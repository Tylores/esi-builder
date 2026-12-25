use std::collections::{BTreeMap, HashMap};

use horned_owl::model::{
    Annotation, AnnotationAssertion, AnnotationValue, ArcStr, Build, ClassExpression,
    DeclareAnnotationProperty, DeclareClass, DeclareDatatype, DeclareNamedIndividual,
    DeclareObjectProperty, EquivalentClasses, Literal, MutableOntology, OntologyAnnotation,
    OntologyID, SubClassOf,
};
use horned_owl::ontology::set::SetOntology;
use horned_owl::vocab::RDFS;
use rusqlite::Connection;

use crate::db::{
    list_entities, list_esi_phases, list_grid_services, list_mappings, list_phase_bindings,
    list_standards,
};
use crate::error::{Result, WorkstationError};
use crate::ontology::base_ontology::{BaseOntologySeed, SeedConceptMatcher, SeedMatchResult};
use crate::ontology::serializer::{OntologyFormat, OntologySerializer};

pub const WORKSTATION_ONTOLOGY_IRI: &str = "https://esi.ontology.local/workstation";
pub const ESI_VOCAB_NS: &str = "https://esi.ontology.local/vocab#";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CandidateSeedMapping {
    pub entity_curie: String,
    pub entity_label: String,
    pub standard_id: String,
    pub match_result: SeedMatchResult,
    pub suggested_predicate: String,
}

fn build_curie_map(conn: &Connection) -> Result<BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    map.insert(
        "owl".to_string(),
        "http://www.w3.org/2002/07/owl#".to_string(),
    );
    map.insert(
        "rdf".to_string(),
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#".to_string(),
    );
    map.insert(
        "rdfs".to_string(),
        "http://www.w3.org/2000/01/rdf-schema#".to_string(),
    );
    map.insert(
        "skos".to_string(),
        "http://www.w3.org/2004/02/skos/core#".to_string(),
    );
    map.insert(
        "semapv".to_string(),
        "https://w3id.org/semapv/vocab/".to_string(),
    );
    map.insert(
        "xsd".to_string(),
        "http://www.w3.org/2001/XMLSchema#".to_string(),
    );
    map.insert("esi".to_string(), ESI_VOCAB_NS.to_string());

    for std_row in list_standards(conn)? {
        map.insert(std_row.curie_prefix, std_row.namespace_iri);
    }
    Ok(map)
}

fn expand_curie(curie: &str, curie_map: &BTreeMap<String, String>) -> Result<String> {
    if curie.starts_with("http://") || curie.starts_with("https://") || curie.starts_with("urn:") {
        return Ok(curie.to_string());
    }
    let (prefix, local) = curie
        .split_once(':')
        .ok_or_else(|| WorkstationError::UnresolvedCurie(curie.to_string()))?;
    let base = curie_map
        .get(prefix)
        .ok_or_else(|| WorkstationError::UnresolvedCurie(curie.to_string()))?;
    Ok(format!("{base}{local}"))
}

fn sanitize_tsv_cell(value: &str) -> String {
    value.replace(['\t', '\r', '\n'], " ")
}

fn mk_ann(ap: horned_owl::model::AnnotationProperty<ArcStr>, av: AnnotationValue<ArcStr>) -> Annotation<ArcStr> {
    Annotation {
        ap,
        av,
        ann: Default::default(),
    }
}

/// Export curated (approved) cross-standard mappings in SSSOM TSV format with a YAML header block.
pub fn export_sssom_tsv(conn: &Connection) -> Result<String> {
    let curie_map = build_curie_map(conn)?;
    let mappings = list_mappings(conn, Some("approved"))?;

    let mut out = String::new();
    out.push_str("#curie_map:\n");
    for (prefix, iri) in &curie_map {
        out.push_str(&format!("#  {prefix}: {iri}\n"));
    }
    out.push_str(&format!(
        "#mapping_set_id: {WORKSTATION_ONTOLOGY_IRI}/mappings.sssom.tsv\n"
    ));
    out.push_str("#mapping_set_title: ESI Ontology Workstation Curated Mappings\n");
    out.push_str("#license: https://creativecommons.org/publicdomain/zero/1.0/\n");

    out.push_str(
        "subject_id\tsubject_label\tpredicate_id\tobject_id\tobject_label\tmapping_justification\tconfidence\tauthor_id\treviewer_id\tcomment\n",
    );

    for detail in mappings {
        let m = &detail.mapping;
        let confidence = m.confidence.map(|c| format!("{c:.4}")).unwrap_or_default();
        let reviewer = m.reviewer_id.as_deref().unwrap_or("");
        let comment = m.comment.as_deref().unwrap_or("");

        let cols = [
            sanitize_tsv_cell(&m.subject_id),
            sanitize_tsv_cell(&detail.subject_label),
            sanitize_tsv_cell(&m.predicate_id),
            sanitize_tsv_cell(&m.object_id),
            sanitize_tsv_cell(&detail.object_label),
            sanitize_tsv_cell(&m.mapping_justification),
            confidence,
            sanitize_tsv_cell(&m.author_id),
            sanitize_tsv_cell(reviewer),
            sanitize_tsv_cell(comment),
        ];
        out.push_str(&cols.join("\t"));
        out.push('\n');
    }

    Ok(out)
}

/// Construct an OWL 2.0 [`SetOntology<ArcStr>`] from registered entities, approved SSSOM mappings,
/// and ESI lifecycle phase bindings across the 5 fixed phases (`discovery`, `negotiation`,
/// `dispatch`, `telemetry`, `settlement`).
pub fn build_workstation_ontology(conn: &Connection) -> Result<SetOntology<ArcStr>> {
    let curie_map = build_curie_map(conn)?;
    let entities = list_entities(conn, None)?;
    let mappings = list_mappings(conn, Some("approved"))?;
    let phases = list_esi_phases(conn)?;
    let services = list_grid_services(conn)?;

    let b = Build::new_arc();
    let mut ont: SetOntology<ArcStr> = SetOntology::new();

    ont.insert(OntologyID {
        iri: Some(b.iri(WORKSTATION_ONTOLOGY_IRI)),
        viri: None,
    });
    ont.insert(OntologyAnnotation(mk_ann(
        b.annotation_property(RDFS::Label),
        AnnotationValue::Literal(Literal::Simple {
            literal: "ESI Ontology Workstation".to_string(),
        }),
    )));

    // Declare core ESI lifecycle classes & annotation properties
    let esi_phase_cls = b.class(format!("{ESI_VOCAB_NS}EsiPhase"));
    let esi_service_cls = b.class(format!("{ESI_VOCAB_NS}GridService"));
    let bound_to_phase_ap = b.annotation_property(format!("{ESI_VOCAB_NS}boundToPhase"));
    let supports_service_ap = b.annotation_property(format!("{ESI_VOCAB_NS}supportsService"));
    ont.insert(DeclareClass(esi_phase_cls.clone()));
    ont.insert(DeclareClass(esi_service_cls.clone()));
    ont.insert(DeclareAnnotationProperty(bound_to_phase_ap.clone()));
    ont.insert(DeclareAnnotationProperty(supports_service_ap.clone()));

    for phase in &phases {
        let phase_iri = b.iri(format!("{ESI_VOCAB_NS}phase/{}", phase.id));
        let phase_ind = b.named_individual(phase_iri.clone());
        ont.insert(DeclareNamedIndividual(phase_ind.clone()));
        ont.insert(horned_owl::model::ClassAssertion {
            ce: ClassExpression::Class(esi_phase_cls.clone()),
            i: phase_ind.into(),
        });
        ont.insert(AnnotationAssertion {
            subject: phase_iri.clone().into(),
            ann: mk_ann(
                b.annotation_property(RDFS::Label),
                AnnotationValue::Literal(Literal::Simple {
                    literal: phase.id.clone(),
                }),
            ),
        });
        ont.insert(AnnotationAssertion {
            subject: phase_iri.into(),
            ann: mk_ann(
                b.annotation_property(RDFS::Comment),
                AnnotationValue::Literal(Literal::Simple {
                    literal: phase.description.clone(),
                }),
            ),
        });
    }

    let mut entity_types: HashMap<String, String> = HashMap::new();

    for entity in &entities {
        let iri_str = expand_curie(&entity.curie, &curie_map)?;
        let iri = b.iri(iri_str);
        entity_types.insert(entity.curie.clone(), entity.entity_type.clone());

        match entity.entity_type.as_str() {
            "property" => {
                ont.insert(DeclareObjectProperty(b.object_property(iri.clone())));
            }
            "datatype" => {
                ont.insert(DeclareDatatype(b.datatype(iri.clone())));
            }
            "enum_value" => {
                ont.insert(DeclareNamedIndividual(b.named_individual(iri.clone())));
            }
            _ => {
                // class, logical_node, command
                ont.insert(DeclareClass(b.class(iri.clone())));
            }
        }

        ont.insert(AnnotationAssertion {
            subject: iri.clone().into(),
            ann: mk_ann(
                b.annotation_property(RDFS::Label),
                AnnotationValue::Literal(Literal::Simple {
                    literal: entity.label.clone(),
                }),
            ),
        });

        if let Some(def) = entity.definition.as_deref().filter(|d| !d.trim().is_empty()) {
            ont.insert(AnnotationAssertion {
                subject: iri.into(),
                ann: mk_ann(
                    b.annotation_property(RDFS::Comment),
                    AnnotationValue::Literal(Literal::Simple {
                        literal: def.to_string(),
                    }),
                ),
            });
        }
    }

    // Export approved SSSOM mappings
    for detail in &mappings {
        let m = &detail.mapping;
        let subj_iri_str = expand_curie(&m.subject_id, &curie_map)?;
        let obj_iri_str = expand_curie(&m.object_id, &curie_map)?;
        let pred_iri_str = expand_curie(&m.predicate_id, &curie_map)?;

        let subj_is_class = is_class_like(entity_types.get(&m.subject_id).map(String::as_str));
        let obj_is_class = is_class_like(entity_types.get(&m.object_id).map(String::as_str));

        match (m.predicate_id.as_str(), subj_is_class && obj_is_class) {
            ("owl:equivalentClass" | "skos:exactMatch", true) => {
                ont.insert(EquivalentClasses(vec![
                    ClassExpression::Class(b.class(subj_iri_str.clone())),
                    ClassExpression::Class(b.class(obj_iri_str.clone())),
                ]));
            }
            ("rdfs:subClassOf" | "skos:broadMatch", true) => {
                ont.insert(SubClassOf {
                    sub: ClassExpression::Class(b.class(subj_iri_str.clone())),
                    sup: ClassExpression::Class(b.class(obj_iri_str.clone())),
                });
            }
            ("skos:narrowMatch", true) => {
                ont.insert(SubClassOf {
                    sub: ClassExpression::Class(b.class(obj_iri_str.clone())),
                    sup: ClassExpression::Class(b.class(subj_iri_str.clone())),
                });
            }
            _ => {
                let ap = b.annotation_property(pred_iri_str);
                ont.insert(DeclareAnnotationProperty(ap.clone()));
                ont.insert(AnnotationAssertion {
                    subject: b.iri(subj_iri_str).into(),
                    ann: mk_ann(ap, AnnotationValue::IRI(b.iri(obj_iri_str))),
                });
            }
        }
    }

    // Export ESI grid services and lifecycle phase bindings
    for svc in &services {
        let svc_iri = b.iri(format!("{ESI_VOCAB_NS}service/{}", svc.id));
        let svc_ind = b.named_individual(svc_iri.clone());
        ont.insert(DeclareNamedIndividual(svc_ind.clone()));
        ont.insert(horned_owl::model::ClassAssertion {
            ce: ClassExpression::Class(esi_service_cls.clone()),
            i: svc_ind.into(),
        });
        ont.insert(AnnotationAssertion {
            subject: svc_iri.clone().into(),
            ann: mk_ann(
                b.annotation_property(RDFS::Label),
                AnnotationValue::Literal(Literal::Simple {
                    literal: svc.name.clone(),
                }),
            ),
        });
        ont.insert(AnnotationAssertion {
            subject: svc_iri.clone().into(),
            ann: mk_ann(
                b.annotation_property(RDFS::Comment),
                AnnotationValue::Literal(Literal::Simple {
                    literal: svc.description.clone(),
                }),
            ),
        });

        for binding in list_phase_bindings(conn, &svc.id)? {
            let entity_iri_str = expand_curie(&binding.entity_curie, &curie_map)?;
            let entity_iri = b.iri(entity_iri_str);
            let phase_iri = b.iri(format!("{ESI_VOCAB_NS}phase/{}", binding.phase_id));
            ont.insert(AnnotationAssertion {
                subject: entity_iri.clone().into(),
                ann: mk_ann(bound_to_phase_ap.clone(), AnnotationValue::IRI(phase_iri)),
            });
            ont.insert(AnnotationAssertion {
                subject: entity_iri.into(),
                ann: mk_ann(
                    supports_service_ap.clone(),
                    AnnotationValue::IRI(svc_iri.clone()),
                ),
            });
        }
    }

    Ok(ont)
}

/// Export the workstation ontology in any format supported by [`OntologySerializer`]
/// (`Turtle`, `JsonLd`, `Ofn`, `RdfXml`, `Mermaid`).
pub fn export_ontology(conn: &Connection, format: OntologyFormat) -> Result<String> {
    let ont = build_workstation_ontology(conn)?;
    OntologySerializer::serialize(&ont, format).map_err(|e| WorkstationError::Owl(e.to_string()))
}

/// Export registered entities, approved mappings, and ESI lifecycle links as OWL 2.0 Turtle (`.ttl`).
pub fn export_owl_turtle(conn: &Connection) -> Result<String> {
    export_ontology(conn, OntologyFormat::Turtle)
}

/// Match registered SQLite entities against a loaded [`BaseOntologySeed`] to suggest
/// candidate cross-ontology mappings (never writes directly to live tables).
pub fn suggest_seed_mappings(
    conn: &Connection,
    seed: &BaseOntologySeed,
    standard_filter: Option<&str>,
) -> Result<Vec<CandidateSeedMapping>> {
    let entities = list_entities(conn, standard_filter)?;
    let mut suggestions = Vec::new();

    for entity in entities {
        let def = entity.definition.as_deref().unwrap_or("");
        if let Some(m) = SeedConceptMatcher::match_term(&entity.label, def, seed) {
            let predicate = if m.suggested_mapping == "equivalentClass" {
                "owl:equivalentClass".to_string()
            } else {
                "rdfs:subClassOf".to_string()
            };
            suggestions.push(CandidateSeedMapping {
                entity_curie: entity.curie,
                entity_label: entity.label,
                standard_id: entity.standard_id,
                match_result: m,
                suggested_predicate: predicate,
            });
        }
    }

    Ok(suggestions)
}

fn is_class_like(entity_type: Option<&str>) -> bool {
    matches!(
        entity_type,
        Some("class" | "logical_node" | "command") | None
    )
}
