//! Versioned catalog of supported inherent calls, independent of rustc.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::generic::GenericStructType;
use crate::test_case::{Output, Signature, Statement, ValueId, ValueType};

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
    pub fn constructs(&self, ty: &ValueType) -> bool {
        self.receiver == ReceiverMode::Static
            && ty.owned_struct_key().as_deref() == Some(self.owner.as_str())
            && matches!(&self.signature.output, Output::Value(output) if output == ty)
            && self
                .signature
                .parameters
                .iter()
                .all(|ty| matches!(ty, ValueType::I32 | ValueType::Bool))
    }

    pub fn call(
        &self,
        path: &str,
        receiver: Option<ValueId>,
        arguments: Vec<ValueId>,
        result: Option<ValueId>,
    ) -> Statement {
        if let Some(owner) = &self.generic_owner {
            Statement::GenericAssociatedCall {
                owner: owner.clone(),
                function: path.rsplit_once("::").map_or(path, |(_, name)| name).into(),
                receiver,
                arguments,
                result,
            }
        } else {
            Statement::AssociatedCall {
                function: path.into(),
                receiver,
                arguments,
                result,
            }
        }
    }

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
