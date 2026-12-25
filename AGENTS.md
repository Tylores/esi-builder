# AGENTS.md — Rules for Coding & Ontology Agents

All automated agents operating on this repository or its SQLite database (`workstation.db`) MUST obey the following invariants:

## 1. Standard-Agnostic Design
- **Never hardcode per-standard tables or schemas** (e.g., no `ieee2030_5_*`, `iec61850_*`, or `ocpp_*` tables or dedicated columns).
- Every standard or control profile MUST register as a row in `standards` with a unique `curie_prefix` and `namespace_iri`.
- All clauses, entities, mappings, and bindings MUST reference `standards(id)` or `entities(curie)` generically.

## 2. Mandatory Approval Gate (`pending_review`)
- **Agents may NEVER `INSERT`, `UPDATE`, or `DELETE` rows directly in `mappings`, `esi_phase_bindings`, or `clause_impacts`.**
- All agent-generated proposals MUST be staged via `stage_proposal()` (or `esi-ws propose`) into `pending_review` with a clear `rationale`, `proposed_by` (e.g., `agent:agy`), and valid `payload_json`.
- Proposals are applied to live tables **only** via the atomic `approve_proposal()` transaction triggered by explicit human approval in the UI.

## 3. Schema & Migration Integrity
- `migrations/001_init.sql` is the authoritative baseline schema. Do not alter existing applied migrations; add numbered follow-up migrations (`002_*.sql`, etc.) if future milestones extend the schema.
- Always enforce `PRAGMA foreign_keys = ON;` on every SQLite connection.

## 4. Verification Discipline
- **Keep `cargo test` green after every change.**
- Every new feature, parser, proposal handler, or exporter must include automated tests covering happy paths and edge cases.
- Keep the frontend zero-build: server-rendered HTML (`maud`) + Datastar via CDN only (no npm, Node.js, or JS bundlers).
