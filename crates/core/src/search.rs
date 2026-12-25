use rusqlite::{Connection, params};

use crate::error::Result;
use crate::models::{Clause, ClauseSearchFilter, ClauseSearchResult};

const DEFAULT_SEARCH_LIMIT: usize = 100;

/// Search clauses using `clauses_fts` (Porter + Unicode61) with optional `standard_id`
/// and `modality` filters. When `filter.query` is blank, returns filtered clauses ordered
/// deterministically by standard, section reference, and sentence index.
pub fn search_clauses(
    conn: &Connection,
    filter: &ClauseSearchFilter,
) -> Result<Vec<ClauseSearchResult>> {
    let limit = filter.limit.unwrap_or(DEFAULT_SEARCH_LIMIT) as i64;
    let standard_id = filter
        .standard_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let modality = filter
        .modality
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let query = filter.query.trim();

    if query.is_empty() {
        let mut stmt = conn.prepare(
            "SELECT id, standard_id, artifact_id, section_ref, sentence_index,
                    text, text_hash, modality, page_num
             FROM clauses
             WHERE (?1 IS NULL OR standard_id = ?1)
               AND (?2 IS NULL OR modality = ?2)
             ORDER BY standard_id ASC, section_ref ASC, sentence_index ASC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![standard_id, modality, limit], |row| {
            let text: String = row.get(5)?;
            Ok(ClauseSearchResult {
                clause: Clause {
                    id: row.get(0)?,
                    standard_id: row.get(1)?,
                    artifact_id: row.get(2)?,
                    section_ref: row.get(3)?,
                    sentence_index: row.get(4)?,
                    text: text.clone(),
                    text_hash: row.get(6)?,
                    modality: row.get(7)?,
                    page_num: row.get(8)?,
                },
                rank: None,
                snippet: text,
            })
        })?;
        return Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?);
    }

    match run_fts_query(conn, query, standard_id, modality, limit) {
        Ok(results) => Ok(results),
        Err(rusqlite::Error::SqliteFailure(_, Some(msg)))
            if msg.contains("fts5: syntax error") || msg.contains("no such column") =>
        {
            let escaped = escape_fts5_terms(query);
            if escaped.is_empty() {
                return Ok(Vec::new());
            }
            Ok(run_fts_query(conn, &escaped, standard_id, modality, limit)?)
        }
        Err(e) => Err(e.into()),
    }
}

fn run_fts_query(
    conn: &Connection,
    fts_expr: &str,
    standard_id: Option<&str>,
    modality: Option<&str>,
    limit: i64,
) -> rusqlite::Result<Vec<ClauseSearchResult>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.standard_id, c.artifact_id, c.section_ref, c.sentence_index,
                c.text, c.text_hash, c.modality, c.page_num,
                bm25(clauses_fts) AS rank,
                snippet(clauses_fts, 0, '[', ']', '...', 24) AS snippet
         FROM clauses_fts
         JOIN clauses c ON c.id = clauses_fts.rowid
         WHERE clauses_fts MATCH ?1
           AND (?2 IS NULL OR c.standard_id = ?2)
           AND (?3 IS NULL OR c.modality = ?3)
         ORDER BY rank ASC, c.standard_id ASC, c.section_ref ASC, c.sentence_index ASC
         LIMIT ?4",
    )?;

    let rows = stmt.query_map(params![fts_expr, standard_id, modality, limit], |row| {
        Ok(ClauseSearchResult {
            clause: Clause {
                id: row.get(0)?,
                standard_id: row.get(1)?,
                artifact_id: row.get(2)?,
                section_ref: row.get(3)?,
                sentence_index: row.get(4)?,
                text: row.get(5)?,
                text_hash: row.get(6)?,
                modality: row.get(7)?,
                page_num: row.get(8)?,
            },
            rank: row.get(9)?,
            snippet: row.get(10)?,
        })
    })?;
    rows.collect()
}

fn escape_fts5_terms(raw: &str) -> String {
    raw.split_whitespace()
        .map(|tok| format!("\"{}\"", tok.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" ")
}
