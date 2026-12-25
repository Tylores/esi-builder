use std::path::{Path, PathBuf};

use esi_core::{
    AgyProposalEnvelope, ClauseSearchFilter, NewStandard, OntologyFormat, OntologySerializer,
    approve_proposal, build_workstation_ontology, list_clause_entity_mentions, list_entities,
    list_mappings, open_db, parse_agy_json, run_migrations, search_clauses, stage_agy_envelope,
};
use esi_ingest::{
    IEC_61850_STANDARD_ID, SchemaFormat, default_nsd_paths, ingest_iec61850_nsd, ingest_parsed_pdf,
    ingest_supporting_schema, parse_standard_pages, seed_database,
};

fn workspace_data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn temp_test_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "esi_ws_m2_{}_{}",
        tag,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn temp_db_migrations_nsd_ingest_lookup_and_roundtrip_turtle_export() {
    let dir = temp_test_dir("nsd_roundtrip");
    let db_path = dir.join("workstation.db");

    // 1. Apply migrations (001 + 002) to a temp SQLite DB and verify idempotency
    let mut conn = open_db(&db_path).expect("initialize temp sqlite db");
    run_migrations(&mut conn).expect("re-running migrations must be idempotent");

    // Seed baseline standards (ieee_2030_5, ocpp_2_0) + grid service
    seed_database(&mut conn).expect("seed baseline");

    // 2. Ingest all 4 official data/IEC_61850-*.nsd files and verify resolved LN/DO lookup
    let nsd_paths = default_nsd_paths(&workspace_data_dir());
    assert_eq!(nsd_paths.len(), 4, "expected 4 official IEC 61850 NSD files");

    let (report, nsd_data) =
        ingest_iec61850_nsd(&mut conn, &nsd_paths).expect("ingest IEC 61850 NSD files");
    assert_eq!(report.files_loaded, 4);
    assert!(report.ln_classes_upserted > 50);
    assert!(report.data_objects_upserted > 500);

    // Verify resolved LN/DO lookups (DGEN and MMXU, including inherited DOs)
    assert!(nsd_data.get_ln("DGEN").is_some(), "DGEN LN should exist");
    assert!(nsd_data.get_ln("MMXU").is_some(), "MMXU LN should exist");
    let mmxu_totw = nsd_data
        .get_do_def("MMXU", "TotW")
        .expect("MMXU.TotW must resolve");
    assert_eq!(mmxu_totw.cdc_type, "MV");

    let dgen_search = nsd_data.search("DGEN.WMax", 20);
    assert!(
        dgen_search
            .do_matches
            .iter()
            .any(|m| m.ln_class == "DGEN" && m.do_name.contains("WMax")),
        "expected DGEN.WMax* match in NSD search"
    );

    // Verify SQLite persistence of IEC 61850 entities
    let iec_entities = list_entities(&conn, Some(IEC_61850_STANDARD_ID)).unwrap();
    assert!(iec_entities.iter().any(|e| e.curie == "iec61850:DGEN"));
    assert!(iec_entities.iter().any(|e| e.curie == "iec61850:MMXU"));
    assert!(iec_entities.iter().any(|e| e.curie == "iec61850:MMXU.TotW"));

    // 3. Round-trip agy::parse_agy_json -> pending_review -> explicit approval -> Turtle export
    let agy_envelope = r#"{
        "status": "SUCCESS",
        "structured_output": {
            "summary": "Mapped IEC 61850 DGEN to IEEE 2030.5 DERControl",
            "proposals": [
                {
                    "proposal_type": "mapping_create",
                    "target_table": "mappings",
                    "payload": {
                        "subject_id": "iec61850:DGEN",
                        "predicate_id": "skos:exactMatch",
                        "object_id": "ieee2030_5:DERControl",
                        "mapping_justification": "semapv:ManualMappingCuration",
                        "confidence": 0.93,
                        "author_id": "agent:agy",
                        "comment": "DER generator LN aligned with SEP 2.0 DERControl"
                    },
                    "rationale": "Cross-standard DER control alignment verified against NSD."
                }
            ]
        }
    }"#;

    let parsed: AgyProposalEnvelope = parse_agy_json(agy_envelope).expect("parse agy envelope");
    let staged = stage_agy_envelope(&conn, &parsed, "agent:agy");
    assert_eq!(staged.staged_ids.len(), 1);

    // Approve explicitly
    approve_proposal(&mut conn, staged.staged_ids[0], "human:curator")
        .expect("approve staged mapping");
    assert!(
        list_mappings(&conn, Some("approved"))
            .unwrap()
            .iter()
            .any(|m| m.mapping.subject_id == "iec61850:DGEN"
                && m.mapping.object_id == "ieee2030_5:DERControl")
    );

    let ont = build_workstation_ontology(&conn).expect("build workstation SetOntology");
    let ttl = OntologySerializer::serialize(&ont, OntologyFormat::Turtle)
        .expect("serialize ontology to Turtle");
    assert!(ttl.contains("https://iec.ch/TC57/61850#DGEN"));
    assert!(ttl.contains("https://standards.ieee.org/ieee/2030.5/DERControl"));
    assert!(ttl.contains("owl:equivalentClass"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn supporting_schema_xsd_and_json_schema_ingestion() {
    let dir = temp_test_dir("schemas");
    let db_path = dir.join("workstation.db");
    let mut conn = open_db(&db_path).unwrap();

    // Sample IEEE 2030.5-style XSD fixture
    let xsd_path = dir.join("sep_sample.xsd");
    std::fs::write(
        &xsd_path,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" targetNamespace="urn:ieee:std:2030.5:ns">
  <xs:complexType name="DERControl">
    <xs:annotation><xs:documentation>Distributed energy resource control event.</xs:documentation></xs:annotation>
    <xs:sequence>
      <xs:element name="opModMaxLimW" type="xs:unsignedShort" minOccurs="0"/>
    </xs:sequence>
  </xs:complexType>
</xs:schema>"#,
    )
    .unwrap();

    let xsd_report = ingest_supporting_schema(
        &mut conn,
        &NewStandard {
            id: "ieee_2030_5_xsd".to_string(),
            curie_prefix: "sep2".to_string(),
            title: "IEEE 2030.5 XSD".to_string(),
            version: "2018".to_string(),
            namespace_iri: "https://standards.ieee.org/ieee/2030.5/".to_string(),
        },
        &[xsd_path],
        SchemaFormat::Xsd,
    )
    .expect("ingest XSD");
    assert!(xsd_report.classes_upserted >= 1);
    let xsd_entities = list_entities(&conn, Some("ieee_2030_5_xsd")).unwrap();
    assert!(xsd_entities.iter().any(|e| e.curie == "sep2:DERControl"));

    // Sample OCPP 2.0-style JSON Schema fixture
    let json_path = dir.join("ChargingProfile.json");
    std::fs::write(
        &json_path,
        r##"{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "ChargingProfileType",
  "type": "object",
  "definitions": {
    "ChargingRateUnitEnumType": {
      "type": "string",
      "enum": ["W", "A"]
    }
  },
  "properties": {
    "stackLevel": { "type": "integer", "description": "Stack priority level" },
    "chargingRateUnit": { "$ref": "#/definitions/ChargingRateUnitEnumType" }
  }
}"##,
    )
    .unwrap();

    let json_report = ingest_supporting_schema(
        &mut conn,
        &NewStandard {
            id: "ocpp_2_0_schema".to_string(),
            curie_prefix: "ocpp2".to_string(),
            title: "OCPP 2.0.1 JSON Schema".to_string(),
            version: "2.0.1".to_string(),
            namespace_iri: "https://openchargealliance.org/protocols/ocpp-2.0.1#".to_string(),
        },
        &[json_path],
        SchemaFormat::JsonSchema,
    )
    .expect("ingest JSON Schema");
    assert!(json_report.classes_upserted >= 1);
    assert!(json_report.enumerations_upserted >= 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_level_pdf_indexing_populates_blocks_clauses_fts_and_mentions() {
    let dir = temp_test_dir("pdf");
    let db_path = dir.join("workstation.db");
    let mut conn = open_db(&db_path).unwrap();

    let pages = vec![(
        15usize,
        r#"
IEEE Std 1547-2018
5.3.2 Active Power and Reactive Power Controls
A DER shall support IEEE 1547 Category III Volt-Var response and honor DERControl setpoints mapped to DGEN.WMax. A Charging Station should process SetChargingProfileRequest per K01.FR.01.

Table 5 — Grid Support Requirements
Standard      Identifier              Modality
IEEE 2030.5   DERControl              shall
OCPP 2.0      ChargingProfile         should
15
"#
        .to_string(),
    )];

    let parsed = parse_standard_pages(&pages);
    let report = ingest_parsed_pdf(
        &mut conn,
        &NewStandard {
            id: "ieee_1547".to_string(),
            curie_prefix: "ieee1547".to_string(),
            title: "IEEE Std 1547-2018".to_string(),
            version: "2018".to_string(),
            namespace_iri: "https://standards.ieee.org/ieee/1547/".to_string(),
        },
        "ieee1547_sample.pdf",
        "sha256-sample",
        &parsed,
    )
    .expect("ingest parsed PDF");

    assert_eq!(report.page_count, 1);
    assert_eq!(report.blocks_inserted, 2);
    assert!(report.clauses_inserted >= 4);
    assert!(report.mentions_inserted >= 5);

    // Search via FTS5 filtered by standard_id and modality = "shall"
    let hits = search_clauses(
        &conn,
        &ClauseSearchFilter {
            query: "Volt-Var".to_string(),
            standard_id: Some("ieee_1547".to_string()),
            modality: Some("shall".to_string()),
            limit: Some(10),
        },
    )
    .unwrap();
    assert_eq!(hits.len(), 1);
    let mentions = list_clause_entity_mentions(&conn, hits[0].clause.id).unwrap();
    assert!(mentions
        .iter()
        .any(|m| m.entity_kind == "ieee1547" && m.entity_value == "Volt-Var"));
    assert!(mentions
        .iter()
        .any(|m| m.entity_kind == "iec61850" && m.entity_value == "DGEN.WMax"));
    assert!(mentions
        .iter()
        .any(|m| m.entity_kind == "ieee2030_5" && m.entity_value == "DERControl"));

    let _ = std::fs::remove_dir_all(&dir);
}
