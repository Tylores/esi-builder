//! Standard PDF Extractor & Two-Level Structural Indexer
//!
//! Extracts page-by-page text from standard specification PDFs using
//! `pdftotext -layout` (with a Python fallback if `pdftotext` is unavailable),
//! parses it into structural blocks (paragraphs and tables) plus fine-grained
//! searchable units (sentences and table rows), tags normative modality
//! (`shall`, `should`, `may`, `informative`), and extracts standard identifiers
//! for IEC 61850, IEEE 2030.5, OCPP 2.0, and IEEE 1547/1547.1.

use std::collections::HashSet;
use std::path::Path;
use std::process::Command;

use anyhow::{anyhow, Context, Result};
use regex::Regex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedEntity {
    pub entity_type: String,
    pub entity_value: String,
}

#[derive(Debug, Clone)]
pub struct ParsedUnit {
    pub unit_type: String, // "sentence" | "table_row"
    pub unit_idx: usize,
    pub text: String,
    pub modality: String,  // "shall" | "should" | "may" | "informative"
    pub entities: Vec<ParsedEntity>,
}

#[derive(Debug, Clone)]
pub struct ParsedBlock {
    pub page_num: usize,
    pub clause: String,
    pub block_type: String, // "paragraph" | "table"
    pub block_idx: usize,
    pub text: String,
    pub units: Vec<ParsedUnit>,
}

#[derive(Debug, Clone)]
pub struct ParsedStandard {
    pub page_count: usize,
    pub blocks: Vec<ParsedBlock>,
}

/// Extract `(1-based page_num, page_text)` pairs from a local PDF file.
pub fn extract_pdf_pages(pdf_path: &Path) -> Result<Vec<(usize, String)>> {
    if !pdf_path.exists() {
        return Err(anyhow!("PDF file not found: {}", pdf_path.display()));
    }

    // 1. Primary: `pdftotext -layout` (poppler-utils) preserves tables & page breaks (\x0c).
    if let Ok(output) = Command::new("pdftotext")
        .arg("-layout")
        .arg("-enc")
        .arg("UTF-8")
        .arg(pdf_path)
        .arg("-")
        .output()
    {
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout).to_string();
            let pages = split_form_feed_pages(&text);
            if !pages.is_empty() {
                return Ok(pages);
            }
        }
    }

    // 2. Fallback: python3 with pypdf / fitz (PyMuPDF) / pdfplumber.
    let py_script = r#"
import sys, json
path = sys.argv[1]
pages = None
try:
    import fitz
    doc = fitz.open(path)
    pages = [page.get_text("text") or "" for page in doc]
except Exception:
    pass
if pages is None:
    try:
        import pdfplumber
        with pdfplumber.open(path) as pdf:
            pages = [p.extract_text(layout=True) or "" for p in pdf.pages]
    except Exception:
        pass
if pages is None:
    try:
        from pypdf import PdfReader
        reader = PdfReader(path)
        pages = [p.extract_text() or "" for p in reader.pages]
    except Exception:
        pass
if pages is None:
    sys.exit(2)
print(json.dumps(pages))
"#;
    if let Ok(output) = Command::new("python3")
        .arg("-c")
        .arg(py_script)
        .arg(pdf_path)
        .output()
    {
        if output.status.success() {
            let raw: Vec<String> = serde_json::from_slice(&output.stdout)
                .context("Failed to decode JSON page list from Python PDF fallback")?;
            let pages: Vec<(usize, String)> = raw
                .into_iter()
                .enumerate()
                .map(|(i, t)| (i + 1, t))
                .collect();
            if !pages.is_empty() {
                return Ok(pages);
            }
        }
    }

    Err(anyhow!(
        "Could not extract text from PDF. Please install poppler-utils (`sudo apt install poppler-utils` for `pdftotext`) or Python `pypdf`/`pymupdf`."
    ))
}

fn split_form_feed_pages(text: &str) -> Vec<(usize, String)> {
    let mut pages: Vec<(usize, String)> = text
        .split('\u{000C}')
        .enumerate()
        .map(|(idx, p)| (idx + 1, p.to_string()))
        .collect();
    // pdftotext appends a trailing form-feed producing an empty final element
    if pages
        .last()
        .is_some_and(|(_, t)| t.trim().is_empty())
        && pages.len() > 1
    {
        pages.pop();
    }
    pages
}

/// Parse extracted PDF pages into two-level hierarchical blocks and searchable units.
pub fn parse_standard_pages(pages: &[(usize, String)]) -> ParsedStandard {
    let re_running_hdr = Regex::new(
        r"(?i)^\s*(IEEE\s+Std\s+\d+(?:\.\d+)*|IEEE\s+Standard\s+for|IEC\s+\d+(?:-\d+)*|Authorized\s+licensed\s+use\s+limited\s+to|Copyright\s*©|©\s*\d{4}\s*(?:IEEE|IEC|Open\s+Charge\s+Alliance)|Downloaded\s+on\s+|Restrictions\s+apply\.)"
    ).unwrap();
    let re_page_num = Regex::new(r"^\s*(\d{1,4}|[ivxlcdm]{1,6})\s*$").unwrap();
    let re_clause_num = Regex::new(r"^\s*(\d+(?:\.\d+){0,4})\s+([A-Z][^\n]{2,110})$").unwrap();
    let re_annex = Regex::new(r"^\s*(Annex\s+[A-Z])\b(.*)$").unwrap();
    let re_table_cap = Regex::new(r"^\s*(Table\s+[A-Z]?\d+(?:[.-]\d+)?)\s*[—–\-:]\s*(.+)$").unwrap();
    let re_col_gap = Regex::new(r" {2,}").unwrap();

    let mut current_clause = "Front Matter".to_string();
    let mut blocks: Vec<ParsedBlock> = Vec::new();
    let mut global_block_idx = 0usize;

    for &(page_num, ref raw_page) in pages {
        let mut cleaned_lines: Vec<String> = Vec::new();
        for raw_line in raw_page.lines() {
            let trimmed = raw_line.trim();
            if !trimmed.is_empty()
                && (re_running_hdr.is_match(trimmed) || re_page_num.is_match(trimmed))
            {
                continue;
            }
            cleaned_lines.push(raw_line.trim_end().to_string());
        }

        // Partition page lines into raw segments separated by blank lines or clause headings
        let mut current_lines: Vec<String> = Vec::new();
        let mut in_table_caption: Option<String> = None;

        let flush_segment = |lines: &mut Vec<String>,
                             clause: &str,
                             table_cap: &Option<String>,
                             blocks: &mut Vec<ParsedBlock>,
                             block_idx: &mut usize| {
            if lines.is_empty() {
                return;
            }
            let non_empty: Vec<&String> = lines.iter().filter(|l| !l.trim().is_empty()).collect();
            if non_empty.is_empty() {
                lines.clear();
                return;
            }

            // Heuristic: a block is a table if >=2 lines have columnar multi-space gaps,
            // or if it immediately follows a Table caption and has columnar gaps.
            let gap_lines = non_empty
                .iter()
                .filter(|l| re_col_gap.find_iter(l.trim()).count() >= 1)
                .count();
            let is_table = (gap_lines >= 2 && gap_lines * 2 >= non_empty.len())
                || (table_cap.is_some() && gap_lines >= 1);

            let effective_clause = if let Some(cap) = table_cap {
                if clause.is_empty() {
                    cap.clone()
                } else {
                    format!("{} ({})", clause, cap)
                }
            } else {
                clause.to_string()
            };

            if is_table {
                let mut rows: Vec<String> = Vec::new();
                for l in &non_empty {
                    let row_text = re_col_gap
                        .replace_all(l.trim(), " | ")
                        .trim()
                        .to_string();
                    if !row_text.is_empty() {
                        rows.push(row_text);
                    }
                }
                if !rows.is_empty() {
                    let block_text = rows.join("\n");
                    let units: Vec<ParsedUnit> = rows
                        .into_iter()
                        .enumerate()
                        .map(|(ui, row_text)| {
                            let modality = detect_modality(&row_text).to_string();
                            let entities = extract_entities(&row_text);
                            ParsedUnit {
                                unit_type: "table_row".to_string(),
                                unit_idx: ui,
                                text: row_text,
                                modality,
                                entities,
                            }
                        })
                        .collect();
                    blocks.push(ParsedBlock {
                        page_num,
                        clause: effective_clause,
                        block_type: "table".to_string(),
                        block_idx: *block_idx,
                        text: block_text,
                        units,
                    });
                    *block_idx += 1;
                }
            } else {
                let para_text = join_paragraph_lines(&non_empty);
                if !para_text.is_empty() {
                    let sentences = split_sentences(&para_text);
                    let units: Vec<ParsedUnit> = sentences
                        .into_iter()
                        .enumerate()
                        .map(|(ui, sent)| {
                            let modality = detect_modality(&sent).to_string();
                            let entities = extract_entities(&sent);
                            ParsedUnit {
                                unit_type: "sentence".to_string(),
                                unit_idx: ui,
                                text: sent,
                                modality,
                                entities,
                            }
                        })
                        .collect();
                    blocks.push(ParsedBlock {
                        page_num,
                        clause: clause.to_string(),
                        block_type: "paragraph".to_string(),
                        block_idx: *block_idx,
                        text: para_text,
                        units,
                    });
                    *block_idx += 1;
                }
            }
            lines.clear();
        };

        for line in cleaned_lines {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                flush_segment(
                    &mut current_lines,
                    &current_clause,
                    &in_table_caption,
                    &mut blocks,
                    &mut global_block_idx,
                );
                continue;
            }

            // Detect clause headings (avoid matching table rows that start with numbers + multi-space columns)
            let has_col_gap = re_col_gap.is_match(trimmed);
            if !has_col_gap {
                if let Some(caps) = re_clause_num.captures(trimmed) {
                    let num = caps.get(1).unwrap().as_str();
                    let title = caps.get(2).unwrap().as_str().trim();
                    // Avoid false positives like "2025 IEEE ..." or TOC dotted lines
                    let is_toc = title.contains("....") || title.contains(". . .");
                    let first_num: u32 = num.split('.').next().and_then(|s| s.parse().ok()).unwrap_or(999);
                    if !is_toc && first_num <= 50 && !title.ends_with('.') {
                        flush_segment(
                            &mut current_lines,
                            &current_clause,
                            &in_table_caption,
                            &mut blocks,
                            &mut global_block_idx,
                        );
                        in_table_caption = None;
                        current_clause = format!("{} {}", num, title);
                        continue;
                    }
                } else if let Some(caps) = re_annex.captures(trimmed) {
                    let annex = caps.get(1).unwrap().as_str();
                    let rest = caps.get(2).unwrap().as_str().trim();
                    if !rest.contains("....") && rest.len() < 100 {
                        flush_segment(
                            &mut current_lines,
                            &current_clause,
                            &in_table_caption,
                            &mut blocks,
                            &mut global_block_idx,
                        );
                        in_table_caption = None;
                        current_clause = if rest.is_empty() {
                            annex.to_string()
                        } else {
                            format!("{} {}", annex, rest)
                        };
                        continue;
                    }
                } else if let Some(caps) = re_table_cap.captures(trimmed) {
                    flush_segment(
                        &mut current_lines,
                        &current_clause,
                        &in_table_caption,
                        &mut blocks,
                        &mut global_block_idx,
                    );
                    let tnum = caps.get(1).unwrap().as_str();
                    let tdesc = caps.get(2).unwrap().as_str().trim();
                    in_table_caption = Some(format!("{} — {}", tnum, tdesc));
                    continue;
                }
            }

            current_lines.push(line);
        }

        flush_segment(
            &mut current_lines,
            &current_clause,
            &in_table_caption,
            &mut blocks,
            &mut global_block_idx,
        );
    }

    ParsedStandard {
        page_count: pages.len(),
        blocks,
    }
}

/// Join wrapped prose lines into a single clean paragraph, de-hyphenating line breaks.
fn join_paragraph_lines(lines: &[&String]) -> String {
    let mut out = String::new();
    for line in lines {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if out.is_empty() {
            out.push_str(t);
        } else if out.ends_with('-')
            && t.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        {
            out.pop();
            out.push_str(t);
        } else {
            out.push(' ');
            out.push_str(t);
        }
    }
    // Collapse interior multi-spaces
    let mut collapsed = String::with_capacity(out.len());
    let mut prev_space = false;
    for ch in out.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                collapsed.push(' ');
                prev_space = true;
            }
        } else {
            collapsed.push(ch);
            prev_space = false;
        }
    }
    collapsed.trim().to_string()
}

/// Split prose paragraph into sentences while preserving IEC 61850 dot-paths
/// (e.g. `DGEN.WMax.setMag`), decimal numbers (`1815.2`), and common abbreviations.
pub fn split_sentences(paragraph: &str) -> Vec<String> {
    const ABBREVS: &[&str] = &[
        "std.", "fig.", "sec.", "no.", "vs.", "etc.", "e.g.", "i.e.", "al.", "ref.", "eq.",
        "min.", "max.", "approx.", "assoc.", "dr.", "mr.", "ms.", "inc.",
    ];

    let chars: Vec<char> = paragraph.chars().collect();
    let n = chars.len();
    let mut sentences: Vec<String> = Vec::new();
    let mut start = 0usize;

    let mut i = 0usize;
    while i < n {
        let c = chars[i];
        if (c == '.' || c == '!' || c == '?') && i + 1 < n && chars[i + 1].is_whitespace() {
            // Find next non-whitespace char
            let mut j = i + 1;
            while j < n && chars[j].is_whitespace() {
                j += 1;
            }
            let next_starts_sentence = j < n
                && (chars[j].is_ascii_uppercase()
                    || chars[j].is_ascii_digit()
                    || chars[j] == '('
                    || chars[j] == '[');

            if next_starts_sentence {
                let mut is_abbrev = false;
                if c == '.' {
                    // Check preceding token
                    let mut k = i;
                    while k > start && !chars[k - 1].is_whitespace() {
                        k -= 1;
                    }
                    let token: String = chars[k..=i].iter().collect();
                    let lower = token.to_lowercase();
                    if ABBREVS.iter().any(|a| lower.ends_with(a)) {
                        is_abbrev = true;
                    }
                    // Protect single-letter initials like "A." or clause numbers like "5.3."
                    if token.len() <= 2 && chars[k].is_ascii_alphabetic() {
                        is_abbrev = true;
                    }
                }

                if !is_abbrev {
                    let s: String = chars[start..=i].iter().collect();
                    let trimmed = s.trim().to_string();
                    if !trimmed.is_empty() {
                        sentences.push(trimmed);
                    }
                    start = j;
                    i = j;
                    continue;
                }
            }
        }
        i += 1;
    }

    if start < n {
        let s: String = chars[start..].iter().collect();
        let trimmed = s.trim().to_string();
        if !trimmed.is_empty() {
            sentences.push(trimmed);
        }
    }

    if sentences.is_empty() && !paragraph.trim().is_empty() {
        sentences.push(paragraph.trim().to_string());
    }
    sentences
}

/// Detect normative modality (`shall`, `should`, `may`, or `informative`) per IEEE/IEC/RFC 2119
/// drafting rules, prioritizing the strongest normative verb in the clause.
pub fn detect_modality(text: &str) -> &'static str {
    let re_shall = Regex::new(r"(?i)\bshall(?:\s+not)?\b").unwrap();
    let re_should = Regex::new(r"(?i)\bshould(?:\s+not)?\b").unwrap();
    let re_may = Regex::new(r"(?i)\bmay(?:\s+not)?\b").unwrap();

    if re_shall.is_match(text) {
        "shall"
    } else if re_should.is_match(text) {
        "should"
    } else if re_may.is_match(text) {
        "may"
    } else {
        "informative"
    }
}

/// Extract normative modality tags and standard identifiers (IEC 61850, IEEE 2030.5,
/// OCPP 2.0, and IEEE 1547/1547.1) from a sentence or table row.
pub fn extract_entities(text: &str) -> Vec<ParsedEntity> {
    // Matches IEC 61850 paths like DGEN.WMax, MMXU.PhV.phsA, Prefix.DGEN1.WMax.setMag
    let re_iec = Regex::new(
        r"\b(?:[A-Za-z][A-Za-z0-9_/]{0,20}\.)?([A-Z]{4})\d{0,3}\.([A-Za-z][A-Za-z0-9_]{1,24})(?:\.[A-Za-z][A-Za-z0-9_]{0,24}){0,3}\b"
    ).unwrap();

    // IEEE 2030.5 SEP 2.0 REST paths (/sep2/...) and canonical resource/type names
    let re_2030_5_path = Regex::new(r"/sep2/[A-Za-z0-9_/\-]+").unwrap();
    let re_2030_5_type = Regex::new(
        r"\b(DERControl(?:List|Base)?|DERSettings|DERCapability|DERStatus|DERProgram(?:List)?|DERCurve|DefaultDERControl|MirrorUsagePoint|UsagePoint|FunctionSetAssignments|EndDevice(?:List)?|FlowReservation(?:Request|Response)|DemandResponseProgram|LoadShedAvailability|ActivePower|ReactivePower|PowerFactorWithExcitation)\b"
    ).unwrap();

    // OCPP 2.0.1 messages, profile types, and functional requirement identifiers (e.g. K01.FR.01)
    let re_ocpp_fr = Regex::new(r"\b([A-Z]\d{2}\.FR\.\d{2,3})\b").unwrap();
    let re_ocpp_type = Regex::new(
        r"\b(ChargingProfile(?:Type)?|ChargingSchedule(?:Period)?|SetChargingProfile(?:Request|Response)|ClearChargingProfile(?:Request|Response)|NotifyEVChargingNeeds(?:Request|Response)|NotifyEVChargingSchedule(?:Request|Response)|MeterValues(?:Request|Response)|TransactionEvent(?:Request|Response)|GetCompositeSchedule(?:Request|Response)|ReportChargingProfiles(?:Request|Response))\b"
    ).unwrap();

    // IEEE 1547 / 1547.1 references, DER categories, and grid-support functions
    let re_1547_ref = Regex::new(
        r"(?i)\b(IEEE\s+(?:Std\.?\s+)?1547(?:\.1)?(?:-\d{4})?|Category\s+(?:III|II|I|A|B)|Volt-Var|Volt-Watt|Freq-Watt|Constant\s+Power\s+Factor|Constant\s+Reactive\s+Power|Active\s+Power-Reactive\s+Power|Ride-Through)\b"
    ).unwrap();

    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut out: Vec<ParsedEntity> = Vec::new();

    let mut push_unique = |kind: &str, value: String| {
        if seen.insert((kind.to_string(), value.clone())) {
            out.push(ParsedEntity {
                entity_type: kind.to_string(),
                entity_value: value,
            });
        }
    };

    // Tag normative modality when non-informative
    let modality = detect_modality(text);
    if modality != "informative" {
        push_unique("modality", modality.to_string());
    }

    // IEC 61850 LN.DO paths
    for caps in re_iec.captures_iter(text) {
        let full = caps.get(0).unwrap().as_str().to_string();
        let ln = caps.get(1).unwrap().as_str();
        let do_name = caps.get(2).unwrap().as_str();
        if matches!(ln, "IEEE" | "ANSI" | "NIST" | "NOTE" | "OCPP" | "CSMS") {
            continue;
        }
        push_unique("iec61850", full.clone());
        let canonical_ln_do = format!("{}.{}", ln, do_name);
        if canonical_ln_do != full {
            push_unique("iec61850", canonical_ln_do);
        }
    }

    // IEEE 2030.5 paths and resource identifiers
    for m in re_2030_5_path.find_iter(text) {
        push_unique("ieee2030_5", m.as_str().to_string());
    }
    for m in re_2030_5_type.find_iter(text) {
        push_unique("ieee2030_5", m.as_str().to_string());
    }

    // OCPP 2.0 functional requirements and message/schema types
    for m in re_ocpp_fr.find_iter(text) {
        push_unique("ocpp2_0", m.as_str().to_string());
    }
    for m in re_ocpp_type.find_iter(text) {
        push_unique("ocpp2_0", m.as_str().to_string());
    }

    // IEEE 1547 / 1547.1 references and DER grid-support functions
    for m in re_1547_ref.find_iter(text) {
        push_unique("ieee1547", m.as_str().to_string());
    }

    out
}

/// Derive canonical IEC 61850 lookup candidates (full UID + `LN.DO` suffix) for querying.
pub fn iec61850_lookup_keys(uid: &str) -> Vec<String> {
    let trimmed = uid.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut keys = Vec::new();
    let mut seen = HashSet::new();
    if seen.insert(trimmed.to_string()) {
        keys.push(trimmed.to_string());
    }
    for ent in extract_entities(trimmed) {
        if ent.entity_type == "iec61850" && seen.insert(ent.entity_value.clone()) {
            keys.push(ent.entity_value);
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentence_splitter_preserves_iec61850_and_std_abbrevs() {
        let para = "Per IEEE Std. 1547, DERControl maps to DGEN.WMax.setMag for active power limiting. The associated telemetry reports MMXU.TotW in Watts.";
        let sents = split_sentences(para);
        assert_eq!(sents.len(), 2, "Expected 2 sentences, got {:?}", sents);
        assert!(sents[0].contains("DGEN.WMax.setMag"));
        assert!(sents[1].contains("MMXU.TotW"));
    }

    #[test]
    fn parser_indexes_clauses_tables_modalities_and_multistandard_entities() {
        let page1 = r#"
IEEE Std 2030.5-2018
5.3.2 Active Power Limit
A DER client shall apply DERControl via INV.DGEN1.WMax.setMag and satisfy IEEE 1547 Category III Volt-Var response. The CSMS should send SetChargingProfileRequest per K01.FR.01 using ChargingProfile.

Table 12 — Cross-Standard Mapping Summary
Resource         IEC 61850       OCPP 2.0
DERControl       DGEN.WMax       ChargingProfile
MirrorUsagePoint MMXU.TotW       MeterValuesRequest
42
"#;
        let parsed = parse_standard_pages(&[(42, page1.to_string())]);
        assert_eq!(parsed.page_count, 1);
        assert_eq!(parsed.blocks.len(), 2);
        assert_eq!(parsed.blocks[0].block_type, "paragraph");
        assert_eq!(parsed.blocks[0].clause, "5.3.2 Active Power Limit");
        assert_eq!(parsed.blocks[0].units.len(), 2);

        let u0 = &parsed.blocks[0].units[0];
        assert_eq!(u0.modality, "shall");
        let u0_ents: Vec<(&str, &str)> = u0
            .entities
            .iter()
            .map(|e| (e.entity_type.as_str(), e.entity_value.as_str()))
            .collect();
        assert!(u0_ents.contains(&("modality", "shall")));
        assert!(u0_ents.contains(&("iec61850", "INV.DGEN1.WMax.setMag")));
        assert!(u0_ents.contains(&("iec61850", "DGEN.WMax")));
        assert!(u0_ents.contains(&("ieee2030_5", "DERControl")));
        assert!(u0_ents.contains(&("ieee1547", "Category III")));
        assert!(u0_ents.contains(&("ieee1547", "Volt-Var")));

        let u1 = &parsed.blocks[0].units[1];
        assert_eq!(u1.modality, "should");
        let u1_ents: Vec<(&str, &str)> = u1
            .entities
            .iter()
            .map(|e| (e.entity_type.as_str(), e.entity_value.as_str()))
            .collect();
        assert!(u1_ents.contains(&("ocpp2_0", "SetChargingProfileRequest")));
        assert!(u1_ents.contains(&("ocpp2_0", "K01.FR.01")));
        assert!(u1_ents.contains(&("ocpp2_0", "ChargingProfile")));

        assert_eq!(parsed.blocks[1].block_type, "table");
        assert_eq!(parsed.blocks[1].units.len(), 3);
        assert!(parsed.blocks[1].units[1]
            .text
            .contains("DERControl | DGEN.WMax | ChargingProfile"));
    }
}
