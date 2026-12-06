//! Native batch search pipeline. No Java, database or rustc_private.

mod board;
mod crossover;
mod dynamosa;
mod evaluation;
mod import;
mod methods;
mod mutation;
mod seeding;
mod selection;

pub use import::{preview_archive_import, preview_archive_patch};

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use rusty_unit_core::associated::{Catalog, MethodSignatures, SCHEMA_VERSION};
use rusty_unit_core::generic::{self, GenericSignatures, ScalarArgument};
use rusty_unit_core::mir_model::Analysis;
use rusty_unit_core::report::{SKIP_REPORT_SCHEMA_VERSION, SkipReport, SkipScope, SkippedItem};
use rusty_unit_core::test_case::{
    BoardStep, Field, Output, RepeatedMove, ResultExpectation, Signature, Signatures, Statement,
    StructDefinition, Structs, TestCase, ValueType,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, String>;

pub struct Config {
    pub input: PathBuf,
    pub output: PathBuf,
    pub driver: PathBuf,
    pub seed: u64,
    pub samples: usize,
    pub timeout_seconds: u64,
}

#[derive(Default)]
pub struct CargoFeatures {
    pub features: Option<String>,
    pub no_default_features: bool,
}

#[derive(Default)]
pub struct SearchOptions {
    pub cargo_features: CargoFeatures,
    pub parser_corpus: Option<PathBuf>,
    pub enum_method_checks: Option<PathBuf>,
    pub repeated_move_checks: Option<PathBuf>,
    pub board_sequences: Option<PathBuf>,
    pub enum_sampling: EnumSampling,
    pub package: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RepeatedMoveCorpus {
    constructor: String,
    method: String,
    cases: Vec<RepeatedMove>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EnumSampling {
    #[default]
    Distinct,
    Random,
}

impl std::str::FromStr for EnumSampling {
    type Err = String;

    fn from_str(name: &str) -> Result<Self> {
        match name {
            "distinct" => Ok(Self::Distinct),
            "random" => Ok(Self::Random),
            _ => Err(format!(
                "unknown enum sampling policy {name}; use distinct or random"
            )),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct EnumMethodCheck {
    variant: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    argument: Option<i32>,
    expect: EnumMethodExpectation,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum EnumMethodExpectation {
    U8(u8),
    Variant(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Algorithm {
    #[default]
    RandomSearch,
    ConstantSeeding,
    CallableSeeding,
    Crossover,
    FixedTargetSelection,
    DynaMosa,
    ScalarMutation,
    StructuralMutation,
}

impl Algorithm {
    pub fn name(self) -> &'static str {
        match self {
            Self::RandomSearch => "random-search",
            Self::ConstantSeeding => "constant-seeding",
            Self::CallableSeeding => "callable-seeding",
            Self::Crossover => "crossover",
            Self::FixedTargetSelection => "fixed-target-selection",
            Self::DynaMosa => "dynamosa",
            Self::ScalarMutation => "scalar-mutation",
            Self::StructuralMutation => "structural-mutation",
        }
    }
}

impl std::str::FromStr for Algorithm {
    type Err = String;

    fn from_str(name: &str) -> Result<Self> {
        match name {
            "random-search" => Ok(Self::RandomSearch),
            "constant-seeding" => Ok(Self::ConstantSeeding),
            "callable-seeding" => Ok(Self::CallableSeeding),
            "crossover" => Ok(Self::Crossover),
            "fixed-target-selection" => Ok(Self::FixedTargetSelection),
            "dynamosa" => Ok(Self::DynaMosa),
            "scalar-mutation" => Ok(Self::ScalarMutation),
            "structural-mutation" => Ok(Self::StructuralMutation),
            _ => Err(format!(
                "unknown algorithm {name}; use random-search, constant-seeding, callable-seeding, crossover, fixed-target-selection, dynamosa, scalar-mutation or structural-mutation"
            )),
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Candidate {
    pub id: u64,
    pub function: String,
    pub arguments: Vec<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub string_argument: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_result: Option<ResultExpectation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub round_trip_decoder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_u8: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_variant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board_steps: Option<Vec<BoardStep>>,
    pub source: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub call_sequence: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type_argument: Option<ScalarArgument>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub donor_id: Option<u64>,
}

#[derive(Serialize)]
struct SavedProgram {
    id: u64,
    program: TestCase,
}

impl Candidate {
    fn has_expectation(&self) -> bool {
        self.expected_result.is_some()
            || self.expected_text.is_some()
            || self.round_trip_decoder.is_some()
            || self.has_enum_expectation()
            || self.board_steps.is_some()
    }

    fn has_enum_expectation(&self) -> bool {
        self.expected_u8.is_some() || self.expected_variant.is_some()
    }

    fn expected_calls(&self) -> &[String] {
        if self.call_sequence.is_empty() {
            std::slice::from_ref(&self.function)
        } else {
            &self.call_sequence
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Summary {
    pub schema_version: u32,
    pub algorithm: &'static str,
    pub seed: u64,
    pub toolchain: String,
    pub candidates: Vec<Candidate>,
    pub archive: Vec<Candidate>,
    pub passed: usize,
    pub failed: usize,
    pub covered_blocks: usize,
    pub total_blocks: usize,
    pub skipped: Vec<String>,
}

struct Callable {
    name: String,
    source: PathBuf,
    layout: Vec<ValueType>,
    method_chain: Vec<String>,
}

impl Callable {
    fn expected_calls(&self) -> &[String] {
        if self.method_chain.is_empty() {
            std::slice::from_ref(&self.name)
        } else {
            &self.method_chain
        }
    }
}

/// SplitMix64 with a fixed algorithm; seed zero is valid.
pub struct Random(u64);
impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    pub fn i32(&mut self) -> i32 {
        let value = self.next();
        if value & 1 == 0 {
            [i32::MIN, -1, 0, 1, i32::MAX][((value >> 1) % 5) as usize]
        } else {
            (value >> 32) as i32
        }
    }

    fn scalar(&mut self, ty: &ValueType) -> i32 {
        match ty {
            ValueType::Bool => (self.next() & 1) as i32,
            ValueType::UnitEnum(ty) => (self.next() % ty.variants.len() as u64) as i32,
            _ => self.i32(),
        }
    }
}

pub fn toolchain() -> &'static str {
    include_str!("../../../rust-toolchain.toml")
        .lines()
        .find_map(|line| {
            line.strip_prefix("channel = \"")
                .and_then(|v| v.strip_suffix('"'))
        })
        .expect("workspace toolchain must have a quoted channel")
}

pub fn search(config: Config) -> Result<Summary> {
    search_with_algorithm(config, Algorithm::RandomSearch)
}

pub fn search_with_algorithm(config: Config, algorithm: Algorithm) -> Result<Summary> {
    search_with_cargo_features(config, algorithm, CargoFeatures::default())
}

pub fn search_with_cargo_features(
    config: Config,
    algorithm: Algorithm,
    cargo_features: CargoFeatures,
) -> Result<Summary> {
    search_with_options(
        config,
        algorithm,
        SearchOptions {
            cargo_features,
            ..SearchOptions::default()
        },
    )
}

pub fn search_with_options(
    config: Config,
    algorithm: Algorithm,
    options: SearchOptions,
) -> Result<Summary> {
    if !(1..=10000).contains(&config.samples) || !(1..=3600).contains(&config.timeout_seconds) {
        return Err("samples must be 1..10000 and timeout-seconds 1..3600".into());
    }
    let input = config.input.canonicalize().map_err(|e| e.to_string())?;
    let mut corpus: BTreeMap<String, Vec<seeding::ParserInput>> = options
        .parser_corpus
        .as_ref()
        .map(|path| {
            read_json(path).map_err(|error| format!("parser corpus {}: {error}", path.display()))
        })
        .transpose()?
        .unwrap_or_default();
    let enum_method_corpus: BTreeMap<String, Vec<EnumMethodCheck>> = options
        .enum_method_checks
        .as_ref()
        .map(|path| read_json(path).map_err(|error| format!("enum method checks: {error}")))
        .transpose()?
        .unwrap_or_default();
    let repeated_moves: Option<RepeatedMoveCorpus> = options
        .repeated_move_checks
        .as_ref()
        .map(|path| read_json(path))
        .transpose()?;
    let board_plan: Option<board::BoardPlan> = options
        .board_sequences
        .as_ref()
        .map(|path| read_json(path))
        .transpose()?;
    if board_plan.is_some()
        && (repeated_moves.is_some()
            || options.parser_corpus.is_some()
            || options.enum_method_checks.is_some())
    {
        return Err("board sequences cannot be combined with other corpora".into());
    }
    let board_cases = board_plan
        .as_ref()
        .map(|plan| plan.generate(config.seed, config.samples))
        .transpose()?;
    if let Some(plan) = &repeated_moves {
        if options.parser_corpus.is_some() || options.enum_method_checks.is_some() {
            return Err("repeated-move checks are a standalone corpus".into());
        }
        if plan.cases.len() != config.samples {
            return Err(format!(
                "repeated-move sample budget must match its {} explicit cases",
                plan.cases.len()
            ));
        }
    }
    let driver = config
        .driver
        .canonicalize()
        .map_err(|e| format!("driver not found: {e}"))?;
    // Resolve the parent before reserving a new output directory. Never overwrite
    // an existing run, and never copy into the source tree recursively.
    let output_name = config
        .output
        .file_name()
        .ok_or("invalid output directory")?;
    let parent = config
        .output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let output = parent.join(output_name);
    if output.starts_with(&input) {
        return Err("output must be outside the input crate".into());
    }
    fs::create_dir(&output).map_err(|e| format!("output must be a new directory: {e}"))?;
    let work = output.join("crate");
    copy_tree(&input, &work)?;
    let mut runner = Runner {
        root: work.clone(),
        output: output.clone(),
        driver,
        cargo_features: options.cargo_features,
        selected: None,
        timeout: Duration::from_secs(config.timeout_seconds),
        stage: 0,
    };
    // Isolate the copy even if it is placed beneath another Cargo workspace.
    let manifest = fs::read_to_string(work.join("Cargo.toml")).map_err(|e| e.to_string())?;
    if !manifest
        .lines()
        .any(|line| line.trim().starts_with("[workspace"))
    {
        fs::write(
            work.join("Cargo.toml"),
            format!("{manifest}\n[workspace]\n"),
        )
        .map_err(|e| e.to_string())?;
    }
    fs::write(
        work.join("rust-toolchain.toml"),
        include_str!("../../../rust-toolchain.toml"),
    )
    .map_err(|e| e.to_string())?;
    runner.run(
        "metadata",
        &[
            "metadata",
            "--offline",
            "--no-deps",
            "--format-version",
            "1",
        ],
        &[],
    )?;
    let metadata: Value = read_json(&output.join("metadata.stdout"))?;
    let packages = metadata["packages"]
        .as_array()
        .ok_or("invalid Cargo metadata")?;
    if metadata["workspace_root"].as_str().map(Path::new) != Some(work.as_path()) {
        return Err("--crate must point to the copied workspace root".into());
    }
    let package = match options.package.as_deref() {
        Some(name) => packages
            .iter()
            .find(|package| package["name"] == name)
            .ok_or_else(|| format!("package {name} is not a member of this workspace"))?,
        None => {
            let [package] = packages.as_slice() else {
                return Err(
                    "workspace has multiple packages; select a library with --package NAME".into(),
                );
            };
            package
        }
    };
    let manifest = copied_path(&package["manifest_path"], &work, "package manifest")?;
    let package_dir = manifest
        .parent()
        .ok_or("missing package directory")?
        .to_owned();
    let mut has_dependencies = false;
    for member in packages {
        copied_path(&member["manifest_path"], &work, "workspace member manifest")?;
        let dependencies = member["dependencies"]
            .as_array()
            .ok_or("invalid dependencies")?;
        has_dependencies |= !dependencies.is_empty();
        for dependency in dependencies {
            if dependency["path"].is_string() {
                copied_path(&dependency["path"], &work, "path dependency")?;
            } else if !is_registry_source(&dependency["source"]) {
                return Err("only registry dependencies and path dependencies inside the copied workspace are supported".into());
            }
        }
    }
    runner.selected = Some(SelectedPackage {
        name: package["name"]
            .as_str()
            .ok_or("missing package name")?
            .into(),
        manifest,
    });
    let targets = package["targets"].as_array().ok_or("invalid targets")?;
    if targets.iter().any(|t| {
        t["kind"]
            .as_array()
            .is_some_and(|k| k.iter().any(|v| v == "custom-build" || v == "proc-macro"))
    }) {
        return Err("build scripts and proc-macro crates are not supported".into());
    }
    let library = targets
        .iter()
        .find(|t| {
            t["kind"]
                .as_array()
                .is_some_and(|k| k.iter().any(|v| v == "lib"))
        })
        .ok_or("library target required")?;
    let edition = library["edition"]
        .as_str()
        .ok_or("missing library edition")?;
    let crate_name = library["name"]
        .as_str()
        .ok_or("missing crate name")?
        .to_owned();
    let library_source = PathBuf::from(
        library["src_path"]
            .as_str()
            .ok_or("missing library source")?,
    )
    .canonicalize()
    .map_err(|e| e.to_string())?;
    if !library_source.starts_with(&package_dir) {
        return Err("library source must be inside the selected package copy".into());
    }
    if !work.join("Cargo.lock").exists() {
        runner.run("lockfile", &["generate-lockfile", "--offline"], &[])?;
    }
    if has_dependencies
        || options.package.is_some()
        || runner.cargo_features.features.is_some()
        || runner.cargo_features.no_default_features
    {
        // Check the resolved graph too: a declaration may be overridden by a patch.
        runner.run(
            "dependencies",
            &["metadata", "--offline", "--locked", "--format-version", "1"],
            &[],
        )?;
        let resolved: Value = read_json(&output.join("dependencies.stdout"))?;
        let resolved_packages = resolved["packages"]
            .as_array()
            .ok_or("invalid resolved Cargo metadata")?;
        for dependency in resolved_packages {
            if dependency["source"].is_null() {
                copied_path(
                    &dependency["manifest_path"],
                    &work,
                    "resolved local dependency",
                )?;
            } else if !is_registry_source(&dependency["source"]) {
                return Err("resolved dependencies must be registry packages or local packages inside the copied workspace".into());
            }
        }
    }
    let hir_path = output.join("hir.json");
    let methods_path = output.join("associated.json");
    let generic_path = output.join("generic.json");
    let mir_path = output.join("mir.json");
    let skipped_path = output.join("skipped.json");
    let mut analysis_env = vec![
        ("RU_CRATE_NAME", crate_name.clone()),
        ("RU_HIR_OUTPUT", hir_path.display().to_string()),
        ("RU_ASSOCIATED_OUTPUT", methods_path.display().to_string()),
        ("RU_GENERIC_OUTPUT", generic_path.display().to_string()),
        ("RU_MIR_OUTPUT", mir_path.display().to_string()),
        ("RU_SKIPPED_OUTPUT", skipped_path.display().to_string()),
    ];
    let uses_constant_seeds = matches!(
        algorithm,
        Algorithm::ConstantSeeding
            | Algorithm::Crossover
            | Algorithm::FixedTargetSelection
            | Algorithm::DynaMosa
    );
    if uses_constant_seeds {
        analysis_env.push(("RU_MIR_COMPARISON_CONSTANTS", "1".into()));
    }
    runner.run(
        "analysis",
        &["check", "--offline", "--locked", "--lib"],
        &analysis_env,
    )?;
    let hir: Value = read_json(&hir_path)?;
    let mir: Analysis = read_json(&mir_path)?;
    if !matches!(mir.schema_version, 1 | 2) || mir.name != crate_name {
        return Err("incompatible MIR analysis".into());
    }
    let bodies: BTreeMap<_, _> = mir.functions.iter().map(|f| (f.name.as_str(), f)).collect();
    let mut functions = Vec::new();
    let mut signatures = Signatures::new();
    let mut skipped = Vec::new();
    let driver_skips = read_driver_skips(&skipped_path, &crate_name)?;
    let driver_report_available = driver_skips.is_some();
    let mut skipped_items = driver_skips.unwrap_or_default();
    let mut structs = Structs::new();
    for callable in hir["callables"].as_array().ok_or("invalid HIR callables")? {
        let Some(init) = callable.get("StructInit") else {
            continue;
        };
        let Some(name) = init["return_type"]["Struct"]["name"].as_str() else {
            continue;
        };
        let source = init["src_file_path"]
            .as_str()
            .and_then(|path| Path::new(path).canonicalize().ok());
        let fields = init["params"].as_array().and_then(|params| {
            params
                .iter()
                .map(|field| {
                    let name = field["name"].as_str()?;
                    if !identifier(name) || name.contains("::") {
                        return None;
                    }
                    Some(Field {
                        name: name.into(),
                        ty: scalar_type(&field["ty"])?,
                    })
                })
                .collect::<Option<Vec<_>>>()
        });
        if init["is_public"] == true
            && !name.contains("::")
            && identifier(name)
            && source.as_ref() == Some(&library_source)
            && fields.is_some()
        {
            structs.insert(
                name.into(),
                StructDefinition {
                    fields: fields.unwrap(),
                },
            );
        } else {
            let reason = "only crate-root public scalar fields are supported";
            skipped.push(format!("struct {name}: {reason}"));
            skipped_items.push(engine_skip("struct", name, reason));
        }
    }
    for callable in hir["callables"].as_array().ok_or("invalid HIR callables")? {
        let Some(function) = callable.get("Function") else {
            continue;
        };
        let name = function["name"].as_str().ok_or("invalid function name")?;
        if mir.string_targets.contains(name) || mir.enum_targets.contains_key(name) {
            continue;
        }
        let params = function["params"]
            .as_array()
            .ok_or("invalid function parameters")?;
        let Some(body) = bodies.get(name) else {
            skipped_items.push(engine_skip("function", name, "no matching MIR body"));
            continue;
        };
        let parameters = params
            .iter()
            .map(|p| {
                if p["ty"] == json!({"Prim":{"Int":"I32"}}) {
                    Some(ValueType::I32)
                } else {
                    let name = p["ty"]["Struct"]["name"].as_str()?;
                    structs
                        .contains_key(name)
                        .then(|| ValueType::Struct(name.into()))
                }
            })
            .collect::<Option<Vec<_>>>();
        if parameters.is_none()
            || body.control_dependence.status != "complete"
            || name.contains("::")
            || name.split("::").any(|part| !identifier(part))
        {
            let reason = if parameters.is_none() {
                "unsupported parameter types"
            } else if body.control_dependence.status != "complete" {
                "incomplete MIR control dependence"
            } else if name.contains("::") {
                "module-qualified free functions require string parser mode"
            } else {
                "invalid identifier path"
            };
            skipped.push(name.to_owned());
            skipped_items.push(engine_skip("function", name, reason));
            continue;
        }
        let source = PathBuf::from(
            function["src_file_path"]
                .as_str()
                .ok_or("invalid source path")?,
        )
        .canonicalize()
        .map_err(|e| e.to_string())?;
        if !source.starts_with(&work) {
            return Err("analysis source is outside the crate copy".into());
        }
        let parameters = parameters.unwrap();
        let layout =
            scalar_layout(&parameters, &structs).ok_or("unsupported free-function layout")?;
        functions.push(Callable {
            name: name.into(),
            source,
            layout,
            method_chain: Vec::new(),
        });
        let output = match &function["return_type"] {
            Value::Null => Output::Unit,
            value if *value == json!({"Prim":{"Int":"I32"}}) => Output::Value(ValueType::I32),
            value if *value == json!({"Prim":"Bool"}) => Output::Value(ValueType::Bool),
            _ => Output::DiscardOnly,
        };
        signatures.insert(name.into(), Signature { parameters, output });
    }
    let round_trip_decoders: BTreeSet<_> = corpus
        .values()
        .flatten()
        .filter_map(seeding::ParserInput::round_trip_decoder)
        .collect();
    let mut generic_trace_ids = BTreeSet::new();
    for name in &mir.string_targets {
        let is_encoder = mir.cow_str_string_targets.contains(name);
        if is_encoder && !corpus.contains_key(name) {
            continue;
        }
        let body = bodies.get(name.as_str()).ok_or("missing parser MIR body")?;
        if body.control_dependence.status != "complete"
            || !rusty_unit_core::test_case::valid_path(name)
        {
            let reason = if body.control_dependence.status != "complete" {
                "incomplete MIR control dependence"
            } else {
                "invalid identifier path"
            };
            skipped.push(name.clone());
            skipped_items.push(engine_skip("string_target", name, reason));
            continue;
        }
        let source = Path::new(&body.src_file_path)
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if !source.starts_with(&work) {
            return Err("analysis source is outside the crate copy".into());
        }
        let layout = vec![ValueType::Str];
        let checked = corpus.get(name).is_some_and(|inputs| {
            inputs
                .iter()
                .any(|input| input.is_checked() && input.round_trip_decoder().is_none())
        });
        let duration_checked = corpus
            .get(name)
            .is_some_and(|inputs| inputs.iter().any(seeding::ParserInput::expects_duration));
        let text_checked = round_trip_decoders.contains(name.as_str())
            || corpus
                .get(name)
                .is_some_and(|inputs| inputs.iter().any(seeding::ParserInput::expects_text));
        if duration_checked && !mir.duration_result_string_targets.contains(name) {
            return Err(format!(
                "parser corpus target {name} must return Result<Duration, _> to check a duration"
            ));
        }
        if checked && !mir.result_string_targets.contains(name) {
            return Err(format!(
                "parser corpus target {name} must return a standard Result to use an expectation"
            ));
        }
        if text_checked && !mir.cow_str_result_string_targets.contains(name) {
            return Err(format!(
                "parser corpus target {name} must return Result<Cow<str>, _> to check text"
            ));
        }
        if is_encoder {
            generic_trace_ids.insert(body.trace_id);
        }
        signatures.insert(
            name.clone(),
            Signature {
                parameters: layout.clone(),
                output: if is_encoder {
                    Output::CowStr
                } else if duration_checked {
                    Output::ResultDuration
                } else if text_checked {
                    Output::ResultCowStr
                } else if checked {
                    Output::ResultStatus
                } else {
                    Output::DiscardOnly
                },
            },
        );
        functions.push(Callable {
            name: name.clone(),
            source,
            layout,
            method_chain: Vec::new(),
        });
    }
    for (name, signature) in mir.enum_targets.iter().chain(&mir.enum_method_targets) {
        let body = bodies
            .get(name.as_str())
            .ok_or("missing enum target MIR body")?;
        if body.control_dependence.status != "complete"
            || !rusty_unit_core::test_case::valid_path(name)
        {
            skipped_items.push(engine_skip(
                "function",
                name.as_str(),
                "incomplete MIR control dependence or invalid enum target path",
            ));
            continue;
        }
        let source = Path::new(&body.src_file_path)
            .canonicalize()
            .map_err(|error| error.to_string())?;
        if !source.starts_with(&work) {
            return Err("analysis source is outside the crate copy".into());
        }
        match (signature.parameters.as_slice(), &signature.output) {
            ([ValueType::UnitEnum(ty)], Output::CheckableEnum)
            | ([ValueType::UnitEnum(ty), ValueType::I32], Output::CheckableU8)
            | (
                [ValueType::UnitEnum(ty), ValueType::I32]
                | [ValueType::I32, ValueType::UnitEnum(ty)],
                Output::Unit | Output::DiscardOnly,
            ) if (1..=32).contains(&ty.variants.len()) => {}
            _ => return Err("invalid enum target signature".into()),
        }
        signatures.insert(name.clone(), signature.clone());
        functions.push(Callable {
            name: name.clone(),
            source,
            layout: signature.parameters.clone(),
            method_chain: Vec::new(),
        });
    }
    let mut generics = GenericSignatures::new();
    let mut generic_struct_keys = BTreeSet::new();
    if generic_path
        .try_exists()
        .map_err(|error| error.to_string())?
    {
        let catalog: generic::Catalog = read_json(&generic_path)?;
        if !(1..=generic::SCHEMA_VERSION).contains(&catalog.schema_version)
            || catalog.name != crate_name
            || (catalog.schema_version == 1
                && (!catalog.structs.is_empty() || !catalog.struct_consumers.is_empty()))
        {
            return Err("incompatible generic-call catalog".into());
        }
        for target in catalog.targets {
            let name = target.path;
            let source = Path::new(&target.src_file_path).canonicalize().ok();
            let body = bodies.get(name.as_str()).filter(|body| {
                body.control_dependence.status == "complete"
                    && body.src_file_path == target.src_file_path
            });
            let Some(body) =
                body.filter(|_| identifier(&name) && source.as_ref() == Some(&library_source))
            else {
                let reason = "unsupported source or MIR";
                skipped.push(format!("generic function {name}: {reason}"));
                skipped_items.push(engine_skip("generic_function", name, reason));
                continue;
            };
            if signatures.contains_key(&name) || !generic_trace_ids.insert(body.trace_id) {
                return Err("duplicate path or trace ID in generic-call catalog".into());
            }
            functions.push(Callable {
                name: name.clone(),
                source: library_source.clone(),
                layout: target.instantiation.signature.parameters.clone(),
                method_chain: Vec::new(),
            });
            generics.insert(name, target.instantiation);
        }
        for target in catalog.structs {
            let key = target.ty.rust_path();
            let source = Path::new(&target.src_file_path).canonicalize().ok();
            if !target.ty.valid_path() || source.as_ref() != Some(&library_source) {
                let reason = "unsupported path or source";
                skipped.push(format!("generic struct {key}: {reason}"));
                skipped_items.push(engine_skip("generic_struct", key, reason));
                continue;
            }
            if structs.insert(key.clone(), target.definition).is_some() {
                return Err("duplicate struct in generic-call catalog".into());
            }
            generic_struct_keys.insert(key);
        }
        for consumer in catalog.struct_consumers {
            let name = consumer.path;
            let source = Path::new(&consumer.src_file_path).canonicalize().ok();
            let body = bodies.get(name.as_str()).filter(|body| {
                body.control_dependence.status == "complete"
                    && body.src_file_path == consumer.src_file_path
            });
            let Some(layout) =
                scalar_layout(&consumer.signature.parameters, &structs).filter(|_| {
                    body.is_some()
                        && identifier(&name)
                        && source.as_ref() == Some(&library_source)
                        && consumer
                            .signature
                            .parameters
                            .iter()
                            .any(|ty| matches!(ty, ValueType::GenericStruct(_)))
                })
            else {
                let reason = "unsupported source, signature or MIR";
                skipped.push(format!("generic struct consumer {name}: {reason}"));
                skipped_items.push(engine_skip("generic_struct_consumer", name, reason));
                continue;
            };
            if generics.contains_key(&name)
                || signatures
                    .insert(name.clone(), consumer.signature)
                    .is_some()
            {
                return Err("duplicate consumer in generic-call catalog".into());
            }
            functions.push(Callable {
                name,
                source: library_source.clone(),
                layout,
                method_chain: Vec::new(),
            });
        }
    }
    let mut methods = MethodSignatures::new();
    if methods_path
        .try_exists()
        .map_err(|error| error.to_string())?
    {
        let catalog: Catalog = read_json(&methods_path)?;
        if !(1..=SCHEMA_VERSION).contains(&catalog.schema_version) || catalog.name != crate_name {
            return Err("incompatible associated-call catalog".into());
        }
        for method in catalog.methods {
            if catalog.schema_version == 1 && method.call.has_reference_parameters() {
                return Err("reference parameters require associated-call catalog v2".into());
            }
            if catalog.schema_version < 3 && method.call.generic_owner.is_some() {
                return Err("generic method owners require associated-call catalog v3".into());
            }
            let source = Path::new(&method.src_file_path).canonicalize().ok();
            let body = bodies.get(method.path.as_str()).filter(|body| {
                body.control_dependence.status == "complete"
                    && body.src_file_path == method.src_file_path
            });
            let Some(body) = body.filter(|_| {
                method.is_public
                    && structs.contains_key(&method.call.owner)
                    && source.as_ref() == Some(&library_source)
            }) else {
                let reason = "unsupported owner, visibility, source or MIR";
                skipped.push(format!("method {}: {reason}", method.path));
                skipped_items.push(engine_skip("method", method.path, reason));
                continue;
            };
            if method.call.generic_owner.is_some() {
                generic_trace_ids.insert(body.trace_id);
            }
            if methods.insert(method.path, method.call).is_some() {
                return Err("duplicate path in associated-call catalog".into());
            }
        }
    }
    let mut planned_owners = BTreeSet::new();
    for owner in structs.keys() {
        let Some(chain) = methods::plan(owner, &methods) else {
            if methods.values().any(|method| &method.owner == owner) {
                skipped_items.push(SkippedItem {
                    scope: SkipScope::MethodSequence,
                    ..engine_skip(
                        "method_sequence",
                        owner.as_str(),
                        "no supported constructor/read/update sequence",
                    )
                });
            }
            continue;
        };
        planned_owners.insert(owner);
        let layout = chain
            .iter()
            .flat_map(|call| &methods[call].signature.parameters)
            .filter(|ty| matches!(ty, ValueType::I32 | ValueType::Bool))
            .cloned()
            .collect();
        functions.push(Callable {
            name: chain[0].clone(),
            source: library_source.clone(),
            layout,
            method_chain: chain,
        });
    }
    let planned_methods: BTreeSet<_> = functions
        .iter()
        .flat_map(|target| &target.method_chain)
        .collect();
    for (path, method) in &methods {
        if !planned_methods.contains(path) && planned_owners.contains(&method.owner) {
            skipped_items.push(SkippedItem {
                scope: SkipScope::MethodSequence,
                ..engine_skip(
                    "method",
                    path.as_str(),
                    "not selected for the bounded sequence",
                )
            });
        }
    }
    let board_paths = if let Some(plan) = &board_plan {
        Some(
            [&plan.constructor, &plan.put, &plan.get]
                .into_iter()
                .chain(&plan.next_player)
                .collect::<Vec<_>>(),
        )
    } else {
        repeated_moves
            .as_ref()
            .map(|plan| vec![&plan.constructor, &plan.method])
    };
    if let Some(paths) = board_paths {
        let mut selected = Signatures::new();
        for path in &paths {
            let signature = mir
                .repeated_move_targets
                .get(*path)
                .ok_or_else(|| format!("unsupported repeated-move callable {path}"))?;
            if !bodies
                .get(path.as_str())
                .is_some_and(|body| body.control_dependence.status == "complete")
            {
                return Err(format!("repeated-move callable {path} lacks complete MIR"));
            }
            selected.insert((*path).clone(), signature.clone());
        }
        if let Some(plan) = &repeated_moves {
            for check in &plan.cases {
                TestCase::from_repeated_move(
                    &plan.constructor,
                    &plan.method,
                    check.clone(),
                    &selected,
                )?;
            }
            write_json(&output.join("repeated-move-checks.json"), plan)?;
        }
        if let Some((plan, cases)) = board_plan.as_ref().zip(board_cases.as_ref()) {
            for steps in cases {
                TestCase::from_board_sequence_with_players(
                    &plan.constructor,
                    &plan.put,
                    &plan.get,
                    plan.next_player.as_deref(),
                    steps.clone(),
                    &selected,
                )?;
            }
            write_json(&output.join("board-sequences.json"), plan)?;
        }
        let source = Path::new(&bodies[paths[1].as_str()].src_file_path)
            .canonicalize()
            .map_err(|error| error.to_string())?;
        functions = vec![Callable {
            name: paths[1].clone(),
            source,
            layout: Vec::new(),
            method_chain: if let Some(plan) = &repeated_moves {
                vec![
                    plan.constructor.clone(),
                    plan.method.clone(),
                    plan.method.clone(),
                ]
            } else {
                paths.into_iter().cloned().collect()
            },
        }];
        signatures = selected;
    }
    skipped_items.retain(|item| {
        if item.scope != SkipScope::Api {
            return true;
        }
        match item.kind.as_str() {
            "function" | "generic_function" | "generic_struct_consumer" => {
                !signatures.contains_key(&item.path) && !generics.contains_key(&item.path)
            }
            "struct" => {
                !structs.contains_key(&item.path)
                    && !generic_struct_keys.iter().any(|key| {
                        key.split_once("::<")
                            .is_some_and(|(path, _)| path == item.path)
                    })
            }
            "method" => !methods.contains_key(&item.path) && !signatures.contains_key(&item.path),
            _ => true,
        }
    });
    skipped_items.sort();
    skipped_items.dedup();
    let skip_report = SkipReport {
        schema_version: SKIP_REPORT_SCHEMA_VERSION,
        name: crate_name.clone(),
        driver_report_available,
        items: skipped_items,
    };
    write_json(&skipped_path, &skip_report)?;
    if functions.is_empty() {
        return Err(format!(
            "no supported free functions, generic instantiations or inherent method sequences ({}; details in {})",
            skip_report.summary(5),
            skipped_path.display()
        ));
    }
    functions.sort_by(|a, b| a.name.cmp(&b.name));
    for (name, inputs) in &mut corpus {
        let Some(index) = functions.iter().position(|target| {
            target.name == *name && target.layout.as_slice() == [ValueType::Str]
        }) else {
            return Err(format!(
                "parser corpus target {name} is not an eligible string parser"
            ));
        };
        if inputs.is_empty() {
            return Err(format!("parser corpus target {name} has no inputs"));
        }
        for decoder in inputs
            .iter()
            .filter_map(seeding::ParserInput::round_trip_decoder)
        {
            if signatures[name].output != Output::CowStr {
                return Err(format!(
                    "round-trip encoder {name} must accept a string literal and return Cow<str>"
                ));
            }
            if !signatures
                .get(decoder)
                .is_some_and(|signature| signature.output == Output::ResultCowStr)
            {
                return Err(format!(
                    "round-trip decoder {decoder} must be a selected string target returning Result<Cow<str>, _>"
                ));
            }
        }
        let visits = config
            .samples
            .saturating_sub(index)
            .div_ceil(functions.len());
        let checks = inputs.iter().filter(|input| input.is_checked()).count();
        if checks > visits {
            return Err(format!(
                "parser corpus target {name} needs {checks} checked visits but the sample budget provides {visits}"
            ));
        }
        inputs.sort_by_key(|input| !input.is_checked());
    }
    if options.parser_corpus.is_some() {
        write_json(&output.join("parser-corpus.json"), &json!(corpus))?;
    }
    let mut enum_checks = BTreeMap::new();
    for (name, checks) in &enum_method_corpus {
        let Some(index) = functions
            .iter()
            .position(|target| target.name == *name && mir.enum_method_targets.contains_key(name))
        else {
            return Err(format!(
                "enum method check target {name} is not an eligible enum method"
            ));
        };
        if checks.is_empty() {
            return Err(format!("enum method check target {name} has no checks"));
        }
        let visits = config
            .samples
            .saturating_sub(index)
            .div_ceil(functions.len());
        if checks.len() > visits {
            return Err(format!(
                "enum method check target {name} needs {} checked visits but the sample budget provides {visits}",
                checks.len()
            ));
        }
        let signature = &mir.enum_method_targets[name];
        let Some(ValueType::UnitEnum(ty)) = signature.parameters.first() else {
            return Err(format!("invalid enum method signature for {name}"));
        };
        let checked_inputs = checks
            .iter()
            .map(|check| {
                let variant = ty
                    .variants
                    .iter()
                    .position(|variant| variant == &check.variant)
                    .ok_or_else(|| {
                        format!("unknown variant {} for enum method {name}", check.variant)
                    })?;
                let inputs = match (&signature.output, check.argument, &check.expect) {
                    (Output::CheckableU8, Some(argument), EnumMethodExpectation::U8(_)) => {
                        vec![variant as i32, argument]
                    }
                    (Output::CheckableEnum, None, EnumMethodExpectation::Variant(expected))
                        if ty.variants.contains(expected) => vec![variant as i32],
                    (Output::CheckableEnum, None, EnumMethodExpectation::Variant(expected)) => {
                        return Err(format!("unknown expected variant {expected} for enum method {name}"));
                    }
                    _ => return Err(format!("enum method check for {name} does not match the argument and result types")),
                };
                Ok((inputs, &check.expect))
            })
            .collect::<Result<Vec<_>>>()?;
        enum_checks.insert(name.as_str(), checked_inputs);
    }
    if options.enum_method_checks.is_some() {
        write_json(&output.join("enum-method-checks.json"), &enum_method_corpus)?;
    }
    let mut originals = BTreeMap::new();
    for source in functions.iter().map(|f| &f.source).chain([&library_source]) {
        if !source.starts_with(&package_dir) {
            return Err("generated tests must be written inside the selected package copy".into());
        }
        let content = fs::read_to_string(source).map_err(|e| e.to_string())?;
        if content.contains("mod rusty_monitor") || content.contains("mod rusty_tests") {
            return Err("reserved module rusty_monitor or rusty_tests already exists".into());
        }
        originals.insert(source.clone(), content);
    }
    let runtime_dir = library_source.parent().ok_or("missing source directory")?;
    for (name, text) in [
        (
            "rusty_monitor.rs",
            include_str!("../../../compiler/driver/runtime/monitor.rs"),
        ),
        (
            "branch_distance.rs",
            include_str!("../../core/src/distance.rs"),
        ),
    ] {
        let file = runtime_dir.join(name);
        if file.exists() {
            return Err(format!(
                "reserved runtime file already exists: {}",
                file.display()
            ));
        }
        fs::write(file, text).map_err(|e| e.to_string())?;
    }
    let catalogs = ProgramCatalogs {
        signatures: &signatures,
        structs: &structs,
        methods: &methods,
        generics: &generics,
        generic_struct_keys: &generic_struct_keys,
    };
    let batch_context = BatchContext {
        originals: &originals,
        library: &library_source,
        crate_name: &crate_name,
        mir: &mir,
        selected: functions
            .iter()
            .flat_map(Callable::expected_calls)
            .map(String::as_str)
            .collect(),
        generic_ids: &generic_trace_ids,
    };
    let uses_selection = matches!(
        algorithm,
        Algorithm::FixedTargetSelection | Algorithm::DynaMosa
    );
    let mut dynamic = (algorithm == Algorithm::DynaMosa)
        .then(|| dynamosa::DynamicSearch::new(&mir, &batch_context.selected));
    let mut selection = selection::Selection::default();
    let mut selection_random = Random::new(config.seed ^ 0xD6E8_FEB8_6659_FD93);
    let mut evaluations: Option<evaluation::BatchEvaluation> = None;
    let mut generation = 0;
    let mut batch_start = 0;
    let batch_size = 8.max(functions.len() * 2);
    let mut search_deadline = None;
    let function_ids: BTreeMap<_, _> = mir
        .functions
        .iter()
        .map(|body| (body.name.as_str(), body.trace_id))
        .collect();
    let mut random = Random::new(config.seed);
    let mut candidates: Vec<Candidate> = Vec::with_capacity(config.samples);
    let mut programs: Vec<SavedProgram> = Vec::with_capacity(config.samples);
    let mut schema_version = 2;
    let mut rendered = BTreeMap::new();
    let seeds: Vec<_> = if uses_constant_seeds && mir.schema_version == 2 {
        functions
            .iter()
            .map(|target| {
                let constants = target
                    .expected_calls()
                    .iter()
                    .filter_map(|call| mir.comparison_constants.get(call))
                    .flatten()
                    .copied();
                seeding::ConstantSeeds::new(&target.layout, constants)
            })
            .collect()
    } else {
        Vec::new()
    };
    let callable_seeds: Vec<_> = if algorithm == Algorithm::CallableSeeding {
        functions
            .iter()
            .map(|target| {
                signatures.get(&target.name).and_then(|signature| {
                    seeding::CallableSeed::plan(signature, &structs, &methods)
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    // Operator draws must not shift the baseline's random stream.
    let mut factory_random = Random::new(config.seed ^ 0xD5F9_367C_A5E1_410B);
    let mut crossover_random = Random::new(config.seed ^ 0xAB8E_25C7_F643_D019);
    let mut enum_passes: Vec<_> = functions
        .iter()
        .map(|target| {
            (options.enum_sampling == EnumSampling::Distinct)
                .then(|| seeding::EnumPass::new(&target.layout))
                .flatten()
        })
        .collect();
    for (index, target) in functions.iter().cycle().take(config.samples).enumerate() {
        let id = index as u64 + 1;
        let target_index = index % functions.len();
        let visit = index / functions.len();
        let (string_argument, parser_expectation) = if target.layout.as_slice() == [ValueType::Str]
        {
            let (input, expected) = seeding::parser_input(
                corpus.get(&target.name).map(Vec::as_slice),
                config.seed,
                visit,
            );
            (Some(input), expected)
        } else {
            (None, None)
        };
        let enum_checks_for_target = enum_checks
            .get(target.name.as_str())
            .map_or(&[][..], Vec::as_slice);
        let enum_check = enum_checks_for_target.get(visit);
        let repeated_check = repeated_moves
            .as_ref()
            .map(|plan| (&plan.constructor, &plan.method, &plan.cases[visit]));
        let board_case = board_plan
            .as_ref()
            .zip(board_cases.as_ref().map(|cases| &cases[visit]));
        let enum_pass = &mut enum_passes[target_index];
        let can_edit = string_argument.is_none()
            && enum_check.is_none()
            && repeated_check.is_none()
            && board_case.is_none()
            && !enum_pass
                .as_ref()
                .is_some_and(seeding::EnumPass::has_remaining);
        let callable_seed = callable_seeds
            .get(target_index)
            .and_then(Option::as_ref)
            .filter(|_| visit % 2 == 0);
        let type_argument = generics.get(&target.name).map(|entry| entry.type_argument);
        let accepts = |proposal: &TestCase| {
            proposal
                .validate_with_catalogs(&signatures, &structs, &methods, &generics)
                .is_ok()
        };
        let crossed = if can_edit
            && algorithm == Algorithm::Crossover
            && visit >= enum_checks_for_target.len() + 2
        {
            let parent = index - functions.len();
            let donor = parent - functions.len();
            crossover::combine(
                &programs[parent].program,
                &programs[donor].program,
                &target.name,
                &mut crossover_random,
                accepts,
            )
            .map(|program| (program, candidates[parent].id, candidates[donor].id))
        } else {
            None
        };
        let donor_id = crossed.as_ref().map(|(_, _, donor)| *donor);
        let selected_offspring = can_edit
            .then(|| selection.parent(&target.name, (index - batch_start) / functions.len()))
            .flatten()
            .and_then(|parent_id| {
                let mut program = programs[(parent_id - 1) as usize].program.clone();
                if program.statements.len() > 256 {
                    return None;
                }
                mutation::change_scalar(&mut program, &mut selection_random)?;
                accepts(&program).then_some((program, parent_id))
            });
        let parent_index = if can_edit
            && visit > enum_checks_for_target.len()
            && matches!(
                algorithm,
                Algorithm::ScalarMutation | Algorithm::StructuralMutation
            ) {
            index.checked_sub(functions.len())
        } else {
            None
        };
        let (program, arguments, parent_id) = if let Some((plan, steps)) = board_case {
            let program = TestCase::from_board_sequence_with_players(
                &plan.constructor,
                &plan.put,
                &plan.get,
                plan.next_player.as_deref(),
                steps.clone(),
                &signatures,
            )?;
            let inputs = steps
                .iter()
                .filter_map(BoardStep::position)
                .flat_map(|(row, column)| [i32::from(row), i32::from(column)])
                .collect();
            (program, inputs, None)
        } else if let Some((constructor, method, check)) = repeated_check {
            let program =
                TestCase::from_repeated_move(constructor, method, check.clone(), &signatures)?;
            (
                program,
                vec![i32::from(check.row), i32::from(check.column)],
                None,
            )
        } else if let Some(input) = string_argument {
            let program = match parser_expectation {
                Some(seeding::ParserExpectation::Result(expected)) => {
                    TestCase::from_checked_string_input(
                        &target.name,
                        input.into(),
                        *expected,
                        &signatures,
                    )?
                }
                Some(seeding::ParserExpectation::Text { text }) => {
                    TestCase::from_checked_text_input(
                        &target.name,
                        input.into(),
                        text.clone(),
                        &signatures,
                    )?
                }
                Some(seeding::ParserExpectation::RoundTrip { round_trip }) => {
                    TestCase::from_text_round_trip(
                        &target.name,
                        round_trip,
                        input.into(),
                        &signatures,
                    )?
                }
                None => TestCase::from_string_input(&target.name, input.into(), &signatures)?,
            };
            (program, Vec::new(), None)
        } else if let Some((inputs, expected)) = enum_check {
            if let Some(pass) = enum_pass {
                pass.record(inputs);
            }
            let program = match expected {
                EnumMethodExpectation::U8(expected) => TestCase::from_checked_enum_method(
                    &target.name,
                    inputs,
                    *expected,
                    &signatures,
                )?,
                EnumMethodExpectation::Variant(expected) => TestCase::from_checked_enum_transition(
                    &target.name,
                    inputs,
                    expected,
                    &signatures,
                )?,
            };
            (program, inputs.clone(), None)
        } else if let Some(parent_index) = parent_index {
            let parent = &candidates[parent_index];
            let parent_program = &programs[parent_index].program;
            if algorithm == Algorithm::StructuralMutation {
                let first_unchecked = target_index + enum_checks_for_target.len() * functions.len();
                let fragment = &programs[first_unchecked].program;
                let changed =
                    mutation::change_structure(parent_program, fragment, &mut random, |proposal| {
                        proposal
                            .statements
                            .iter()
                            .filter_map(Statement::call_path)
                            .any(|path| path == target.name)
                            && accepts(proposal)
                    });
                if let Some(program) = changed {
                    let arguments = mutation::scalar_slots(&program);
                    (program, arguments, Some(parent.id))
                } else {
                    (parent_program.clone(), parent.arguments.clone(), None)
                }
            } else {
                let mut program = parent_program.clone();
                let mut arguments = parent.arguments.clone();
                let parent_id = if let Some((slot, value)) =
                    mutation::change_scalar(&mut program, &mut random)
                {
                    *arguments
                        .get_mut(slot)
                        .ok_or("mutated literal has no corresponding seed slot")? = value;
                    Some(parent.id)
                } else {
                    None
                };
                (program, arguments, parent_id)
            }
        } else {
            // Consume the same baseline draws even when crossover succeeds.
            let mut arguments: Vec<_> = target.layout.iter().map(|ty| random.scalar(ty)).collect();
            if let Some(pass) = enum_pass {
                pass.apply(&mut arguments);
            }
            if let Some(seeds) = seeds.get(target_index) {
                seeds.apply(visit, &mut arguments);
            }
            if let Some((program, parent)) = crossed
                .map(|(program, parent, _)| (program, parent))
                .or(selected_offspring)
            {
                let arguments = mutation::scalar_slots(&program);
                (program, arguments, Some(parent))
            } else {
                let program = if let Some(seed) = callable_seed {
                    seed.apply(&mut arguments, &mut factory_random);
                    TestCase::from_factory_inputs(
                        &target.name,
                        &arguments,
                        &signatures,
                        &structs,
                        &methods,
                        seed.factory,
                    )?
                } else if type_argument.is_some() {
                    TestCase::from_generic_inputs(&target.name, &arguments, &generics)?
                } else if target.method_chain.is_empty() {
                    TestCase::from_inputs(&target.name, &arguments, &signatures, &structs)?
                } else {
                    methods::program(&target.method_chain, &arguments, &methods)?
                };
                (program, arguments, None)
            }
        };
        schema_version = schema_version.max(program.schema_version);
        // Validate every program after editing, before recording it or using
        // it as a parent. Execution and archive replay use the same Rust text.
        rendered.insert(
            id,
            program.render_with_catalogs(&signatures, &structs, &methods, &generics)?,
        );
        let round_trip_decoder = match parser_expectation {
            Some(seeding::ParserExpectation::RoundTrip { round_trip }) => Some(round_trip.clone()),
            _ => None,
        };
        let call_sequence = if let Some((plan, steps)) = board_case {
            plan.call_sequence(steps)
        } else if let Some(decoder) = &round_trip_decoder {
            vec![target.name.clone(), decoder.clone()]
        } else if donor_id.is_some()
            || callable_seed.is_some()
            || (algorithm == Algorithm::StructuralMutation && !target.method_chain.is_empty())
        {
            program
                .statements
                .iter()
                .filter_map(Statement::call_path)
                .map(std::borrow::Cow::into_owned)
                .collect()
        } else {
            target.method_chain.clone()
        };
        programs.push(SavedProgram { id, program });
        let (expected_u8, mut expected_variant) = match enum_check.map(|(_, expected)| expected) {
            Some(EnumMethodExpectation::U8(value)) => (Some(*value), None),
            Some(EnumMethodExpectation::Variant(variant)) => (None, Some(variant.clone())),
            None => (None, None),
        };
        if let Some((_, _, check)) = repeated_check {
            expected_variant = Some(check.error_variant.clone());
        }
        let (expected_result, expected_text) = match parser_expectation {
            Some(seeding::ParserExpectation::Result(value)) => (Some(*value), None),
            Some(seeding::ParserExpectation::Text { text }) => (None, Some(text.clone())),
            _ => (None, None),
        };
        candidates.push(Candidate {
            id,
            function: target.name.clone(),
            arguments,
            string_argument: string_argument.map(str::to_owned),
            expected_result,
            expected_text,
            round_trip_decoder,
            expected_u8,
            expected_variant,
            board_steps: board_case.map(|(_, steps)| steps.clone()),
            source: target
                .source
                .strip_prefix(&work)
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            call_sequence,
            type_argument,
            parent_id,
            donor_id,
        });
        if uses_selection && (index + 1 - batch_start == batch_size || index + 1 == config.samples)
        {
            generation += 1;
            let dir = output.join("generations").join(generation.to_string());
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let batch_candidates = &candidates[batch_start..];
            let batch_programs = &programs[batch_start..];
            catalogs.write(&dir, schema_version, batch_programs)?;
            let deadline = *search_deadline.get_or_insert_with(|| Instant::now() + runner.timeout);
            let report = batch_context.evaluate(
                &mut runner,
                &dir,
                batch_candidates,
                &rendered,
                Some(deadline),
            )?;
            let activation = dynamic.as_mut().map(|dynamic| {
                let before = dynamic.active().clone();
                dynamic.update(batch_programs, &report);
                json!({"before": before, "after": dynamic.active()})
            });
            let ranking = selection.update(
                &functions,
                &function_ids,
                batch_candidates,
                batch_programs,
                &report,
                dynamic.as_ref().map(dynamosa::DynamicSearch::active),
            );
            let mut ranking = json!({"schema_version": 1, "targets": ranking});
            if let Some(activation) = activation {
                ranking["schema_version"] = json!(dynamosa::goal_schema_version(&report));
                ranking["activation"] = activation;
            }
            write_json(&dir.join("selection.json"), &ranking)?;
            if let Some(previous) = &mut evaluations {
                previous.cases.extend(report.cases);
            } else {
                evaluations = Some(report);
            }
            batch_start = index + 1;
        }
    }
    catalogs.write(&output, schema_version, &programs)?;
    let evaluations = if let Some(report) = evaluations {
        report.write(&output)?;
        report
    } else {
        batch_context.evaluate(&mut runner, &output, &candidates, &rendered, None)?
    };
    let mut archive_ids = dynamic
        .as_ref()
        .map_or_else(BTreeSet::new, dynamosa::DynamicSearch::representatives);
    for (candidate, case) in candidates.iter().zip(&evaluations.cases) {
        if candidate.has_expectation() {
            if case.outcome != evaluation::CaseOutcome::Passed {
                if candidate.board_steps.is_some() {
                    return Err(format!(
                        "board sequence case_{} did not pass; inspect {}",
                        candidate.id,
                        output.join("evaluations.json").display()
                    ));
                }
                if let Some(expected) = candidate.expected_u8 {
                    return Err(format!(
                        "enum method check for {} did not pass (expected {expected}_u8, case_{}); inspect {}",
                        candidate.function,
                        candidate.id,
                        output.join("evaluations.json").display()
                    ));
                }
                if let Some(expected) = &candidate.expected_variant {
                    return Err(format!(
                        "enum method check for {} did not pass (expected variant {expected}, case_{}); inspect {}",
                        candidate.function,
                        candidate.id,
                        output.join("evaluations.json").display()
                    ));
                }
                let expected = if let Some(decoder) = &candidate.round_trip_decoder {
                    format!("round trip through {decoder}")
                } else if let Some(text) = &candidate.expected_text {
                    format!("text {text:?}")
                } else {
                    format!(
                        "{:?}",
                        candidate.expected_result.expect("checked candidate")
                    )
                };
                return Err(format!(
                    "parser check for {} with input {:?} did not pass (expected {expected}, case_{}); inspect {}",
                    candidate.function,
                    candidate.string_argument.as_deref().unwrap_or_default(),
                    candidate.id,
                    output.join("evaluations.json").display(),
                ));
            }
            archive_ids.insert(candidate.id);
        }
    }
    let mut covered: BTreeSet<_> = evaluations
        .cases
        .iter()
        .filter(|case| archive_ids.contains(&case.id))
        .flat_map(|case| case.covered_blocks.iter().copied())
        .collect();
    // Keep block coverage comparable across modes, including blocks that have
    // no supported dynamic branch goal.
    for (candidate, case) in candidates.iter().zip(&evaluations.cases) {
        let visited = &case.covered_blocks;
        if visited.iter().any(|goal| !covered.contains(goal)) {
            covered.extend(visited.iter().copied());
            archive_ids.insert(candidate.id);
        }
    }
    let archive: Vec<_> = candidates
        .iter()
        .filter(|candidate| archive_ids.contains(&candidate.id))
        .cloned()
        .collect();
    write_tests(
        &originals,
        &work,
        &archive,
        &rendered,
        TestOutput::Archive {
            runner: &runner,
            edition,
        },
    )?;
    // These files were exclusively created by this run after collision checks.
    fs::remove_file(runtime_dir.join("rusty_monitor.rs")).map_err(|e| e.to_string())?;
    fs::remove_file(runtime_dir.join("branch_distance.rs")).map_err(|e| e.to_string())?;
    runner.run(
        "verification",
        &[
            "test",
            "--offline",
            "--locked",
            "--lib",
            "--",
            "rusty_tests::case_",
        ],
        &[],
    )?;
    write_archive_manifest(&runner, &archive)?;
    let by_function = evaluation::coverage_by_function(&mir, &batch_context.selected, &covered);
    write_json(
        &output.join("coverage-by-function.json"),
        &json!({
            "schema_version": 1,
            "enum_sampling": options.enum_sampling,
            "functions": by_function,
        }),
    )?;
    if let Some(dynamic) = dynamic {
        write_json(
            &output.join("branch-archive.json"),
            &dynamic.report(&evaluations),
        )?;
    }
    let passed = evaluations
        .cases
        .iter()
        .filter(|case| case.outcome == evaluation::CaseOutcome::Passed)
        .count();
    let summary = Summary {
        schema_version,
        algorithm: algorithm.name(),
        seed: config.seed,
        toolchain: toolchain().into(),
        candidates,
        archive,
        passed,
        failed: evaluations.cases.len() - passed,
        covered_blocks: covered.len(),
        total_blocks: evaluations.total_blocks,
        skipped,
    };
    fs::write(
        output.join("summary.json"),
        serde_json::to_vec_pretty(&summary).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(summary)
}

struct ProgramCatalogs<'a> {
    signatures: &'a Signatures,
    structs: &'a Structs,
    methods: &'a MethodSignatures,
    generics: &'a GenericSignatures,
    generic_struct_keys: &'a BTreeSet<String>,
}

impl ProgramCatalogs<'_> {
    fn write(&self, output: &Path, schema_version: u32, programs: &[SavedProgram]) -> Result<()> {
        let statements = || programs.iter().flat_map(|case| &case.program.statements);
        let compatible_structs: BTreeMap<_, _> = self
            .structs
            .iter()
            .filter(|(key, _)| schema_version >= 6 || !self.generic_struct_keys.contains(*key))
            .collect();
        let compatible_signatures: BTreeMap<_, _> = self
            .signatures
            .iter()
            .filter(|(_, signature)| {
                (schema_version >= 9 || signature.output != Output::ResultStatus)
                    && (schema_version >= 10 || signature.output != Output::ResultDuration)
                    && (schema_version >= 12 || signature.output != Output::CheckableU8)
                    && (schema_version >= 14 || signature.output != Output::CowStr)
                    && (schema_version >= 15
                        || !matches!(
                            signature.output,
                            Output::MoveConstructor { .. } | Output::MoveMethod { .. }
                        ))
                    && (schema_version >= 16
                        || !matches!(signature.output, Output::BoardRead { .. }))
                    && (schema_version >= 17
                        || !matches!(signature.output, Output::BoardPlayer { .. }))
                    && (schema_version >= 13
                        || !matches!(
                            signature.output,
                            Output::CheckableEnum | Output::ResultCowStr
                        ))
                    && signature.parameters.iter().all(|ty| match ty {
                        ValueType::GenericStruct(_) => schema_version >= 6,
                        ValueType::Str => schema_version >= 8,
                        ValueType::UnitEnum(_) => schema_version >= 11,
                        _ => true,
                    })
            })
            .collect();
        let mut ir = json!({
            "schema_version": schema_version, "signatures": compatible_signatures,
            "structs": compatible_structs, "cases": programs
        });
        if statements().any(|statement| {
            matches!(
                statement,
                Statement::AssociatedCall { .. } | Statement::GenericAssociatedCall { .. }
            )
        }) {
            let compatible: BTreeMap<_, _> = self
                .methods
                .iter()
                .filter(|(_, method)| {
                    (schema_version >= 4 || !method.has_reference_parameters())
                        && (schema_version >= 7 || method.generic_owner.is_none())
                })
                .collect();
            ir["methods"] = json!(compatible);
        }
        if statements().any(|statement| matches!(statement, Statement::GenericCall { .. })) {
            ir["generics"] = json!(self.generics);
        }
        write_json(&output.join("test-cases.json"), &ir)
    }
}

struct BatchContext<'a> {
    originals: &'a BTreeMap<PathBuf, String>,
    library: &'a Path,
    crate_name: &'a str,
    mir: &'a Analysis,
    selected: BTreeSet<&'a str>,
    generic_ids: &'a BTreeSet<u64>,
}

impl BatchContext<'_> {
    fn evaluate(
        &self,
        runner: &mut Runner,
        output: &Path,
        candidates: &[Candidate],
        rendered: &BTreeMap<u64, String>,
        deadline: Option<Instant>,
    ) -> Result<evaluation::BatchEvaluation> {
        write_tests(
            self.originals,
            &runner.root,
            candidates,
            rendered,
            TestOutput::Instrumented {
                library: self.library,
            },
        )?;
        let target = (output != runner.output).then(|| runner.output.join("target-generations"));
        let timeout = deadline.map_or(runner.timeout, |deadline| {
            deadline.saturating_duration_since(Instant::now())
        });
        let execution = runner.execute_in(
            "execution",
            &[
                "test",
                "--offline",
                "--locked",
                "--lib",
                "--message-format=json",
                "--",
                "rusty_tests::case_",
                "--format=json",
                "-Z",
                "unstable-options",
                "--test-threads=1",
            ],
            &[
                ("RU_CRATE_NAME", self.crate_name.into()),
                ("RU_INSTRUMENT", "1".into()),
                (
                    "RU_TRACE_FILE",
                    output.join("traces.txt").display().to_string(),
                ),
            ],
            output,
            target.as_deref(),
            timeout,
        );
        let report = evaluation::evaluate(
            output,
            candidates,
            self.mir,
            &self.selected,
            self.generic_ids,
            execution,
        );
        report.write(output)?;
        if let Some(error) = &report.error {
            return Err(error.clone());
        }
        Ok(report)
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    fs::write(
        path,
        serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn write_archive_manifest(runner: &Runner, archive: &[Candidate]) -> Result<()> {
    #[derive(Default, Serialize)]
    struct ModuleCases {
        behavior_checks: Vec<u64>,
        coverage_only: Vec<u64>,
    }

    let mut modules = BTreeMap::<&str, ModuleCases>::new();
    for case in archive {
        let cases = modules.entry(&case.source).or_default();
        if case.has_expectation() {
            cases.behavior_checks.push(case.id);
        } else {
            cases.coverage_only.push(case.id);
        }
    }
    let package = runner.selected.as_ref().ok_or("missing selected package")?;
    let manifest = package
        .manifest
        .strip_prefix(&runner.root)
        .map_err(|error| error.to_string())?;
    write_json(
        &runner.output.join("archive-import.json"),
        &json!({
            "schema_version": 1,
            "package": package.name,
            "manifest": manifest,
            "toolchain": toolchain(),
            "features": runner.cargo_features.features,
            "no_default_features": runner.cargo_features.no_default_features,
            "modules": modules,
        }),
    )
}

fn scalar_type(value: &Value) -> Option<ValueType> {
    if *value == json!({"Prim":{"Int":"I32"}}) {
        Some(ValueType::I32)
    } else if *value == json!({"Prim":"Bool"}) {
        Some(ValueType::Bool)
    } else {
        None
    }
}

fn scalar_layout(parameters: &[ValueType], structs: &Structs) -> Option<Vec<ValueType>> {
    let mut slots = Vec::new();
    for parameter in parameters {
        if let Some(key) = parameter.owned_struct_key() {
            for field in &structs.get(key.as_ref())?.fields {
                if !matches!(field.ty, ValueType::I32 | ValueType::Bool) {
                    return None;
                }
                slots.push(field.ty.clone());
            }
        } else if matches!(parameter, ValueType::I32 | ValueType::Bool) {
            slots.push(parameter.clone());
        } else {
            return None;
        }
    }
    Some(slots)
}

fn identifier(text: &str) -> bool {
    !text.contains("::") && rusty_unit_core::test_case::valid_path(text)
}

enum TestOutput<'a> {
    Instrumented {
        library: &'a Path,
    },
    Archive {
        runner: &'a Runner,
        edition: &'a str,
    },
}

fn write_tests(
    originals: &BTreeMap<PathBuf, String>,
    root: &Path,
    cases: &[Candidate],
    rendered: &BTreeMap<u64, String>,
    output: TestOutput<'_>,
) -> Result<()> {
    let instrumented = matches!(output, TestOutput::Instrumented { .. });
    for (file, original) in originals {
        let mut text = original.clone();
        if matches!(&output, TestOutput::Instrumented { library } if file.as_path() == *library) {
            text.push_str("\nmod rusty_monitor;\n");
        }
        let local: Vec<_> = cases
            .iter()
            .filter(|case| root.join(&case.source) == *file)
            .collect();
        if !local.is_empty() {
            let mut module = String::from("#[cfg(test)] mod rusty_tests {\n");
            for case in local {
                module.push_str(&format!("#[test] fn case_{}() {{", case.id));
                if instrumented {
                    module.push_str(&format!("crate::rusty_monitor::set_test_id({});", case.id));
                }
                module.push_str(&rendered[&case.id]);
                module.push_str("}\n");
            }
            module.push_str("}\n");
            if let TestOutput::Archive { runner, edition } = &output {
                let source = file.strip_prefix(root).map_err(|e| e.to_string())?;
                module = runner.format_archive(source, edition, &module)?;
            }
            text.push('\n');
            text.push_str(&module);
        }
        fs::write(file, text).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn is_registry_source(source: &Value) -> bool {
    source
        .as_str()
        .is_some_and(|source| source.starts_with("registry+"))
}

fn copied_path(value: &Value, root: &Path, label: &str) -> Result<PathBuf> {
    let path = value
        .as_str()
        .ok_or_else(|| format!("missing {label} path"))?;
    let path = Path::new(path)
        .canonicalize()
        .map_err(|error| format!("{label} {path}: {error}"))?;
    if !path.starts_with(root) {
        return Err(format!(
            "{label} must be inside the copied workspace: {}",
            path.display()
        ));
    }
    Ok(path)
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir(to).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(from).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if ["target", ".git", ".vscode"]
            .iter()
            .any(|name| entry.file_name() == *name)
        {
            continue;
        }
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_symlink() {
            return Err("symlinks are not supported in the initial crate copier".into());
        }
        if kind.is_dir() {
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        } else if kind.is_file() {
            fs::copy(entry.path(), to.join(entry.file_name())).map_err(|e| e.to_string())?;
        } else {
            return Err("special files are not supported".into());
        }
    }
    Ok(())
}

enum StageError {
    Io(String),
    Timeout(String),
}

impl StageError {
    fn message(self) -> String {
        match self {
            Self::Io(message) | Self::Timeout(message) => message,
        }
    }
}

impl From<std::io::Error> for StageError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

struct Runner {
    root: PathBuf,
    output: PathBuf,
    driver: PathBuf,
    cargo_features: CargoFeatures,
    selected: Option<SelectedPackage>,
    timeout: Duration,
    stage: usize,
}
struct SelectedPackage {
    name: String,
    manifest: PathBuf,
}

impl Runner {
    fn format_archive(&self, source: &Path, edition: &str, module: &str) -> Result<String> {
        let file = self.output.join("generated-tests").join(source);
        fs::create_dir_all(file.parent().ok_or("missing generated-test directory")?)
            .map_err(|e| e.to_string())?;
        fs::write(&file, module).map_err(|e| e.to_string())?;
        let diagnostics = self.output.join("formatting.stderr");
        let mut command = Command::new("rustfmt");
        command
            .args(["--edition", edition, "--config", "skip_children=true"])
            .arg(&file)
            .current_dir(&self.output)
            .env("RUSTUP_TOOLCHAIN", toolchain())
            .stdout(Stdio::null())
            .stderr(File::create(&diagnostics).map_err(|e| e.to_string())?);
        let status = run_process(&mut command, self.timeout, || {
            StageError::Timeout(format!(
                "rustfmt timed out; inspect {}",
                diagnostics.display()
            ))
        })
        .map_err(|e| format!("cannot format generated tests: {}", e.message()))?;
        if !status.success() {
            return Err(format!("rustfmt failed; inspect {}", diagnostics.display()));
        }
        fs::read_to_string(file).map_err(|e| e.to_string())
    }

    fn run(&mut self, label: &str, args: &[&str], env: &[(&str, String)]) -> Result<()> {
        if self
            .execute(label, args, env)
            .map_err(StageError::message)?
            .success()
        {
            Ok(())
        } else {
            Err(format!(
                "{label} failed; inspect {}",
                self.output.join(format!("{label}.stderr")).display()
            ))
        }
    }
    fn execute(
        &mut self,
        label: &str,
        args: &[&str],
        env: &[(&str, String)],
    ) -> std::result::Result<ExitStatus, StageError> {
        self.execute_in(label, args, env, &self.output.clone(), None, self.timeout)
    }

    fn execute_in(
        &mut self,
        label: &str,
        args: &[&str],
        env: &[(&str, String)],
        output: &Path,
        target: Option<&Path>,
        timeout: Duration,
    ) -> std::result::Result<ExitStatus, StageError> {
        let timeout_error = || {
            StageError::Timeout(format!(
                "{label} exceeded its process timeout; run retained at {}",
                output.display()
            ))
        };
        if timeout.is_zero() {
            return Err(timeout_error());
        }
        self.stage += 1;
        let stage_target = self.output.join(format!("target-{}", self.stage));
        let mut command = Command::new("cargo");
        let (subcommand, arguments) = args.split_first().expect("Cargo subcommand required");
        command.arg(subcommand);
        command.env_remove("RU_PACKAGE_DIR");
        if let Some(selected) = &self.selected {
            command.arg("--manifest-path").arg(&selected.manifest);
            if matches!(*subcommand, "check" | "test") {
                command.args(["--package", &selected.name]);
                command.env(
                    "RU_PACKAGE_DIR",
                    selected.manifest.parent().expect("package directory"),
                );
            }
        }
        if matches!(*subcommand, "check" | "test")
            || (*subcommand == "metadata" && !arguments.contains(&"--no-deps"))
        {
            if self.cargo_features.no_default_features {
                command.arg("--no-default-features");
            }
            if let Some(features) = &self.cargo_features.features {
                command.args(["--features", features]);
            }
        }
        command
            .args(arguments)
            .current_dir(&self.root)
            .env("RUSTUP_TOOLCHAIN", toolchain())
            .env("CARGO_TARGET_DIR", target.unwrap_or(&stage_target))
            .env("RUSTC_WRAPPER", "")
            .env("RUSTC_WORKSPACE_WRAPPER", &self.driver)
            .env_remove("RUSTC")
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .env_remove("RU_HIR_OUTPUT")
            .env_remove("RU_HIR_REPORT")
            .env_remove("RU_ASSOCIATED_OUTPUT")
            .env_remove("RU_GENERIC_OUTPUT")
            .env_remove("RU_SKIPPED_OUTPUT")
            .env_remove("RU_MIR_OUTPUT")
            .env_remove("RU_MIR_COMPARISON_CONSTANTS")
            .env_remove("RU_INSTRUMENT")
            .env_remove("RU_CRATE_NAME")
            .env_remove("RU_TRACE_FILE")
            .stdout(Stdio::from(File::create(
                output.join(format!("{label}.stdout")),
            )?))
            .stderr(Stdio::from(File::create(
                output.join(format!("{label}.stderr")),
            )?));
        for (key, value) in env {
            command.env(key, value);
        }
        run_process(&mut command, timeout, timeout_error)
    }
}

fn run_process(
    command: &mut Command,
    timeout: Duration,
    timeout_error: impl Fn() -> StageError,
) -> std::result::Result<ExitStatus, StageError> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(not(unix))]
    return Err(StageError::Io(
        "process-group timeouts currently require macOS or Linux".into(),
    ));
    let mut child = command.spawn()?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if started.elapsed() >= timeout {
            #[cfg(unix)]
            unsafe {
                unsafe extern "C" {
                    fn kill(pid: i32, signal: i32) -> i32;
                }
                // This group was created exclusively for this child, never a user shell.
                kill(-(child.id() as i32), 9);
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(timeout_error());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn engine_skip(kind: &str, path: impl Into<String>, reason: &str) -> SkippedItem {
    SkippedItem {
        scope: SkipScope::Api,
        stage: "engine".into(),
        kind: kind.into(),
        path: path.into(),
        reason: reason.into(),
    }
}

fn read_driver_skips(path: &Path, crate_name: &str) -> Result<Option<Vec<SkippedItem>>> {
    if !path.try_exists().map_err(|error| error.to_string())? {
        return Ok(None);
    }
    let report: SkipReport = read_json(path)?;
    if report.schema_version != SKIP_REPORT_SCHEMA_VERSION || report.name != crate_name {
        return Err("incompatible skipped-API report".into());
    }
    Ok(Some(report.items))
}
