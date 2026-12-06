use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::graph::ControlDependence;
use crate::test_case::Signatures;

#[derive(Deserialize, Serialize)]
pub struct Analysis {
    pub schema_version: u32,
    pub name: String,
    pub compiler: String,
    pub mir_stage: String,
    pub functions: Vec<Function>,
    /// MIR schema 2: resolved i32 comparison operands keyed by callable path.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub comparison_constants: BTreeMap<String, Vec<i32>>,
    /// Compiler-checked paths accepting exactly one shared string slice.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub string_targets: BTreeSet<String>,
    /// String targets returning the standard Rust Result type.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub result_string_targets: BTreeSet<String>,
    /// String targets returning a standard Result with a standard Duration payload.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub duration_result_string_targets: BTreeSet<String>,
    /// String targets returning a standard Result with a standard Cow<str> payload.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub cow_str_result_string_targets: BTreeSet<String>,
    /// String-literal instantiations with a standard Cow<str> return.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub cow_str_string_targets: BTreeSet<String>,
    /// Compiler-checked free functions taking a local unit enum and an i32.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub enum_targets: Signatures,
    /// Public inherent methods with a local unit-enum receiver and a checkable result.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub enum_method_targets: Signatures,
    /// Constructors and methods for explicitly configured repeated-move scenarios.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub repeated_move_targets: Signatures,
}

#[derive(Deserialize, Serialize)]
pub struct Function {
    pub name: String,
    pub global_id: String,
    pub trace_id: u64,
    pub src_file_path: String,
    pub entry: usize,
    pub blocks: Vec<Block>,
    pub edges: Vec<Edge>,
    pub control_dependence: ControlDependence,
    #[serde(default)]
    pub branches: Vec<Branch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub match_arms: Vec<MatchArm>,
}

/// One explicit integer switch value with an unambiguous successor.
#[derive(Deserialize, Serialize)]
pub struct MatchArm {
    pub block: usize,
    pub target: usize,
    pub value: i32,
}

#[derive(Deserialize, Serialize)]
pub struct Branch {
    pub block: usize,
    pub true_target: usize,
    pub false_target: usize,
    pub strategy: String,
    pub operator: Option<String>,
    #[serde(default)]
    pub negated: bool,
}

#[derive(Deserialize, Serialize)]
pub struct Block {
    pub id: usize,
    pub is_cleanup: bool,
    pub statements: Vec<String>,
    pub terminator_kind: String,
    pub terminator: String,
    pub source: Option<SourceLocation>,
}

#[derive(Deserialize, Serialize)]
pub struct SourceLocation {
    pub file: String,
    pub line: usize,
    pub column: usize,
}

#[derive(Deserialize, Serialize)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub kind: EdgeKind,
    pub label: String,
}

#[derive(Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Normal,
    Unwind,
    Imaginary,
}

/// Independent of rustc definition indices, which can change when tests are added.
pub fn trace_id(crate_name: &str, function_name: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in crate_name.bytes().chain([0]).chain(function_name.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}
