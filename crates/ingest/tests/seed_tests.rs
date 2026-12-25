use esi_core::{
    ClauseSearchFilter, list_grid_services, list_pending_reviews, list_standards, open_in_memory,
    search_clauses,
};
use esi_ingest::{parser_for_kind, seed_database};

#[test]
fn seed_database_is_idempotent_and_populates_expected_records() {
    let mut conn = open_in_memory().expect("open in-memory db");

    let first = seed_database(&mut conn).expect("first seed");
    assert_eq!(first.standards, 2);
    assert_eq!(first.grid_services, 1);
    assert_eq!(first.pending_proposals_created, 1);

    let second = seed_database(&mut conn).expect("second seed");
    assert_eq!(second.pending_proposals_created, 0);

    let standards = list_standards(&conn).unwrap();
    let std_ids: Vec<&str> = standards.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(std_ids, vec!["ieee_2030_5", "ocpp_2_0"]);

    let services = list_grid_services(&conn).unwrap();
    assert_eq!(services.len(), 1);
    assert_eq!(services[0].id, "managed_ev_charging");

    let pending = list_pending_reviews(&conn, Some("pending")).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].proposal_type, "mapping_create");

    let shall_clauses = search_clauses(
        &conn,
        &ClauseSearchFilter {
            query: String::new(),
            standard_id: None,
            modality: Some("shall".to_string()),
            limit: Some(20),
        },
    )
    .unwrap();
    assert!(shall_clauses.len() >= 2);
}

#[test]
fn parser_registry_resolves_all_standard_parser_kinds() {
    for (kind, expected_artifact) in [
        ("pdf_sentences", "pdf"),
        ("xsd", "xsd"),
        ("nsd", "nsd"),
        ("json_schema", "json_schema"),
    ] {
        let parser = parser_for_kind(kind).expect("parser kind should resolve");
        assert_eq!(parser.artifact_type(), expected_artifact);
    }
}
