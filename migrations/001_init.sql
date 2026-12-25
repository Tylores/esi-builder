PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;

CREATE TABLE standards (
    id              TEXT PRIMARY KEY,
    curie_prefix    TEXT NOT NULL UNIQUE,
    title           TEXT NOT NULL,
    version         TEXT NOT NULL,
    namespace_iri   TEXT NOT NULL,
    created_at      TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE source_artifacts (
    id              INTEGER PRIMARY KEY,
    standard_id     TEXT NOT NULL REFERENCES standards(id) ON DELETE CASCADE,
    artifact_type   TEXT NOT NULL CHECK (artifact_type IN ('pdf', 'xsd', 'nsd', 'json_schema', 'ttl', 'other')),
    filename        TEXT NOT NULL,
    sha256          TEXT NOT NULL,
    ingested_at     TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(standard_id, filename, sha256)
);

CREATE TABLE clauses (
    id              INTEGER PRIMARY KEY,
    standard_id     TEXT NOT NULL REFERENCES standards(id) ON DELETE CASCADE,
    artifact_id     INTEGER REFERENCES source_artifacts(id) ON DELETE SET NULL,
    section_ref     TEXT NOT NULL,
    sentence_index  INTEGER NOT NULL,
    text            TEXT NOT NULL,
    text_hash       TEXT NOT NULL,
    modality        TEXT NOT NULL DEFAULT 'informative'
                    CHECK (modality IN ('shall', 'should', 'may', 'informative')),
    page_num        INTEGER,
    UNIQUE(standard_id, section_ref, sentence_index)
);

CREATE VIRTUAL TABLE clauses_fts USING fts5(
    text,
    section_ref,
    standard_id UNINDEXED,
    modality UNINDEXED,
    content='clauses',
    content_rowid='id',
    tokenize='porter unicode61'
);

CREATE TRIGGER clauses_ai AFTER INSERT ON clauses BEGIN
    INSERT INTO clauses_fts(rowid, text, section_ref, standard_id, modality)
    VALUES (new.id, new.text, new.section_ref, new.standard_id, new.modality);
END;

CREATE TRIGGER clauses_ad AFTER DELETE ON clauses BEGIN
    INSERT INTO clauses_fts(clauses_fts, rowid, text, section_ref, standard_id, modality)
    VALUES ('delete', old.id, old.text, old.section_ref, old.standard_id, old.modality);
END;

CREATE TRIGGER clauses_au AFTER UPDATE ON clauses BEGIN
    INSERT INTO clauses_fts(clauses_fts, rowid, text, section_ref, standard_id, modality)
    VALUES ('delete', old.id, old.text, old.section_ref, old.standard_id, old.modality);
    INSERT INTO clauses_fts(rowid, text, section_ref, standard_id, modality)
    VALUES (new.id, new.text, new.section_ref, new.standard_id, new.modality);
END;

CREATE TABLE entities (
    curie            TEXT PRIMARY KEY,
    standard_id      TEXT NOT NULL REFERENCES standards(id) ON DELETE CASCADE,
    label            TEXT NOT NULL,
    entity_type      TEXT NOT NULL CHECK (entity_type IN ('class', 'property', 'datatype', 'enum_value', 'command', 'logical_node')),
    source_path      TEXT,
    definition       TEXT,
    source_clause_id INTEGER REFERENCES clauses(id) ON DELETE SET NULL
);

CREATE TABLE mappings (
    id                    INTEGER PRIMARY KEY,
    subject_id            TEXT NOT NULL REFERENCES entities(curie) ON DELETE CASCADE,
    predicate_id          TEXT NOT NULL,
    object_id             TEXT NOT NULL REFERENCES entities(curie) ON DELETE CASCADE,
    mapping_justification TEXT NOT NULL,
    confidence            REAL CHECK (confidence >= 0.0 AND confidence <= 1.0),
    author_id             TEXT NOT NULL,
    reviewer_id           TEXT,
    review_status         TEXT NOT NULL DEFAULT 'unverified'
                          CHECK (review_status IN ('unverified', 'approved', 'rejected', 'needs_review')),
    comment               TEXT,
    updated_at            TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(subject_id, predicate_id, object_id)
);

CREATE TABLE esi_phases (
    id          TEXT PRIMARY KEY CHECK (id IN ('discovery', 'negotiation', 'dispatch', 'telemetry', 'settlement')),
    sort_order  INTEGER NOT NULL UNIQUE,
    description TEXT NOT NULL
);

INSERT INTO esi_phases (id, sort_order, description) VALUES
    ('discovery',   1, 'Capability advertisement, registration, and device/profile discovery'),
    ('negotiation', 2, 'Service enrollment, constraints, bids, and schedule agreement'),
    ('dispatch',    3, 'Control setpoints, event activation, and curve/schedule execution'),
    ('telemetry',   4, 'Measurement, status reporting, and verification feedback'),
    ('settlement',  5, 'Performance accounting, reconciliation, and post-event audit');

CREATE TABLE grid_services (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT NOT NULL
);

CREATE TABLE esi_phase_bindings (
    id           INTEGER PRIMARY KEY,
    service_id   TEXT NOT NULL REFERENCES grid_services(id) ON DELETE CASCADE,
    phase_id     TEXT NOT NULL REFERENCES esi_phases(id),
    entity_curie TEXT NOT NULL REFERENCES entities(curie) ON DELETE CASCADE,
    role_note    TEXT,
    UNIQUE(service_id, phase_id, entity_curie)
);

CREATE TABLE clause_impacts (
    id             INTEGER PRIMARY KEY,
    clause_id      INTEGER NOT NULL REFERENCES clauses(id) ON DELETE CASCADE,
    service_id     TEXT NOT NULL REFERENCES grid_services(id) ON DELETE CASCADE,
    phase_id       TEXT NOT NULL REFERENCES esi_phases(id),
    impact_summary TEXT NOT NULL,
    verified_by    TEXT,
    UNIQUE(clause_id, service_id, phase_id)
);

CREATE TABLE pending_review (
    id            INTEGER PRIMARY KEY,
    proposal_type TEXT NOT NULL CHECK (proposal_type IN (
                      'mapping_create', 'mapping_update', 'mapping_reject',
                      'phase_binding', 'clause_impact'
                  )),
    target_table  TEXT NOT NULL,
    target_id     TEXT,
    payload_json  TEXT NOT NULL,
    rationale     TEXT NOT NULL,
    proposed_by   TEXT NOT NULL DEFAULT 'agent:agy',
    status        TEXT NOT NULL DEFAULT 'pending'
                  CHECK (status IN ('pending', 'approved', 'rejected')),
    reviewed_at   TEXT,
    created_at    TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX idx_mappings_status ON mappings(review_status);
CREATE INDEX idx_clauses_modality ON clauses(standard_id, modality);
CREATE INDEX idx_pending_status ON pending_review(status, proposal_type);
