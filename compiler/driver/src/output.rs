use std::path::{Path, PathBuf};

pub fn optional_path(variable: &str) -> Result<Option<PathBuf>, String> {
    std::env::var_os(variable)
        .map(|value| {
            let path = PathBuf::from(value);
            if path.is_absolute() {
                Ok(path)
            } else {
                Err(format!("{variable} must be an absolute file path"))
            }
        })
        .transpose()
}

pub fn crate_name() -> Result<String, String> {
    let name = std::env::var("RU_CRATE_NAME")
        .map_err(|_| "RU_CRATE_NAME is required when an analysis output is enabled")?;
    if name.is_empty() {
        return Err("RU_CRATE_NAME must not be empty".into());
    }
    Ok(name)
}

pub fn write(path: &Path, content: impl AsRef<[u8]>) -> Result<(), String> {
    let parent = path.parent().ok_or("output has no parent directory")?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    std::fs::write(path, content)
        .map_err(|error| format!("could not write {}: {error}", path.display()))
}
