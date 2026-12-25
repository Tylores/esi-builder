use esi_core::{
    AgyModelsResponse, CandidateSeedMapping, ClauseImpactView, ClauseSearchResult, Entity,
    EsiPhase, GridService, MappingDetail, PendingReview, PhaseBindingView, SourceArtifact,
    Standard,
};
use esi_ingest::NsdSearchResponse;
use maud::{DOCTYPE, Html, html};

const DATASTAR_CDN: &str =
    "https://cdn.jsdelivr.net/gh/starfederation/datastar@1.0.0-RC.6/bundles/datastar.js";

const STYLESHEET: &str = r#"
:root {
  --bg: #0f172a;
  --surface: #1e293b;
  --surface-alt: #162032;
  --border: #334155;
  --text: #e2e8f0;
  --muted: #94a3b8;
  --accent: #38bdf8;
  --accent-strong: #0284c7;
  --ok: #22c55e;
  --warn: #f59e0b;
  --danger: #ef4444;
  --mono: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  --sans: system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
}
* { box-sizing: border-box; }
body {
  margin: 0;
  font-family: var(--sans);
  background: var(--bg);
  color: var(--text);
  line-height: 1.5;
}
header {
  background: var(--surface);
  border-bottom: 1px solid var(--border);
  padding: 1rem 1.5rem;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
}
.brand h1 {
  margin: 0;
  font-size: 1.25rem;
  letter-spacing: 0.01em;
}
.brand p {
  margin: 0.15rem 0 0;
  font-size: 0.82rem;
  color: var(--muted);
}
nav.tabs {
  display: flex;
  gap: 0.5rem;
  flex-wrap: wrap;
}
nav.tabs button {
  background: var(--surface-alt);
  color: var(--text);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 0.5rem 0.9rem;
  font-size: 0.88rem;
  font-weight: 600;
  cursor: pointer;
}
nav.tabs button:hover {
  border-color: var(--accent);
}
nav.tabs button.active {
  background: var(--accent-strong);
  border-color: var(--accent);
  color: #ffffff;
}
main {
  max-width: 1280px;
  margin: 1.25rem auto 3rem;
  padding: 0 1.25rem;
}
.toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  margin-bottom: 1rem;
}
.btn-group {
  display: flex;
  gap: 0.5rem;
  flex-wrap: wrap;
}
.btn, button.btn {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  background: var(--surface);
  color: var(--text);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 0.45rem 0.8rem;
  font-size: 0.84rem;
  font-weight: 600;
  text-decoration: none;
  cursor: pointer;
}
.btn:hover { border-color: var(--accent); }
.btn-primary {
  background: var(--accent-strong);
  border-color: var(--accent);
  color: #fff;
}
.btn-approve {
  background: rgba(34, 197, 94, 0.15);
  border-color: var(--ok);
  color: #86efac;
}
.btn-reject {
  background: rgba(239, 68, 68, 0.15);
  border-color: var(--danger);
  color: #fca5a5;
}
.card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 1rem 1.15rem;
  margin-bottom: 1.15rem;
}
.card h2 {
  margin: 0 0 0.75rem;
  font-size: 1.05rem;
  display: flex;
  align-items: center;
  gap: 0.5rem;
}
.card h3 {
  margin: 0 0 0.4rem;
  font-size: 0.96rem;
}
.flash {
  padding: 0.65rem 0.9rem;
  border-radius: 6px;
  margin-bottom: 1rem;
  font-size: 0.88rem;
  border: 1px solid var(--accent);
  background: rgba(56, 189, 248, 0.12);
}
.flash-error {
  border-color: var(--danger);
  background: rgba(239, 68, 68, 0.15);
  color: #fecaca;
}
table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.86rem;
}
th, td {
  text-align: left;
  padding: 0.55rem 0.65rem;
  border-bottom: 1px solid var(--border);
  vertical-align: top;
}
th {
  color: var(--muted);
  font-size: 0.76rem;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
code, .mono {
  font-family: var(--mono);
  font-size: 0.82rem;
}
.badge {
  display: inline-block;
  padding: 0.12rem 0.48rem;
  border-radius: 999px;
  font-size: 0.74rem;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.03em;
  border: 1px solid var(--border);
  background: var(--surface-alt);
}
.badge-approved { border-color: var(--ok); color: #86efac; }
.badge-shall { border-color: var(--danger); color: #fca5a5; }
.badge-should, .badge-pending { border-color: var(--warn); color: #fde68a; }
.badge-may { border-color: var(--accent); color: #7dd3fc; }
.badge-informative, .badge-rejected { border-color: var(--muted); color: var(--muted); }
.phase-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(320px, 1fr));
  gap: 1rem;
}
.tools-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(420px, 1fr));
  gap: 1rem;
}
.phase-card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 0.95rem 1rem;
  display: flex;
  flex-direction: column;
  gap: 0.7rem;
}
.phase-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  border-bottom: 1px solid var(--border);
  padding-bottom: 0.45rem;
}
.phase-desc {
  margin: 0;
  font-size: 0.82rem;
  color: var(--muted);
}
.binding-item {
  background: var(--surface-alt);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 0.5rem 0.65rem;
  display: flex;
  justify-content: space-between;
  align-items: flex-start;
  gap: 0.5rem;
}
.impact-item {
  background: rgba(245, 158, 11, 0.08);
  border: 1px solid rgba(245, 158, 11, 0.35);
  border-radius: 6px;
  padding: 0.45rem 0.6rem;
  font-size: 0.82rem;
}
.form-row {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  align-items: center;
}
.form-stack {
  display: flex;
  flex-direction: column;
  gap: 0.55rem;
}
input[type="text"], input[type="search"], select, textarea {
  background: var(--surface-alt);
  color: var(--text);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 0.45rem 0.65rem;
  font-size: 0.86rem;
  font-family: inherit;
}
textarea {
  width: 100%;
  min-height: 82px;
  font-family: var(--mono);
  font-size: 0.8rem;
}
input[type="search"] {
  flex: 1 1 260px;
}
.muted { color: var(--muted); font-size: 0.82rem; }
.payload-pre {
  margin: 0.25rem 0 0;
  padding: 0.45rem 0.6rem;
  background: var(--surface-alt);
  border-radius: 4px;
  font-size: 0.76rem;
  white-space: pre-wrap;
  word-break: break-word;
  max-width: 420px;
}
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Mappings,
    Lifecycle,
    Query,
    Tools,
}

pub fn page_shell(active: ActiveTab, body: Html) -> Html {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { "ESI Ontology Workstation" }
                style { (Html::from_already_escaped_const(STYLESHEET)) }
                script type="module" src=(DATASTAR_CDN) {}
            }
            body {
                header {
                    div class="brand" {
                        h1 { "ESI Ontology Workstation" }
                        p { "Standard-agnostic SSSOM mapping curation, ESI lifecycle builder, normative audit & schema ingestion" }
                    }
                    (nav_tabs(active))
                }
                main {
                    (body)
                }
            }
        }
    }
}

pub fn nav_tabs(active: ActiveTab) -> Html {
    html! {
        nav id="nav-tabs" class="tabs" {
            button
                type="button"
                class=(if active == ActiveTab::Mappings { "active" } else { "" })
                data-on:click="@get('/views/mappings')"
            {
                "1. Mapping Review (SSSOM)"
            }
            button
                type="button"
                class=(if active == ActiveTab::Lifecycle { "active" } else { "" })
                data-on:click="@get('/views/lifecycle')"
            {
                "2. ESI Lifecycle Builder"
            }
            button
                type="button"
                class=(if active == ActiveTab::Query { "active" } else { "" })
                data-on:click="@get('/views/query')"
            {
                "3. Normative Query"
            }
            button
                type="button"
                class=(if active == ActiveTab::Tools { "active" } else { "" })
                data-on:click="@get('/views/tools')"
            {
                "4. Ingest & Tools"
            }
        }
    }
}

pub fn mapping_review_view(
    mappings: &[MappingDetail],
    proposals: &[PendingReview],
    flash: Option<(&str, bool)>,
) -> Html {
    let pending_count = proposals.iter().filter(|p| p.status == "pending").count();

    html! {
        section id="workstation-view" {
            @if let Some((msg, is_err)) = flash {
                div class=(if is_err { "flash flash-error" } else { "flash" }) { (msg) }
            }

            div class="toolbar" {
                div {
                    span class="muted" {
                        (mappings.len()) " curated mapping(s) · " (pending_count) " pending agent proposal(s)"
                    }
                }
                div class="btn-group" {
                    a class="btn btn-primary" href="/export/sssom.tsv" download="mappings.sssom.tsv" {
                        "Export SSSOM TSV"
                    }
                    a class="btn btn-primary" href="/export/ontology.ttl" download="esi-workstation.ttl" {
                        "OWL Turtle (.ttl)"
                    }
                    a class="btn" href="/export/ontology?format=jsonld" download="esi-workstation.jsonld" {
                        "JSON-LD"
                    }
                    a class="btn" href="/export/ontology?format=ofn" download="esi-workstation.ofn" {
                        "OFN"
                    }
                    a class="btn" href="/export/ontology?format=rdfxml" download="esi-workstation.rdf" {
                        "RDF/XML"
                    }
                    a class="btn" href="/export/ontology?format=mermaid" download="esi-workstation.mmd" {
                        "Mermaid"
                    }
                }
            }

            div class="card" {
                h2 {
                    "Pending Review Queue (" (pending_count) " pending)"
                }
                @if proposals.is_empty() {
                    p class="muted" { "No proposals staged in pending_review." }
                } @else {
                    table {
                        thead {
                            tr {
                                th { "ID" }
                                th { "Type / Target" }
                                th { "Proposed By" }
                                th { "Rationale & Payload" }
                                th { "Status" }
                                th { "Action" }
                            }
                        }
                        tbody {
                            @for p in proposals {
                                tr id=(format!("proposal-{}", p.id)) {
                                    td class="mono" { "#" (p.id) }
                                    td {
                                        span class="badge" { (&p.proposal_type) }
                                        div class="muted mono" { (&p.target_table) }
                                    }
                                    td class="mono" { (&p.proposed_by) }
                                    td {
                                        div { (&p.rationale) }
                                        pre class="payload-pre" { (&p.payload_json) }
                                    }
                                    td {
                                        span class=(status_badge_class(&p.status)) { (&p.status) }
                                    }
                                    td {
                                        @if p.status == "pending" {
                                            div class="btn-group" {
                                                button
                                                    type="button"
                                                    class="btn btn-approve"
                                                    data-on:click=(format!("@post('/proposals/{}/approve')", p.id))
                                                {
                                                    "Approve"
                                                }
                                                button
                                                    type="button"
                                                    class="btn btn-reject"
                                                    data-on:click=(format!("@post('/proposals/{}/reject')", p.id))
                                                {
                                                    "Reject"
                                                }
                                            }
                                        } @else {
                                            span class="muted" {
                                                (p.reviewed_at.as_deref().unwrap_or("reviewed"))
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            div class="card" {
                h2 { "Live SSSOM Mappings (" (mappings.len()) ")" }
                @if mappings.is_empty() {
                    p class="muted" { "No live mappings yet. Approve a staged proposal above to create one." }
                } @else {
                    table {
                        thead {
                            tr {
                                th { "Subject" }
                                th { "Predicate" }
                                th { "Object" }
                                th { "Justification & Confidence" }
                                th { "Provenance" }
                                th { "Status" }
                            }
                        }
                        tbody {
                            @for detail in mappings {
                                @let m = &detail.mapping;
                                tr {
                                    td {
                                        div class="mono" { (&m.subject_id) }
                                        div class="muted" { (&detail.subject_label) }
                                    }
                                    td class="mono" { (&m.predicate_id) }
                                    td {
                                        div class="mono" { (&m.object_id) }
                                        div class="muted" { (&detail.object_label) }
                                    }
                                    td {
                                        div class="mono" { (&m.mapping_justification) }
                                        @if let Some(conf) = m.confidence {
                                            div class="muted" { "Confidence: " (format!("{:.0}%", conf * 100.0)) }
                                        }
                                        @if let Some(comment) = &m.comment {
                                            div class="muted" { (comment) }
                                        }
                                    }
                                    td {
                                        div class="muted" { "Author: " code { (&m.author_id) } }
                                        @if let Some(rev) = &m.reviewer_id {
                                            div class="muted" { "Reviewer: " code { (rev) } }
                                        }
                                    }
                                    td {
                                        span class=(status_badge_class(&m.review_status)) { (&m.review_status) }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            div class="card" {
                h2 { "Base Ontology Seed Matcher (Optional)" }
                p class="muted" style="margin-top:0;" {
                    "Load a local base ontology file path or paste OFN / RDF-XML / JSON-LD text to suggest candidate concept matches against registered entities."
                }
                form
                    class="form-stack"
                    method="post"
                    action="/ontology/match-seed"
                    data-on:submit__prevent="@post('/ontology/match-seed', {contentType: 'form'})"
                {
                    div class="form-row" {
                        input type="text" name="file_path" placeholder="Optional local path (.ofn, .rdf, .ttl, .jsonld)" style="flex:1 1 280px;";
                        button type="submit" class="btn btn-primary" { "Find Seed Matches" }
                    }
                    textarea name="content" placeholder="Or paste base ontology content (OFN / RDF-XML / JSON-LD)..." {}
                }
                div id="seed-match-results" style="margin-top:0.75rem;" {}
            }
        }
    }
}

pub fn seed_match_results_fragment(
    ontology_iri: Option<&str>,
    matches: &[CandidateSeedMapping],
    error: Option<&str>,
) -> Html {
    html! {
        div id="seed-match-results" style="margin-top:0.75rem;" {
            @if let Some(err) = error {
                div class="flash flash-error" { (err) }
            } @else if let Some(iri) = ontology_iri {
                p class="muted" {
                    "Seed ontology " code { (iri) } " produced " (matches.len()) " candidate match(es)."
                }
                @if !matches.is_empty() {
                    table {
                        thead {
                            tr {
                                th { "Entity CURIE" }
                                th { "Suggested Predicate" }
                                th { "Seed Concept" }
                                th { "Boost" }
                            }
                        }
                        tbody {
                            @for m in matches {
                                tr {
                                    td class="mono" { (&m.entity_curie) }
                                    td class="mono" { (&m.suggested_predicate) }
                                    td {
                                        div { (&m.match_result.concept_name) }
                                        div class="muted mono" { (&m.match_result.target_iri) }
                                    }
                                    td class="mono" { (format!("+{:.2}", m.match_result.confidence_boost)) }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn lifecycle_builder_view(
    services: &[GridService],
    selected_service: Option<&GridService>,
    phases: &[EsiPhase],
    bindings: &[PhaseBindingView],
    impacts: &[ClauseImpactView],
    entities: &[Entity],
    flash: Option<(&str, bool)>,
) -> Html {
    let selected_id = selected_service.map(|s| s.id.as_str()).unwrap_or("");

    html! {
        section
            id="workstation-view"
            data-signals=(format!("{{\"serviceId\": {}}}", serde_json::to_string(selected_id).unwrap_or_else(|_| "\"\"".into())))
        {
            @if let Some((msg, is_err)) = flash {
                div class=(if is_err { "flash flash-error" } else { "flash" }) { (msg) }
            }

            div class="card" {
                div class="toolbar" style="margin-bottom:0;" {
                    div {
                        h2 style="margin-bottom:0.25rem;" { "ESI Lifecycle Builder" }
                        @if let Some(svc) = selected_service {
                            p class="muted" style="margin:0;" { (&svc.description) }
                        }
                    }
                    div class="form-row" {
                        label for="service-select" class="muted" { "Grid Service:" }
                        select
                            id="service-select"
                            data-bind:service-id
                            data-on:change="@get('/views/lifecycle?service_id=' + encodeURIComponent($serviceId))"
                        {
                            @for svc in services {
                                option value=(&svc.id) selected[svc.id == selected_id] {
                                    (&svc.name) " (" (&svc.id) ")"
                                }
                            }
                        }
                    }
                }
            }

            @if selected_service.is_none() {
                div class="card" {
                    p class="muted" { "No grid services registered yet. Run `esi-ws init --seed` to populate sample data." }
                }
            } @else {
                div class="phase-grid" {
                    @for phase in phases {
                        @let phase_bindings: Vec<&PhaseBindingView> = bindings.iter().filter(|b| b.phase_id == phase.id).collect();
                        @let phase_impacts: Vec<&ClauseImpactView> = impacts.iter().filter(|i| i.phase_id == phase.id).collect();
                        div class="phase-card" {
                            div class="phase-header" {
                                h3 { (phase.sort_order) ". " (capitalize(&phase.id)) }
                                span class="badge" { (phase_bindings.len()) " bound" }
                            }
                            p class="phase-desc" { (&phase.description) }

                            @if phase_bindings.is_empty() {
                                p class="muted" style="margin:0;" { "No entities bound to this phase yet." }
                            } @else {
                                @for b in &phase_bindings {
                                    div class="binding-item" {
                                        div {
                                            div class="mono" { (&b.entity_curie) }
                                            div class="muted" { (&b.entity_label) " · " (&b.entity_type) " · " (&b.standard_id) }
                                            @if let Some(note) = &b.role_note {
                                                div class="muted" { (note) }
                                            }
                                        }
                                        button
                                            type="button"
                                            class="btn btn-reject"
                                            style="padding:0.2rem 0.5rem; font-size:0.74rem;"
                                            data-on:click=(format!("@post('/lifecycle/unbind/{}?service_id={}')", b.id, selected_id))
                                        {
                                            "Remove"
                                        }
                                    }
                                }
                            }

                            @if !phase_impacts.is_empty() {
                                @for imp in &phase_impacts {
                                    div class="impact-item" {
                                        div {
                                            span class=(modality_badge_class(&imp.modality)) { (&imp.modality) }
                                            " "
                                            code { (&imp.standard_id) " §" (&imp.section_ref) }
                                        }
                                        div style="margin-top:0.25rem;" { (&imp.impact_summary) }
                                    }
                                }
                            }

                            form
                                method="post"
                                action="/lifecycle/bind"
                                data-on:submit__prevent="@post('/lifecycle/bind', {contentType: 'form'})"
                                style="margin-top:auto; padding-top:0.5rem; border-top:1px solid var(--border);"
                            {
                                input type="hidden" name="service_id" value=(selected_id);
                                input type="hidden" name="phase_id" value=(&phase.id);
                                div class="form-row" {
                                    select name="entity_curie" required style="flex:1 1 160px; max-width:100%;" {
                                        @for e in entities.iter().take(200) {
                                            option value=(&e.curie) { (&e.curie) " (" (&e.label) ")" }
                                        }
                                    }
                                    input type="text" name="role_note" placeholder="Role note (optional)" style="flex:1 1 140px;";
                                    button type="submit" class="btn btn-primary" { "Bind" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn normative_query_view(
    standards: &[Standard],
    results: &[ClauseSearchResult],
    query: &str,
    selected_standard: &str,
    selected_modality: &str,
) -> Html {
    let signals = serde_json::json!({
        "q": query,
        "standard": selected_standard,
        "modality": selected_modality,
    })
    .to_string();

    let search_expr = "@get('/views/query/results?q=' + encodeURIComponent($q) + '&standard=' + encodeURIComponent($standard) + '&modality=' + encodeURIComponent($modality))";

    html! {
        section id="workstation-view" data-signals=(signals) {
            div class="card" {
                h2 { "Normative Clause Search (SQLite FTS5)" }
                form
                    class="form-row"
                    data-on:submit__prevent=(search_expr)
                {
                    input
                        type="search"
                        name="q"
                        placeholder="Search clauses (e.g. ChargingProfile, setpoint, telemetry, ramp)..."
                        value=(query)
                        data-bind:q
                        "data-on:input__debounce.250ms"=(search_expr);
                    select
                        name="standard"
                        data-bind:standard
                        data-on:change=(search_expr)
                    {
                        option value="" selected[selected_standard.is_empty()] { "All Standards" }
                        @for s in standards {
                            option value=(&s.id) selected[s.id == selected_standard] {
                                (&s.title) " (" (&s.id) ")"
                            }
                        }
                    }
                    select
                        name="modality"
                        data-bind:modality
                        data-on:change=(search_expr)
                    {
                        option value="" selected[selected_modality.is_empty()] { "All Modalities" }
                        @for m in ["shall", "should", "may", "informative"] {
                            option value=(m) selected[m == selected_modality] { (m) }
                        }
                    }
                    button type="submit" class="btn btn-primary" { "Search" }
                }
            }

            (query_results_fragment(results, query))
        }
    }
}

pub fn query_results_fragment(results: &[ClauseSearchResult], query: &str) -> Html {
    html! {
        div id="query-results" class="card" {
            h2 {
                "Matching Clauses (" (results.len()) ")"
                @if !query.trim().is_empty() {
                    span class="muted" style="font-weight:400;" { " for \"" (query.trim()) "\"" }
                }
            }
            @if results.is_empty() {
                p class="muted" { "No clauses matched the current search and filter criteria." }
            } @else {
                table {
                    thead {
                        tr {
                            th { "Standard" }
                            th { "Section" }
                            th { "Modality" }
                            th { "Clause Text" }
                            th { "Page" }
                        }
                    }
                    tbody {
                        @for r in results {
                            @let c = &r.clause;
                            tr {
                                td class="mono" { (&c.standard_id) }
                                td class="mono" { "§" (&c.section_ref) }
                                td {
                                    span class=(modality_badge_class(&c.modality)) { (&c.modality) }
                                }
                                td {
                                    div { (&r.snippet) }
                                }
                                td class="muted" {
                                    @if let Some(p) = c.page_num {
                                        "p. " (p)
                                    } @else {
                                        "—"
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn tools_view(
    standards: &[Standard],
    artifacts: &[SourceArtifact],
    nsd_loaded: bool,
    nsd_initial: Option<&NsdSearchResponse>,
    agy_status: &AgyModelsResponse,
    flash: Option<(&str, bool)>,
) -> Html {
    let nsd_search_expr = "@get('/nsd/search?q=' + encodeURIComponent($nsdQuery))";

    html! {
        section id="workstation-view" data-signals="{\"nsdQuery\": \"\"}" {
            @if let Some((msg, is_err)) = flash {
                div class=(if is_err { "flash flash-error" } else { "flash" }) { (msg) }
            }

            div class="card" {
                div class="toolbar" style="margin-bottom:0.5rem;" {
                    div {
                        h2 style="margin-bottom:0.2rem;" { "IEC 61850 NSD Ingestion & Resolved LN/DO/CDC Lookup" }
                        p class="muted" style="margin:0;" {
                            "Loads official data/IEC_61850-*.nsd files (7-2, 7-3, 7-4, 7-420) with full Logical Node inheritance, CDCs, and enumerations."
                        }
                    }
                    button
                        type="button"
                        class="btn btn-primary"
                        data-on:click="@post('/ingest/nsd')"
                    {
                        "Ingest data/IEC_61850-*.nsd into SQLite"
                    }
                }

                form class="form-row" data-on:submit__prevent=(nsd_search_expr) {
                    input
                        type="search"
                        name="q"
                        placeholder="Inspect resolved NSD paths (e.g. DGEN.WMax, MMXU, FSCH.SchdSt, ScheduleStateKind)..."
                        data-bind:nsd-query
                        "data-on:input__debounce.250ms"=(nsd_search_expr);
                    button type="submit" class="btn" { "Lookup NSD" }
                }

                (nsd_results_fragment(nsd_loaded, nsd_initial))
            }

            div class="tools-grid" {
                div class="card" {
                    h2 { "Supporting Schema Ingestion (XSD / JSON Schema / NSD)" }
                    p class="muted" style="margin-top:0;" {
                        "Ingest local IEEE 2030.5 XSD, OCPP 2.0 JSON Schema, or NSD files into registered SQLite entities."
                    }
                    form
                        class="form-stack"
                        method="post"
                        action="/ingest/schema"
                        data-on:submit__prevent="@post('/ingest/schema', {contentType: 'form'})"
                    {
                        div class="form-row" {
                            input type="text" name="standard_id" placeholder="standard_id (e.g. ieee_2030_5)" required style="flex:1;";
                            input type="text" name="curie_prefix" placeholder="curie_prefix (e.g. ieee2030_5)" required style="flex:1;";
                        }
                        div class="form-row" {
                            input type="text" name="title" placeholder="Standard Title" required style="flex:2;";
                            input type="text" name="version" placeholder="Version" value="1.0" required style="flex:1;";
                        }
                        input type="text" name="namespace_iri" placeholder="Namespace IRI (e.g. https://standards.ieee.org/ieee/2030.5/)" required;
                        div class="form-row" {
                            select name="format" {
                                option value="auto" { "Auto-detect" }
                                option value="xsd" { "XSD" }
                                option value="json_schema" { "JSON Schema" }
                                option value="nsd" { "NSD" }
                                option value="json_model" { "JSON Model" }
                            }
                            input type="text" name="path" placeholder="Local file or directory path" required style="flex:1;";
                            button type="submit" class="btn btn-primary" { "Ingest Schema" }
                        }
                    }
                }

                div class="card" {
                    h2 { "Two-Level Normative PDF Ingestion" }
                    p class="muted" style="margin-top:0;" {
                        "Extracts pages via pdftotext -layout (with Python fallback), indexes blocks, sentences/table rows, modality tags, and FTS5."
                    }
                    form
                        class="form-stack"
                        method="post"
                        action="/ingest/pdf"
                        data-on:submit__prevent="@post('/ingest/pdf', {contentType: 'form'})"
                    {
                        div class="form-row" {
                            input type="text" name="standard_id" placeholder="standard_id (e.g. ieee_1547)" required style="flex:1;";
                            input type="text" name="curie_prefix" placeholder="curie_prefix (e.g. ieee1547)" required style="flex:1;";
                        }
                        div class="form-row" {
                            input type="text" name="title" placeholder="Standard Title" required style="flex:2;";
                            input type="text" name="version" placeholder="Version" value="2018" required style="flex:1;";
                        }
                        input type="text" name="namespace_iri" placeholder="Namespace IRI (e.g. https://standards.ieee.org/ieee/1547/)" required;
                        div class="form-row" {
                            input type="text" name="path" placeholder="Local PDF path (/path/to/standard.pdf)" required style="flex:1;";
                            button type="submit" class="btn btn-primary" { "Ingest PDF" }
                        }
                    }
                }
            }

            div class="card" {
                div class="toolbar" style="margin-bottom:0.5rem;" {
                    div {
                        h2 style="margin-bottom:0.2rem;" { "Approval-Gated `agy` Agent Runner (Read-Only)" }
                        p class="muted" style="margin:0;" {
                            "Runs headless `agy` over read-only SQLite excerpts and stages all proposed mappings or clause impacts strictly into `pending_review`."
                        }
                    }
                    button
                        type="button"
                        class="btn"
                        data-on:click="@get('/agy/status')"
                    {
                        "Refresh `agy` Status"
                    }
                }

                (agy_status_fragment(agy_status))

                form
                    class="form-stack"
                    style="margin-top:0.75rem;"
                    method="post"
                    action="/agy/propose"
                    data-on:submit__prevent="@post('/agy/propose', {contentType: 'form'})"
                {
                    div class="form-row" {
                        select name="model" style="min-width:180px;" {
                            option value="" { "(Default model)" }
                            @for m in &agy_status.models {
                                option value=(m) { (m) }
                            }
                        }
                        input type="text" name="query" placeholder="FTS5 focus query (e.g. dispatch, ChargingProfile)" style="flex:1;";
                        select name="standard_id" {
                            option value="" { "All Standards" }
                            @for s in standards {
                                option value=(&s.id) { (&s.id) }
                            }
                        }
                        input type="text" name="extra_args" placeholder="Optional extra CLI args" style="flex:1;";
                    }
                    textarea name="skill_markdown" placeholder="Optional SKILL.md / analysis instructions (YAML frontmatter stripped automatically)..." {}
                    div class="form-row" {
                        button type="submit" class="btn btn-primary" {
                            "Run Read-Only `agy` Pass -> Stage to pending_review"
                        }
                        span class="muted" { "All proposals require explicit human approval in Tab 1." }
                    }
                }
            }

            @if !artifacts.is_empty() {
                div class="card" {
                    h2 { "Ingested Source Artifacts (" (artifacts.len()) ")" }
                    table {
                        thead {
                            tr {
                                th { "Standard" }
                                th { "Type" }
                                th { "Filename" }
                                th { "Ingested At" }
                            }
                        }
                        tbody {
                            @for a in artifacts.iter().take(25) {
                                tr {
                                    td class="mono" { (&a.standard_id) }
                                    td { span class="badge" { (&a.artifact_type) } }
                                    td class="mono" { (&a.filename) }
                                    td class="muted" { (&a.ingested_at) }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn agy_status_fragment(status: &AgyModelsResponse) -> Html {
    html! {
        div id="agy-status-panel" class="binding-item" {
            div {
                span class=(if status.available { "badge badge-approved" } else { "badge badge-rejected" }) {
                    (if status.available { "agy available" } else { "agy unavailable" })
                }
                " "
                @if status.models.is_empty() {
                    span class="muted" {
                        (status.error.as_deref().unwrap_or("No models discovered"))
                    }
                } @else {
                    span class="muted" {
                        "Models: " code { (status.models.join(", ")) }
                    }
                }
            }
        }
    }
}

pub fn nsd_results_fragment(nsd_loaded: bool, results: Option<&NsdSearchResponse>) -> Html {
    html! {
        div id="nsd-results" style="margin-top:0.75rem;" {
            @if !nsd_loaded {
                p class="muted" { "NSD files not loaded yet. Ensure `data/IEC_61850-*.nsd` exists and click Ingest." }
            } @else if let Some(res) = results {
                p class="muted" {
                    (res.ln_matches.len()) " LN class(es) · "
                    (res.do_matches.len()) " resolved Data Object(s) · "
                    (res.enum_matches.len()) " enumeration(s)"
                }
                @if !res.do_matches.is_empty() {
                    table {
                        thead {
                            tr {
                                th { "LN.DO" }
                                th { "CDC / Type" }
                                th { "Presence / Source" }
                                th { "Enum Literals" }
                            }
                        }
                        tbody {
                            @for d in res.do_matches.iter().take(25) {
                                tr {
                                    td class="mono" {
                                        (&d.ln_class) "." (&d.do_name)
                                        @if d.inherited {
                                            " "
                                            span class="badge" { "inherited" }
                                        }
                                    }
                                    td class="mono" {
                                        (&d.cdc_type)
                                        @if let Some(ref ut) = d.underlying_type {
                                            div class="muted" { (ut) }
                                        }
                                    }
                                    td class="muted" {
                                        (d.pres_cond.as_deref().unwrap_or("—"))
                                        " · "
                                        (&d.do_source_file)
                                    }
                                    td class="muted" {
                                        @if d.enum_literals.is_empty() {
                                            "—"
                                        } @else {
                                            (d.enum_literals.iter().take(6).map(|l| format!("{}={}", l.value, l.name)).collect::<Vec<_>>().join(", "))
                                        }
                                    }
                                }
                            }
                        }
                    }
                } @else if !res.ln_matches.is_empty() {
                    table {
                        thead {
                            tr {
                                th { "Logical Node" }
                                th { "Base" }
                                th { "Resolved DOs" }
                                th { "Source" }
                            }
                        }
                        tbody {
                            @for ln in res.ln_matches.iter().take(20) {
                                tr {
                                    td class="mono" { (&ln.name) }
                                    td class="mono muted" { (ln.base.as_deref().unwrap_or("—")) }
                                    td class="mono" { (ln.do_count) }
                                    td class="muted" { (&ln.source_file) }
                                }
                            }
                        }
                    }
                } @else {
                    p class="muted" { "No NSD matches for \"" (&res.query) "\"." }
                }
            }
        }
    }
}

fn status_badge_class(status: &str) -> &'static str {
    match status {
        "approved" => "badge badge-approved",
        "pending" | "unverified" | "needs_review" => "badge badge-pending",
        "rejected" => "badge badge-rejected",
        _ => "badge",
    }
}

fn modality_badge_class(modality: &str) -> &'static str {
    match modality {
        "shall" => "badge badge-shall",
        "should" => "badge badge-should",
        "may" => "badge badge-may",
        _ => "badge badge-informative",
    }
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}
