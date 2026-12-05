//! Versioned catalog of supported inherent calls, independent of rustc.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::generic::GenericStructType;
use crate::test_case::{Signature, ValueType};

pub const SCHEMA_VERSION: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiverMode {
    Static,
    Owned,
    Shared,
    Mutable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MethodSignature {
    pub owner: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generic_owner: Option<GenericStructType>,
    pub receiver: ReceiverMode,
    pub signature: Signature,
}

impl MethodSignature {
    pub fn has_reference_parameters(&self) -> bool {
        self.signature
            .parameters
            .iter()
            .any(|ty| matches!(ty, ValueType::Reference { .. }))
    }
}

pub type MethodSignatures = BTreeMap<String, MethodSignature>;

#[derive(Debug, Serialize, Deserialize)]
pub struct Method {
    pub path: String,
    pub src_file_path: String,
    pub is_public: bool,
    #[serde(flatten)]
    pub call: MethodSignature,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Catalog {
    pub schema_version: u32,
    pub name: String,
    pub methods: Vec<Method>,
}
