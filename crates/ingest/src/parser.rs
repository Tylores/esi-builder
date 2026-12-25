use std::collections::HashMap;
use std::path::Path;

use esi_core::{NewClause, NewEntity};
use thiserror::Error;

use crate::pdf::{extract_pdf_pages, parse_standard_pages};
use crate::schema::{SchemaFormat, SupportingSchemaLoader};
use crate::service::fingerprint_bytes;

#[derive(Debug, Error)]
pub enum IngestError {
    #[error("core error: {0}")]
    Core(#[from] esi_core::WorkstationError),

    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("parse error: {0}")]
    Parse(String),
}

/// Output emitted by a pluggable standard artifact parser.
#[derive(Debug, Default, Clone)]
pub struct IngestOutput {
    pub clauses: Vec<NewClause>,
    pub entities: Vec<NewEntity>,
}

/// Pluggable parser interface for ingesting standard specifications and schemas.
pub trait StandardParser: Send + Sync {
    /// Parser identifier (e.g., `pdf_sentences`, `xsd`, `nsd`, `json_schema`).
    fn kind(&self) -> &'static str;

    /// Corresponding `source_artifacts.artifact_type` value.
    fn artifact_type(&self) -> &'static str;

    /// Parse an artifact file into clauses and/or ontology entities.
    fn parse(&self, standard_id: &str, path: &Path) -> Result<IngestOutput, IngestError>;
}

/// Two-level PDF normative clause and table-row extractor (`pdftotext -layout` + Python fallback).
pub struct PdfSentencesParser;

impl StandardParser for PdfSentencesParser {
    fn kind(&self) -> &'static str {
        "pdf_sentences"
    }

    fn artifact_type(&self) -> &'static str {
        "pdf"
    }

    fn parse(&self, standard_id: &str, path: &Path) -> Result<IngestOutput, IngestError> {
        let pages = extract_pdf_pages(path).map_err(|e| IngestError::Parse(e.to_string()))?;
        let parsed = parse_standard_pages(&pages);
        let mut section_counters: HashMap<String, i64> = HashMap::new();
        let mut clauses = Vec::new();

        for block in parsed.blocks {
            for unit in block.units {
                let idx = section_counters.entry(block.clause.clone()).or_insert(0);
                let sentence_index = *idx;
                *idx += 1;

                clauses.push(NewClause {
                    standard_id: standard_id.to_string(),
                    artifact_id: None,
                    section_ref: block.clause.clone(),
                    sentence_index,
                    text_hash: fingerprint_bytes(unit.text.as_bytes()),
                    text: unit.text,
                    modality: unit.modality,
                    page_num: Some(block.page_num as i64),
                });
            }
        }

        Ok(IngestOutput {
            clauses,
            entities: Vec::new(),
        })
    }
}

/// XML Schema (XSD) entity extractor (e.g., IEEE 2030.5 sep.xsd).
pub struct XsdParser;

impl StandardParser for XsdParser {
    fn kind(&self) -> &'static str {
        "xsd"
    }

    fn artifact_type(&self) -> &'static str {
        "xsd"
    }

    fn parse(&self, standard_id: &str, path: &Path) -> Result<IngestOutput, IngestError> {
        parse_supporting_schema_to_output(standard_id, path, SchemaFormat::Xsd)
    }
}

/// IEC 61850 Namespace Definition (NSD) logical node/data object extractor.
pub struct NsdParser;

impl StandardParser for NsdParser {
    fn kind(&self) -> &'static str {
        "nsd"
    }

    fn artifact_type(&self) -> &'static str {
        "nsd"
    }

    fn parse(&self, standard_id: &str, path: &Path) -> Result<IngestOutput, IngestError> {
        parse_supporting_schema_to_output(standard_id, path, SchemaFormat::Nsd)
    }
}

/// JSON Schema entity extractor (e.g., OCPP 2.0.1 message schemas).
pub struct JsonSchemaParser;

impl StandardParser for JsonSchemaParser {
    fn kind(&self) -> &'static str {
        "json_schema"
    }

    fn artifact_type(&self) -> &'static str {
        "json_schema"
    }

    fn parse(&self, standard_id: &str, path: &Path) -> Result<IngestOutput, IngestError> {
        parse_supporting_schema_to_output(standard_id, path, SchemaFormat::JsonSchema)
    }
}

fn parse_supporting_schema_to_output(
    standard_id: &str,
    path: &Path,
    format: SchemaFormat,
) -> Result<IngestOutput, IngestError> {
    let ctx = SupportingSchemaLoader::load_paths(&[path.to_path_buf()], Some(format))
        .map_err(|e| IngestError::Parse(e.to_string()))?;
    let mut entities = Vec::new();
    for cls in ctx.classes {
        entities.push(NewEntity {
            curie: format!("{standard_id}:{}", cls.name),
            standard_id: standard_id.to_string(),
            label: cls.name,
            entity_type: "class".to_string(),
            source_path: cls.module.or(cls.namespace),
            definition: cls.description,
            source_clause_id: None,
        });
    }
    for op in ctx.object_properties {
        entities.push(NewEntity {
            curie: format!("{standard_id}:{}", op.name),
            standard_id: standard_id.to_string(),
            label: op.name,
            entity_type: "property".to_string(),
            source_path: op.module,
            definition: op.description,
            source_clause_id: None,
        });
    }
    for en in ctx.enumerations {
        entities.push(NewEntity {
            curie: format!("{standard_id}:{}", en.name),
            standard_id: standard_id.to_string(),
            label: en.name,
            entity_type: "enum_value".to_string(),
            source_path: en.module.or(en.namespace),
            definition: en.description,
            source_clause_id: None,
        });
    }
    Ok(IngestOutput {
        clauses: Vec::new(),
        entities,
    })
}

/// Resolve a parser implementation by kind name.
pub fn parser_for_kind(kind: &str) -> Option<Box<dyn StandardParser>> {
    match kind {
        "pdf_sentences" | "pdf" => Some(Box::new(PdfSentencesParser)),
        "xsd" => Some(Box::new(XsdParser)),
        "nsd" => Some(Box::new(NsdParser)),
        "json_schema" => Some(Box::new(JsonSchemaParser)),
        _ => None,
    }
}
