//! Concrete, compiler-checked instantiations of functions and named structs.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::test_case::{Signature, StructDefinition, valid_path};

pub const SCHEMA_VERSION: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScalarArgument {
    I32,
    Bool,
}

impl ScalarArgument {
    pub const SUPPORTED: [Self; 2] = [Self::I32, Self::Bool];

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

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct GenericStructType {
    pub path: String,
    pub type_argument: ScalarArgument,
}

impl GenericStructType {
    pub fn valid_path(&self) -> bool {
        !self.path.contains("::") && valid_path(&self.path)
    }

    /// Also used as the key in the serialized struct field catalog.
    pub fn rust_path(&self) -> String {
        format!("{}::<{}>", self.path, self.type_argument.rust_name())
    }

    pub fn method_path(&self, method: &str) -> String {
        format!("{}::{method}", self.rust_path())
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StructTarget {
    pub ty: GenericStructType,
    pub src_file_path: String,
    pub definition: StructDefinition,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StructConsumer {
    pub path: String,
    pub src_file_path: String,
    pub signature: Signature,
}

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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub structs: Vec<StructTarget>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub struct_consumers: Vec<StructConsumer>,
}
