use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use axum::Json;
use axum::extract::{Form, Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use esi_core::{
    AgyRunConfig, BaseOntologyLoader, ClauseSearchFilter, NewStandard, OntologyFormat,
    approve_proposal, bind_entity_to_phase, build_readonly_prompt, delete_phase_binding,
    execute_agy_prompt, export_ontology, export_owl_turtle, export_sssom_tsv, list_agy_models,
    list_clause_impacts, list_entities, list_esi_phases, list_grid_services, list_mappings,
    list_pending_reviews, list_phase_bindings, list_source_artifacts, list_standards,
    reject_proposal, search_clauses, stage_agy_envelope, suggest_seed_mappings,
};
use esi_ingest::{
    NSDData, SchemaFormat, default_nsd_paths, ingest_iec61850_nsd, ingest_pdf_file,
    ingest_supporting_schema, load_nsd_from_dir,
};
use maud::Html;
use rusqlite::Connection;
use serde::Deserialize;

use crate::views::{
    ActiveTab, agy_status_fragment, lifecycle_builder_view, mapping_review_view, nav_tabs,
    normative_query_view, nsd_results_fragment, page_shell, query_results_fragment,
    seed_match_results_fragment, tools_view,
};

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Mutex<Connection>>,
    pub nsd_cache: Arc<RwLock<Option<NSDData>>>,
    pub data_dir: PathBuf,
}

impl AppState {
    pub fn new(conn: Connection) -> Self {
        Self::with_data_dir(conn, resolve_default_data_dir())
    }

    pub fn with_data_dir(conn: Connection, data_dir: PathBuf) -> Self {
        let initial_nsd = load_nsd_from_dir(&data_dir).ok();
        Self {
            db: Arc::new(Mutex::new(conn)),
            nsd_cache: Arc::new(RwLock::new(initial_nsd)),
            data_dir,
        }
    }

    fn ensure_nsd_loaded(&self) -> bool {
        if self.nsd_cache.read().ok().is_some_and(|g| g.is_some()) {
            return true;
        }
        if let Ok(loaded) = load_nsd_from_dir(&self.data_dir)
            && let Ok(mut guard) = self.nsd_cache.write()
        {
            *guard = Some(loaded);
            return true;
        }
        false
    }
}

fn resolve_default_data_dir() -> PathBuf {
    let direct = PathBuf::from("data");
    if direct.is_dir() {
        return direct;
    }
    let workspace_fallback = FsPath::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    if workspace_fallback.is_dir() {
        return workspace_fallback;
    }
    direct
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index_handler))
        .route("/views/mappings", get(view_mappings_sse))
        .route("/views/lifecycle", get(view_lifecycle_sse))
        .route("/views/query", get(view_query_sse))
        .route("/views/query/results", get(query_results_sse))
        .route("/views/tools", get(view_tools_sse))
        .route("/proposals/{id}/approve", post(approve_proposal_handler))
        .route("/proposals/{id}/reject", post(reject_proposal_handler))
        .route("/lifecycle/bind", post(bind_phase_handler))
        .route("/lifecycle/unbind/{id}", post(unbind_phase_handler))
        .route("/export/sssom.tsv", get(export_sssom_handler))
        .route("/export/ontology.ttl", get(export_ttl_handler))
        .route("/export/ontology", get(export_ontology_handler))
        .route("/ontology/match-seed", post(match_seed_handler))
        .route("/ingest/nsd", post(ingest_nsd_handler))
        .route("/ingest/schema", post(ingest_schema_handler))
        .route("/ingest/pdf", post(ingest_pdf_handler))
        .route("/nsd/search", get(nsd_search_sse))
        .route("/api/nsd/search", get(api_nsd_search_handler))
        .route("/api/entities", get(api_entities_handler))
        .route("/agy/status", get(agy_status_sse))
        .route("/api/agy/status", get(api_agy_status_handler))
        .route("/agy/propose", post(agy_propose_handler))
        .with_state(state)
}

#[derive(Debug, Default, Deserialize)]
struct IndexQuery {
    tab: Option<String>,
    service_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct LifecycleQuery {
    service_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct NormativeQueryParams {
    q: Option<String>,
    standard: Option<String>,
    modality: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct OntologyExportParams {
    format: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct NsdSearchParams {
    q: Option<String>,
    limit: Option<usize>,
}

#[derive(Debug, Default, Deserialize)]
struct EntityQueryParams {
    standard_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BindPhaseForm {
    service_id: String,
    phase_id: String,
    entity_curie: String,
    role_note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SeedMatchForm {
    file_path: Option<String>,
    content: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IngestSchemaForm {
    standard_id: String,
    curie_prefix: String,
    title: String,
    version: String,
    namespace_iri: String,
    format: Option<String>,
    path: String,
}

#[derive(Debug, Deserialize)]
struct IngestPdfForm {
    standard_id: String,
    curie_prefix: String,
    title: String,
    version: String,
    namespace_iri: String,
    path: String,
}

#[derive(Debug, Deserialize)]
struct AgyProposeForm {
    model: Option<String>,
    extra_args: Option<String>,
    query: Option<String>,
    standard_id: Option<String>,
    modality: Option<String>,
    skill_markdown: Option<String>,
}

async fn index_handler(
    State(state): State<AppState>,
    Query(params): Query<IndexQuery>,
) -> Response {
    match params.tab.as_deref() {
        Some("lifecycle") => {
            let conn = match state.db.lock() {
                Ok(guard) => guard,
                Err(_) => return internal_error("database lock poisoned"),
            };
            match render_lifecycle(&conn, params.service_id.as_deref(), None) {
                Ok(view) => page_shell(ActiveTab::Lifecycle, view).into_response(),
                Err(e) => internal_error(&e.to_string()),
            }
        }
        Some("query") => {
            let conn = match state.db.lock() {
                Ok(guard) => guard,
                Err(_) => return internal_error("database lock poisoned"),
            };
            match render_query(&conn, "", "", "") {
                Ok(view) => page_shell(ActiveTab::Query, view).into_response(),
                Err(e) => internal_error(&e.to_string()),
            }
        }
        Some("tools") => {
            let agy_status = list_agy_models().await;
            match render_tools(&state, &agy_status, None) {
                Ok(view) => page_shell(ActiveTab::Tools, view).into_response(),
                Err(e) => internal_error(&e.to_string()),
            }
        }
        _ => {
            let conn = match state.db.lock() {
                Ok(guard) => guard,
                Err(_) => return internal_error("database lock poisoned"),
            };
            match render_mappings(&conn, None) {
                Ok(view) => page_shell(ActiveTab::Mappings, view).into_response(),
                Err(e) => internal_error(&e.to_string()),
            }
        }
    }
}

async fn view_mappings_sse(State(state): State<AppState>) -> Response {
    let conn = match state.db.lock() {
        Ok(guard) => guard,
        Err(_) => return internal_error("database lock poisoned"),
    };
    match render_mappings(&conn, None) {
        Ok(view) => sse_patch_fragments(&[nav_tabs(ActiveTab::Mappings), view]),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn view_lifecycle_sse(
    State(state): State<AppState>,
    Query(params): Query<LifecycleQuery>,
) -> Response {
    let conn = match state.db.lock() {
        Ok(guard) => guard,
        Err(_) => return internal_error("database lock poisoned"),
    };
    match render_lifecycle(&conn, params.service_id.as_deref(), None) {
        Ok(view) => sse_patch_fragments(&[nav_tabs(ActiveTab::Lifecycle), view]),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn view_query_sse(
    State(state): State<AppState>,
    Query(params): Query<NormativeQueryParams>,
) -> Response {
    let conn = match state.db.lock() {
        Ok(guard) => guard,
        Err(_) => return internal_error("database lock poisoned"),
    };
    let q = params.q.as_deref().unwrap_or("");
    let standard = params.standard.as_deref().unwrap_or("");
    let modality = params.modality.as_deref().unwrap_or("");
    match render_query(&conn, q, standard, modality) {
        Ok(view) => sse_patch_fragments(&[nav_tabs(ActiveTab::Query), view]),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn view_tools_sse(State(state): State<AppState>) -> Response {
    let agy_status = list_agy_models().await;
    match render_tools(&state, &agy_status, None) {
        Ok(view) => sse_patch_fragments(&[nav_tabs(ActiveTab::Tools), view]),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn query_results_sse(
    State(state): State<AppState>,
    Query(params): Query<NormativeQueryParams>,
) -> Response {
    let conn = match state.db.lock() {
        Ok(guard) => guard,
        Err(_) => return internal_error("database lock poisoned"),
    };
    let q = params.q.unwrap_or_default();
    let filter = ClauseSearchFilter {
        query: q.clone(),
        standard_id: params.standard.filter(|s| !s.trim().is_empty()),
        modality: params.modality.filter(|s| !s.trim().is_empty()),
        limit: Some(100),
    };
    match search_clauses(&conn, &filter) {
        Ok(results) => sse_patch_fragments(&[query_results_fragment(&results, &q)]),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn approve_proposal_handler(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Response {
    let mut conn = match state.db.lock() {
        Ok(guard) => guard,
        Err(_) => return internal_error("database lock poisoned"),
    };

    let flash = match approve_proposal(&mut conn, id, "human:ui") {
        Ok(outcome) => (
            format!(
                "Approved proposal #{} ({}) -> {} #{}",
                outcome.proposal_id,
                outcome.proposal_type,
                outcome.target_table,
                outcome.applied_target_id
            ),
            false,
        ),
        Err(e) => (format!("Failed to approve proposal #{id}: {e}"), true),
    };

    match render_mappings(&conn, Some((&flash.0, flash.1))) {
        Ok(view) => sse_patch_fragments(&[view]),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn reject_proposal_handler(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Response {
    let mut conn = match state.db.lock() {
        Ok(guard) => guard,
        Err(_) => return internal_error("database lock poisoned"),
    };

    let flash = match reject_proposal(&mut conn, id) {
        Ok(()) => (
            format!("Rejected proposal #{id} (live tables untouched)."),
            false,
        ),
        Err(e) => (format!("Failed to reject proposal #{id}: {e}"), true),
    };

    match render_mappings(&conn, Some((&flash.0, flash.1))) {
        Ok(view) => sse_patch_fragments(&[view]),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn bind_phase_handler(
    State(state): State<AppState>,
    Form(form): Form<BindPhaseForm>,
) -> Response {
    let conn = match state.db.lock() {
        Ok(guard) => guard,
        Err(_) => return internal_error("database lock poisoned"),
    };

    let role_note = form
        .role_note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let flash = match bind_entity_to_phase(
        &conn,
        &form.service_id,
        &form.phase_id,
        &form.entity_curie,
        role_note,
    ) {
        Ok(_) => (
            format!(
                "Bound {} to {} phase '{}'.",
                form.entity_curie, form.service_id, form.phase_id
            ),
            false,
        ),
        Err(e) => (format!("Failed to bind entity: {e}"), true),
    };

    match render_lifecycle(&conn, Some(&form.service_id), Some((&flash.0, flash.1))) {
        Ok(view) => sse_patch_fragments(&[view]),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn unbind_phase_handler(
    State(state): State<AppState>,
    Path(binding_id): Path<i64>,
    Query(params): Query<LifecycleQuery>,
) -> Response {
    let conn = match state.db.lock() {
        Ok(guard) => guard,
        Err(_) => return internal_error("database lock poisoned"),
    };

    let flash = match delete_phase_binding(&conn, binding_id) {
        Ok(()) => (format!("Removed phase binding #{binding_id}."), false),
        Err(e) => (format!("Failed to remove binding #{binding_id}: {e}"), true),
    };

    match render_lifecycle(
        &conn,
        params.service_id.as_deref(),
        Some((&flash.0, flash.1)),
    ) {
        Ok(view) => sse_patch_fragments(&[view]),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn export_sssom_handler(State(state): State<AppState>) -> Response {
    let conn = match state.db.lock() {
        Ok(guard) => guard,
        Err(_) => return internal_error("database lock poisoned"),
    };
    match export_sssom_tsv(&conn) {
        Ok(tsv) => (
            [
                (
                    header::CONTENT_TYPE,
                    "text/tab-separated-values; charset=utf-8",
                ),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"mappings.sssom.tsv\"",
                ),
            ],
            tsv,
        )
            .into_response(),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn export_ttl_handler(State(state): State<AppState>) -> Response {
    let conn = match state.db.lock() {
        Ok(guard) => guard,
        Err(_) => return internal_error("database lock poisoned"),
    };
    match export_owl_turtle(&conn) {
        Ok(ttl) => (
            [
                (header::CONTENT_TYPE, "text/turtle; charset=utf-8"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"esi-workstation.ttl\"",
                ),
            ],
            ttl,
        )
            .into_response(),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn export_ontology_handler(
    State(state): State<AppState>,
    Query(params): Query<OntologyExportParams>,
) -> Response {
    let fmt_str = params.format.as_deref().unwrap_or("turtle");
    let (format, content_type, filename) = match fmt_str.to_ascii_lowercase().as_str() {
        "turtle" | "ttl" => (
            OntologyFormat::Turtle,
            "text/turtle; charset=utf-8",
            "esi-workstation.ttl",
        ),
        "jsonld" | "json-ld" => (
            OntologyFormat::JsonLd,
            "application/ld+json; charset=utf-8",
            "esi-workstation.jsonld",
        ),
        "ofn" => (
            OntologyFormat::Ofn,
            "text/owl-functional; charset=utf-8",
            "esi-workstation.ofn",
        ),
        "rdfxml" | "rdf" | "xml" => (
            OntologyFormat::RdfXml,
            "application/rdf+xml; charset=utf-8",
            "esi-workstation.rdf",
        ),
        "mermaid" | "mmd" => (
            OntologyFormat::Mermaid,
            "text/plain; charset=utf-8",
            "esi-workstation.mmd",
        ),
        other => {
            return (
                StatusCode::BAD_REQUEST,
                format!("Unsupported ontology export format '{other}'"),
            )
                .into_response();
        }
    };

    let conn = match state.db.lock() {
        Ok(guard) => guard,
        Err(_) => return internal_error("database lock poisoned"),
    };

    match export_ontology(&conn, format) {
        Ok(body) => (
            [
                (header::CONTENT_TYPE, content_type),
                (
                    header::CONTENT_DISPOSITION,
                    &format!("attachment; filename=\"{filename}\""),
                ),
            ],
            body,
        )
            .into_response(),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn match_seed_handler(
    State(state): State<AppState>,
    Form(form): Form<SeedMatchForm>,
) -> Response {
    let loaded = if let Some(path) = form.file_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        BaseOntologyLoader::from_file(path)
    } else if let Some(content) = form.content.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        BaseOntologyLoader::from_str(content)
    } else {
        return sse_patch_fragments(&[seed_match_results_fragment(
            None,
            &[],
            Some("Provide either a local file path or base ontology content."),
        )]);
    };

    match loaded {
        Ok((_ont, seed)) => {
            let conn = match state.db.lock() {
                Ok(guard) => guard,
                Err(_) => return internal_error("database lock poisoned"),
            };
            match suggest_seed_mappings(&conn, &seed, None) {
                Ok(matches) => sse_patch_fragments(&[seed_match_results_fragment(
                    Some(&seed.ontology_iri),
                    &matches,
                    None,
                )]),
                Err(e) => sse_patch_fragments(&[seed_match_results_fragment(
                    None,
                    &[],
                    Some(&format!("Seed matching failed: {e}")),
                )]),
            }
        }
        Err(e) => sse_patch_fragments(&[seed_match_results_fragment(
            None,
            &[],
            Some(&format!("Failed to parse base ontology: {e}")),
        )]),
    }
}

async fn ingest_nsd_handler(State(state): State<AppState>) -> Response {
    let paths = default_nsd_paths(&state.data_dir);
    let flash = if paths.is_empty() {
        (
            format!("No .nsd files found in '{}'.", state.data_dir.display()),
            true,
        )
    } else {
        let mut conn = match state.db.lock() {
            Ok(guard) => guard,
            Err(_) => return internal_error("database lock poisoned"),
        };
        match ingest_iec61850_nsd(&mut conn, &paths) {
            Ok((report, nsd_data)) => {
                if let Ok(mut guard) = state.nsd_cache.write() {
                    *guard = Some(nsd_data);
                }
                (
                    format!(
                        "Ingested {} IEC 61850 NSD file(s): {} LN classes, {} resolved DOs, {} CDCs, {} enums.",
                        report.files_loaded,
                        report.ln_classes_upserted,
                        report.data_objects_upserted,
                        report.cdcs_upserted,
                        report.enumerations_upserted
                    ),
                    false,
                )
            }
            Err(e) => (format!("NSD ingestion failed: {e}"), true),
        }
    };

    let agy_status = list_agy_models().await;
    match render_tools(&state, &agy_status, Some((&flash.0, flash.1))) {
        Ok(view) => sse_patch_fragments(&[view]),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn ingest_schema_handler(
    State(state): State<AppState>,
    Form(form): Form<IngestSchemaForm>,
) -> Response {
    let format = parse_schema_format(form.format.as_deref().unwrap_or("auto"));
    let standard = NewStandard {
        id: form.standard_id.trim().to_string(),
        curie_prefix: form.curie_prefix.trim().to_string(),
        title: form.title.trim().to_string(),
        version: form.version.trim().to_string(),
        namespace_iri: form.namespace_iri.trim().to_string(),
    };
    let path = PathBuf::from(form.path.trim());

    let flash = {
        let mut conn = match state.db.lock() {
            Ok(guard) => guard,
            Err(_) => return internal_error("database lock poisoned"),
        };
        match ingest_supporting_schema(&mut conn, &standard, &[path], format) {
            Ok(report) => (
                format!(
                    "Ingested {} schema source(s) for '{}': {} classes, {} properties, {} enums.",
                    report.sources_loaded,
                    report.standard_id,
                    report.classes_upserted,
                    report.properties_upserted,
                    report.enumerations_upserted
                ),
                false,
            ),
            Err(e) => (format!("Schema ingestion failed: {e}"), true),
        }
    };

    let agy_status = list_agy_models().await;
    match render_tools(&state, &agy_status, Some((&flash.0, flash.1))) {
        Ok(view) => sse_patch_fragments(&[view]),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn ingest_pdf_handler(
    State(state): State<AppState>,
    Form(form): Form<IngestPdfForm>,
) -> Response {
    let standard = NewStandard {
        id: form.standard_id.trim().to_string(),
        curie_prefix: form.curie_prefix.trim().to_string(),
        title: form.title.trim().to_string(),
        version: form.version.trim().to_string(),
        namespace_iri: form.namespace_iri.trim().to_string(),
    };
    let path = PathBuf::from(form.path.trim());

    let flash = {
        let mut conn = match state.db.lock() {
            Ok(guard) => guard,
            Err(_) => return internal_error("database lock poisoned"),
        };
        match ingest_pdf_file(&mut conn, &standard, &path) {
            Ok(report) => (
                format!(
                    "Indexed PDF '{}' ({} pages) for '{}': {} blocks, {} clauses, {} mentions.",
                    report.filename,
                    report.page_count,
                    report.standard_id,
                    report.blocks_inserted,
                    report.clauses_inserted,
                    report.mentions_inserted
                ),
                false,
            ),
            Err(e) => (format!("PDF ingestion failed: {e}"), true),
        }
    };

    let agy_status = list_agy_models().await;
    match render_tools(&state, &agy_status, Some((&flash.0, flash.1))) {
        Ok(view) => sse_patch_fragments(&[view]),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn nsd_search_sse(
    State(state): State<AppState>,
    Query(params): Query<NsdSearchParams>,
) -> Response {
    let loaded = state.ensure_nsd_loaded();
    let q = params.q.as_deref().unwrap_or("");
    let limit = params.limit.unwrap_or(40).min(200);
    let results = if loaded {
        state
            .nsd_cache
            .read()
            .ok()
            .and_then(|guard| guard.as_ref().map(|nsd| nsd.search(q, limit)))
    } else {
        None
    };

    sse_patch_fragments(&[nsd_results_fragment(loaded, results.as_ref())])
}

async fn api_nsd_search_handler(
    State(state): State<AppState>,
    Query(params): Query<NsdSearchParams>,
) -> Response {
    if !state.ensure_nsd_loaded() {
        return (
            StatusCode::NOT_FOUND,
            "No IEC 61850 NSD files loaded in data directory",
        )
            .into_response();
    }
    let q = params.q.as_deref().unwrap_or("");
    let limit = params.limit.unwrap_or(50).min(250);
    let guard = match state.nsd_cache.read() {
        Ok(g) => g,
        Err(_) => return internal_error("NSD cache lock poisoned"),
    };
    match guard.as_ref() {
        Some(nsd) => Json(nsd.search(q, limit)).into_response(),
        None => (StatusCode::NOT_FOUND, "NSD cache empty").into_response(),
    }
}

async fn api_entities_handler(
    State(state): State<AppState>,
    Query(params): Query<EntityQueryParams>,
) -> Response {
    let conn = match state.db.lock() {
        Ok(guard) => guard,
        Err(_) => return internal_error("database lock poisoned"),
    };
    let std_id = params
        .standard_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match list_entities(&conn, std_id) {
        Ok(entities) => Json(entities).into_response(),
        Err(e) => internal_error(&e.to_string()),
    }
}

async fn agy_status_sse() -> Response {
    let status = list_agy_models().await;
    sse_patch_fragments(&[agy_status_fragment(&status)])
}

async fn api_agy_status_handler() -> Response {
    Json(list_agy_models().await).into_response()
}

async fn agy_propose_handler(
    State(state): State<AppState>,
    Form(form): Form<AgyProposeForm>,
) -> Response {
    let config = AgyRunConfig {
        model: form.model.filter(|s| !s.trim().is_empty()),
        extra_args: form.extra_args.unwrap_or_default(),
        skill_markdown: form.skill_markdown.filter(|s| !s.trim().is_empty()),
        query: form.query.unwrap_or_default(),
        standard_id: form.standard_id.filter(|s| !s.trim().is_empty()),
        modality: form.modality.filter(|s| !s.trim().is_empty()),
        timeout_secs: 90,
        proposed_by: "agent:agy".to_string(),
    };

    // Build prompt while briefly holding DB lock; drop before spawning async `agy` process
    let prompt_res = {
        let conn = match state.db.lock() {
            Ok(guard) => guard,
            Err(_) => return internal_error("database lock poisoned"),
        };
        build_readonly_prompt(
            &conn,
            &config.query,
            config.standard_id.as_deref(),
            config.modality.as_deref(),
            config.skill_markdown.as_deref(),
        )
    };

    let flash = match prompt_res {
        Ok(prompt) => match execute_agy_prompt(&prompt, &config).await {
            Ok(envelope) => {
                let conn = match state.db.lock() {
                    Ok(guard) => guard,
                    Err(_) => return internal_error("database lock poisoned"),
                };
                let report = stage_agy_envelope(&conn, &envelope, &config.proposed_by);
                (
                    format!(
                        "Staged {} proposal(s) into pending_review ({} skipped). Review and approve in Tab 1.",
                        report.staged_ids.len(),
                        report.skipped.len()
                    ),
                    false,
                )
            }
            Err(e) => (format!("`agy` proposal pass failed: {e}"), true),
        },
        Err(e) => (format!("Failed preparing read-only prompt: {e}"), true),
    };

    let agy_status = list_agy_models().await;
    match render_tools(&state, &agy_status, Some((&flash.0, flash.1))) {
        Ok(view) => sse_patch_fragments(&[view]),
        Err(e) => internal_error(&e.to_string()),
    }
}

fn render_mappings(conn: &Connection, flash: Option<(&str, bool)>) -> esi_core::Result<Html> {
    let mappings = list_mappings(conn, None)?;
    let proposals = list_pending_reviews(conn, None)?;
    Ok(mapping_review_view(&mappings, &proposals, flash))
}

fn render_lifecycle(
    conn: &Connection,
    service_id: Option<&str>,
    flash: Option<(&str, bool)>,
) -> esi_core::Result<Html> {
    let services = list_grid_services(conn)?;
    let selected = service_id
        .and_then(|id| services.iter().find(|s| s.id == id))
        .or_else(|| services.first());
    let phases = list_esi_phases(conn)?;
    let entities = list_entities(conn, None)?;

    let (bindings, impacts) = match selected {
        Some(svc) => (
            list_phase_bindings(conn, &svc.id)?,
            list_clause_impacts(conn, &svc.id)?,
        ),
        None => (Vec::new(), Vec::new()),
    };

    Ok(lifecycle_builder_view(
        &services, selected, &phases, &bindings, &impacts, &entities, flash,
    ))
}

fn render_query(
    conn: &Connection,
    query: &str,
    standard: &str,
    modality: &str,
) -> esi_core::Result<Html> {
    let standards = list_standards(conn)?;
    let filter = ClauseSearchFilter {
        query: query.to_string(),
        standard_id: (!standard.trim().is_empty()).then(|| standard.to_string()),
        modality: (!modality.trim().is_empty()).then(|| modality.to_string()),
        limit: Some(100),
    };
    let results = search_clauses(conn, &filter)?;
    Ok(normative_query_view(
        &standards, &results, query, standard, modality,
    ))
}

fn render_tools(
    state: &AppState,
    agy_status: &esi_core::AgyModelsResponse,
    flash: Option<(&str, bool)>,
) -> esi_core::Result<Html> {
    let (standards, artifacts) = {
        let conn = state.db.lock().map_err(|_| {
            esi_core::WorkstationError::Owl("database lock poisoned".to_string())
        })?;
        (list_standards(&conn)?, list_source_artifacts(&conn, None)?)
    };

    let nsd_loaded = state.ensure_nsd_loaded();
    let nsd_initial = if nsd_loaded {
        state
            .nsd_cache
            .read()
            .ok()
            .and_then(|guard| guard.as_ref().map(|nsd| nsd.search("", 20)))
    } else {
        None
    };

    Ok(tools_view(
        &standards,
        &artifacts,
        nsd_loaded,
        nsd_initial.as_ref(),
        agy_status,
        flash,
    ))
}

fn parse_schema_format(raw: &str) -> SchemaFormat {
    match raw.trim().to_ascii_lowercase().as_str() {
        "xsd" => SchemaFormat::Xsd,
        "nsd" => SchemaFormat::Nsd,
        "json_schema" | "jsonschema" => SchemaFormat::JsonSchema,
        "json_model" | "jsonmodel" => SchemaFormat::JsonModel,
        _ => SchemaFormat::Auto,
    }
}

/// Encode one or more Maud HTML fragments as Datastar `datastar-patch-elements` SSE events.
fn sse_patch_fragments(fragments: &[Html]) -> Response {
    let mut body = String::new();
    for frag in fragments {
        let html_str = frag.clone().into_string();
        body.push_str("event: datastar-patch-elements\n");
        for line in html_str.lines() {
            body.push_str("data: elements ");
            body.push_str(line);
            body.push('\n');
        }
        body.push('\n');
    }

    (
        [
            (header::CONTENT_TYPE, "text/event-stream; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
        .into_response()
}

fn internal_error(msg: &str) -> Response {
    (StatusCode::INTERNAL_SERVER_ERROR, msg.to_string()).into_response()
}
