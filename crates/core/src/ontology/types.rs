//! Plain-data ontology definition structs extracted from `OwlScribe-main/src/ontology/mcguinness_builder.rs`
//! so `schema` and `ontology::staging` compile without SAREF or McGuinnessBuilder coupling.

use serde::{Deserialize, Serialize};

fn default_mapping_type() -> String {
    "equivalentClass".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassDefinition {
    pub name: String,
    pub parent_class: Option<String>,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectPropertyDefinition {
    pub name: String,
    pub domain: Option<String>,
    pub range: Option<String>,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataPropertyDefinition {
    pub name: String,
    pub domain: Option<String>,
    pub range: Option<String>,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndividualDefinition {
    pub name: String,
    pub class_name: String,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassMapping {
    pub term: String,
    pub target_iri: String,
    #[serde(default = "default_mapping_type")]
    pub mapping_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PropertyMapping {
    pub property_name: String,
    pub target_iri: String,
    #[serde(default = "default_mapping_type")]
    pub mapping_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PropertyRestrictionDefinition {
    pub class_name: String,
    pub property_name: String,
    pub is_object_property: bool,
    pub target: String,
    pub min_cardinality: Option<u32>,
    pub max_cardinality: Option<u32>,
}
