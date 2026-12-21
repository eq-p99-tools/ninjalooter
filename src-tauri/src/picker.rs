//! Directory listings for the themed alternative to system file dialogs.
use super::{background, Desktop, Reply};
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tauri::State;

pub fn extension(kind: &str) -> &'static str {
    match kind {
        "save" | "load" => "json",
        "eqdkp" | "excel" => "xlsx",
        _ => "",
    }
}

pub fn suggestion(kind: &str) -> String {
    if !matches!(kind, "save" | "eqdkp" | "excel") {
        return String::new();
    }
    format!(
        "NinjaLooter-{kind}-{}.{}",
        ninjalooter_runtime::now().strftime("%Y%m%d-%H%M%S"),
        extension(kind)
    )
}
fn allowed(kind: &str, path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default();
    match kind {
        "sound" => ext.eq_ignore_ascii_case("wav") || ext.eq_ignore_ascii_case("mp3"),
        "load" | "save" | "eqdkp" | "excel" => ext.eq_ignore_ascii_case(extension(kind)),
        _ => false,
    }
}
pub fn validate(kind: &str, path: &Path) -> Result<()> {
    ensure!(path.is_absolute(), "Choose an absolute path");
    if kind == "directory" {
        ensure!(path.is_dir(), "Choose a folder");
        return Ok(());
    }
    ensure!(allowed(kind, path), "Invalid file type");
    if matches!(kind, "load" | "sound") {
        ensure!(path.is_file(), "Choose an existing file")
    }
    Ok(())
}

#[tauri::command]
pub async fn browse_directory(
    state: State<'_, Desktop>,
    kind: String,
    folder: Option<PathBuf>,
) -> Reply<Value> {
    background(state, move |d| {
        let (home, logs) = {
            let s = d.lock();
            (s.root.clone(), s.directory())
        };
        let folder = folder.unwrap_or_else(|| {
            if kind == "directory" && logs.is_dir() {
                logs
            } else {
                home.clone()
            }
        });
        let folder = std::path::absolute(folder)?;
        let mut rows = vec![];
        for entry in std::fs::read_dir(&folder)? {
            let entry = entry?;
            let path = entry.path();
            let directory = path.is_dir();
            if !directory && !allowed(&kind, &path) {
                continue;
            }
            if let Ok(name) = entry.file_name().into_string() {
                rows.push((!directory, name));
            }
        }
        rows.sort_by_cached_key(|(file, name)| (*file, name.to_lowercase()));
        Ok(
            json!({"folder":folder,"up":folder.parent(),"home":std::path::absolute(home)?,
          "separator":std::path::MAIN_SEPARATOR_STR,"rows":rows,"suggestion":suggestion(&kind)}),
        )
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_matches_the_action_and_extension() {
        assert!(allowed("load", Path::new("STATE.JSON")));
        assert!(allowed("eqdkp", Path::new("raid.xlsx")));
        assert!(allowed("sound", Path::new("bell.mp3")));
        assert!(!allowed("directory", Path::new("raid.json")));
        assert!(!allowed("save", Path::new("raid.json.exe")));
        assert!(!allowed("excel", Path::new("state.json")));
        assert!(validate("save", Path::new("relative.json")).is_err());
    }
}
