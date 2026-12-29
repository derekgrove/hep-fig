//! Finding and reading input files, with the file named in every complaint.

use std::fmt::Display;
use std::path::{Path, PathBuf};

/// `<path>: <what is wrong with it>`
pub fn in_file(path: &Path, error: impl Display) -> String {
    format!("{}: {error}", path.display())
}

/// What `parse` makes of a text file.
pub fn read<T>(path: &Path, parse: impl FnOnce(&str) -> Result<T, String>) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|e| in_file(path, e))?;
    parse(&text).map_err(|e| in_file(path, e))
}

/// The ending of a file name in lower case, empty if there is none.
pub fn extension(path: &Path) -> String {
    let extension = path.extension().and_then(|e| e.to_str());
    extension.unwrap_or_default().to_ascii_lowercase()
}

/// What is in a folder, in name order; nothing if it cannot be read.
pub fn entries(folder: &Path) -> Vec<PathBuf> {
    let found = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut paths: Vec<PathBuf> = found.map(|entry| entry.path()).collect();
    paths.sort();
    paths
}

/// The file an input path stands for: itself or, for a folder, the first of `names` that is in it.
pub fn find(input: &Path, names: &[&str]) -> Result<Option<PathBuf>, String> {
    if input.is_file() {
        return Ok(Some(input.to_path_buf()));
    }
    if !input.exists() {
        return Err(in_file(input, "no such file or directory"));
    }
    let mut files = names.iter().map(|name| input.join(name));
    Ok(files.find(|file| file.is_file()))
}

/// The files called `name` that an input path stands for: itself, the one in the folder, or those of a run folder's
/// `datacards/*/` (one per signal point, in name order).
pub fn find_per_point(input: &Path, name: &str) -> Result<Vec<PathBuf>, String> {
    if let Some(file) = find(input, &[name])? {
        return Ok(vec![file]);
    }
    let cards = entries(&input.join("datacards")).into_iter();
    let files: Vec<PathBuf> = cards
        .map(|card| card.join(name))
        .filter(|file| file.is_file())
        .collect();
    if files.is_empty() {
        let nothing = format!("found neither {name} nor datacards/*/{name} here");
        return Err(in_file(input, nothing));
    }
    Ok(files)
}
