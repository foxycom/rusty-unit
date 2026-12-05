//! Concrete, compiler-checked instantiations of free functions.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::test_case::Signature;

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScalarArgument {
    I32,
    Bool,
}

impl ScalarArgument {
    pub fn rust_name(self) -> &'static str {
        match self {
            Self::I32 => "i32",
            Self::Bool => "bool",
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Instantiation {
    pub type_argument: ScalarArgument,
    pub signature: Signature,
}

pub type GenericSignatures = BTreeMap<String, Instantiation>;

#[derive(Debug, Serialize, Deserialize)]
pub struct Target {
    pub path: String,
    pub src_file_path: String,
    #[serde(flatten)]
    pub instantiation: Instantiation,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Catalog {
    pub schema_version: u32,
    pub name: String,
    pub targets: Vec<Target>,
}
