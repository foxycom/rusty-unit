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
            existing_test_module: contents.contains("mod rusty_tests"),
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
