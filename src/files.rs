//! Input file lookup and loading helpers with file-path error context.

use std::fmt::Display;
use std::path::{Path, PathBuf};

/// Prefixes an error message with `<path>: `.
pub fn in_file(path: &Path, error: impl Display) -> String {
    format!("{}: {error}", path.display())
}

/// Reads a UTF-8 text file and parses its contents with `parse`, prefixing any error with `path`.
pub fn read<T>(path: &Path, parse: impl FnOnce(&str) -> Result<T, String>) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|e| in_file(path, e))?;
    parse(&text).map_err(|e| in_file(path, e))
}

/// Returns the lowercase file extension, or an empty string if none is present.
pub fn extension(path: &Path) -> String {
    let extension = path.extension().and_then(|e| e.to_str());
    extension.unwrap_or_default().to_ascii_lowercase()
}

/// Lists directory entries sorted by path, returning an empty list if the directory cannot be read.
pub fn entries(folder: &Path) -> Vec<PathBuf> {
    let found = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut paths: Vec<PathBuf> = found.map(|entry| entry.path()).collect();
    paths.sort();
    paths
}

/// Resolves `input` to itself if it is a file, or to the first matching filename in `names` if it is a directory.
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

/// Finds files named `name` at `input`: `input` itself if it is a file, `<input>/<name>`, or
/// `<input>/datacards/*/<name>` (one per signal point, sorted by path).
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
