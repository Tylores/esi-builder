use esi_core::{
    AgyProposalEnvelope, BaseOntologyLoader, ClauseImpactPayload, ClauseSearchFilter, GridService,
    MappingCreatePayload, MappingRejectPayload, MappingUpdatePayload, NewClause, NewEntity,
    NewStandard, OntologyFormat, OntologySerializer, PhaseBindingPayload, StageProposalInput,
    WORKSTATION_ONTOLOGY_IRI, WorkstationError, approve_proposal, bind_entity_to_phase,
    build_workstation_ontology, export_ontology, export_owl_turtle, export_sssom_tsv,
    get_pending_review, insert_clause, list_clause_impacts, list_esi_phases, list_mappings,
    list_phase_bindings, open_in_memory, parse_agy_json, reject_proposal, run_migrations,
    search_clauses, stage_agy_envelope, stage_proposal, suggest_seed_mappings, upsert_entity,
    upsert_grid_service, upsert_standard,
};
use rusqlite::Connection;

fn setup_fixture_db() -> (Connection, i64, i64) {
    let conn = open_in_memory().expect("open in-memory db");

    upsert_standard(
        &conn,
        &NewStandard {
            id: "ieee_2030_5".to_string(),
            curie_prefix: "ieee2030_5".to_string(),
            title: "IEEE 2030.5".to_string(),
            version: "2018".to_string(),
            namespace_iri: "https://standards.ieee.org/ieee/2030.5/".to_string(),
        },
    )
    .unwrap();

    upsert_standard(
        &conn,
        &NewStandard {
            id: "ocpp_2_0".to_string(),
            curie_prefix: "ocpp2_0".to_string(),
            title: "OCPP 2.0.1".to_string(),
            version: "2.0.1".to_string(),
            namespace_iri: "https://openchargealliance.org/protocols/ocpp-2.0.1#".to_string(),
        },
    )
    .unwrap();

    let c1 = insert_clause(
        &conn,
        &NewClause {
            standard_id: "ieee_2030_5".to_string(),
            artifact_id: None,
            section_ref: "10.7.1".to_string(),
            sentence_index: 0,
            text: "A DER client shall honor active power dispatch setpoints within the ramp window."
                .to_string(),
            text_hash: "hash-1".to_string(),
            modality: "shall".to_string(),
            page_num: Some(142),
        },
    )
    .unwrap();

    let _c2 = insert_clause(
        &conn,
        &NewClause {
            standard_id: "ieee_2030_5".to_string(),
            artifact_id: None,
            section_ref: "10.7.2".to_string(),
            sentence_index: 0,
            text: "A DER client should randomize dispatch start times to smooth aggregate load."
                .to_string(),
            text_hash: "hash-2".to_string(),
            modality: "should".to_string(),
            page_num: Some(144),
        },
    )
    .unwrap();

    let c3 = insert_clause(
        &conn,
        &NewClause {
            standard_id: "ocpp_2_0".to_string(),
            artifact_id: None,
            section_ref: "K01.FR.01".to_string(),
            sentence_index: 0,
            text: "The Charging Station shall apply the highest stackLevel ChargingProfile during dispatch."
                .to_string(),
            text_hash: "hash-3".to_string(),
            modality: "shall".to_string(),
            page_num: Some(312),
        },
    )
    .unwrap();

    let _c4 = insert_clause(
        &conn,
        &NewClause {
            standard_id: "ocpp_2_0".to_string(),
            artifact_id: None,
            section_ref: "E01.FR.09".to_string(),
            sentence_index: 0,
            text: "The CSMS may request charging needs prior to dispatch.".to_string(),
            text_hash: "hash-4".to_string(),
            modality: "may".to_string(),
            page_num: Some(204),
        },
    )
    .unwrap();

    upsert_entity(
        &conn,
        &NewEntity {
            curie: "ieee2030_5:DERControl".to_string(),
            standard_id: "ieee_2030_5".to_string(),
            label: "DERControl".to_string(),
            entity_type: "class".to_string(),
            source_path: Some("/sep2/DERControl".to_string()),
            definition: Some("Scheduled DER power control event.".to_string()),
            source_clause_id: Some(c1),
        },
    )
    .unwrap();

    upsert_entity(
        &conn,
        &NewEntity {
            curie: "ocpp2_0:ChargingProfile".to_string(),
            standard_id: "ocpp_2_0".to_string(),
            label: "ChargingProfile".to_string(),
            entity_type: "class".to_string(),
            source_path: Some("#/definitions/ChargingProfileType".to_string()),
            definition: Some("EV charging power limit profile.".to_string()),
            source_clause_id: Some(c3),
        },
    )
    .unwrap();

    upsert_entity(
        &conn,
        &NewEntity {
            curie: "ieee2030_5:MirrorUsagePoint".to_string(),
            standard_id: "ieee_2030_5".to_string(),
            label: "MirrorUsagePoint".to_string(),
            entity_type: "class".to_string(),
            source_path: Some("/sep2/MirrorUsagePoint".to_string()),
            definition: Some("Mirrored metering point.".to_string()),
            source_clause_id: None,
        },
    )
    .unwrap();

    upsert_entity(
        &conn,
        &NewEntity {
            curie: "ocpp2_0:MeterValuesRequest".to_string(),
            standard_id: "ocpp_2_0".to_string(),
            label: "MeterValuesRequest".to_string(),
            entity_type: "command".to_string(),
            source_path: Some("#/messages/MeterValuesRequest".to_string()),
            definition: Some("Periodic sampled meter readings.".to_string()),
            source_clause_id: None,
        },
    )
    .unwrap();

    upsert_grid_service(
        &conn,
        &GridService {
            id: "managed_ev_charging".to_string(),
            name: "Managed EV Charging".to_string(),
            description: "Coordinated EVSE charging service.".to_string(),
        },
    )
    .unwrap();

    (conn, c1, c3)
}

#[test]
fn migration_idempotency_and_fixed_phases() {
    let mut conn = open_in_memory().expect("first init");
    // Re-running migrations repeatedly must succeed idempotently.
    run_migrations(&mut conn).expect("second migration run");
    run_migrations(&mut conn).expect("third migration run");

    let phases = list_esi_phases(&conn).expect("list esi_phases");
    let phase_ids: Vec<&str> = phases.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        phase_ids,
        vec![
            "discovery",
            "negotiation",
            "dispatch",
            "telemetry",
            "settlement"
        ]
    );

    let fk_enabled: i64 = conn
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .unwrap();
    assert_eq!(fk_enabled, 1);
}

#[test]
fn fts5_search_with_standard_and_modality_filters() {
    let (conn, c1, _) = setup_fixture_db();

    // Unfiltered FTS5 query matches across both standards and all modalities
    let all_dispatch = search_clauses(
        &conn,
        &ClauseSearchFilter {
            query: "dispatch".to_string(),
            standard_id: None,
            modality: None,
            limit: Some(20),
        },
    )
    .unwrap();
    assert_eq!(all_dispatch.len(), 4);

    // Filter by modality = "shall"
    let shall_only = search_clauses(
        &conn,
        &ClauseSearchFilter {
            query: "dispatch".to_string(),
            standard_id: None,
            modality: Some("shall".to_string()),
            limit: Some(20),
        },
    )
    .unwrap();
    assert_eq!(shall_only.len(), 2);
    assert!(shall_only.iter().all(|r| r.clause.modality == "shall"));

    // Filter by standard_id = "ieee_2030_5" AND modality = "should"
    let ieee_should = search_clauses(
        &conn,
        &ClauseSearchFilter {
            query: "dispatch".to_string(),
            standard_id: Some("ieee_2030_5".to_string()),
            modality: Some("should".to_string()),
            limit: Some(20),
        },
    )
    .unwrap();
    assert_eq!(ieee_should.len(), 1);
    assert_eq!(ieee_should[0].clause.section_ref, "10.7.2");

    // Verify FTS5 syntax-error fallback handles dotted/special tokens gracefully
    let special = search_clauses(
        &conn,
        &ClauseSearchFilter {
            query: "10.7.1".to_string(),
            standard_id: None,
            modality: None,
            limit: Some(20),
        },
    )
    .unwrap();
    assert_eq!(special.len(), 1);
    assert_eq!(special[0].clause.id, c1);

    // Verify UPDATE trigger syncs FTS index
    conn.execute(
        "UPDATE clauses SET text = 'Updated clause text mentioning inverter frequency.' WHERE id = ?1",
        [c1],
    )
    .unwrap();
    let updated_hits = search_clauses(
        &conn,
        &ClauseSearchFilter {
            query: "inverter".to_string(),
            standard_id: None,
            modality: None,
            limit: Some(10),
        },
    )
    .unwrap();
    assert_eq!(updated_hits.len(), 1);
    assert_eq!(updated_hits[0].clause.id, c1);
}

#[test]
fn atomic_pending_review_approval_and_rejection() {
    let (mut conn, c1, _) = setup_fixture_db();

    // 1. Stage mapping_create proposal
    let mapping_payload = MappingCreatePayload {
        subject_id: "ieee2030_5:DERControl".to_string(),
        predicate_id: "skos:exactMatch".to_string(),
        object_id: "ocpp2_0:ChargingProfile".to_string(),
        mapping_justification: "semapv:SemanticSimilarityThresholdMatching".to_string(),
        confidence: Some(0.92),
        author_id: Some("agent:agy".to_string()),
        comment: Some("Matched dispatch control objects".to_string()),
    };
    let p_map = stage_proposal(
        &conn,
        &StageProposalInput {
            proposal_type: "mapping_create".to_string(),
            target_table: "mappings".to_string(),
            target_id: None,
            payload_json: serde_json::to_string(&mapping_payload).unwrap(),
            rationale: "Both express scheduled power limits.".to_string(),
            proposed_by: "agent:agy".to_string(),
        },
    )
    .unwrap();

    // Approval gate: live mappings table must still be empty prior to approval
    assert!(list_mappings(&conn, None).unwrap().is_empty());

    // Approve atomically
    let outcome = approve_proposal(&mut conn, p_map, "human:alice").unwrap();
    assert_eq!(outcome.proposal_type, "mapping_create");

    let live_mappings = list_mappings(&conn, Some("approved")).unwrap();
    assert_eq!(live_mappings.len(), 1);
    assert_eq!(live_mappings[0].mapping.subject_id, "ieee2030_5:DERControl");
    assert_eq!(
        live_mappings[0].mapping.reviewer_id.as_deref(),
        Some("human:alice")
    );

    let reviewed = get_pending_review(&conn, p_map).unwrap().unwrap();
    assert_eq!(reviewed.status, "approved");
    assert!(reviewed.reviewed_at.is_some());

    // Re-approving the same proposal must fail
    let dup = approve_proposal(&mut conn, p_map, "human:alice");
    assert!(matches!(dup, Err(WorkstationError::ProposalNotPending(_, _))));

    // 2. Stage and approve phase_binding
    let binding_payload = PhaseBindingPayload {
        service_id: "managed_ev_charging".to_string(),
        phase_id: "dispatch".to_string(),
        entity_curie: "ieee2030_5:DERControl".to_string(),
        role_note: Some("Dispatches active power ceiling".to_string()),
    };
    let p_bind = stage_proposal(
        &conn,
        &StageProposalInput {
            proposal_type: "phase_binding".to_string(),
            target_table: "esi_phase_bindings".to_string(),
            target_id: None,
            payload_json: serde_json::to_string(&binding_payload).unwrap(),
            rationale: "Bind DERControl to dispatch phase.".to_string(),
            proposed_by: "agent:agy".to_string(),
        },
    )
    .unwrap();
    approve_proposal(&mut conn, p_bind, "human:alice").unwrap();
    let bindings = list_phase_bindings(&conn, "managed_ev_charging").unwrap();
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0].phase_id, "dispatch");
    assert_eq!(bindings[0].entity_curie, "ieee2030_5:DERControl");

    // 3. Stage and approve clause_impact
    let impact_payload = ClauseImpactPayload {
        clause_id: c1,
        service_id: "managed_ev_charging".to_string(),
        phase_id: "dispatch".to_string(),
        impact_summary: "Enforces ramp-bounded setpoint tracking.".to_string(),
        verified_by: None,
    };
    let p_impact = stage_proposal(
        &conn,
        &StageProposalInput {
            proposal_type: "clause_impact".to_string(),
            target_table: "clause_impacts".to_string(),
            target_id: None,
            payload_json: serde_json::to_string(&impact_payload).unwrap(),
            rationale: "Clause 10.7.1 governs dispatch ramp timing.".to_string(),
            proposed_by: "agent:agy".to_string(),
        },
    )
    .unwrap();
    approve_proposal(&mut conn, p_impact, "human:alice").unwrap();
    let impacts = list_clause_impacts(&conn, "managed_ev_charging").unwrap();
    assert_eq!(impacts.len(), 1);
    assert_eq!(impacts[0].verified_by.as_deref(), Some("human:alice"));

    // 4. Stage mapping_update and mapping_reject
    let mapping_id = live_mappings[0].mapping.id;
    let p_upd = stage_proposal(
        &conn,
        &StageProposalInput {
            proposal_type: "mapping_update".to_string(),
            target_table: "mappings".to_string(),
            target_id: Some(mapping_id.to_string()),
            payload_json: serde_json::to_string(&MappingUpdatePayload {
                mapping_id: None,
                predicate_id: None,
                mapping_justification: None,
                confidence: Some(0.95),
                review_status: Some("approved".to_string()),
                comment: Some("Refined confidence".to_string()),
            })
            .unwrap(),
            rationale: "Higher confidence after cross-checking spec.".to_string(),
            proposed_by: "agent:agy".to_string(),
        },
    )
    .unwrap();
    approve_proposal(&mut conn, p_upd, "human:bob").unwrap();
    assert_eq!(
        list_mappings(&conn, Some("approved")).unwrap()[0]
            .mapping
            .confidence,
        Some(0.95)
    );

    // 5. Reject a staged proposal without mutating live tables
    let p_rej = stage_proposal(
        &conn,
        &StageProposalInput {
            proposal_type: "mapping_reject".to_string(),
            target_table: "mappings".to_string(),
            target_id: Some(mapping_id.to_string()),
            payload_json: serde_json::to_string(&MappingRejectPayload {
                mapping_id: None,
                comment: Some("False alarm".to_string()),
            })
            .unwrap(),
            rationale: "Suggest rejecting mapping".to_string(),
            proposed_by: "agent:agy".to_string(),
        },
    )
    .unwrap();
    reject_proposal(&mut conn, p_rej).unwrap();
    assert_eq!(
        get_pending_review(&conn, p_rej).unwrap().unwrap().status,
        "rejected"
    );
    // Live mapping remains approved because the rejection proposal itself was rejected
    assert_eq!(list_mappings(&conn, Some("approved")).unwrap().len(), 1);

    // 6. Verify atomicity: approving a proposal with a broken FK leaves pending_review untouched
    let bad_payload = MappingCreatePayload {
        subject_id: "ieee2030_5:NonExistent".to_string(),
        predicate_id: "skos:exactMatch".to_string(),
        object_id: "ocpp2_0:ChargingProfile".to_string(),
        mapping_justification: "semapv:ManualMappingCuration".to_string(),
        confidence: Some(0.5),
        author_id: None,
        comment: None,
    };
    let p_bad = stage_proposal(
        &conn,
        &StageProposalInput {
            proposal_type: "mapping_create".to_string(),
            target_table: "mappings".to_string(),
            target_id: None,
            payload_json: serde_json::to_string(&bad_payload).unwrap(),
            rationale: "Intentional FK violation test".to_string(),
            proposed_by: "agent:agy".to_string(),
        },
    )
    .unwrap();
    assert!(approve_proposal(&mut conn, p_bad, "human:alice").is_err());
    assert_eq!(
        get_pending_review(&conn, p_bad).unwrap().unwrap().status,
        "pending"
    );
}

#[test]
fn export_sssom_tsv_and_valid_owl2_turtle() {
    let (mut conn, _, _) = setup_fixture_db();

    // Approve two mappings: one skos:exactMatch (owl:equivalentClass) and one skos:closeMatch (annotation)
    let p1 = stage_proposal(
        &conn,
        &StageProposalInput {
            proposal_type: "mapping_create".to_string(),
            target_table: "mappings".to_string(),
            target_id: None,
            payload_json: serde_json::to_string(&MappingCreatePayload {
                subject_id: "ieee2030_5:DERControl".to_string(),
                predicate_id: "skos:exactMatch".to_string(),
                object_id: "ocpp2_0:ChargingProfile".to_string(),
                mapping_justification: "semapv:ManualMappingCuration".to_string(),
                confidence: Some(0.95),
                author_id: Some("agent:agy".to_string()),
                comment: Some("Dispatch power schedule equivalence".to_string()),
            })
            .unwrap(),
            rationale: "Exact dispatch mapping".to_string(),
            proposed_by: "agent:agy".to_string(),
        },
    )
    .unwrap();
    approve_proposal(&mut conn, p1, "human:curator").unwrap();

    let p2 = stage_proposal(
        &conn,
        &StageProposalInput {
            proposal_type: "mapping_create".to_string(),
            target_table: "mappings".to_string(),
            target_id: None,
            payload_json: serde_json::to_string(&MappingCreatePayload {
                subject_id: "ieee2030_5:MirrorUsagePoint".to_string(),
                predicate_id: "skos:closeMatch".to_string(),
                object_id: "ocpp2_0:MeterValuesRequest".to_string(),
                mapping_justification: "semapv:ManualMappingCuration".to_string(),
                confidence: Some(0.82),
                author_id: Some("agent:agy".to_string()),
                comment: Some("Telemetry reporting".to_string()),
            })
            .unwrap(),
            rationale: "Close telemetry mapping".to_string(),
            proposed_by: "agent:agy".to_string(),
        },
    )
    .unwrap();
    approve_proposal(&mut conn, p2, "human:curator").unwrap();

    // SSSOM TSV checks
    let tsv = export_sssom_tsv(&conn).expect("export sssom tsv");
    assert!(tsv.contains("#curie_map:"));
    assert!(tsv.contains("#  ieee2030_5: https://standards.ieee.org/ieee/2030.5/"));
    assert!(tsv.contains("#  ocpp2_0: https://openchargealliance.org/protocols/ocpp-2.0.1#"));
    assert!(tsv.contains("subject_id\tsubject_label\tpredicate_id\tobject_id"));
    assert!(tsv.contains("ieee2030_5:DERControl\tDERControl\tskos:exactMatch\tocpp2_0:ChargingProfile\tChargingProfile"));
    assert!(tsv.contains("ieee2030_5:MirrorUsagePoint\tMirrorUsagePoint\tskos:closeMatch\tocpp2_0:MeterValuesRequest\tMeterValuesRequest"));

    // Bind entity to an ESI phase so lifecycle links are verified in ontology exports
    bind_entity_to_phase(
        &conn,
        "managed_ev_charging",
        "dispatch",
        "ieee2030_5:DERControl",
        Some("Primary dispatch control object"),
    )
    .unwrap();

    // OWL 2.0 Turtle via OntologySerializer
    let ont = build_workstation_ontology(&conn).expect("build workstation SetOntology");
    let ttl = OntologySerializer::serialize(&ont, OntologyFormat::Turtle)
        .expect("serialize ontology to Turtle");
    assert_eq!(ttl, export_owl_turtle(&conn).unwrap());
    assert!(
        ttl.contains(WORKSTATION_ONTOLOGY_IRI),
        "missing ontology IRI in:\n{ttl}"
    );
    assert!(
        ttl.contains("https://standards.ieee.org/ieee/2030.5/DERControl"),
        "missing DERControl IRI in:\n{ttl}"
    );
    assert!(
        ttl.contains("https://openchargealliance.org/protocols/ocpp-2.0.1#ChargingProfile"),
        "missing ChargingProfile IRI in:\n{ttl}"
    );
    assert!(
        ttl.contains("owl:equivalentClass"),
        "missing equivalentClass axiom in:\n{ttl}"
    );
    assert!(
        ttl.contains("closeMatch"),
        "missing closeMatch annotation in:\n{ttl}"
    );
    assert!(
        ttl.contains("boundToPhase") && ttl.contains("phase/dispatch"),
        "missing ESI lifecycle dispatch binding in:\n{ttl}"
    );

    // JSON-LD, OFN, RDF/XML, and Mermaid formats
    let jsonld = export_ontology(&conn, OntologyFormat::JsonLd).expect("export json-ld");
    assert!(jsonld.contains("@context") && jsonld.contains("DERControl"));

    let ofn = export_ontology(&conn, OntologyFormat::Ofn).expect("export ofn");
    assert!(ofn.contains("EquivalentClasses") && ofn.contains("DERControl"));
    // Round-trip parse OFN back through BaseOntologyLoader
    let (_parsed_ont, parsed_seed) =
        BaseOntologyLoader::from_str(&ofn).expect("round-trip parse exported OFN");
    assert!(parsed_seed.top_classes.iter().any(|c| c.name == "DERControl"));

    let rdfxml = export_ontology(&conn, OntologyFormat::RdfXml).expect("export rdf/xml");
    assert!(rdfxml.contains("rdf:RDF") && rdfxml.contains("DERControl"));

    let mermaid = export_ontology(&conn, OntologyFormat::Mermaid).expect("export mermaid");
    assert!(mermaid.contains("classDiagram"));
}

#[test]
fn base_ontology_seed_matcher_and_agy_envelope_round_trip() {
    let (mut conn, _, _) = setup_fixture_db();

    // 1. Optional BaseOntologyLoader + SeedConceptMatcher candidate matching
    let seed_ofn = r#"Prefix(:=<https://esi.ontology.local/seed#>)
Ontology(<https://esi.ontology.local/seed#>
Declaration(Class(<https://esi.ontology.local/seed#DERControl>))
Declaration(Class(<https://esi.ontology.local/seed#ChargingProfile>))
)"#;
    let (_ont, seed) = BaseOntologyLoader::from_str(seed_ofn).unwrap();
    let suggestions = suggest_seed_mappings(&conn, &seed, None).unwrap();
    assert!(
        suggestions
            .iter()
            .any(|s| s.entity_curie == "ieee2030_5:DERControl"
                && s.suggested_predicate == "owl:equivalentClass")
    );

    // 2. Parse a sample agy JSON envelope -> stage strictly to pending_review -> approve -> Turtle
    let agy_stdout = r#"{
        "status": "SUCCESS",
        "structured_output": {
            "summary": "Matched DERControl to ChargingProfile",
            "proposals": [
                {
                    "proposal_type": "mapping_create",
                    "target_table": "mappings",
                    "payload": {
                        "subject_id": "ieee2030_5:DERControl",
                        "predicate_id": "skos:exactMatch",
                        "object_id": "ocpp2_0:ChargingProfile",
                        "mapping_justification": "semapv:SemanticSimilarityThresholdMatching",
                        "confidence": 0.94,
                        "author_id": "agent:agy"
                    },
                    "rationale": "Both govern scheduled power limits during dispatch."
                }
            ]
        }
    }"#;

    let env: AgyProposalEnvelope = parse_agy_json(agy_stdout).unwrap();
    let report = stage_agy_envelope(&conn, &env, "agent:agy");
    assert_eq!(report.staged_ids.len(), 1);
    assert!(list_mappings(&conn, None).unwrap().is_empty());

    approve_proposal(&mut conn, report.staged_ids[0], "human:reviewer").unwrap();
    let ttl = export_owl_turtle(&conn).unwrap();
    assert!(ttl.contains("owl:equivalentClass"));
}
