// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! Automatic update, at startup — a deliberate choice:
//! - at most **one check per day** (state in
//!   `~/.aronde/update.txt`), so no command is slowed down;
//! - **can be disabled**: `ARONDE_NO_UPDATE=1`;
//! - the latest version is read from the forge releases
//!   (`noesya/aronde`, GitHub API);
//! - the archive matching the platform is downloaded, its SHA-256 sum
//!   is verified against `checksums.txt`, the old binary is kept
//!   (`aronde.aronde-<timestamp>`) and the new one takes its place;
//! - everything is announced, nothing happens in the background; on a
//!   network failure or a bad sum, aronde keeps running with its
//!   version.
//! The command being run always completes: the new version takes
//! effect on the next launch. In development (binary under `target/`),
//! no check ever happens.

use crate::journal::Journal;
use crate::session::send_request;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::forge::{API, APP as REPO, URL as FORGE};

/// Runs at startup. Returns what is worth telling the user (empty when
/// all is well); never interrupts what follows.
pub fn check_at_startup() -> Vec<String> {
    let mut notices = Vec::new();
    if disabled() {
        return notices;
    }
    // In development (cargo run, target/), nothing is touched.
    if let Ok(exe) = std::env::current_exe() {
        if exe.to_string_lossy().contains("target") {
            return notices;
        }
    }
    if checked_today() {
        return notices;
    }
    record_check();

    let local = env!("CARGO_PKG_VERSION").to_string();
    let Ok(latest) = latest_version() else {
        return notices; // no network, forge silent: carry on in silence
    };
    if !is_newer(&latest, &local) {
        return notices;
    }

    let journal = Journal::open();
    match apply(&latest) {
        Ok(old) => {
            notices.push(format!(
                "Aronde {latest} est installé (ancienne version gardée : {old}). Il prendra effet au prochain lancement."
            ));
            journal.event(
                "aronde",
                "update",
                &format!("update {local} → {latest} (previous binary: {old})"),
                &HashMap::new(),
            );
        }
        Err(error) => {
            notices.push(format!(
                "La mise à jour vers Aronde {latest} a échoué : {error}. Aronde continue en {local}."
            ));
            journal.event(
                "aronde",
                "update",
                &format!("failed update to {latest}: {error}"),
                &HashMap::new(),
            );
        }
    }
    notices
}

/// Version, platform, update and frameworks: `aronde version` and the
/// window's "À propos".
pub fn describe() -> Vec<String> {
    let mut lines = vec![format!(
        "Aronde {} ({}/{})",
        env!("CARGO_PKG_VERSION"),
        crate::session::current_system(),
        std::env::consts::ARCH
    )];
    if disabled() {
        lines.push("Mise à jour au lancement : désactivée (ARONDE_NO_UPDATE).".into());
    } else {
        lines.push("Mise à jour au lancement : active, une vérification par jour au plus.".into());
    }
    lines.push(crate::catalog::describe());
    lines
}

pub(crate) fn disabled() -> bool {
    std::env::var("ARONDE_NO_UPDATE")
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false)
}

fn state_file() -> PathBuf {
    let mut path = crate::substitution::home_dir();
    path.push(".aronde");
    path.push("update.txt");
    path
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
    if let Some(folder) = state_file().parent() {
        let _ = fs::create_dir_all(folder);
    }
    let _ = fs::write(state_file(), today());
}

/// Latest published version (GitHub API, "tag_name" field).
fn latest_version() -> Result<String, String> {
    let response = send_request(
        &format!("{API}/repos/{REPO}/releases/latest"),
        "GET",
        &["Accept: application/vnd.github+json".to_string()],
        None,
    )?;
    let value: Value =
        serde_json::from_str(&response).map_err(|_| "unreadable response from the forge".to_string())?;
    Ok(value
        .get("tag_name")
        .and_then(|tag| tag.as_str())
        .unwrap_or_default()
        .trim_start_matches('v')
        .to_string())
}

/// Is the candidate newer than the local version?
fn is_newer(candidate: &str, local: &str) -> bool {
    let segments = |version: &str| -> Vec<u64> {
        version
            .trim_start_matches('v')
            .split('.')
            .map(|part| part.trim().parse().unwrap_or(0))
            .collect()
    };
    let (a, b) = (segments(candidate), segments(local));
    for rank in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(rank).copied().unwrap_or(0), b.get(rank).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

fn platform() -> &'static str {
    if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "macos-aarch64"
        } else {
            "macos-x86_64"
        }
    } else if cfg!(target_os = "windows") {
        "windows-x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "linux-aarch64"
    } else {
        "linux-x86_64"
    }
}

/// Downloads `url` to `target` (silently), through the system's curl.
pub(crate) fn download(url: &str, target: &Path) -> Result<(), String> {
    let output = crate::process::command("curl")
        .args(["-fsSL", "--connect-timeout", "5", "--max-time", "600"])
        .arg("-o")
        .arg(target)
        .arg(url)
        .output()
        .map_err(|e| format!("curl unavailable: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "download failed ({})",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// SHA-256 sum of a file, through the system's tool
/// (shasum / sha256sum / certutil).
fn sha256(path: &Path) -> Result<String, String> {
    let name = path.to_string_lossy().to_string();
    let output = if cfg!(target_os = "windows") {
        crate::process::command("certutil").args(["-hashfile", &name, "SHA256"]).output()
    } else if cfg!(target_os = "macos") {
        crate::process::command("shasum").args(["-a", "256", &name]).output()
    } else {
        crate::process::command("sha256sum").arg(&name).output()
    }
    .map_err(|e| format!("sum tool unavailable: {e}"))?;
    if !output.status.success() {
        return Err("cannot compute the sum".into());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        for part in line.split_whitespace() {
            if part.len() == 64 && part.chars().all(|c| c.is_ascii_hexdigit()) {
                return Ok(part.to_lowercase());
            }
        }
    }
    Err("unreadable sum".into())
}

/// Unpacks the archive and returns the path of the extracted binary
/// (tar on Unix, Expand-Archive on Windows).
fn unpack(archive: &Path, folder: &Path) -> Result<PathBuf, String> {
    let status = if cfg!(target_os = "windows") {
        crate::process::command("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!(
                "Expand-Archive -Force -LiteralPath '{}' -DestinationPath '{}'",
                archive.display(),
                folder.display()
            ))
            .status()
    } else {
        crate::process::command("tar")
            .arg("-xzf")
            .arg(archive)
            .arg("-C")
            .arg(folder)
            .status()
    }
    .map_err(|e| format!("unpack tool unavailable: {e}"))?;
    if !status.success() {
        return Err("cannot unpack the archive".into());
    }
    let binary = if cfg!(target_os = "windows") { "aronde.exe" } else { "aronde" };
    let target = folder.join(binary);
    if target.is_file() {
        Ok(target)
    } else {
        Err("the archive does not contain the expected binary".into())
    }
}

/// Puts the new binary where the current one is; returns the path of
/// the old one, kept.
fn replace(new: &Path) -> Result<String, String> {
    let current = std::env::current_exe().map_err(|e| e.to_string())?;
    let old = current.with_file_name(format!(
        "{}.aronde-{}",
        current.file_name().unwrap_or_default().to_string_lossy(),
        crate::journal::compact_timestamp()
    ));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(new, fs::Permissions::from_mode(0o755));
    }
    fs::rename(&current, &old)
        .map_err(|e| format!("cannot keep the old binary: {e}"))?;
    fs::copy(new, &current)
        .map_err(|e| format!("cannot install the new binary: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&current, fs::Permissions::from_mode(0o755));
    }
    Ok(old.to_string_lossy().to_string())
}

/// Downloads, verifies, replaces.
fn apply(version: &str) -> Result<String, String> {
    let mut folder = crate::substitution::home_dir();
    folder.push(".aronde");
    folder.push("tmp");
    fs::create_dir_all(&folder).map_err(|e| format!("folder unavailable: {e}"))?;
    let tag = format!("{}-{}", crate::journal::compact_timestamp(), std::process::id());

    let archive_name = if cfg!(target_os = "windows") {
        format!("aronde-v{version}-{}.zip", platform())
    } else {
        format!("aronde-v{version}-{}.tar.gz", platform())
    };
    let base = format!("{FORGE}/{REPO}/releases/download/v{version}");
    let archive = folder.join(format!("archive-{tag}"));
    let sums = folder.join(format!("sums-{tag}"));
    download(&format!("{base}/{archive_name}"), &archive)?;
    download(&format!("{base}/checksums.txt"), &sums)?;

    // Expected sum: the checksums.txt line ending with this platform's
    // archive name.
    let content = fs::read_to_string(&sums).map_err(|_| "unreadable checksums.txt".to_string())?;
    let expected = content
        .lines()
        .find(|line| line.ends_with(&archive_name))
        .and_then(|line| line.split_whitespace().next())
        .ok_or_else(|| "archive missing from checksums.txt".to_string())?
        .to_lowercase();
    let computed = sha256(&archive)?;
    if computed != expected {
        let _ = fs::remove_file(&archive);
        return Err("incorrect checksum — archive rejected".into());
    }

    let destination = folder.join(format!("extraction-{tag}"));
    fs::create_dir_all(&destination).map_err(|e| e.to_string())?;
    let binary = unpack(&archive, &destination)?;
    let old = replace(&binary)?;

    let _ = fs::remove_file(&archive);
    let _ = fs::remove_file(&sums);
    let _ = fs::remove_dir_all(&destination);
    Ok(old)
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn version_comparisons() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.1.1"));
        assert!(is_newer("1.2", "1.1.9"));
        assert!(!is_newer("1.2", "1.2.0"));
    }
}
