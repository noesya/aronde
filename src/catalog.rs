// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! Local copy of the business know-how (`aronde-metiers` repository:
//! frameworks and tool recipes), kept in `~/.aronde/metiers`:
//! - downloaded on first launch (without it, Aronde has nothing to
//!   offer);
//! - then refreshed at startup, at most **once per day** (state in
//!   `~/.aronde/metiers-update.txt`), only when the `main` branch has
//!   moved: the commit in place is written in `.aronde-commit`;
//! - `ARONDE_NO_UPDATE=1` stops the refresh (the first download still
//!   happens); `ARONDE_SOURCES` replaces the copy altogether;
//! - the new copy is unpacked aside, checked, then swapped in: on a
//!   network failure or an unexpected archive, the copy in place stays.
//! Frameworks evolve without publishing a new binary.

use crate::journal::Journal;
use crate::session::send_request;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::forge::{API, FRAMEWORKS as REPO, URL as FORGE};
const BRANCH: &str = "main";
const COMMIT_FILE: &str = ".aronde-commit";

/// Folder of the local copy.
pub fn folder() -> PathBuf {
    aronde_dir().join("metiers")
}

fn aronde_dir() -> PathBuf {
    let mut path = crate::substitution::home_dir();
    path.push(".aronde");
    path
}

/// A copy is in place when its `_tools/` folder exists.
fn present() -> bool {
    folder().join("_tools").is_dir()
}

/// Commit of the copy in place, if known.
pub fn local_commit() -> Option<String> {
    fs::read_to_string(folder().join(COMMIT_FILE))
        .ok()
        .map(|content| content.trim().to_string())
        .filter(|commit| !commit.is_empty())
}

/// Address of the frameworks' repository, for messages.
pub fn origin() -> String {
    format!("{FORGE}/{REPO}")
}

/// Runs at startup. Returns what is worth telling the user (empty when
/// all is well); never interrupts what follows.
pub fn sync_at_startup() -> Vec<String> {
    sync(false)
}

/// Opening the app: one call to the forge each time, so a corrected
/// recipe reaches people at their next opening, not the next day.
pub fn sync_on_open() -> Vec<String> {
    sync(true)
}

/// Asked by the person ("Actualiser"): looks for new frameworks now,
/// whatever the daily rhythm, and says when nothing changed.
pub fn refresh_now() -> Vec<String> {
    let mut notices = sync(true);
    if notices.is_empty() && crate::sources::override_folder().is_none() {
        notices.push("Les métiers sont à jour.".into());
    }
    notices
}

fn sync(force: bool) -> Vec<String> {
    let mut notices = Vec::new();
    if crate::sources::override_folder().is_some() {
        return notices;
    }
    let present = present();
    if present && !force && (crate::update::disabled() || checked_today()) {
        return notices;
    }
    if present {
        // Offline, a check per day at most: no command is slowed down.
        record_check();
    }
    let latest = match latest_commit() {
        Ok(commit) => commit,
        Err(error) => {
            if !present {
                notices.push(format!(
                    "Impossible de télécharger les métiers ({}) : {error}. Vérifiez la connexion à Internet et relancez Aronde.",
                    origin()
                ));
            } else if force {
                notices.push(format!("Impossible de vérifier les métiers : {error}."));
            }
            return notices; // without a copy, retried on the next launch
        }
    };
    if present && local_commit().as_deref() == Some(latest.as_str()) {
        return notices;
    }

    let journal = Journal::open();
    match apply(&latest) {
        Ok(()) => {
            let short = &latest[..latest.len().min(10)];
            if present {
                notices.push(format!("Métiers mis à jour ({short})."));
            } else {
                notices.push(format!("Métiers téléchargés ({short}), dans {}.", folder().display()));
            }
            journal.event(
                "aronde",
                "frameworks",
                &format!("business frameworks at {latest}"),
                &HashMap::new(),
            );
        }
        Err(error) => {
            notices.push(format!("Métiers non mis à jour : {error}."));
            journal.event(
                "aronde",
                "frameworks",
                &format!("failed update to {latest}: {error}"),
                &HashMap::new(),
            );
        }
    }
    notices
}

/// Where the frameworks come from, for `aronde version` and the window.
pub fn describe() -> String {
    if let Some(path) = crate::sources::override_folder() {
        return format!("Métiers : {} (ARONDE_SOURCES).", path.display());
    }
    match local_commit() {
        Some(commit) if present() => format!(
            "Métiers : {}, version {} de {}.",
            folder().display(),
            &commit[..commit.len().min(10)],
            origin()
        ),
        _ => format!("Métiers : pas encore téléchargés ({}).", origin()),
    }
}

fn state_file() -> PathBuf {
    aronde_dir().join("metiers-update.txt")
}

fn today() -> String {
    let (date, _) = crate::journal::timestamp();
    date
}

fn checked_today() -> bool {
    fs::read_to_string(state_file())
        .map(|content| content.trim() == today())
        .unwrap_or(false)
}

fn record_check() {
    let _ = fs::create_dir_all(aronde_dir());
    let _ = fs::write(state_file(), today());
}

/// Last commit of the branch (GitHub API, "commit.sha" field).
fn latest_commit() -> Result<String, String> {
    let response = send_request(
        &format!("{API}/repos/{REPO}/branches/{BRANCH}"),
        "GET",
        &["Accept: application/vnd.github+json".to_string()],
        None,
    )?;
    let value: Value =
        serde_json::from_str(&response).map_err(|_| "unreadable response from the forge".to_string())?;
    let commit = value
        .pointer("/commit/sha")
        .and_then(|id| id.as_str())
        .unwrap_or_default()
        .to_string();
    if commit.len() >= 7 && commit.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(commit)
    } else {
        Err("no commit in the response from the forge".into())
    }
}

/// Downloads the archive of `commit`, unpacks it aside, swaps it in.
fn apply(commit: &str) -> Result<(), String> {
    install_from(&format!("{FORGE}/{REPO}/archive/{commit}.tar.gz"), commit, &aronde_dir())
}

/// Installs the archive at `url` as `<base>/metiers`.
fn install_from(url: &str, commit: &str, base: &Path) -> Result<(), String> {
    let tmp = base.join("tmp");
    fs::create_dir_all(&tmp).map_err(|e| format!("folder unavailable: {e}"))?;
    let tag = format!("{}-{}", crate::journal::compact_timestamp(), std::process::id());
    let archive = tmp.join(format!("metiers-{tag}.tar.gz"));
    let extraction = tmp.join(format!("metiers-{tag}"));

    let result = (|| {
        crate::update::download(url, &archive)?;
        fs::create_dir_all(&extraction).map_err(|e| e.to_string())?;
        unpack(&archive, &extraction)?;
        let root = single_folder(&extraction)?;
        if !root.join("_tools").is_dir() {
            return Err("the archive holds no _tools/ folder".to_string());
        }
        fs::write(root.join(COMMIT_FILE), commit).map_err(|e| e.to_string())?;
        swap(&root, base)
    })();

    let _ = fs::remove_file(&archive);
    let _ = fs::remove_dir_all(&extraction);
    result
}

/// tar is shipped with macOS, Linux and Windows 10+.
fn unpack(archive: &Path, destination: &Path) -> Result<(), String> {
    let status = crate::process::command("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(destination)
        .status()
        .map_err(|e| format!("tar unavailable: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("cannot unpack the archive".into())
    }
}

/// Forge archives hold one top folder (`aronde-metiers/`).
fn single_folder(extraction: &Path) -> Result<PathBuf, String> {
    let folders: Vec<PathBuf> = fs::read_dir(extraction)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    match folders.as_slice() {
        [only] => Ok(only.clone()),
        _ => Err("unexpected archive layout".into()),
    }
}

/// Puts `new` in place of the current copy; the old one is removed
/// once the new one is in.
fn swap(new: &Path, base: &Path) -> Result<(), String> {
    let current = base.join("metiers");
    let old = base.join(format!("metiers.aronde-{}", crate::journal::compact_timestamp()));
    let had_copy = current.exists();
    if had_copy {
        fs::rename(&current, &old).map_err(|e| format!("cannot move the old copy: {e}"))?;
    }
    if let Err(e) = fs::rename(new, &current) {
        if had_copy {
            let _ = fs::rename(&old, &current);
        }
        return Err(format!("cannot install the new copy: {e}"));
    }
    if had_copy {
        let _ = fs::remove_dir_all(&old);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{install_from, COMMIT_FILE};
    use std::fs;
    use std::process::Command;

    #[test]
    fn archive_installed_then_replaced() {
        let base = std::env::temp_dir().join(format!("aronde-catalog-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let source = base.join("source/aronde-metiers");
        fs::create_dir_all(source.join("_tools/opencode")).unwrap();
        fs::create_dir_all(source.join("code")).unwrap();
        fs::write(source.join("code/framework.toml"), "v1").unwrap();
        let archive = base.join("archive.tar.gz");
        let pack = |archive: &std::path::Path| {
            let status = Command::new("tar")
                .arg("-czf")
                .arg(archive)
                .arg("-C")
                .arg(base.join("source"))
                .arg("aronde-metiers")
                .status()
                .unwrap();
            assert!(status.success());
        };
        pack(&archive);
        let url = format!("file://{}", archive.display());

        install_from(&url, "abc1234", &base).unwrap();
        let installed = base.join("metiers");
        assert_eq!(fs::read_to_string(installed.join("code/framework.toml")).unwrap(), "v1");
        assert_eq!(fs::read_to_string(installed.join(COMMIT_FILE)).unwrap(), "abc1234");

        fs::write(source.join("code/framework.toml"), "v2").unwrap();
        pack(&archive);
        install_from(&url, "def5678", &base).unwrap();
        assert_eq!(fs::read_to_string(installed.join("code/framework.toml")).unwrap(), "v2");
        // Only the new copy and the empty tmp folder remain.
        let mut left: Vec<String> = fs::read_dir(&base)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        left.sort();
        assert_eq!(left, vec!["archive.tar.gz", "metiers", "source", "tmp"]);

        // An archive without _tools/ is rejected, the copy stays.
        fs::remove_dir_all(source.join("_tools")).unwrap();
        pack(&archive);
        assert!(install_from(&url, "0000000", &base).is_err());
        assert_eq!(fs::read_to_string(installed.join(COMMIT_FILE)).unwrap(), "def5678");
        let _ = fs::remove_dir_all(&base);
    }
}
