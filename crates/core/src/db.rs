use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use crate::error::Result;
use crate::models::{
    ClauseEntityMention, ClauseImpactView, Entity, EsiPhase, GridService, Mapping, MappingDetail,
    NewClause, NewClauseBlock, NewEntity, NewStandard, PendingReview, PhaseBindingView,
    SourceArtifact, Standard,
};

pub const MIGRATION_001_INIT: &str = include_str!("../../../migrations/001_init.sql");
pub const MIGRATION_002_INGEST: &str =
    include_str!("../../../migrations/002_ingest_blocks_and_mentions.sql");

/// Open a SQLite database file at `path`, configure pragmas, and run migrations idempotently.
pub fn open_db<P: AsRef<Path>>(path: P) -> Result<Connection> {
    if let Some(parent) = path.as_ref().parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| {
            rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::new(
                e.kind(),
                format!("failed to create db directory: {e}"),
            )))
        })?;
    }
    let mut conn = Connection::open(path)?;
    run_migrations(&mut conn)?;
    Ok(conn)
}

/// Open an in-memory SQLite database and run migrations idempotently.
pub fn open_in_memory() -> Result<Connection> {
    let mut conn = Connection::open_in_memory()?;
    run_migrations(&mut conn)?;
    Ok(conn)
}

/// Enforce required SQLite pragmas on an existing connection.
pub fn configure_connection(conn: &Connection) -> Result<()> {
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
    Ok(())
}

/// Idempotently run embedded SQL migrations against `conn`.
pub fn run_migrations(conn: &mut Connection) -> Result<()> {
    configure_connection(conn)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version    TEXT PRIMARY KEY,
            applied_at TEXT NOT NULL DEFAULT (datetime('now'))
        );",
    )?;

    let m001_applied: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = ?1)",
        ["001_init.sql"],
        |row| row.get(0),
    )?;

    if !m001_applied {
        let baseline_exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'standards')",
            [],
            |row| row.get(0),
        )?;

        if baseline_exists {
            conn.execute(
                "INSERT OR IGNORE INTO schema_migrations (version) VALUES (?1)",
                ["001_init.sql"],
            )?;
        } else {
            let sql_without_pragmas: String = MIGRATION_001_INIT
                .lines()
                .filter(|line| !line.trim_start().to_ascii_uppercase().starts_with("PRAGMA "))
                .collect::<Vec<_>>()
                .join("\n");

            let tx = conn.transaction()?;
            tx.execute_batch(&sql_without_pragmas)?;
            tx.execute(
                "INSERT INTO schema_migrations (version) VALUES (?1)",
                ["001_init.sql"],
            )?;
            tx.commit()?;
        }
    }

    let m002_applied: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = ?1)",
        ["002_ingest_blocks_and_mentions.sql"],
        |row| row.get(0),
    )?;

    if !m002_applied {
        let blocks_exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'clause_blocks')",
            [],
            |row| row.get(0),
        )?;

        if blocks_exists {
            conn.execute(
                "INSERT OR IGNORE INTO schema_migrations (version) VALUES (?1)",
                ["002_ingest_blocks_and_mentions.sql"],
            )?;
        } else {
            let tx = conn.transaction()?;
            tx.execute_batch(MIGRATION_002_INGEST)?;
            tx.execute(
                "INSERT INTO schema_migrations (version) VALUES (?1)",
                ["002_ingest_blocks_and_mentions.sql"],
            )?;
            tx.commit()?;
        }
    }

    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    Ok(())
}

pub fn upsert_standard(conn: &Connection, std_in: &NewStandard) -> Result<()> {
    conn.execute(
        "INSERT INTO standards (id, curie_prefix, title, version, namespace_iri)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(id) DO UPDATE SET
             curie_prefix = excluded.curie_prefix,
             title = excluded.title,
             version = excluded.version,
             namespace_iri = excluded.namespace_iri",
        params![
            std_in.id,
            std_in.curie_prefix,
            std_in.title,
            std_in.version,
            std_in.namespace_iri
        ],
    )?;
    Ok(())
}

pub fn list_standards(conn: &Connection) -> Result<Vec<Standard>> {
    let mut stmt = conn.prepare(
        "SELECT id, curie_prefix, title, version, namespace_iri, created_at
         FROM standards
         ORDER BY id ASC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(Standard {
            id: row.get(0)?,
            curie_prefix: row.get(1)?,
            title: row.get(2)?,
            version: row.get(3)?,
            namespace_iri: row.get(4)?,
            created_at: row.get(5)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn upsert_source_artifact(
    conn: &Connection,
    standard_id: &str,
    artifact_type: &str,
    filename: &str,
    sha256: &str,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO source_artifacts (standard_id, artifact_type, filename, sha256)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(standard_id, filename, sha256) DO UPDATE SET
             artifact_type = excluded.artifact_type,
             ingested_at = datetime('now')",
        params![standard_id, artifact_type, filename, sha256],
    )?;
    let id: i64 = conn.query_row(
        "SELECT id FROM source_artifacts
         WHERE standard_id = ?1 AND filename = ?2 AND sha256 = ?3",
        params![standard_id, filename, sha256],
        |row| row.get(0),
    )?;
    Ok(id)
}

pub fn list_source_artifacts(
    conn: &Connection,
    standard_id: Option<&str>,
) -> Result<Vec<SourceArtifact>> {
    let mut stmt = conn.prepare(
        "SELECT id, standard_id, artifact_type, filename, sha256, ingested_at
         FROM source_artifacts
         WHERE (?1 IS NULL OR standard_id = ?1)
         ORDER BY id DESC",
    )?;
    let rows = stmt.query_map([standard_id], |row| {
        Ok(SourceArtifact {
            id: row.get(0)?,
            standard_id: row.get(1)?,
            artifact_type: row.get(2)?,
            filename: row.get(3)?,
            sha256: row.get(4)?,
            ingested_at: row.get(5)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn insert_clause_block(conn: &Connection, block: &NewClauseBlock) -> Result<i64> {
    conn.execute(
        "INSERT INTO clause_blocks (
            standard_id, artifact_id, page_num, clause_ref, block_type, block_idx, text
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(standard_id, artifact_id, block_idx) DO UPDATE SET
            page_num = excluded.page_num,
            clause_ref = excluded.clause_ref,
            block_type = excluded.block_type,
            text = excluded.text",
        params![
            block.standard_id,
            block.artifact_id,
            block.page_num,
            block.clause_ref,
            block.block_type,
            block.block_idx,
            block.text,
        ],
    )?;
    let id: i64 = conn.query_row(
        "SELECT id FROM clause_blocks
         WHERE standard_id = ?1 AND artifact_id IS ?2 AND block_idx = ?3",
        params![block.standard_id, block.artifact_id, block.block_idx],
        |row| row.get(0),
    )?;
    Ok(id)
}

pub fn insert_clause(conn: &Connection, clause: &NewClause) -> Result<i64> {
    insert_clause_with_block(conn, clause, None, "sentence")
}

pub fn insert_clause_with_block(
    conn: &Connection,
    clause: &NewClause,
    block_id: Option<i64>,
    unit_type: &str,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO clauses (
            standard_id, artifact_id, section_ref, sentence_index,
            text, text_hash, modality, page_num, block_id, unit_type
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(standard_id, section_ref, sentence_index) DO UPDATE SET
            artifact_id = excluded.artifact_id,
            text = excluded.text,
            text_hash = excluded.text_hash,
            modality = excluded.modality,
            page_num = excluded.page_num,
            block_id = excluded.block_id,
            unit_type = excluded.unit_type",
        params![
            clause.standard_id,
            clause.artifact_id,
            clause.section_ref,
            clause.sentence_index,
            clause.text,
            clause.text_hash,
            clause.modality,
            clause.page_num,
            block_id,
            unit_type,
        ],
    )?;

    let id: i64 = conn.query_row(
        "SELECT id FROM clauses
         WHERE standard_id = ?1 AND section_ref = ?2 AND sentence_index = ?3",
        params![clause.standard_id, clause.section_ref, clause.sentence_index],
        |row| row.get(0),
    )?;
    Ok(id)
}

pub fn insert_clause_entity_mention(
    conn: &Connection,
    clause_id: i64,
    entity_kind: &str,
    entity_value: &str,
) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO clause_entity_mentions (clause_id, entity_kind, entity_value)
         VALUES (?1, ?2, ?3)",
        params![clause_id, entity_kind, entity_value],
    )?;
    Ok(())
}

pub fn list_clause_entity_mentions(
    conn: &Connection,
    clause_id: i64,
) -> Result<Vec<ClauseEntityMention>> {
    let mut stmt = conn.prepare(
        "SELECT id, clause_id, entity_kind, entity_value
         FROM clause_entity_mentions
         WHERE clause_id = ?1
         ORDER BY entity_kind ASC, entity_value ASC",
    )?;
    let rows = stmt.query_map([clause_id], |row| {
        Ok(ClauseEntityMention {
            id: row.get(0)?,
            clause_id: row.get(1)?,
            entity_kind: row.get(2)?,
            entity_value: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn upsert_entity(conn: &Connection, entity: &NewEntity) -> Result<()> {
    conn.execute(
        "INSERT INTO entities (
            curie, standard_id, label, entity_type, source_path, definition, source_clause_id
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(curie) DO UPDATE SET
            standard_id = excluded.standard_id,
            label = excluded.label,
            entity_type = excluded.entity_type,
            source_path = excluded.source_path,
            definition = excluded.definition,
            source_clause_id = excluded.source_clause_id",
        params![
            entity.curie,
            entity.standard_id,
            entity.label,
            entity.entity_type,
            entity.source_path,
            entity.definition,
            entity.source_clause_id,
        ],
    )?;
    Ok(())
}

pub fn list_entities(conn: &Connection, standard_id: Option<&str>) -> Result<Vec<Entity>> {
    let mut stmt = conn.prepare(
        "SELECT curie, standard_id, label, entity_type, source_path, definition, source_clause_id
         FROM entities
         WHERE (?1 IS NULL OR standard_id = ?1)
         ORDER BY standard_id ASC, curie ASC",
    )?;
    let rows = stmt.query_map([standard_id], |row| {
        Ok(Entity {
            curie: row.get(0)?,
            standard_id: row.get(1)?,
            label: row.get(2)?,
            entity_type: row.get(3)?,
            source_path: row.get(4)?,
            definition: row.get(5)?,
            source_clause_id: row.get(6)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn list_mappings(conn: &Connection, status_filter: Option<&str>) -> Result<Vec<MappingDetail>> {
    let mut stmt = conn.prepare(
        "SELECT m.id, m.subject_id, m.predicate_id, m.object_id,
                m.mapping_justification, m.confidence, m.author_id,
                m.reviewer_id, m.review_status, m.comment, m.updated_at,
                se.label, oe.label
         FROM mappings m
         JOIN entities se ON se.curie = m.subject_id
         JOIN entities oe ON oe.curie = m.object_id
         WHERE (?1 IS NULL OR m.review_status = ?1)
         ORDER BY m.id ASC",
    )?;
    let rows = stmt.query_map([status_filter], |row| {
        Ok(MappingDetail {
            mapping: Mapping {
                id: row.get(0)?,
                subject_id: row.get(1)?,
                predicate_id: row.get(2)?,
                object_id: row.get(3)?,
                mapping_justification: row.get(4)?,
                confidence: row.get(5)?,
                author_id: row.get(6)?,
                reviewer_id: row.get(7)?,
                review_status: row.get(8)?,
                comment: row.get(9)?,
                updated_at: row.get(10)?,
            },
            subject_label: row.get(11)?,
            object_label: row.get(12)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn list_esi_phases(conn: &Connection) -> Result<Vec<EsiPhase>> {
    let mut stmt = conn.prepare(
        "SELECT id, sort_order, description
         FROM esi_phases
         ORDER BY sort_order ASC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(EsiPhase {
            id: row.get(0)?,
            sort_order: row.get(1)?,
            description: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn upsert_grid_service(conn: &Connection, service: &GridService) -> Result<()> {
    conn.execute(
        "INSERT INTO grid_services (id, name, description)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(id) DO UPDATE SET
             name = excluded.name,
             description = excluded.description",
        params![service.id, service.name, service.description],
    )?;
    Ok(())
}

pub fn list_grid_services(conn: &Connection) -> Result<Vec<GridService>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, description
         FROM grid_services
         ORDER BY id ASC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(GridService {
            id: row.get(0)?,
            name: row.get(1)?,
            description: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// Bind an entity to a grid service phase directly (for explicit human UI actions).
pub fn bind_entity_to_phase(
    conn: &Connection,
    service_id: &str,
    phase_id: &str,
    entity_curie: &str,
    role_note: Option<&str>,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO esi_phase_bindings (service_id, phase_id, entity_curie, role_note)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(service_id, phase_id, entity_curie) DO UPDATE SET
             role_note = excluded.role_note",
        params![service_id, phase_id, entity_curie, role_note],
    )?;
    let id: i64 = conn.query_row(
        "SELECT id FROM esi_phase_bindings
         WHERE service_id = ?1 AND phase_id = ?2 AND entity_curie = ?3",
        params![service_id, phase_id, entity_curie],
        |row| row.get(0),
    )?;
    Ok(id)
}

/// Remove a phase binding by id (for explicit human UI actions).
pub fn delete_phase_binding(conn: &Connection, binding_id: i64) -> Result<()> {
    conn.execute("DELETE FROM esi_phase_bindings WHERE id = ?1", [binding_id])?;
    Ok(())
}

pub fn list_phase_bindings(conn: &Connection, service_id: &str) -> Result<Vec<PhaseBindingView>> {
    let mut stmt = conn.prepare(
        "SELECT b.id, b.service_id, b.phase_id, b.entity_curie,
                e.label, e.entity_type, e.standard_id, b.role_note
         FROM esi_phase_bindings b
         JOIN entities e ON e.curie = b.entity_curie
         JOIN esi_phases p ON p.id = b.phase_id
         WHERE b.service_id = ?1
         ORDER BY p.sort_order ASC, b.entity_curie ASC",
    )?;
    let rows = stmt.query_map([service_id], |row| {
        Ok(PhaseBindingView {
            id: row.get(0)?,
            service_id: row.get(1)?,
            phase_id: row.get(2)?,
            entity_curie: row.get(3)?,
            entity_label: row.get(4)?,
            entity_type: row.get(5)?,
            standard_id: row.get(6)?,
            role_note: row.get(7)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn list_clause_impacts(conn: &Connection, service_id: &str) -> Result<Vec<ClauseImpactView>> {
    let mut stmt = conn.prepare(
        "SELECT ci.id, ci.clause_id, c.standard_id, c.section_ref, c.modality, c.text,
                ci.service_id, ci.phase_id, ci.impact_summary, ci.verified_by
         FROM clause_impacts ci
         JOIN clauses c ON c.id = ci.clause_id
         JOIN esi_phases p ON p.id = ci.phase_id
         WHERE ci.service_id = ?1
         ORDER BY p.sort_order ASC, c.standard_id ASC, c.section_ref ASC",
    )?;
    let rows = stmt.query_map([service_id], |row| {
        Ok(ClauseImpactView {
            id: row.get(0)?,
            clause_id: row.get(1)?,
            standard_id: row.get(2)?,
            section_ref: row.get(3)?,
            modality: row.get(4)?,
            clause_text: row.get(5)?,
            service_id: row.get(6)?,
            phase_id: row.get(7)?,
            impact_summary: row.get(8)?,
            verified_by: row.get(9)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn list_pending_reviews(
    conn: &Connection,
    status_filter: Option<&str>,
) -> Result<Vec<PendingReview>> {
    let mut stmt = conn.prepare(
        "SELECT id, proposal_type, target_table, target_id, payload_json,
                rationale, proposed_by, status, reviewed_at, created_at
         FROM pending_review
         WHERE (?1 IS NULL OR status = ?1)
         ORDER BY CASE status WHEN 'pending' THEN 0 ELSE 1 END, id DESC",
    )?;
    let rows = stmt.query_map([status_filter], |row| {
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
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn get_pending_review(conn: &Connection, id: i64) -> Result<Option<PendingReview>> {
    conn.query_row(
        "SELECT id, proposal_type, target_table, target_id, payload_json,
                rationale, proposed_by, status, reviewed_at, created_at
         FROM pending_review
         WHERE id = ?1",
        [id],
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
    .optional()
    .map_err(Into::into)
}
