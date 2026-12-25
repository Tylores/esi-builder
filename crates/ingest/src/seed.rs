use esi_core::{
    GridService, MappingCreatePayload, NewClause, NewEntity, NewStandard, StageProposalInput,
    bind_entity_to_phase, insert_clause, list_pending_reviews, stage_proposal, upsert_entity,
    upsert_grid_service, upsert_standard,
};
use rusqlite::{Connection, params};

use crate::parser::IngestError;

/// Summary of records seeded by [`seed_database`].
#[derive(Debug, Clone)]
pub struct SeedSummary {
    pub standards: usize,
    pub clauses: usize,
    pub entities: usize,
    pub grid_services: usize,
    pub pending_proposals_created: usize,
}

/// Idempotently populate the database with Milestone 1 sample standards (`ieee_2030_5`, `ocpp_2_0`),
/// normative clauses (`shall`/`should`/`may`/`informative`), entities, 1 sample grid service
/// (`managed_ev_charging`), baseline lifecycle bindings, and 1 pending mapping proposal in
/// `pending_review`.
pub fn seed_database(conn: &mut Connection) -> Result<SeedSummary, IngestError> {
    let standards = vec![
        NewStandard {
            id: "ieee_2030_5".to_string(),
            curie_prefix: "ieee2030_5".to_string(),
            title: "IEEE 2030.5 Smart Energy Profile 2.0".to_string(),
            version: "2018".to_string(),
            namespace_iri: "https://standards.ieee.org/ieee/2030.5/".to_string(),
        },
        NewStandard {
            id: "ocpp_2_0".to_string(),
            curie_prefix: "ocpp2_0".to_string(),
            title: "Open Charge Point Protocol (OCPP) 2.0.1".to_string(),
            version: "2.0.1".to_string(),
            namespace_iri: "https://openchargealliance.org/protocols/ocpp-2.0.1#".to_string(),
        },
    ];

    for std_item in &standards {
        upsert_standard(conn, std_item)?;
    }

    let clauses = vec![
        NewClause {
            standard_id: "ieee_2030_5".to_string(),
            artifact_id: None,
            section_ref: "10.7.1".to_string(),
            sentence_index: 0,
            text: "A DER client shall honor an active DERControl event setpoint within the ramp time specified in DERSettings.".to_string(),
            text_hash: "seed-ieee2030_5-10.7.1-0".to_string(),
            modality: "shall".to_string(),
            page_num: Some(142),
        },
        NewClause {
            standard_id: "ieee_2030_5".to_string(),
            artifact_id: None,
            section_ref: "10.7.2".to_string(),
            sentence_index: 0,
            text: "A DER client should randomize event start times using the randomizeStart attribute to avoid synchronized load steps.".to_string(),
            text_hash: "seed-ieee2030_5-10.7.2-0".to_string(),
            modality: "should".to_string(),
            page_num: Some(144),
        },
        NewClause {
            standard_id: "ieee_2030_5".to_string(),
            artifact_id: None,
            section_ref: "10.8.1".to_string(),
            sentence_index: 0,
            text: "A DER server may publish MirrorUsagePoint interval readings for post-event telemetry verification and settlement.".to_string(),
            text_hash: "seed-ieee2030_5-10.8.1-0".to_string(),
            modality: "may".to_string(),
            page_num: Some(151),
        },
        NewClause {
            standard_id: "ieee_2030_5".to_string(),
            artifact_id: None,
            section_ref: "4.1".to_string(),
            sentence_index: 0,
            text: "IEEE 2030.5 specifies a RESTful XML/EXI application protocol for distributed energy resource management.".to_string(),
            text_hash: "seed-ieee2030_5-4.1-0".to_string(),
            modality: "informative".to_string(),
            page_num: Some(18),
        },
        NewClause {
            standard_id: "ocpp_2_0".to_string(),
            artifact_id: None,
            section_ref: "K01.FR.01".to_string(),
            sentence_index: 0,
            text: "The Charging Station shall apply the composite ChargingProfile with the highest stackLevel when dispatching EV charging power limits.".to_string(),
            text_hash: "seed-ocpp2_0-K01.FR.01-0".to_string(),
            modality: "shall".to_string(),
            page_num: Some(312),
        },
        NewClause {
            standard_id: "ocpp_2_0".to_string(),
            artifact_id: None,
            section_ref: "K02.FR.04".to_string(),
            sentence_index: 0,
            text: "The Charging Station should report MeterValues periodically during an active charging transaction for telemetry verification.".to_string(),
            text_hash: "seed-ocpp2_0-K02.FR.04-0".to_string(),
            modality: "should".to_string(),
            page_num: Some(318),
        },
        NewClause {
            standard_id: "ocpp_2_0".to_string(),
            artifact_id: None,
            section_ref: "E01.FR.09".to_string(),
            sentence_index: 0,
            text: "The CSMS may request a NotifyEVChargingNeeds negotiation message prior to calculating a composite charging schedule.".to_string(),
            text_hash: "seed-ocpp2_0-E01.FR.09-0".to_string(),
            modality: "may".to_string(),
            page_num: Some(204),
        },
    ];

    let mut clause_ids = Vec::with_capacity(clauses.len());
    for c in &clauses {
        clause_ids.push(insert_clause(conn, c)?);
    }

    let entities = vec![
        NewEntity {
            curie: "ieee2030_5:DERControl".to_string(),
            standard_id: "ieee_2030_5".to_string(),
            label: "DERControl".to_string(),
            entity_type: "class".to_string(),
            source_path: Some("/sep2/DERControl".to_string()),
            definition: Some(
                "Scheduled distributed energy resource control event carrying active/reactive power setpoints.".to_string(),
            ),
            source_clause_id: Some(clause_ids[0]),
        },
        NewEntity {
            curie: "ieee2030_5:DERCapability".to_string(),
            standard_id: "ieee_2030_5".to_string(),
            label: "DERCapability".to_string(),
            entity_type: "class".to_string(),
            source_path: Some("/sep2/DERCapability".to_string()),
            definition: Some(
                "Nameplate and operational capability ratings advertised by a DER device.".to_string(),
            ),
            source_clause_id: None,
        },
        NewEntity {
            curie: "ieee2030_5:MirrorUsagePoint".to_string(),
            standard_id: "ieee_2030_5".to_string(),
            label: "MirrorUsagePoint".to_string(),
            entity_type: "class".to_string(),
            source_path: Some("/sep2/MirrorUsagePoint".to_string()),
            definition: Some(
                "Server-hosted mirror of device metering readings for telemetry and settlement.".to_string(),
            ),
            source_clause_id: Some(clause_ids[2]),
        },
        NewEntity {
            curie: "ocpp2_0:ChargingProfile".to_string(),
            standard_id: "ocpp_2_0".to_string(),
            label: "ChargingProfile".to_string(),
            entity_type: "class".to_string(),
            source_path: Some("#/definitions/ChargingProfileType".to_string()),
            definition: Some(
                "Time-based power or current limit schedule dispatched to an EV Charging Station.".to_string(),
            ),
            source_clause_id: Some(clause_ids[4]),
        },
        NewEntity {
            curie: "ocpp2_0:NotifyEVChargingNeedsRequest".to_string(),
            standard_id: "ocpp_2_0".to_string(),
            label: "NotifyEVChargingNeedsRequest".to_string(),
            entity_type: "command".to_string(),
            source_path: Some("#/messages/NotifyEVChargingNeedsRequest".to_string()),
            definition: Some(
                "Message conveying EV departure time and energy demand constraints for schedule negotiation.".to_string(),
            ),
            source_clause_id: Some(clause_ids[6]),
        },
        NewEntity {
            curie: "ocpp2_0:MeterValuesRequest".to_string(),
            standard_id: "ocpp_2_0".to_string(),
            label: "MeterValuesRequest".to_string(),
            entity_type: "command".to_string(),
            source_path: Some("#/messages/MeterValuesRequest".to_string()),
            definition: Some(
                "Periodic sampled energy and power measurements reported by a Charging Station.".to_string(),
            ),
            source_clause_id: Some(clause_ids[5]),
        },
    ];

    for entity in &entities {
        upsert_entity(conn, entity)?;
    }

    let service = GridService {
        id: "managed_ev_charging".to_string(),
        name: "Managed EV Charging".to_string(),
        description: "Coordinated electric vehicle charging discovery, constraint negotiation, power-limit dispatch, telemetry reporting, and settlement.".to_string(),
    };
    upsert_grid_service(conn, &service)?;

    // Seed baseline human-curated phase bindings and an initial approved telemetry mapping
    bind_entity_to_phase(
        conn,
        "managed_ev_charging",
        "discovery",
        "ieee2030_5:DERCapability",
        Some("Advertises EVSE/DER nameplate charge and discharge limits"),
    )?;
    bind_entity_to_phase(
        conn,
        "managed_ev_charging",
        "negotiation",
        "ocpp2_0:NotifyEVChargingNeedsRequest",
        Some("Communicates driver energy request and departure window"),
    )?;
    bind_entity_to_phase(
        conn,
        "managed_ev_charging",
        "telemetry",
        "ocpp2_0:MeterValuesRequest",
        Some("Periodic power/energy telemetry during active session"),
    )?;

    // Baseline verified clause impact for demo visibility
    conn.execute(
        "INSERT OR IGNORE INTO clause_impacts (clause_id, service_id, phase_id, impact_summary, verified_by)
         VALUES (?1, 'managed_ev_charging', 'dispatch', 'Charging Station must enforce highest stackLevel composite power limit.', 'curator:seed')",
        params![clause_ids[4]],
    )?;

    // Baseline approved mapping so SSSOM / OWL export works immediately before approving the pending item
    conn.execute(
        "INSERT OR IGNORE INTO mappings (
            subject_id, predicate_id, object_id, mapping_justification,
            confidence, author_id, reviewer_id, review_status, comment
         ) VALUES (
            'ieee2030_5:MirrorUsagePoint', 'skos:closeMatch', 'ocpp2_0:MeterValuesRequest',
            'semapv:ManualMappingCuration', 0.85, 'curator:seed', 'curator:seed', 'approved',
            'Both carry periodic energy/power telemetry readings for verification.'
         )",
        [],
    )?;

    // Stage 1 pending mapping proposal in pending_review (idempotently)
    let existing = list_pending_reviews(conn, None)?;
    let has_seed_proposal = existing.iter().any(|p| {
        p.proposal_type == "mapping_create"
            && p.payload_json.contains("ieee2030_5:DERControl")
            && p.payload_json.contains("ocpp2_0:ChargingProfile")
    });

    let mut pending_proposals_created = 0;
    if !has_seed_proposal {
        let payload = MappingCreatePayload {
            subject_id: "ieee2030_5:DERControl".to_string(),
            predicate_id: "skos:exactMatch".to_string(),
            object_id: "ocpp2_0:ChargingProfile".to_string(),
            mapping_justification: "semapv:SemanticSimilarityThresholdMatching".to_string(),
            confidence: Some(0.91),
            author_id: Some("agent:agy".to_string()),
            comment: Some(
                "Both schedule time-bounded active power control setpoints during ESI dispatch."
                    .to_string(),
            ),
        };
        stage_proposal(
            conn,
            &StageProposalInput {
                proposal_type: "mapping_create".to_string(),
                target_table: "mappings".to_string(),
                target_id: None,
                payload_json: serde_json::to_string(&payload)?,
                rationale: "IEEE 2030.5 DERControl (§10.7.1) and OCPP 2.0.1 ChargingProfile (K01.FR.01) both dispatch time-bounded power limits.".to_string(),
                proposed_by: "agent:agy".to_string(),
            },
        )?;
        pending_proposals_created = 1;
    }

    Ok(SeedSummary {
        standards: standards.len(),
        clauses: clauses.len(),
        entities: entities.len(),
        grid_services: 1,
        pending_proposals_created,
    })
}
