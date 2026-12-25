use std::collections::HashMap;
use std::path::{Path, PathBuf};

use esi_core::{
    NewClause, NewClauseBlock, NewEntity, NewStandard, insert_clause_block,
    insert_clause_entity_mention, insert_clause_with_block, upsert_entity, upsert_source_artifact,
    upsert_standard,
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::nsd::{NSDData, parse_nsd_files};
use crate::parser::IngestError;
use crate::pdf::{ParsedStandard, extract_pdf_pages, parse_standard_pages};
use crate::schema::{SchemaFormat, SupportingSchemaLoader};

pub const IEC_61850_STANDARD_ID: &str = "iec_61850";
pub const IEC_61850_CURIE_PREFIX: &str = "iec61850";
pub const IEC_61850_NAMESPACE_IRI: &str = "https://iec.ch/TC57/61850#";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NsdIngestReport {
    pub standard_id: String,
    pub files_loaded: usize,
    pub ln_classes_upserted: usize,
    pub data_objects_upserted: usize,
    pub cdcs_upserted: usize,
    pub enumerations_upserted: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaIngestReport {
    pub standard_id: String,
    pub sources_loaded: usize,
    pub classes_upserted: usize,
    pub properties_upserted: usize,
    pub enumerations_upserted: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfIngestReport {
    pub standard_id: String,
    pub filename: String,
    pub page_count: usize,
    pub blocks_inserted: usize,
    pub clauses_inserted: usize,
    pub mentions_inserted: usize,
}

/// Discover `IEC_61850-*.nsd` files in `data_dir`, sorted deterministically so base namespaces
/// (7-2, 7-3, 7-4) load before extensions (7-420).
pub fn default_nsd_paths(data_dir: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(entries) = std::fs::read_dir(data_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("nsd"))
            {
                paths.push(p);
            }
        }
    }
    paths.sort();
    paths
}

/// Load and resolve all `*.nsd` files in `data_dir` into an in-memory [`NSDData`] index.
pub fn load_nsd_from_dir(data_dir: &Path) -> Result<NSDData, IngestError> {
    let paths = default_nsd_paths(data_dir);
    if paths.is_empty() {
        return Err(IngestError::Parse(format!(
            "No .nsd files found in '{}'",
            data_dir.display()
        )));
    }
    let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    parse_nsd_files(&refs).map_err(|e| IngestError::Parse(e.to_string()))
}

/// Parse official IEC 61850 NSD XML files (resolving LN inheritance, CDCs, ConstructedAttributes,
/// and enumerations) and upsert all concepts into SQLite under standard `iec_61850`.
pub fn ingest_iec61850_nsd(
    conn: &mut Connection,
    paths: &[PathBuf],
) -> Result<(NsdIngestReport, NSDData), IngestError> {
    if paths.is_empty() {
        return Err(IngestError::Parse("No NSD file paths provided".to_string()));
    }

    let path_refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    let nsd_data = parse_nsd_files(&path_refs).map_err(|e| IngestError::Parse(e.to_string()))?;

    let tx = conn.transaction()?;

    upsert_standard(
        &tx,
        &NewStandard {
            id: IEC_61850_STANDARD_ID.to_string(),
            curie_prefix: IEC_61850_CURIE_PREFIX.to_string(),
            title: "IEC 61850 Namespace Definitions (7-2, 7-3, 7-4, 7-420)".to_string(),
            version: "2007B6 / 2019A4".to_string(),
            namespace_iri: IEC_61850_NAMESPACE_IRI.to_string(),
        },
    )?;

    for p in paths {
        let content = std::fs::read(p)
            .map_err(|e| IngestError::Parse(format!("Failed reading {}: {e}", p.display())))?;
        let filename = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown.nsd");
        upsert_source_artifact(
            &tx,
            IEC_61850_STANDARD_ID,
            "nsd",
            filename,
            &fingerprint_bytes(&content),
        )?;
    }

    let mut ln_classes_upserted = 0usize;
    let mut data_objects_upserted = 0usize;

    let mut ln_names: Vec<&String> = nsd_data.ln_classes.keys().collect();
    ln_names.sort();

    for ln_name in ln_names {
        let ln = &nsd_data.ln_classes[ln_name];
        let mut def_parts = vec![format!("IEC 61850 Logical Node ({})", ln.source_file)];
        if let Some(ref base) = ln.base {
            def_parts.push(format!("extends {base}"));
        }
        if let Some(ref tid) = ln.title_id {
            def_parts.push(format!("titleID: {tid}"));
        }

        upsert_entity(
            &tx,
            &NewEntity {
                curie: format!("{IEC_61850_CURIE_PREFIX}:{}", ln.name),
                standard_id: IEC_61850_STANDARD_ID.to_string(),
                label: ln.name.clone(),
                entity_type: "logical_node".to_string(),
                source_path: Some(format!("{}#{}", ln.source_file, ln.name)),
                definition: Some(def_parts.join("; ")),
                source_clause_id: None,
            },
        )?;
        ln_classes_upserted += 1;

        for do_name in ln.do_order() {
            let Some(do_def) = ln.data_objects().get(do_name) else {
                continue;
            };
            let inherited = !ln.own_data_objects.contains_key(do_name);
            let mut details = vec![format!("CDC: {}", do_def.cdc_type)];
            if let Some(ref ut) = do_def.underlying_type {
                details.push(format!("type: {ut}"));
            }
            if let Some(ref pc) = do_def.pres_cond {
                details.push(format!("presCond: {pc}"));
            }
            if inherited {
                details.push("inherited".to_string());
            }
            if let Some(ref desc) = do_def.desc_id {
                details.push(format!("descID: {desc}"));
            }

            upsert_entity(
                &tx,
                &NewEntity {
                    curie: format!("{IEC_61850_CURIE_PREFIX}:{}.{}", ln.name, do_def.name),
                    standard_id: IEC_61850_STANDARD_ID.to_string(),
                    label: format!("{}.{}", ln.name, do_def.name),
                    entity_type: "property".to_string(),
                    source_path: Some(format!(
                        "{}#{}.{}",
                        do_def.source_file, ln.name, do_def.name
                    )),
                    definition: Some(details.join(" | ")),
                    source_clause_id: None,
                },
            )?;
            data_objects_upserted += 1;
        }
    }

    let mut cdc_names: Vec<&String> = nsd_data.cdcs.keys().collect();
    cdc_names.sort();
    let mut cdcs_upserted = 0usize;
    for cdc_name in cdc_names {
        let cdc = &nsd_data.cdcs[cdc_name];
        let mut member_names: Vec<&String> = cdc.members.keys().collect();
        member_names.sort();
        let preview: Vec<&str> = member_names.iter().take(12).map(|s| s.as_str()).collect();
        let def = if preview.is_empty() {
            "IEC 61850 Common Data Class".to_string()
        } else {
            format!("Common Data Class; attributes: {}", preview.join(", "))
        };
        upsert_entity(
            &tx,
            &NewEntity {
                curie: format!("{IEC_61850_CURIE_PREFIX}:CDC.{cdc_name}"),
                standard_id: IEC_61850_STANDARD_ID.to_string(),
                label: cdc_name.clone(),
                entity_type: "class".to_string(),
                source_path: Some(format!("IEC_61850-7-3#CDC.{cdc_name}")),
                definition: Some(def),
                source_clause_id: None,
            },
        )?;
        cdcs_upserted += 1;
    }

    let mut enum_names: Vec<&String> = nsd_data.enumerations.keys().collect();
    enum_names.sort();
    let mut enumerations_upserted = 0usize;
    for enum_name in enum_names {
        let en = &nsd_data.enumerations[enum_name];
        let literals: Vec<String> = en
            .sorted_literals()
            .into_iter()
            .take(15)
            .map(|l| format!("{}={}", l.value, l.name))
            .collect();
        upsert_entity(
            &tx,
            &NewEntity {
                curie: format!("{IEC_61850_CURIE_PREFIX}:Enum.{enum_name}"),
                standard_id: IEC_61850_STANDARD_ID.to_string(),
                label: enum_name.clone(),
                entity_type: "enum_value".to_string(),
                source_path: Some(format!("{}#Enum.{enum_name}", en.source_file)),
                definition: Some(format!("Enumeration literals: {}", literals.join(", "))),
                source_clause_id: None,
            },
        )?;
        enumerations_upserted += 1;
    }

    tx.commit()?;

    Ok((
        NsdIngestReport {
            standard_id: IEC_61850_STANDARD_ID.to_string(),
            files_loaded: paths.len(),
            ln_classes_upserted,
            data_objects_upserted,
            cdcs_upserted,
            enumerations_upserted,
        },
        nsd_data,
    ))
}

/// Load user-supplied XSD (e.g. IEEE 2030.5), JSON Schema (e.g. OCPP 2.0), JSON Model, or NSD
/// files via [`SupportingSchemaLoader`] and upsert classes, properties, and enumerations into SQLite.
pub fn ingest_supporting_schema(
    conn: &mut Connection,
    standard: &NewStandard,
    paths: &[PathBuf],
    format: SchemaFormat,
) -> Result<SchemaIngestReport, IngestError> {
    let ctx = SupportingSchemaLoader::load_paths(paths, Some(format))
        .map_err(|e| IngestError::Parse(e.to_string()))?;

    let tx = conn.transaction()?;
    upsert_standard(&tx, standard)?;

    for src in &ctx.sources {
        let artifact_type = match src.detected_format {
            SchemaFormat::Xsd => "xsd",
            SchemaFormat::Nsd => "nsd",
            SchemaFormat::JsonSchema | SchemaFormat::JsonModel => "json_schema",
            SchemaFormat::Auto => "other",
        };
        let p = Path::new(&src.path);
        let filename = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&src.path);
        let bytes = std::fs::read(p).unwrap_or_else(|_| src.path.as_bytes().to_vec());
        upsert_source_artifact(
            &tx,
            &standard.id,
            artifact_type,
            filename,
            &fingerprint_bytes(&bytes),
        )?;
    }

    let prefix = &standard.curie_prefix;
    let mut classes_upserted = 0usize;
    let mut properties_upserted = 0usize;
    let mut enumerations_upserted = 0usize;

    for cls in &ctx.classes {
        let local = sanitize_curie_local(&cls.name);
        if local.is_empty() {
            continue;
        }
        let mut def_parts = Vec::new();
        if let Some(ref parent) = cls.parent_class {
            def_parts.push(format!("parent: {parent}"));
        }
        if let Some(ref d) = cls.description {
            def_parts.push(d.clone());
        }
        upsert_entity(
            &tx,
            &NewEntity {
                curie: format!("{prefix}:{local}"),
                standard_id: standard.id.clone(),
                label: cls.name.clone(),
                entity_type: "class".to_string(),
                source_path: cls.module.clone().or_else(|| cls.namespace.clone()),
                definition: (!def_parts.is_empty()).then(|| def_parts.join(" | ")),
                source_clause_id: None,
            },
        )?;
        classes_upserted += 1;
    }

    for op in &ctx.object_properties {
        let local = match &op.domain {
            Some(dom) if !dom.is_empty() => {
                format!("{}.{}", sanitize_curie_local(dom), sanitize_curie_local(&op.name))
            }
            _ => sanitize_curie_local(&op.name),
        };
        if local.is_empty() {
            continue;
        }
        let mut def_parts = Vec::new();
        if let Some(ref dom) = op.domain {
            def_parts.push(format!("domain: {dom}"));
        }
        if let Some(ref rng) = op.range {
            def_parts.push(format!("range: {rng}"));
        }
        if let Some(ref d) = op.description {
            def_parts.push(d.clone());
        }
        upsert_entity(
            &tx,
            &NewEntity {
                curie: format!("{prefix}:{local}"),
                standard_id: standard.id.clone(),
                label: op.name.clone(),
                entity_type: "property".to_string(),
                source_path: op.module.clone(),
                definition: (!def_parts.is_empty()).then(|| def_parts.join(" | ")),
                source_clause_id: None,
            },
        )?;
        properties_upserted += 1;
    }

    for dp in &ctx.data_properties {
        let local = match &dp.domain {
            Some(dom) if !dom.is_empty() => {
                format!("{}.{}", sanitize_curie_local(dom), sanitize_curie_local(&dp.name))
            }
            _ => sanitize_curie_local(&dp.name),
        };
        if local.is_empty() {
            continue;
        }
        let mut def_parts = vec![format!("datatype: {}", dp.xsd_datatype)];
        if let Some(ref dom) = dp.domain {
            def_parts.push(format!("domain: {dom}"));
        }
        if let Some(ref unit) = dp.unit {
            def_parts.push(format!("unit: {unit}"));
        }
        if let Some(ref d) = dp.description {
            def_parts.push(d.clone());
        }
        upsert_entity(
            &tx,
            &NewEntity {
                curie: format!("{prefix}:{local}"),
                standard_id: standard.id.clone(),
                label: dp.name.clone(),
                entity_type: "property".to_string(),
                source_path: dp.module.clone(),
                definition: Some(def_parts.join(" | ")),
                source_clause_id: None,
            },
        )?;
        properties_upserted += 1;
    }

    for en in &ctx.enumerations {
        let local = sanitize_curie_local(&en.name);
        if local.is_empty() {
            continue;
        }
        let members: Vec<String> = en
            .members
            .iter()
            .take(15)
            .map(|m| match &m.ordinal {
                Some(ord) => format!("{ord}={}", m.name),
                None => m.name.clone(),
            })
            .collect();
        let def = if members.is_empty() {
            en.description.clone()
        } else {
            Some(format!("Values: {}", members.join(", ")))
        };
        upsert_entity(
            &tx,
            &NewEntity {
                curie: format!("{prefix}:{local}"),
                standard_id: standard.id.clone(),
                label: en.name.clone(),
                entity_type: "enum_value".to_string(),
                source_path: en.module.clone().or_else(|| en.namespace.clone()),
                definition: def,
                source_clause_id: None,
            },
        )?;
        enumerations_upserted += 1;
    }

    tx.commit()?;

    Ok(SchemaIngestReport {
        standard_id: standard.id.clone(),
        sources_loaded: ctx.sources.len(),
        classes_upserted,
        properties_upserted,
        enumerations_upserted,
    })
}

/// Extract pages from a PDF via `pdftotext -layout` (with Python fallback), parse into
/// two-level blocks + sentences/table rows, and persist to SQLite (`clause_blocks`, `clauses`,
/// `clauses_fts`, and `clause_entity_mentions`).
pub fn ingest_pdf_file(
    conn: &mut Connection,
    standard: &NewStandard,
    pdf_path: &Path,
) -> Result<PdfIngestReport, IngestError> {
    let bytes = std::fs::read(pdf_path)
        .map_err(|e| IngestError::Parse(format!("Failed reading PDF {}: {e}", pdf_path.display())))?;
    let pages = extract_pdf_pages(pdf_path).map_err(|e| IngestError::Parse(e.to_string()))?;
    let parsed = parse_standard_pages(&pages);
    let filename = pdf_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("standard.pdf");

    ingest_parsed_pdf(conn, standard, filename, &fingerprint_bytes(&bytes), &parsed)
}

/// Persist an already-parsed [`ParsedStandard`] into SQLite (`source_artifacts`, `clause_blocks`,
/// `clauses` + automatic `clauses_fts` indexing, and `clause_entity_mentions`).
pub fn ingest_parsed_pdf(
    conn: &mut Connection,
    standard: &NewStandard,
    filename: &str,
    content_hash: &str,
    parsed: &ParsedStandard,
) -> Result<PdfIngestReport, IngestError> {
    let tx = conn.transaction()?;

    upsert_standard(&tx, standard)?;
    let artifact_id =
        upsert_source_artifact(&tx, &standard.id, "pdf", filename, content_hash)?;

    let mut section_counters: HashMap<String, i64> = HashMap::new();
    let mut blocks_inserted = 0usize;
    let mut clauses_inserted = 0usize;
    let mut mentions_inserted = 0usize;

    for block in &parsed.blocks {
        let block_id = insert_clause_block(
            &tx,
            &NewClauseBlock {
                standard_id: standard.id.clone(),
                artifact_id: Some(artifact_id),
                page_num: block.page_num as i64,
                clause_ref: block.clause.clone(),
                block_type: block.block_type.clone(),
                block_idx: block.block_idx as i64,
                text: block.text.clone(),
            },
        )?;
        blocks_inserted += 1;

        for unit in &block.units {
            let counter = section_counters.entry(block.clause.clone()).or_insert(0);
            let sentence_index = *counter;
            *counter += 1;

            let clause_id = insert_clause_with_block(
                &tx,
                &NewClause {
                    standard_id: standard.id.clone(),
                    artifact_id: Some(artifact_id),
                    section_ref: block.clause.clone(),
                    sentence_index,
                    text: unit.text.clone(),
                    text_hash: fingerprint_bytes(unit.text.as_bytes()),
                    modality: unit.modality.clone(),
                    page_num: Some(block.page_num as i64),
                },
                Some(block_id),
                &unit.unit_type,
            )?;
            clauses_inserted += 1;

            for ent in &unit.entities {
                insert_clause_entity_mention(&tx, clause_id, &ent.entity_type, &ent.entity_value)?;
                mentions_inserted += 1;
            }
        }
    }

    tx.commit()?;

    Ok(PdfIngestReport {
        standard_id: standard.id.clone(),
        filename: filename.to_string(),
        page_count: parsed.page_count,
        blocks_inserted,
        clauses_inserted,
        mentions_inserted,
    })
}

fn sanitize_curie_local(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Deterministic 64-bit FNV-1a hex fingerprint for artifact deduplication and `text_hash`.
pub fn fingerprint_bytes(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("fnv1a64:{hash:016x}")
}
