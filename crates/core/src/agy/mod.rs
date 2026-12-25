//! Standard-agnostic `agy` CLI harness harvested from `ieee-std-1815-2-dev-main`
//! (`src/agy_service.rs` and `src/standard_audit.rs`).
//!
//! Provides PATH discovery, model listing, shell-quoted CLI arg splitting,
//! YAML frontmatter stripping for `SKILL.md` files, path normalization,
//! and resilient JSON envelope/fence/balanced-brace extraction for structured `agy` outputs.

use anyhow::{anyhow, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgyModelsResponse {
    pub available: bool,
    pub models: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AgyJsonEnvelope {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    structured_output: Option<serde_json::Value>,
    #[serde(default)]
    response: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

/// Quick check for whether the `agy` binary is available on `PATH`.
pub fn is_agy_available() -> bool {
    let bin = if cfg!(windows) { "agy.exe" } else { "agy" };
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if dir.join(bin).is_file() {
                return true;
            }
        }
    }
    false
}

/// Run `agy models` to discover installed/available model IDs.
pub async fn list_agy_models() -> AgyModelsResponse {
    if !is_agy_available() {
        return AgyModelsResponse {
            available: false,
            models: Vec::new(),
            error: Some("`agy` CLI not found on PATH".to_string()),
        };
    }

    let mut cmd = Command::new("agy");
    cmd.arg("models");
    cmd.kill_on_drop(true);

    match tokio::time::timeout(Duration::from_secs(12), cmd.output()).await {
        Ok(Ok(output)) if output.status.success() => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let mut models = Vec::new();
            for line in stdout.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty()
                    || trimmed.starts_with('#')
                    || trimmed.starts_with("Available")
                    || trimmed.starts_with("MODEL")
                    || trimmed.starts_with("---")
                {
                    continue;
                }
                let token = trimmed
                    .trim_start_matches(|c: char| {
                        c == '-' || c == '*' || c == '•' || c.is_whitespace()
                    })
                    .split_whitespace()
                    .next()
                    .unwrap_or("");
                if !token.is_empty() && !models.iter().any(|m: &String| m == token) {
                    models.push(token.to_string());
                }
            }
            AgyModelsResponse {
                available: true,
                models,
                error: None,
            }
        }
        Ok(Ok(output)) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            AgyModelsResponse {
                available: true,
                models: Vec::new(),
                error: Some(format!(
                    "`agy models` exited with status {}: {}",
                    output.status,
                    truncate_str(stderr.trim(), 200)
                )),
            }
        }
        Ok(Err(e)) => AgyModelsResponse {
            available: false,
            models: Vec::new(),
            error: Some(format!("Failed to execute `agy models`: {}", e)),
        },
        Err(_) => AgyModelsResponse {
            available: true,
            models: Vec::new(),
            error: Some("`agy models` timed out after 12s".to_string()),
        },
    }
}

/// Strip leading YAML frontmatter (`--- ... ---`) from a `SKILL.md` file.
pub fn strip_frontmatter(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n");
    let trimmed = normalized.trim_start();
    if let Some(rest) = trimmed.strip_prefix("---") {
        if rest.starts_with('\n') || rest.is_empty() {
            let after_open = rest.strip_prefix('\n').unwrap_or(rest);
            if let Some(close_idx) = after_open.find("\n---") {
                let after_close = &after_open[close_idx + 4..];
                return after_close.trim_start_matches('\n').trim().to_string();
            }
        }
    }
    trimmed.trim().to_string()
}

/// Split CLI extra args string respecting single and double quotes.
pub fn split_cli_args(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = raw.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '\\' if in_double => {
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            }
            c if c.is_whitespace() && !in_single && !in_double => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            other => cur.push(other),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Normalize a relative repository path (strip leading `./` and convert backslashes).
pub fn normalize_repo_rel_path(raw: &str) -> String {
    let replaced = raw.trim().replace('\\', "/");
    replaced.strip_prefix("./").unwrap_or(&replaced).to_string()
}

/// Truncate a string by Unicode scalar count with a trailing ellipsis.
pub fn truncate_str(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max_chars).collect();
        format!("{}…", cut.trim_end())
    }
}

/// Extract balanced top-level `{ ... }` JSON object slices from arbitrary text,
/// skipping string literals so curly braces inside prose or filenames (like `{ed2.0}`)
/// do not poison subsequent valid JSON objects.
pub fn extract_balanced_json_objects(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let start = i;
            let mut depth = 0usize;
            let mut in_string = false;
            let mut escaped = false;
            let mut j = i;
            while j < bytes.len() {
                let b = bytes[j];
                if in_string {
                    if escaped {
                        escaped = false;
                    } else if b == b'\\' {
                        escaped = true;
                    } else if b == b'"' {
                        in_string = false;
                    }
                } else {
                    match b {
                        b'"' => in_string = true,
                        b'{' => depth += 1,
                        b'}' => {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                out.push(&text[start..=j]);
                                i = j;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                j += 1;
            }
        }
        i += 1;
    }
    out
}

fn parse_payload_text<T: DeserializeOwned>(raw: &str) -> Result<T> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("Empty response text from `agy`"));
    }

    let mut last_err: Option<serde_json::Error> = None;

    // 1. Direct JSON parse
    match serde_json::from_str::<T>(trimmed) {
        Ok(v) => return Ok(v),
        Err(e) => {
            if trimmed.starts_with('{') {
                last_err = Some(e);
            }
        }
    }

    // 2. Try stripping ```json ... ``` fences (prefer rfind so embedded ``` does not truncate)
    if let Some(start_fence) = trimmed.find("```json") {
        let after = &trimmed[start_fence + 7..];
        for end_fence in [after.rfind("```"), after.find("```")].into_iter().flatten() {
            let inner = after[..end_fence].trim();
            match serde_json::from_str::<T>(inner) {
                Ok(v) => return Ok(v),
                Err(e) => last_err = Some(e),
            }
        }
    }

    // 3. Generic ``` ... ``` fences
    if let Some(start_fence) = trimmed.find("```") {
        let after = &trimmed[start_fence + 3..];
        let after = after.trim_start_matches(|c: char| c.is_ascii_alphabetic());
        for end_fence in [after.rfind("```"), after.find("```")].into_iter().flatten() {
            let inner = after[..end_fence].trim();
            match serde_json::from_str::<T>(inner) {
                Ok(v) => return Ok(v),
                Err(e) => last_err = Some(e),
            }
        }
    }

    // 4. Balanced `{ ... }` object scan
    let candidates = extract_balanced_json_objects(trimmed);
    for slice in candidates.into_iter().rev() {
        match serde_json::from_str::<T>(slice) {
            Ok(v) => return Ok(v),
            Err(e) => last_err = Some(e),
        }
    }

    if let Some(err) = last_err {
        Err(anyhow!("Could not parse JSON payload from `agy` output ({})", err))
    } else {
        Err(anyhow!("Could not find a JSON payload object in `agy` output"))
    }
}

/// Extract and deserialize a typed JSON payload `T` from raw `agy` stdout.
/// Handles both `--output-format json` envelopes (`structured_output` / `response`)
/// and fenced/raw text output.
pub fn parse_agy_json<T: DeserializeOwned>(raw: &str) -> Result<T> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("`agy` exited successfully but produced empty stdout"));
    }

    if let Ok(env) = serde_json::from_str::<AgyJsonEnvelope>(trimmed) {
        let is_envelope = env.status.is_some()
            || env.structured_output.is_some()
            || env.response.is_some()
            || env.error.is_some();
        if is_envelope {
            if let Some(ref status) = env.status {
                if !status.eq_ignore_ascii_case("SUCCESS") {
                    let detail = env
                        .error
                        .as_deref()
                        .or(env.response.as_deref())
                        .unwrap_or("(no error detail)");
                    return Err(anyhow!(
                        "`agy` returned non-success status '{}': {}",
                        status,
                        truncate_str(detail.trim(), 300)
                    ));
                }
            }

            if let Some(structured) = env.structured_output {
                if !structured.is_null() {
                    return serde_json::from_value::<T>(structured)
                        .map_err(|e| anyhow!("Invalid `structured_output` payload from `agy`: {}", e));
                }
            }

            if let Some(ref resp) = env.response {
                return parse_payload_text(resp);
            }

            return Err(anyhow!(
                "`agy` JSON envelope contained neither `structured_output` nor `response`"
            ));
        }
    }

    parse_payload_text(trimmed)
}

/// Configuration for running headless `agy` in strict read-only proposal mode.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgyRunConfig {
    pub model: Option<String>,
    #[serde(default)]
    pub extra_args: String,
    pub skill_markdown: Option<String>,
    pub query: String,
    pub standard_id: Option<String>,
    pub modality: Option<String>,
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    #[serde(default = "default_proposed_by")]
    pub proposed_by: String,
}

fn default_timeout_secs() -> u64 {
    90
}

fn default_proposed_by() -> String {
    "agent:agy".to_string()
}

/// Structured proposal emitted by `agy` that maps 1:1 to `pending_review`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgyStagedProposal {
    pub proposal_type: String,
    #[serde(default)]
    pub target_table: Option<String>,
    #[serde(default)]
    pub target_id: Option<String>,
    pub payload: serde_json::Value,
    pub rationale: String,
}

/// Envelope expected from headless `agy` JSON output.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgyProposalEnvelope {
    #[serde(default)]
    pub proposals: Vec<AgyStagedProposal>,
    #[serde(default)]
    pub summary: Option<String>,
}

/// Result summary after staging parsed `agy` proposals into `pending_review`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgyRunReport {
    pub staged_ids: Vec<i64>,
    pub skipped: Vec<String>,
    pub summary: Option<String>,
}

/// Build a read-only prompt from SQLite excerpts (`entities` and `clauses_fts`) and optional
/// `SKILL.md` instructions (with YAML frontmatter stripped via [`strip_frontmatter`]).
pub fn build_readonly_prompt(
    conn: &rusqlite::Connection,
    query: &str,
    standard_id: Option<&str>,
    modality: Option<&str>,
    skill_markdown: Option<&str>,
) -> Result<String> {
    let clauses = crate::search::search_clauses(
        conn,
        &crate::models::ClauseSearchFilter {
            query: query.to_string(),
            standard_id: standard_id.map(str::to_string),
            modality: modality.map(str::to_string),
            limit: Some(25),
        },
    )?;
    let entities = crate::db::list_entities(conn, standard_id)?;

    let mut prompt = String::new();
    if let Some(skill) = skill_markdown.filter(|s| !s.trim().is_empty()) {
        prompt.push_str(&strip_frontmatter(skill));
        prompt.push_str("\n\n");
    }

    prompt.push_str(
        "You are operating in STRICT READ-ONLY analysis mode for the ESI Ontology Workstation.\n\
         Do NOT modify any files or database tables. Return ONLY a JSON object matching:\n\
         {\"summary\": \"...\", \"proposals\": [{\"proposal_type\": \"mapping_create\"|\"phase_binding\"|\"clause_impact\", \
         \"target_table\": \"mappings\"|\"esi_phase_bindings\"|\"clause_impacts\", \
         \"payload\": {...}, \"rationale\": \"...\"}]}\n\n",
    );

    prompt.push_str("## Registered Entities (sample up to 40)\n");
    for e in entities.iter().take(40) {
        let def = e.definition.as_deref().unwrap_or("");
        prompt.push_str(&format!(
            "- {} [{} / {}]: {}\n",
            e.curie,
            e.entity_type,
            e.standard_id,
            truncate_str(def, 120)
        ));
    }

    prompt.push_str("\n## Normative Clause Excerpts\n");
    for r in clauses.iter().take(25) {
        let c = &r.clause;
        prompt.push_str(&format!(
            "- [clause_id={} | {} §{} | {}] {}\n",
            c.id,
            c.standard_id,
            c.section_ref,
            c.modality,
            truncate_str(&c.text, 220)
        ));
    }

    Ok(prompt)
}

/// Validate and stage every proposal from a parsed [`AgyProposalEnvelope`] strictly into
/// `pending_review` (never writing to `mappings`, `esi_phase_bindings`, or `clause_impacts`).
pub fn stage_agy_envelope(
    conn: &rusqlite::Connection,
    envelope: &AgyProposalEnvelope,
    proposed_by: &str,
) -> AgyRunReport {
    let mut staged_ids = Vec::new();
    let mut skipped = Vec::new();

    for (idx, item) in envelope.proposals.iter().enumerate() {
        let target_table = item
            .target_table
            .clone()
            .unwrap_or_else(|| infer_target_table(&item.proposal_type).to_string());
        let payload_json = match serde_json::to_string(&item.payload) {
            Ok(s) => s,
            Err(e) => {
                skipped.push(format!("proposal[{idx}]: invalid JSON payload ({e})"));
                continue;
            }
        };

        let input = crate::models::StageProposalInput {
            proposal_type: item.proposal_type.clone(),
            target_table,
            target_id: item.target_id.clone(),
            payload_json,
            rationale: item.rationale.clone(),
            proposed_by: proposed_by.to_string(),
        };

        match crate::proposals::stage_proposal(conn, &input) {
            Ok(id) => staged_ids.push(id),
            Err(e) => skipped.push(format!("proposal[{idx}] ({}): {e}", item.proposal_type)),
        }
    }

    AgyRunReport {
        staged_ids,
        skipped,
        summary: envelope.summary.clone(),
    }
}

/// Run headless `agy` with a pre-built read-only prompt (no DB lock held across `.await`).
pub async fn execute_agy_prompt(
    prompt: &str,
    config: &AgyRunConfig,
) -> Result<AgyProposalEnvelope> {
    if !is_agy_available() {
        return Err(anyhow!(
            "`agy` CLI was not found on PATH; install `agy` or stage proposals via `esi-ws propose`"
        ));
    }

    let mut cmd = Command::new("agy");
    if let Some(ref model) = config.model {
        let m = model.trim();
        if !m.is_empty() {
            cmd.arg("--model").arg(m);
        }
    }
    cmd.arg("--output-format").arg("json");
    for extra in split_cli_args(&config.extra_args) {
        cmd.arg(extra);
    }
    cmd.arg("-p").arg(prompt);
    cmd.kill_on_drop(true);

    let timeout = Duration::from_secs(config.timeout_secs.max(5));
    let output = tokio::time::timeout(timeout, cmd.output())
        .await
        .map_err(|_| anyhow!("`agy` timed out after {}s", timeout.as_secs()))?
        .map_err(|e| anyhow!("Failed to launch `agy`: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!(
            "`agy` exited with status {}: {}",
            output.status,
            truncate_str(stderr.trim(), 300)
        ));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_agy_json(&stdout)
}

/// Execute headless `agy` in read-only mode against SQLite excerpts and stage all returned
/// proposals strictly into `pending_review`.
pub async fn run_agy_and_stage(
    conn: &rusqlite::Connection,
    config: &AgyRunConfig,
) -> Result<AgyRunReport> {
    let prompt = build_readonly_prompt(
        conn,
        &config.query,
        config.standard_id.as_deref(),
        config.modality.as_deref(),
        config.skill_markdown.as_deref(),
    )?;
    let envelope = execute_agy_prompt(&prompt, config).await?;
    Ok(stage_agy_envelope(conn, &envelope, &config.proposed_by))
}

fn infer_target_table(proposal_type: &str) -> &'static str {
    match proposal_type {
        "mapping_create" | "mapping_update" | "mapping_reject" => "mappings",
        "phase_binding" => "esi_phase_bindings",
        "clause_impact" => "clause_impacts",
        _ => "mappings",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{list_mappings, list_pending_reviews, open_in_memory};

    #[test]
    fn strip_frontmatter_and_split_cli_args_work() {
        let skill = "---\nname: esi-audit\ndescription: readonly\n---\n\nAnalyze clauses only.";
        assert_eq!(strip_frontmatter(skill), "Analyze clauses only.");

        let args = split_cli_args(r#"--sandbox read-only --label "ESI Audit" --tag 'v2'"#);
        assert_eq!(
            args,
            vec!["--sandbox", "read-only", "--label", "ESI Audit", "--tag", "v2"]
        );
    }

    #[test]
    fn parse_agy_json_handles_structured_envelope_and_stages_only_pending_review() {
        let raw_envelope = r#"{
            "status": "SUCCESS",
            "structured_output": {
                "summary": "Proposed 1 IEC 61850 <-> IEEE 2030.5 mapping",
                "proposals": [
                    {
                        "proposal_type": "mapping_create",
                        "target_table": "mappings",
                        "payload": {
                            "subject_id": "iec61850:DGEN.WMax",
                            "predicate_id": "skos:exactMatch",
                            "object_id": "ieee2030_5:DERControl",
                            "mapping_justification": "semapv:SemanticSimilarityThresholdMatching",
                            "confidence": 0.91,
                            "author_id": "agent:agy",
                            "comment": "Active power ceiling control"
                        },
                        "rationale": "Both control maximum active power output during dispatch."
                    }
                ]
            }
        }"#;

        let parsed: AgyProposalEnvelope =
            parse_agy_json(raw_envelope).expect("parse structured_output envelope");
        assert_eq!(parsed.proposals.len(), 1);
        assert_eq!(parsed.proposals[0].proposal_type, "mapping_create");

        let conn = open_in_memory().unwrap();
        let report = stage_agy_envelope(&conn, &parsed, "agent:agy");
        assert_eq!(report.staged_ids.len(), 1);
        assert!(report.skipped.is_empty());

        // Approval gate invariant: live mappings table remains empty; pending_review has 1 row
        assert!(list_mappings(&conn, None).unwrap().is_empty());
        let pending = list_pending_reviews(&conn, Some("pending")).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].proposed_by, "agent:agy");
    }

    #[test]
    fn parse_agy_json_handles_fenced_response_envelope() {
        let raw = r#"{
            "status": "SUCCESS",
            "response": "Here are the proposed findings:\n```json\n{\"summary\":\"ok\",\"proposals\":[{\"proposal_type\":\"clause_impact\",\"payload\":{\"clause_id\":1,\"service_id\":\"managed_ev_charging\",\"phase_id\":\"dispatch\",\"impact_summary\":\"Must enforce power limit.\"},\"rationale\":\"Normative shall clause\"}]}\n```"
        }"#;

        let parsed: AgyProposalEnvelope =
            parse_agy_json(raw).expect("parse fenced JSON inside response envelope");
        assert_eq!(parsed.proposals.len(), 1);
        assert_eq!(parsed.proposals[0].proposal_type, "clause_impact");
    }
}
