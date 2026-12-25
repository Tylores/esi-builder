-- Additive Milestone 2 migration: two-level PDF blocks & multi-entity clause mentions.
-- Preserves migrations/001_init.sql untouched.

CREATE TABLE clause_blocks (
    id          INTEGER PRIMARY KEY,
    standard_id TEXT NOT NULL REFERENCES standards(id) ON DELETE CASCADE,
    artifact_id INTEGER REFERENCES source_artifacts(id) ON DELETE SET NULL,
    page_num    INTEGER NOT NULL,
    clause_ref  TEXT NOT NULL,
    block_type  TEXT NOT NULL CHECK (block_type IN ('paragraph', 'table')),
    block_idx   INTEGER NOT NULL,
    text        TEXT NOT NULL,
    UNIQUE(standard_id, artifact_id, block_idx)
);

ALTER TABLE clauses ADD COLUMN block_id INTEGER REFERENCES clause_blocks(id) ON DELETE SET NULL;
ALTER TABLE clauses ADD COLUMN unit_type TEXT NOT NULL DEFAULT 'sentence'
    CHECK (unit_type IN ('sentence', 'table_row'));

CREATE TABLE clause_entity_mentions (
    id           INTEGER PRIMARY KEY,
    clause_id    INTEGER NOT NULL REFERENCES clauses(id) ON DELETE CASCADE,
    entity_kind  TEXT NOT NULL,
    entity_value TEXT NOT NULL,
    UNIQUE(clause_id, entity_kind, entity_value)
);

CREATE INDEX idx_clause_blocks_std ON clause_blocks(standard_id, page_num);
CREATE INDEX idx_clause_mentions_clause ON clause_entity_mentions(clause_id);
CREATE INDEX idx_clause_mentions_value ON clause_entity_mentions(entity_kind, entity_value);
