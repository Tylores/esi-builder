use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Standard {
    pub id: String,
    pub curie_prefix: String,
    pub title: String,
    pub version: String,
    pub namespace_iri: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewStandard {
    pub id: String,
    pub curie_prefix: String,
    pub title: String,
    pub version: String,
    pub namespace_iri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SourceArtifact {
    pub id: i64,
    pub standard_id: String,
    pub artifact_type: String,
    pub filename: String,
    pub sha256: String,
    pub ingested_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Clause {
    pub id: i64,
    pub standard_id: String,
    pub artifact_id: Option<i64>,
    pub section_ref: String,
    pub sentence_index: i64,
    pub text: String,
    pub text_hash: String,
    pub modality: String,
    pub page_num: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewClause {
    pub standard_id: String,
    pub artifact_id: Option<i64>,
    pub section_ref: String,
    pub sentence_index: i64,
    pub text: String,
    pub text_hash: String,
    pub modality: String,
    pub page_num: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClauseBlock {
    pub id: i64,
    pub standard_id: String,
    pub artifact_id: Option<i64>,
    pub page_num: i64,
    pub clause_ref: String,
    pub block_type: String,
    pub block_idx: i64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewClauseBlock {
    pub standard_id: String,
    pub artifact_id: Option<i64>,
    pub page_num: i64,
    pub clause_ref: String,
    pub block_type: String,
    pub block_idx: i64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClauseEntityMention {
    pub id: i64,
    pub clause_id: i64,
    pub entity_kind: String,
    pub entity_value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Entity {
    pub curie: String,
    pub standard_id: String,
    pub label: String,
    pub entity_type: String,
    pub source_path: Option<String>,
    pub definition: Option<String>,
    pub source_clause_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewEntity {
    pub curie: String,
    pub standard_id: String,
    pub label: String,
    pub entity_type: String,
    pub source_path: Option<String>,
    pub definition: Option<String>,
    pub source_clause_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Mapping {
    pub id: i64,
    pub subject_id: String,
    pub predicate_id: String,
    pub object_id: String,
    pub mapping_justification: String,
    pub confidence: Option<f64>,
    pub author_id: String,
    pub reviewer_id: Option<String>,
    pub review_status: String,
    pub comment: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MappingDetail {
    pub mapping: Mapping,
    pub subject_label: String,
    pub object_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EsiPhase {
    pub id: String,
    pub sort_order: i64,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GridService {
    pub id: String,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EsiPhaseBinding {
    pub id: i64,
    pub service_id: String,
    pub phase_id: String,
    pub entity_curie: String,
    pub role_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PhaseBindingView {
    pub id: i64,
    pub service_id: String,
    pub phase_id: String,
    pub entity_curie: String,
    pub entity_label: String,
    pub entity_type: String,
    pub standard_id: String,
    pub role_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClauseImpact {
    pub id: i64,
    pub clause_id: i64,
    pub service_id: String,
    pub phase_id: String,
    pub impact_summary: String,
    pub verified_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClauseImpactView {
    pub id: i64,
    pub clause_id: i64,
    pub standard_id: String,
    pub section_ref: String,
    pub modality: String,
    pub clause_text: String,
    pub service_id: String,
    pub phase_id: String,
    pub impact_summary: String,
    pub verified_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PendingReview {
    pub id: i64,
    pub proposal_type: String,
    pub target_table: String,
    pub target_id: Option<String>,
    pub payload_json: String,
    pub rationale: String,
    pub proposed_by: String,
    pub status: String,
    pub reviewed_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageProposalInput {
    pub proposal_type: String,
    pub target_table: String,
    pub target_id: Option<String>,
    pub payload_json: String,
    pub rationale: String,
    pub proposed_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MappingCreatePayload {
    pub subject_id: String,
    pub predicate_id: String,
    pub object_id: String,
    pub mapping_justification: String,
    pub confidence: Option<f64>,
    pub author_id: Option<String>,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MappingUpdatePayload {
    pub mapping_id: Option<i64>,
    pub predicate_id: Option<String>,
    pub mapping_justification: Option<String>,
    pub confidence: Option<f64>,
    pub review_status: Option<String>,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MappingRejectPayload {
    pub mapping_id: Option<i64>,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhaseBindingPayload {
    pub service_id: String,
    pub phase_id: String,
    pub entity_curie: String,
    pub role_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClauseImpactPayload {
    pub clause_id: i64,
    pub service_id: String,
    pub phase_id: String,
    pub impact_summary: String,
    pub verified_by: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ClauseSearchFilter {
    pub query: String,
    pub standard_id: Option<String>,
    pub modality: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ClauseSearchResult {
    pub clause: Clause,
    pub rank: Option<f64>,
    pub snippet: String,
}
