use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use anyhow::{Context, Result};
use quick_xml::events::Event;
use quick_xml::reader::Reader;

// ---------------------------------------------------------------------------
// Data structures
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[allow(dead_code)]
pub struct DataObjectDef {
    pub name: String,
    pub cdc_type: String,
    pub underlying_type: Option<String>,
    pub pres_cond: Option<String>,
    pub desc_id: Option<String>,
    pub source_file: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LNClassDef {
    #[allow(dead_code)]
    pub name: String,
    pub base: Option<String>,
    #[allow(dead_code)]
    pub is_abstract: bool,
    pub title_id: Option<String>,
    pub source_file: String,
    pub own_data_objects: HashMap<String, DataObjectDef>,
    pub own_do_order: Vec<String>,
    pub resolved_dos: Option<HashMap<String, DataObjectDef>>,
    pub resolved_do_order: Option<Vec<String>>,
}

impl LNClassDef {
    pub fn data_objects(&self) -> &HashMap<String, DataObjectDef> {
        self.resolved_dos.as_ref().unwrap_or(&self.own_data_objects)
    }

    pub fn do_order(&self) -> &[String] {
        self.resolved_do_order.as_deref().unwrap_or(&self.own_do_order)
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CdcMemberDef {
    pub name: String,
    pub type_name: String,
    pub underlying_type: Option<String>,
    pub is_array: bool,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CdcDef {
    pub name: String,
    pub members: HashMap<String, CdcMemberDef>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ConstructedAttrDef {
    pub name: String,
    pub members: HashMap<String, CdcMemberDef>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct EnumDef {
    pub name: String,
    #[serde(default)]
    pub source_file: String,
    /// `literalVal` (e.g. `"9"`) -> exact NSD literal `name` (e.g. `"disconnected and blocked"`)
    pub by_val: BTreeMap<String, String>,
    /// Exact NSD literal `name` -> `literalVal`
    pub by_name: HashMap<String, String>,
    /// Lowercased alphanumeric-compressed form -> `(literalVal, exact_name, canonical_pascal)`
    pub by_compact_lower: HashMap<String, (String, String, String)>,
}

/// Convert an NSD enumeration literal name (e.g. `"disconnected and blocked"`)
/// into a valid `UpperCamelCase` Rust enum variant identifier (`"DisconnectedAndBlocked"`).
pub fn to_pascal_identifier(raw: &str) -> String {
    let mut out = String::new();
    for word in raw.split(|c: char| !c.is_ascii_alphanumeric()) {
        if word.is_empty() {
            continue;
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            for ch in chars {
                out.push(ch.to_ascii_lowercase());
            }
        }
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("V{out}")
    } else {
        out
    }
}

fn compact_alnum_lower(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

impl EnumDef {
    pub fn insert_literal(&mut self, literal_val: String, literal_name: String) {
        if literal_name.is_empty() && literal_val.is_empty() {
            return;
        }
        let pascal = to_pascal_identifier(&literal_name);
        let compact = compact_alnum_lower(&literal_name);
        if !literal_name.is_empty() {
            self.by_name
                .insert(literal_name.clone(), literal_val.clone());
        }
        if !compact.is_empty() {
            self.by_compact_lower.insert(
                compact,
                (literal_val.clone(), literal_name.clone(), pascal),
            );
        }
        if !literal_val.is_empty() {
            self.by_val.insert(literal_val, literal_name);
        }
    }

    /// Returns `true` if `candidate` matches either:
    /// 1. An exact NSD `<Literal name="..."/>` (case-sensitive, preserving spaces), OR
    /// 2. A PascalCase (`UpperCamelCase`) identifier matching a literal's alphanumeric words
    ///    (e.g. `DisconnectedAndBlocked` or `CTENotAuthorized`), without accepting mangled
    ///    all-lowercase space-stripped strings like `disconnectedandblocked`.
    pub fn matches_symbolic_name(&self, candidate: &str) -> bool {
        if self.by_name.contains_key(candidate) {
            return true;
        }
        // Accept UpperCamelCase / PascalCase single-token identifiers (no whitespace, starts with uppercase)
        if !candidate.is_empty()
            && !candidate.chars().any(|c| c.is_whitespace())
            && candidate.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        {
            let compact = compact_alnum_lower(candidate);
            return self.by_compact_lower.contains_key(&compact);
        }
        false
    }

    /// Return literals sorted numerically by `literalVal` when parseable as integers,
    /// falling back to lexicographical ordering.
    pub fn sorted_literals(&self) -> Vec<NsdEnumLiteral> {
        let mut items: Vec<NsdEnumLiteral> = self
            .by_val
            .iter()
            .map(|(value, name)| NsdEnumLiteral {
                value: value.clone(),
                name: name.clone(),
            })
            .collect();
        items.sort_by(|a, b| {
            match (a.value.parse::<i64>(), b.value.parse::<i64>()) {
                (Ok(va), Ok(vb)) => va.cmp(&vb).then_with(|| a.name.cmp(&b.name)),
                (Ok(_), Err(_)) => std::cmp::Ordering::Less,
                (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
                (Err(_), Err(_)) => a.value.cmp(&b.value).then_with(|| a.name.cmp(&b.name)),
            }
        });
        items
    }
}

#[derive(Debug, Clone, Default)]
pub struct NSDData {
    /// Concrete LN classes only
    pub ln_classes: HashMap<String, LNClassDef>,
    /// All classes including abstract
    pub all_classes: HashMap<String, LNClassDef>,
    /// Common Data Classes from 7-3 (`SPS`, `DPC`, `MV`, `WYE`, `CSD`, `ENS`, `ENC`, ...)
    pub cdcs: HashMap<String, CdcDef>,
    /// Constructed Data Attributes from 7-2 / 7-3 (`RangeConfig`, `Vector`, `Point`, `CalendarTime`, ...)
    pub constructed_attrs: HashMap<String, ConstructedAttrDef>,
    /// Enumerations across 7-2 / 7-3 / 7-4 / 7-420 (`DERStateKind`, `ScheduleStateKind`, `RangeKind`, ...)
    pub enumerations: HashMap<String, EnumDef>,
}

impl NSDData {
    pub fn get_ln_classes(&self) -> &HashMap<String, LNClassDef> {
        &self.ln_classes
    }

    pub fn get_ln(&self, ln_class_raw: &str) -> Option<&LNClassDef> {
        self.ln_classes
            .get(ln_class_raw)
            .or_else(|| self.all_classes.get(ln_class_raw))
    }

    pub fn has_do(&self, ln_class_raw: &str, do_name: &str) -> bool {
        self.get_ln(ln_class_raw)
            .is_some_and(|c| c.data_objects().contains_key(do_name))
    }

    pub fn get_do_def(&self, ln_class_raw: &str, do_name: &str) -> Option<&DataObjectDef> {
        self.get_ln(ln_class_raw)
            .and_then(|c| c.data_objects().get(do_name))
    }

    pub fn get_enum(&self, enum_name: &str) -> Option<&EnumDef> {
        self.enumerations.get(enum_name)
    }

    /// Returns `true` when `do_a` and `do_b` are NSD-verified `*Ctl` <-> `*St` control/status
    /// sibling Data Objects on the same `ln_class_raw` (e.g. `DCTE.CeaEgzReqCtl` <-> `DCTE.CeaEgzReqSt`).
    pub fn is_ctl_st_sibling_pair(&self, ln_class_raw: &str, do_a: &str, do_b: &str) -> bool {
        if !self.has_do(ln_class_raw, do_a) || !self.has_do(ln_class_raw, do_b) {
            return false;
        }
        let pair_matches = |ctl: &str, st: &str| -> bool {
            match (ctl.strip_suffix("Ctl"), st.strip_suffix("St")) {
                (Some(stem_a), Some(stem_b)) => !stem_a.is_empty() && stem_a == stem_b,
                _ => false,
            }
        };
        pair_matches(do_a, do_b) || pair_matches(do_b, do_a)
    }
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

#[derive(Default)]
struct RawNsdAccumulator {
    all_classes: HashMap<String, LNClassDef>,
    cdcs: HashMap<String, CdcDef>,
    constructed_attrs: HashMap<String, ConstructedAttrDef>,
    enumerations: HashMap<String, EnumDef>,
}

/// Parse one NSD file and accumulate its class, CDC, constructed attribute, and enumeration definitions.
fn parse_nsd_into(path: &Path, acc: &mut RawNsdAccumulator) -> Result<()> {
    let source_file = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown.nsd")
        .to_string();
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("Could not read NSD: {}", path.display()))?;

    let mut reader = Reader::from_str(&content);
    reader.config_mut().trim_text(true);

    let mut in_ln_class = false;
    let mut current_class_name = String::new();
    let mut current_base: Option<String> = None;
    let mut current_is_abstract = false;
    let mut current_is_extension = false;
    let mut current_title_id: Option<String> = None;
    let mut current_dos: HashMap<String, DataObjectDef> = HashMap::new();
    let mut current_do_order: Vec<String> = Vec::new();

    let mut active_cdc: Option<String> = None;
    let mut active_constructed_attr: Option<String> = None;
    let mut active_enum: Option<String> = None;

    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let local_name = e.local_name();
                let tag = std::str::from_utf8(local_name.as_ref()).unwrap_or("");
                handle_open_tag(
                    tag,
                    e,
                    false,
                    &source_file,
                    acc,
                    &mut in_ln_class,
                    &mut current_class_name,
                    &mut current_base,
                    &mut current_is_abstract,
                    &mut current_is_extension,
                    &mut current_title_id,
                    &mut current_dos,
                    &mut current_do_order,
                    &mut active_cdc,
                    &mut active_constructed_attr,
                    &mut active_enum,
                );
            }
            Ok(Event::Empty(ref e)) => {
                let local_name = e.local_name();
                let tag = std::str::from_utf8(local_name.as_ref()).unwrap_or("");
                handle_open_tag(
                    tag,
                    e,
                    true,
                    &source_file,
                    acc,
                    &mut in_ln_class,
                    &mut current_class_name,
                    &mut current_base,
                    &mut current_is_abstract,
                    &mut current_is_extension,
                    &mut current_title_id,
                    &mut current_dos,
                    &mut current_do_order,
                    &mut active_cdc,
                    &mut active_constructed_attr,
                    &mut active_enum,
                );
            }
            Ok(Event::End(ref e)) => {
                let local_name = e.local_name();
                let tag = std::str::from_utf8(local_name.as_ref()).unwrap_or("");

                match tag {
                    "AbstractLNClass" | "LNClass" if in_ln_class => {
                        if current_is_extension {
                            if let Some(existing) = acc.all_classes.get_mut(&current_class_name) {
                                for do_name in &current_do_order {
                                    if !existing.own_data_objects.contains_key(do_name) {
                                        existing.own_do_order.push(do_name.clone());
                                    }
                                }
                                existing.own_data_objects.extend(current_dos.drain());
                            }
                        } else {
                            acc.all_classes.insert(
                                current_class_name.clone(),
                                LNClassDef {
                                    name: current_class_name.clone(),
                                    base: current_base.clone(),
                                    is_abstract: current_is_abstract,
                                    title_id: current_title_id.clone(),
                                    source_file: source_file.clone(),
                                    own_data_objects: current_dos.clone(),
                                    own_do_order: current_do_order.clone(),
                                    resolved_dos: None,
                                    resolved_do_order: None,
                                },
                            );
                        }
                        in_ln_class = false;
                    }
                    "CDC" => active_cdc = None,
                    "ConstructedAttribute" => active_constructed_attr = None,
                    "Enumeration" => active_enum = None,
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(anyhow::anyhow!("XML parse error: {}", e));
            }
            _ => {}
        }
        buf.clear();
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn handle_open_tag(
    tag: &str,
    e: &quick_xml::events::BytesStart<'_>,
    is_empty_element: bool,
    source_file: &str,
    acc: &mut RawNsdAccumulator,
    in_ln_class: &mut bool,
    current_class_name: &mut String,
    current_base: &mut Option<String>,
    current_is_abstract: &mut bool,
    current_is_extension: &mut bool,
    current_title_id: &mut Option<String>,
    current_dos: &mut HashMap<String, DataObjectDef>,
    current_do_order: &mut Vec<String>,
    active_cdc: &mut Option<String>,
    active_constructed_attr: &mut Option<String>,
    active_enum: &mut Option<String>,
) {
    match tag {
        "AbstractLNClass" | "LNClass" => {
            let is_abstract = tag == "AbstractLNClass";
            let mut name = String::new();
            let mut base = None;
            let mut is_ext = false;
            let mut title_id = None;

            for attr in e.attributes().flatten() {
                let local = attr.key.local_name();
                let key = std::str::from_utf8(local.as_ref()).unwrap_or("");
                let val = attr.unescape_value().unwrap_or_default().to_string();
                match key {
                    "name" => name = val,
                    "base" => base = Some(val),
                    "titleID" => title_id = Some(val),
                    "isExtension" => is_ext = val.eq_ignore_ascii_case("true"),
                    _ => {}
                }
            }

            if !name.is_empty() {
                if is_empty_element {
                    if !is_ext {
                        acc.all_classes.insert(
                            name.clone(),
                            LNClassDef {
                                name,
                                base,
                                is_abstract,
                                title_id,
                                source_file: source_file.to_string(),
                                own_data_objects: HashMap::new(),
                                own_do_order: Vec::new(),
                                resolved_dos: None,
                                resolved_do_order: None,
                            },
                        );
                    }
                } else {
                    *in_ln_class = true;
                    *current_class_name = name;
                    *current_base = base;
                    *current_is_abstract = is_abstract;
                    *current_is_extension = is_ext;
                    *current_title_id = title_id;
                    current_dos.clear();
                    current_do_order.clear();
                }
            }
        }
        "DataObject" if *in_ln_class => {
            let mut do_name = String::new();
            let mut do_type = String::new();
            let mut underlying = None;
            let mut pres_cond = None;
            let mut desc_id = None;

            for attr in e.attributes().flatten() {
                let local = attr.key.local_name();
                let key = std::str::from_utf8(local.as_ref()).unwrap_or("");
                let val = attr.unescape_value().unwrap_or_default().to_string();
                match key {
                    "name" => do_name = val,
                    "type" => do_type = val,
                    "underlyingType" => underlying = Some(val),
                    "presCond" => pres_cond = Some(val),
                    "descID" => desc_id = Some(val),
                    _ => {}
                }
            }

            if !do_name.is_empty() && !do_type.is_empty() {
                if !current_dos.contains_key(&do_name) {
                    current_do_order.push(do_name.clone());
                }
                current_dos.insert(
                    do_name.clone(),
                    DataObjectDef {
                        name: do_name,
                        cdc_type: do_type,
                        underlying_type: underlying,
                        pres_cond,
                        desc_id,
                        source_file: source_file.to_string(),
                    },
                );
            }
        }
        "CDC" => {
            let mut name = String::new();
            for attr in e.attributes().flatten() {
                let local = attr.key.local_name();
                if std::str::from_utf8(local.as_ref()).unwrap_or("") == "name" {
                    name = attr.unescape_value().unwrap_or_default().to_string();
                }
            }
            if !name.is_empty() {
                acc.cdcs.entry(name.clone()).or_insert_with(|| CdcDef {
                    name: name.clone(),
                    members: HashMap::new(),
                });
                if !is_empty_element {
                    *active_cdc = Some(name);
                }
            }
        }
        "DataAttribute" | "SubDataObject" if active_cdc.is_some() => {
            let mut m_name = String::new();
            let mut m_type = String::new();
            let mut underlying = None;
            let mut is_array = false;
            for attr in e.attributes().flatten() {
                let local = attr.key.local_name();
                let key = std::str::from_utf8(local.as_ref()).unwrap_or("");
                let val = attr.unescape_value().unwrap_or_default().to_string();
                match key {
                    "name" => m_name = val,
                    "type" => m_type = val,
                    "underlyingType" => underlying = Some(val),
                    "isArray" => is_array = val.eq_ignore_ascii_case("true"),
                    _ => {}
                }
            }
            if !m_name.is_empty() {
                if let Some(cdc_name) = active_cdc.as_deref() {
                    if let Some(cdc) = acc.cdcs.get_mut(cdc_name) {
                        cdc.members
                            .entry(m_name.clone())
                            .and_modify(|existing| {
                                if existing.type_name.is_empty() && !m_type.is_empty() {
                                    existing.type_name = m_type.clone();
                                }
                                if existing.underlying_type.is_none() && underlying.is_some() {
                                    existing.underlying_type = underlying.clone();
                                }
                                existing.is_array |= is_array;
                            })
                            .or_insert(CdcMemberDef {
                                name: m_name,
                                type_name: m_type,
                                underlying_type: underlying,
                                is_array,
                            });
                    }
                }
            }
        }
        "ConstructedAttribute" => {
            let mut name = String::new();
            for attr in e.attributes().flatten() {
                let local = attr.key.local_name();
                if std::str::from_utf8(local.as_ref()).unwrap_or("") == "name" {
                    name = attr.unescape_value().unwrap_or_default().to_string();
                }
            }
            if !name.is_empty() {
                acc.constructed_attrs
                    .entry(name.clone())
                    .or_insert_with(|| ConstructedAttrDef {
                        name: name.clone(),
                        members: HashMap::new(),
                    });
                if !is_empty_element {
                    *active_constructed_attr = Some(name);
                }
            }
        }
        "SubDataAttribute" if active_constructed_attr.is_some() => {
            let mut m_name = String::new();
            let mut m_type = String::new();
            let mut underlying = None;
            let mut is_array = false;
            for attr in e.attributes().flatten() {
                let local = attr.key.local_name();
                let key = std::str::from_utf8(local.as_ref()).unwrap_or("");
                let val = attr.unescape_value().unwrap_or_default().to_string();
                match key {
                    "name" => m_name = val,
                    "type" => m_type = val,
                    "underlyingType" => underlying = Some(val),
                    "isArray" => is_array = val.eq_ignore_ascii_case("true"),
                    _ => {}
                }
            }
            if !m_name.is_empty() {
                if let Some(ca_name) = active_constructed_attr.as_deref() {
                    if let Some(ca) = acc.constructed_attrs.get_mut(ca_name) {
                        ca.members.insert(
                            m_name.clone(),
                            CdcMemberDef {
                                name: m_name,
                                type_name: m_type,
                                underlying_type: underlying,
                                is_array,
                            },
                        );
                    }
                }
            }
        }
        "Enumeration" => {
            let mut name = String::new();
            for attr in e.attributes().flatten() {
                let local = attr.key.local_name();
                if std::str::from_utf8(local.as_ref()).unwrap_or("") == "name" {
                    name = attr.unescape_value().unwrap_or_default().to_string();
                }
            }
            if !name.is_empty() {
                acc.enumerations
                    .entry(name.clone())
                    .and_modify(|en| {
                        if en.source_file.is_empty() {
                            en.source_file = source_file.to_string();
                        }
                    })
                    .or_insert_with(|| EnumDef {
                        name: name.clone(),
                        source_file: source_file.to_string(),
                        ..Default::default()
                    });
                if !is_empty_element {
                    *active_enum = Some(name);
                }
            }
        }
        "Literal" if active_enum.is_some() => {
            let mut lit_name = String::new();
            let mut lit_val = String::new();
            for attr in e.attributes().flatten() {
                let local = attr.key.local_name();
                let key = std::str::from_utf8(local.as_ref()).unwrap_or("");
                let val = attr.unescape_value().unwrap_or_default().to_string();
                match key {
                    "name" => lit_name = val,
                    "literalVal" => lit_val = val,
                    _ => {}
                }
            }
            if let Some(en_name) = active_enum.as_deref() {
                if let Some(en) = acc.enumerations.get_mut(en_name) {
                    en.insert_literal(lit_val, lit_name);
                }
            }
        }
        _ => {}
    }
}

/// Load and merge multiple NSD files into a single [`NSDData`].
///
/// Files are processed **in order**: base-standard files (7-2, 7-3, 7-4) should come before
/// extension files (7-420) so that `isExtension="true"` classes can find their base class.
/// Inheritance is resolved once over the merged class map.
pub fn parse_nsd_files(paths: &[&Path]) -> Result<NSDData> {
    let mut acc = RawNsdAccumulator::default();
    for path in paths {
        parse_nsd_into(path, &mut acc)?;
    }
    Ok(finalise_nsd(acc))
}

/// Load a single NSD file.
#[allow(dead_code)]
pub fn parse_nsd(path: &Path) -> Result<NSDData> {
    let mut acc = RawNsdAccumulator::default();
    parse_nsd_into(path, &mut acc)?;
    Ok(finalise_nsd(acc))
}

/// Resolve inheritance and build the concrete-only map from an accumulated class set.
fn finalise_nsd(mut acc: RawNsdAccumulator) -> NSDData {
    let class_names: Vec<String> = acc.all_classes.keys().cloned().collect();
    for name in &class_names {
        resolve_class(&mut acc.all_classes, name);
    }

    let ln_classes: HashMap<String, LNClassDef> = acc
        .all_classes
        .iter()
        .filter(|(_, cls)| !cls.is_abstract)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();

    NSDData {
        ln_classes,
        all_classes: acc.all_classes,
        cdcs: acc.cdcs,
        constructed_attrs: acc.constructed_attrs,
        enumerations: acc.enumerations,
    }
}

fn resolve_class(all_classes: &mut HashMap<String, LNClassDef>, name: &str) {
    if all_classes
        .get(name)
        .is_none_or(|c| c.resolved_dos.is_some())
    {
        return;
    }

    let base_name = all_classes.get(name).and_then(|c| c.base.clone());

    let mut inherited: HashMap<String, DataObjectDef> = HashMap::new();
    let mut inherited_order: Vec<String> = Vec::new();
    if let Some(ref base) = base_name {
        resolve_class(all_classes, base);
        if let Some(base_cls) = all_classes.get(base) {
            inherited = base_cls.data_objects().clone();
            inherited_order = base_cls.do_order().to_vec();
        }
    }

    if let Some(cls) = all_classes.get(name) {
        let own = cls.own_data_objects.clone();
        for do_name in &cls.own_do_order {
            if !inherited.contains_key(do_name) {
                inherited_order.push(do_name.clone());
            }
        }
        inherited.extend(own);
    }

    if let Some(cls) = all_classes.get_mut(name) {
        cls.resolved_dos = Some(inherited);
        cls.resolved_do_order = Some(inherited_order);
    }
}

// ---------------------------------------------------------------------------
// Search & Inspection API for Web Workbench
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NsdEnumLiteral {
    pub value: String,
    pub name: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NsdEnumMatch {
    pub name: String,
    pub source_file: String,
    pub literals: Vec<NsdEnumLiteral>,
    pub used_by: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NsdDoMatch {
    pub ln_class: String,
    pub ln_base: Option<String>,
    pub ln_source_file: String,
    pub do_name: String,
    pub cdc_type: String,
    pub underlying_type: Option<String>,
    pub pres_cond: Option<String>,
    pub desc_id: Option<String>,
    pub do_source_file: String,
    pub inherited: bool,
    #[serde(default)]
    pub enum_literals: Vec<NsdEnumLiteral>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NsdLnSummary {
    pub name: String,
    pub base: Option<String>,
    pub is_abstract: bool,
    pub title_id: Option<String>,
    pub source_file: String,
    pub do_count: usize,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NsdSearchResponse {
    pub query: String,
    pub ln_matches: Vec<NsdLnSummary>,
    pub do_matches: Vec<NsdDoMatch>,
    #[serde(default)]
    pub enum_matches: Vec<NsdEnumMatch>,
}

impl NSDData {
    /// Search across all loaded NSD files (7-2, 7-3, 7-4, 7-420) by LN class, DO name,
    /// CDC type, enumeration name/literal, descID/titleID, or source file.
    /// Supports dot-notation like `DGEN.WMax` or `FSCH.SchdSt`.
    pub fn search(&self, query: &str, limit: usize) -> NsdSearchResponse {
        let q_raw = query.trim();
        let q = q_raw.to_lowercase();
        let (ln_filter, do_filter) = if let Some((a, b)) = q.split_once('.') {
            (Some(a.trim()), Some(b.trim()))
        } else {
            (None, None)
        };

        let mut ln_matches = Vec::new();
        let mut do_matches = Vec::new();
        let mut enum_usage: HashMap<String, Vec<String>> = HashMap::new();
        let mut matched_enum_names: std::collections::HashSet<String> =
            std::collections::HashSet::new();

        let mut class_names: Vec<&String> = self.all_classes.keys().collect();
        class_names.sort();

        for cname in &class_names {
            let cdef = &self.all_classes[*cname];
            if !cdef.is_abstract {
                for do_name in cdef.do_order() {
                    if let Some(ddef) = cdef.data_objects().get(do_name) {
                        if let Some(ref ut) = ddef.underlying_type {
                            if self.enumerations.contains_key(ut) {
                                enum_usage
                                    .entry(ut.clone())
                                    .or_default()
                                    .push(format!("{}.{}", cdef.name, ddef.name));
                            }
                        }
                    }
                }
            }
        }

        for cname in class_names {
            let cdef = &self.all_classes[cname];
            let cname_l = cdef.name.to_lowercase();
            let title_l = cdef.title_id.as_deref().unwrap_or("").to_lowercase();
            let src_l = cdef.source_file.to_lowercase();

            let ln_hit = if q.is_empty() {
                !cdef.is_abstract
            } else if let Some(lf) = ln_filter {
                cname_l.contains(lf)
            } else {
                cname_l.contains(&q) || title_l.contains(&q) || src_l.contains(&q)
            };

            if ln_hit && ln_matches.len() < limit {
                ln_matches.push(NsdLnSummary {
                    name: cdef.name.clone(),
                    base: cdef.base.clone(),
                    is_abstract: cdef.is_abstract,
                    title_id: cdef.title_id.clone(),
                    source_file: cdef.source_file.clone(),
                    do_count: cdef.data_objects().len(),
                });
            }

            if cdef.is_abstract && !q.is_empty() && ln_filter.is_some() {
                continue;
            }

            for do_name in cdef.do_order() {
                if do_matches.len() >= limit {
                    break;
                }
                let Some(ddef) = cdef.data_objects().get(do_name) else {
                    continue;
                };
                let dname_l = ddef.name.to_lowercase();
                let cdc_l = ddef.cdc_type.to_lowercase();
                let ut_l = ddef
                    .underlying_type
                    .as_deref()
                    .unwrap_or("")
                    .to_lowercase();
                let desc_l = ddef.desc_id.as_deref().unwrap_or("").to_lowercase();
                let dsrc_l = ddef.source_file.to_lowercase();

                let hit = if let (Some(lf), Some(df)) = (ln_filter, do_filter) {
                    (lf.is_empty() || cname_l.contains(lf))
                        && (df.is_empty()
                            || dname_l.contains(df)
                            || ut_l.contains(df)
                            || desc_l.contains(df))
                } else if q.is_empty() {
                    false
                } else {
                    cname_l == q
                        || dname_l.contains(&q)
                        || cdc_l == q
                        || (!ut_l.is_empty() && ut_l.contains(&q))
                        || desc_l.contains(&q)
                        || dsrc_l.contains(&q)
                };

                if hit {
                    let inherited = !cdef.own_data_objects.contains_key(&ddef.name);
                    let enum_literals = ddef
                        .underlying_type
                        .as_deref()
                        .and_then(|u| self.get_enum(u))
                        .map(|en| {
                            matched_enum_names.insert(en.name.clone());
                            en.sorted_literals()
                        })
                        .unwrap_or_default();
                    do_matches.push(NsdDoMatch {
                        ln_class: cdef.name.clone(),
                        ln_base: cdef.base.clone(),
                        ln_source_file: cdef.source_file.clone(),
                        do_name: ddef.name.clone(),
                        cdc_type: ddef.cdc_type.clone(),
                        underlying_type: ddef.underlying_type.clone(),
                        pres_cond: ddef.pres_cond.clone(),
                        desc_id: ddef.desc_id.clone(),
                        do_source_file: ddef.source_file.clone(),
                        inherited,
                        enum_literals,
                    });
                }
            }
        }

        let mut enum_names: Vec<&String> = self.enumerations.keys().collect();
        enum_names.sort();
        let mut enum_matches = Vec::new();
        for ename in enum_names {
            let en = &self.enumerations[ename];
            let ename_l = en.name.to_lowercase();
            let esrc_l = en.source_file.to_lowercase();
            let used_by = enum_usage.get(&en.name).cloned().unwrap_or_default();

            let enum_hit = if q.is_empty() {
                true
            } else if matched_enum_names.contains(&en.name) {
                true
            } else if ln_filter.is_some() {
                used_by.iter().any(|u| u.to_lowercase().contains(&q))
            } else {
                ename_l.contains(&q)
                    || esrc_l.contains(&q)
                    || en
                        .by_val
                        .values()
                        .any(|lit| lit.to_lowercase().contains(&q))
                    || used_by.iter().any(|u| u.to_lowercase().contains(&q))
            };

            if enum_hit {
                enum_matches.push(NsdEnumMatch {
                    name: en.name.clone(),
                    source_file: en.source_file.clone(),
                    literals: en.sorted_literals(),
                    used_by,
                });
            }
        }

        if !q.is_empty() {
            let exact_ln = ln_filter.unwrap_or(&q);
            ln_matches.sort_by_key(|m| if m.name.to_lowercase() == exact_ln { 0 } else { 1 });
            do_matches.sort_by_key(|m| {
                let ln_exact = if m.ln_class.to_lowercase() == exact_ln { 0 } else { 1 };
                let inh = if m.inherited { 1 } else { 0 };
                (ln_exact, inh)
            });
            enum_matches.sort_by_key(|m| {
                let nl = m.name.to_lowercase();
                let rank = if nl == q {
                    0
                } else if nl.starts_with(&q) {
                    1
                } else if nl.contains(&q) {
                    2
                } else {
                    3
                };
                (rank, nl)
            });
        }
        enum_matches.truncate(limit);

        NsdSearchResponse {
            query: q_raw.to_string(),
            ln_matches,
            do_matches,
            enum_matches,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn search_surfaces_enum_literals_for_schdst_and_enum_queries() {
        let data_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let f72 = data_dir.join("IEC_61850-7-2_2007B6.nsd");
        let f73 = data_dir.join("IEC_61850-7-3_2007B6.nsd");
        let f74 = data_dir.join("IEC_61850-7-4_2007B6.nsd");
        let f7420 = data_dir.join("IEC_61850-7-420_2019A4.nsd");
        let nsd = parse_nsd_files(&[
            f72.as_path(),
            f73.as_path(),
            f74.as_path(),
            f7420.as_path(),
        ])
        .expect("load NSD files");

        let by_do = nsd.search("SchdSt", 50);
        let schd = by_do
            .do_matches
            .iter()
            .find(|m| m.ln_class == "FSCH" && m.do_name == "SchdSt")
            .expect("FSCH.SchdSt present in DO matches");
        assert_eq!(schd.underlying_type.as_deref(), Some("ScheduleStateKind"));
        assert_eq!(
            schd.enum_literals,
            vec![
                NsdEnumLiteral {
                    value: "1".to_string(),
                    name: "Not ready".to_string(),
                },
                NsdEnumLiteral {
                    value: "2".to_string(),
                    name: "Start Time required".to_string(),
                },
                NsdEnumLiteral {
                    value: "3".to_string(),
                    name: "Ready".to_string(),
                },
                NsdEnumLiteral {
                    value: "4".to_string(),
                    name: "Running".to_string(),
                },
            ]
        );
        assert!(by_do
            .enum_matches
            .iter()
            .any(|e| e.name == "ScheduleStateKind"));

        let by_enum = nsd.search("ScheduleStateKind", 50);
        let en = by_enum
            .enum_matches
            .iter()
            .find(|e| e.name == "ScheduleStateKind")
            .expect("ScheduleStateKind present in enum_matches");
        assert!(en.source_file.contains("7-4"));
        assert!(en.used_by.iter().any(|u| u == "FSCH.SchdSt"));
        assert!(by_enum
            .do_matches
            .iter()
            .any(|d| d.ln_class == "FSCH" && d.do_name == "SchdSt"));

        let by_literal = nsd.search("Start Time required", 50);
        assert!(by_literal
            .enum_matches
            .iter()
            .any(|e| e.name == "ScheduleStateKind"));
    }
}
