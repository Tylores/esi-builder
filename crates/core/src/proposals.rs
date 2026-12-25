use rusqlite::{Connection, OptionalExtension, params};

use crate::error::{Result, WorkstationError};
use crate::models::{
    ClauseImpactPayload, MappingCreatePayload, MappingRejectPayload, MappingUpdatePayload,
    PendingReview, PhaseBindingPayload, StageProposalInput,
};

/// Result of atomically approving a staged proposal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalOutcome {
    pub proposal_id: i64,
    pub proposal_type: String,
    pub target_table: String,
    pub applied_target_id: String,
}

/// Validate a proposal payload and insert it into `pending_review` with status `'pending'`.
/// Agents must always use this staging API rather than writing to live tables directly.
pub fn stage_proposal(conn: &Connection, input: &StageProposalInput) -> Result<i64> {
    validate_proposal_payload(&input.proposal_type, &input.payload_json)?;

    let proposed_by = if input.proposed_by.trim().is_empty() {
        "agent:agy"
    } else {
        input.proposed_by.trim()
    };

    conn.execute(
        "INSERT INTO pending_review (
            proposal_type, target_table, target_id, payload_json, rationale, proposed_by, status
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending')",
        params![
            input.proposal_type,
            input.target_table,
            input.target_id,
            input.payload_json,
            input.rationale,
            proposed_by,
        ],
    )?;

    Ok(conn.last_insert_rowid())
}

/// Atomically apply a `pending` proposal from `pending_review` to its live target table
/// and mark the staging row `approved`.
pub fn approve_proposal(
    conn: &mut Connection,
    proposal_id: i64,
    reviewer_id: &str,
) -> Result<ApprovalOutcome> {
    let tx = conn.transaction()?;

    let proposal: PendingReview = tx
        .query_row(
            "SELECT id, proposal_type, target_table, target_id, payload_json,
                    rationale, proposed_by, status, reviewed_at, created_at
             FROM pending_review
             WHERE id = ?1",
            [proposal_id],
            |row| {
                Ok(PendingReview {
                    id: row.get(0)?,
                    proposal_type: row.get(1)?,
                    target_table: row.get(2)?,
                    target_id: row.get(3)?,
                    payload_json: row.get(4)?,
                    rationale: row.get(5)?,
                    proposed_by: row.get(6)?,
                    status: row.get(7)?,
                    reviewed_at: row.get(8)?,
                    created_at: row.get(9)?,
                })
            },
        )
        .optional()?
        .ok_or(WorkstationError::ProposalNotFound(proposal_id))?;

    if proposal.status != "pending" {
        return Err(WorkstationError::ProposalNotPending(
            proposal_id,
            proposal.status,
        ));
    }

    let applied_target_id = match proposal.proposal_type.as_str() {
        "mapping_create" => {
            let p: MappingCreatePayload = serde_json::from_str(&proposal.payload_json)?;
            let author = p
                .author_id
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&proposal.proposed_by);
            tx.execute(
                "INSERT INTO mappings (
                    subject_id, predicate_id, object_id, mapping_justification,
                    confidence, author_id, reviewer_id, review_status, comment, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'approved', ?8, datetime('now'))",
                params![
                    p.subject_id,
                    p.predicate_id,
                    p.object_id,
                    p.mapping_justification,
                    p.confidence,
                    author,
                    reviewer_id,
                    p.comment,
                ],
            )?;
            tx.last_insert_rowid().to_string()
        }
        "mapping_update" => {
            let p: MappingUpdatePayload = serde_json::from_str(&proposal.payload_json)?;
            let mapping_id = resolve_mapping_id(p.mapping_id, proposal.target_id.as_deref())?;
            let status = p.review_status.as_deref().unwrap_or("approved");
            let updated = tx.execute(
                "UPDATE mappings SET
                    predicate_id = COALESCE(?1, predicate_id),
                    mapping_justification = COALESCE(?2, mapping_justification),
                    confidence = COALESCE(?3, confidence),
                    review_status = ?4,
                    comment = COALESCE(?5, comment),
                    reviewer_id = ?6,
                    updated_at = datetime('now')
                 WHERE id = ?7",
                params![
                    p.predicate_id,
                    p.mapping_justification,
                    p.confidence,
                    status,
                    p.comment,
                    reviewer_id,
                    mapping_id,
                ],
            )?;
            if updated == 0 {
                return Err(WorkstationError::InvalidPayload(format!(
                    "mapping id {mapping_id} not found"
                )));
            }
            mapping_id.to_string()
        }
        "mapping_reject" => {
            let p: MappingRejectPayload = serde_json::from_str(&proposal.payload_json)?;
            let mapping_id = resolve_mapping_id(p.mapping_id, proposal.target_id.as_deref())?;
            let updated = tx.execute(
                "UPDATE mappings SET
                    review_status = 'rejected',
                    reviewer_id = ?1,
                    comment = COALESCE(?2, comment),
                    updated_at = datetime('now')
                 WHERE id = ?3",
                params![reviewer_id, p.comment, mapping_id],
            )?;
            if updated == 0 {
                return Err(WorkstationError::InvalidPayload(format!(
                    "mapping id {mapping_id} not found"
                )));
            }
            mapping_id.to_string()
        }
        "phase_binding" => {
            let p: PhaseBindingPayload = serde_json::from_str(&proposal.payload_json)?;
            tx.execute(
                "INSERT INTO esi_phase_bindings (service_id, phase_id, entity_curie, role_note)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(service_id, phase_id, entity_curie) DO UPDATE SET
                     role_note = excluded.role_note",
                params![p.service_id, p.phase_id, p.entity_curie, p.role_note],
            )?;
            let id: i64 = tx.query_row(
                "SELECT id FROM esi_phase_bindings
                 WHERE service_id = ?1 AND phase_id = ?2 AND entity_curie = ?3",
                params![p.service_id, p.phase_id, p.entity_curie],
                |row| row.get(0),
            )?;
            id.to_string()
        }
        "clause_impact" => {
            let p: ClauseImpactPayload = serde_json::from_str(&proposal.payload_json)?;
            let verified_by = p
                .verified_by
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(reviewer_id);
            tx.execute(
                "INSERT INTO clause_impacts (clause_id, service_id, phase_id, impact_summary, verified_by)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(clause_id, service_id, phase_id) DO UPDATE SET
                     impact_summary = excluded.impact_summary,
                     verified_by = excluded.verified_by",
                params![
                    p.clause_id,
                    p.service_id,
                    p.phase_id,
                    p.impact_summary,
                    verified_by,
                ],
            )?;
            let id: i64 = tx.query_row(
                "SELECT id FROM clause_impacts
                 WHERE clause_id = ?1 AND service_id = ?2 AND phase_id = ?3",
                params![p.clause_id, p.service_id, p.phase_id],
                |row| row.get(0),
            )?;
            id.to_string()
        }
        other => return Err(WorkstationError::InvalidProposalType(other.to_string())),
    };

    tx.execute(
        "UPDATE pending_review
         SET status = 'approved',
             target_id = ?1,
             reviewed_at = datetime('now')
         WHERE id = ?2",
        params![applied_target_id, proposal_id],
    )?;

    tx.commit()?;

    Ok(ApprovalOutcome {
        proposal_id,
        proposal_type: proposal.proposal_type,
        target_table: proposal.target_table,
        applied_target_id,
    })
}

/// Atomically reject a `pending` proposal without modifying any live tables.
pub fn reject_proposal(conn: &mut Connection, proposal_id: i64) -> Result<()> {
    let tx = conn.transaction()?;

    let status: Option<String> = tx
        .query_row(
            "SELECT status FROM pending_review WHERE id = ?1",
            [proposal_id],
            |row| row.get(0),
        )
        .optional()?;

    let status = status.ok_or(WorkstationError::ProposalNotFound(proposal_id))?;
    if status != "pending" {
        return Err(WorkstationError::ProposalNotPending(proposal_id, status));
    }

    tx.execute(
        "UPDATE pending_review
         SET status = 'rejected',
             reviewed_at = datetime('now')
         WHERE id = ?1",
        [proposal_id],
    )?;

    tx.commit()?;
    Ok(())
}

fn resolve_mapping_id(payload_id: Option<i64>, target_id: Option<&str>) -> Result<i64> {
    if let Some(id) = payload_id {
        return Ok(id);
    }
    if let Some(raw) = target_id {
        return raw.trim().parse::<i64>().map_err(|_| {
            WorkstationError::InvalidPayload(format!("invalid numeric target_id '{raw}'"))
        });
    }
    Err(WorkstationError::InvalidPayload(
        "mapping_id or target_id is required".to_string(),
    ))
}

fn validate_proposal_payload(proposal_type: &str, payload_json: &str) -> Result<()> {
    match proposal_type {
        "mapping_create" => {
            let p: MappingCreatePayload = serde_json::from_str(payload_json)?;
            if p.subject_id.trim().is_empty()
                || p.predicate_id.trim().is_empty()
                || p.object_id.trim().is_empty()
            {
                return Err(WorkstationError::InvalidPayload(
                    "subject_id, predicate_id, and object_id must be non-empty".to_string(),
                ));
            }
            if let Some(c) = p.confidence
                && !(0.0..=1.0).contains(&c)
            {
                return Err(WorkstationError::InvalidPayload(
                    "confidence must be between 0.0 and 1.0".to_string(),
                ));
            }
        }
        "mapping_update" => {
            let _: MappingUpdatePayload = serde_json::from_str(payload_json)?;
        }
        "mapping_reject" => {
            let _: MappingRejectPayload = serde_json::from_str(payload_json)?;
        }
        "phase_binding" => {
            let p: PhaseBindingPayload = serde_json::from_str(payload_json)?;
            if p.service_id.trim().is_empty()
                || p.phase_id.trim().is_empty()
                || p.entity_curie.trim().is_empty()
            {
                return Err(WorkstationError::InvalidPayload(
                    "service_id, phase_id, and entity_curie must be non-empty".to_string(),
                ));
            }
        }
        "clause_impact" => {
            let p: ClauseImpactPayload = serde_json::from_str(payload_json)?;
            if p.service_id.trim().is_empty()
                || p.phase_id.trim().is_empty()
                || p.impact_summary.trim().is_empty()
            {
                return Err(WorkstationError::InvalidPayload(
                    "service_id, phase_id, and impact_summary must be non-empty".to_string(),
                ));
            }
        }
        other => return Err(WorkstationError::InvalidProposalType(other.to_string())),
    }
    Ok(())
}
