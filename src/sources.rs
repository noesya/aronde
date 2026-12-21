// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! Sources of the recipes and frameworks. Nothing is embedded in the
//! binary: the business know-how lives in its own repository,
//! `aronde-metiers`, laid out as
//!
//! ```text
//! <id>/framework.toml        one folder per business framework
//! <id>/LISEZMOI.md           (code/, strategie/…)
//! <id>/documents|rules/…
//! _tools/<id>/recipe.toml     one recipe per tool
//! _tools/<id>/templates/…
//! ```
//!
//! A root folder starting with `_` (or `.`) is never a framework:
//! `_tools/` and any other technical folder stay apart from the
//! business ones.
//!
//! By default the folder is the local copy kept up to date by
//! [`crate::catalog`] (`~/.aronde/metiers`). The `ARONDE_SOURCES`
//! environment variable points to another folder instead
//! (development, custom frameworks): a clone of `aronde-metiers`, or
//! any folder with the same tree.

use std::fs;
use std::path::PathBuf;

/// Folder holding the tool recipes, at the root of the sources.
const TOOLS: &str = "_tools";

pub struct Sources {
    folder: PathBuf,
}

/// Folder given by `ARONDE_SOURCES`, if set.
pub fn override_folder() -> Option<PathBuf> {
    std::env::var("ARONDE_SOURCES")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
}

pub fn load() -> Sources {
    let folder = override_folder().unwrap_or_else(crate::catalog::folder);
    Sources { folder }
}

impl Sources {
    /// Content of a data file by path relative to the sources root
    /// (e.g. "strategie/framework.toml").
    pub fn content(&self, path: &str) -> Result<String, String> {
        let full = self.folder.join(path);
        fs::read_to_string(&full)
            .map_err(|_| format!("source file not found: {}", full.display()))
    }

    /// Identifiers of the available frameworks, sorted: every folder
    /// at the root holding a `framework.toml`, except the technical
    /// ones (`_…`, `.…`).
    pub fn frameworks(&self) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        if let Ok(entries) = fs::read_dir(&self.folder) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('_') || name.starts_with('.') {
                    continue;
                }
                if entry.path().join("framework.toml").is_file() {
                    ids.push(name);
                }
            }
        }
        ids.sort();
        ids
    }

    pub fn framework(&self, id: &str) -> Result<String, String> {
        self.content(&format!("{id}/framework.toml"))
    }

    pub fn readme(&self, id: &str) -> Result<String, String> {
        self.content(&format!("{id}/LISEZMOI.md"))
    }

    pub fn recipe(&self, tool: &str) -> Result<String, String> {
        self.content(&format!("{TOOLS}/{tool}/recipe.toml"))
    }

    /// File of a framework, path relative to the framework folder
    /// (e.g. "rules/rgaa.md") — documents, rules, templates…
    pub fn framework_file(&self, framework: &str, path: &str) -> Result<String, String> {
        self.content(&format!("{framework}/{path}"))
    }

    /// File of a tool, path relative to the tool folder
    /// (e.g. "templates/scaleway.json").
    pub fn tool_file(&self, tool: &str, path: &str) -> Result<String, String> {
        self.content(&format!("{TOOLS}/{tool}/{path}"))
    }
}

#[cfg(test)]
mod tests {
    use super::Sources;
    use std::fs;

    #[test]
    fn frameworks_are_root_folders_with_a_framework_toml() {
        let root = std::env::temp_dir().join(format!("aronde-sources-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for folder in ["code", "strategie", "design", "_tools/opencode", "_drafts/x", ".git"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        fs::write(root.join("code/framework.toml"), "").unwrap();
        fs::write(root.join("strategie/framework.toml"), "").unwrap();
        fs::write(root.join("_tools/framework.toml"), "").unwrap();
        fs::write(root.join("_drafts/framework.toml"), "").unwrap();
        fs::write(root.join("_tools/opencode/recipe.toml"), "tool = \"opencode\"").unwrap();

        let sources = Sources { folder: root.clone() };
        assert_eq!(sources.frameworks(), vec!["code", "strategie"]);
        assert_eq!(sources.recipe("opencode").unwrap(), "tool = \"opencode\"");
        let _ = fs::remove_dir_all(&root);
    }
}
