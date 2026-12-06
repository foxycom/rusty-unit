use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Result, read_json};

#[derive(Deserialize)]
struct ArchiveManifest {
    schema_version: u32,
    package: String,
    manifest: PathBuf,
    toolchain: String,
    features: Option<String>,
    no_default_features: bool,
    modules: BTreeMap<PathBuf, ModuleCases>,
}

#[derive(Deserialize)]
struct ModuleCases {
    behavior_checks: Vec<u64>,
    coverage_only: Vec<u64>,
}

#[derive(Serialize)]
pub struct ImportPreview {
    modules: Vec<ModulePreview>,
    replay: Vec<String>,
}

#[derive(Serialize)]
struct ModulePreview {
    generated: PathBuf,
    destination: PathBuf,
    behavior_checks: usize,
    coverage_only: usize,
    existing_test_module: bool,
}

/// Validate the verified archive's file mappings without writing or starting Cargo.
pub fn preview_archive_import(archive: &Path, workspace: &Path) -> Result<ImportPreview> {
    let archive = archive.canonicalize().map_err(|error| error.to_string())?;
    let workspace = workspace
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let manifest: ArchiveManifest =
        read_json(&existing_file(&archive, Path::new("archive-import.json"))?)?;
    if manifest.schema_version != 1 {
        return Err(format!(
            "unsupported archive import schema {}",
            manifest.schema_version
        ));
    }
    let cargo_manifest = existing_file(&workspace, &manifest.manifest)?;
    let mut modules = Vec::new();
    for (path, cases) in manifest.modules {
        let destination = existing_file(&workspace, &path)?;
        let generated = existing_file(&archive, &Path::new("generated-tests").join(&path))?;
        if !generated.starts_with(archive.join("generated-tests")) {
            return Err(format!(
                "archive module resolves outside generated-tests: {}",
                path.display()
            ));
        }
        if destination == generated {
            return Err(format!(
                "archive module is its own destination: {}",
                destination.display()
            ));
        }
        let contents = fs::read_to_string(&destination)
            .map_err(|error| format!("{}: {error}", destination.display()))?;
        modules.push(ModulePreview {
            generated,
            destination,
            behavior_checks: cases.behavior_checks.len(),
            coverage_only: cases.coverage_only.len(),
            existing_test_module: has_test_module(&contents),
        });
    }
    let manifest_path = cargo_manifest
        .to_str()
        .ok_or("Cargo manifest path is not UTF-8")?;
    let mut replay = vec![
        "cargo".into(),
        format!("+{}", manifest.toolchain),
        "test".into(),
        "--offline".into(),
        "--locked".into(),
        "--manifest-path".into(),
        manifest_path.into(),
        "--package".into(),
        manifest.package,
        "--lib".into(),
    ];
    if manifest.no_default_features {
        replay.push("--no-default-features".into());
    }
    if let Some(features) = manifest.features {
        replay.extend(["--features".into(), features]);
    }
    replay.extend(["--".into(), "rusty_tests::case_".into()]);
    Ok(ImportPreview { modules, replay })
}

/// Return an append-only Git-compatible patch without modifying the workspace.
pub fn preview_archive_patch(archive: &Path, workspace: &Path) -> Result<String> {
    let workspace = workspace
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let preview = preview_archive_import(archive, &workspace)?;
    let mut patch = String::new();
    let mut destinations = std::collections::BTreeSet::new();
    for module in preview.modules {
        let destination = &module.destination;
        if !destinations.insert(destination.clone()) {
            return Err(format!(
                "duplicate import destination: {}",
                destination.display()
            ));
        }
        let contents = fs::read_to_string(destination).map_err(|error| error.to_string())?;
        if has_test_module(&contents) {
            return Err(format!(
                "existing rusty_tests module in {}",
                destination.display()
            ));
        }
        let generated = fs::read_to_string(module.generated).map_err(|error| error.to_string())?;
        let path = destination
            .strip_prefix(&workspace)
            .map_err(|error| error.to_string())?;
        let path = path
            .to_str()
            .ok_or("import destination path is not UTF-8")?;
        patch.push_str(&format!(
            "--- {}\n+++ {}\n",
            patch_path('a', path),
            patch_path('b', path)
        ));
        let lines = contents.lines().count();
        let last = contents
            .strip_suffix('\n')
            .unwrap_or(&contents)
            .rsplit('\n')
            .next()
            .unwrap();
        let added = generated.split_terminator('\n').count();
        if lines == 0 {
            patch.push_str(&format!("@@ -0,0 +1,{} @@\n+\n", added + 1));
        } else if contents.ends_with('\n') {
            patch.push_str(&format!(
                "@@ -{lines},1 +{lines},{} @@\n {last}\n+\n",
                added + 2
            ));
        } else {
            patch.push_str(&format!(
                "@@ -{lines},1 +{lines},{} @@\n-{last}\n\\ No newline at end of file\n+{last}\n",
                added + 1
            ));
        }
        for line in generated.split_terminator('\n') {
            patch.push_str(&format!("+{line}\n"));
        }
        if !generated.is_empty() && !generated.ends_with('\n') {
            patch.push_str("\\ No newline at end of file\n");
        }
    }
    Ok(patch)
}

fn has_test_module(contents: &str) -> bool {
    let mut previous = "";
    let words = contents.split(|ch: char| !ch.is_alphanumeric() && !matches!(ch, '_' | '#'));
    for word in words.filter(|word| !word.is_empty()) {
        if previous == "mod" && word.trim_start_matches("r#") == "rusty_tests" {
            return true;
        }
        previous = word;
    }
    false
}

fn patch_path(prefix: char, path: &str) -> String {
    let mut quoted = format!("\"{prefix}/");
    for byte in path.bytes() {
        match byte {
            b'\\' | b'"' => {
                quoted.push('\\');
                quoted.push(char::from(byte));
            }
            b' '..=b'~' => quoted.push(char::from(byte)),
            _ => quoted.push_str(&format!("\\{byte:03o}")),
        }
    }
    quoted.push('"');
    quoted
}

fn existing_file(root: &Path, relative: &Path) -> Result<PathBuf> {
    if relative.as_os_str().is_empty()
        || !relative
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err(format!(
            "archive import requires a workspace-relative file: {}",
            relative.display()
        ));
    }
    let path = root.join(relative);
    let resolved = path
        .canonicalize()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if !resolved.starts_with(root) || !resolved.is_file() {
        return Err(format!(
            "archive import path is not a file inside {}: {}",
            root.display(),
            relative.display()
        ));
    }
    Ok(resolved)
}
