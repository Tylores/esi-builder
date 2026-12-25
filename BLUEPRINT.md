# ESI Ontology Workstation — Blueprint

## Overview
The **ESI Ontology Workstation** is a local-first, standard-agnostic Rust workspace for indexing energy and device control profile standards (such as IEEE 2030.5, IEC 61850 NSD, IEEE 1547/1547.1, OCPP 2.0, and future profiles), curating cross-standard **SSSOM** ontology mappings with **OWL 2.0 Turtle (`.ttl`)** export, populating fixed-phase **Energy Services Interface (ESI)** grid service lifecycles, and auditing normative (`shall` / `should` / `may` / `informative`) clause impacts.

All state lives in a single local SQLite database (`workstation.db`) with FTS5 full-text indexing and an approval-gated `pending_review` staging workflow for AI-agent proposals.

## Workspace Layout
- `migrations/001_init.sql` — Authoritative SQLite schema (standards, artifacts, clauses + FTS5 triggers, entities, SSSOM mappings, 5 fixed ESI phases, grid services, phase bindings, clause impacts, and `pending_review`).
- `crates/core` (`esi-core`) — Domain structs, idempotent SQLite migration runner, FTS5 normative search, atomic `pending_review` approval/rejection transactions, and SSSOM TSV + OWL 2.0 Turtle exporters.
- `crates/ingest` (`esi-ingest`) — Pluggable parser trait and stubs (`pdf_sentences`, `xsd`, `nsd`, `json_schema`) plus deterministic seed-data loader.
- `crates/web` (`esi-web`) — Axum HTTP server + server-rendered HTML (Maud) + Datastar CDN reactive UI (zero Node/npm/bundler).
- `crates/cli` (`esi-ws`) — CLI binary with `init`, `serve`, `query`, `propose`, `export-sssom`, and `export-ttl`.

## Data Architecture & Governance
1. **Standard-Agnostic Registry:** Every standard registers in `standards` with a unique `curie_prefix` and `namespace_iri`. All clauses and entities reference `standards(id)` rather than hardcoded per-standard tables.
2. **Approval-Gated Staging (`pending_review`):** Agent proposals (`mapping_create`, `mapping_update`, `mapping_reject`, `phase_binding`, `clause_impact`) are written exclusively to `pending_review`. Only explicit UI approval triggers an atomic SQLite transaction that applies the proposal to live tables and marks it `approved`.
3. **Interchange Formats:**
   - **SSSOM TSV** for mapping curation and cross-tool sharing.
   - **OWL 2.0 Turtle (`.ttl`)** built via `horned-owl` for ontology reasoning and semantic web publication.

## The Three Workstation Views
1. **Mapping Review (SSSOM)**
   - Lists live curated `mappings` alongside the `pending_review` proposal queue.
   - Provides reactive **Approve** and **Reject** controls via Datastar SSE (`datastar-patch-elements`) and one-click **Export SSSOM TSV** and **Export OWL `.ttl`** downloads.
2. **ESI Lifecycle Builder**
   - Selects a registered `grid_services` record and displays all 5 fixed ESI phases in order: `discovery`, `negotiation`, `dispatch`, `telemetry`, `settlement`.
   - Displays bound standard entities and verified clause impacts per phase, with interactive forms to bind entities to phases.
3. **Normative Query**
   - Full-text search backed by `clauses_fts` (Porter + Unicode61 tokenizer).
   - Supports live filtering by `standard_id` and normative `modality` (`shall`, `should`, `may`, `informative`).
