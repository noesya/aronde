// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! Every external program (curl, tar, sh, cmd, powershell…) starts
//! here. On Windows the app has no console: without this flag each
//! command would flash a black window.

use std::process::Command;

pub fn command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// A program launched from the Dock, the Finder or a desktop menu
/// does not get the PATH of the user's shell: tools installed with
/// Homebrew, npm or their own installer (opencode…) would look
/// missing. The app asks the login shell for its PATH and adds the
/// usual folders.
#[cfg(unix)]
pub fn complete_path() {
    use std::env;
    let mut parts: Vec<String> = Vec::new();
    let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    if let Ok(output) = Command::new(&shell)
        .args(["-l", "-c", "printf %s \"$PATH\""])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    {
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout).to_string();
            parts.extend(text.split(':').map(str::to_string));
        }
    }
    let home = crate::substitution::home_dir();
    for extra in [".local/bin", ".opencode/bin", ".cargo/bin", ".bun/bin"] {
        parts.push(home.join(extra).to_string_lossy().to_string());
    }
    for extra in ["/opt/homebrew/bin", "/usr/local/bin"] {
        parts.push(extra.to_string());
    }
    if let Ok(current) = env::var("PATH") {
        parts.extend(current.split(':').map(str::to_string));
    }
    let mut seen = std::collections::HashSet::new();
    parts.retain(|p| !p.is_empty() && seen.insert(p.clone()));
    // Called once, at startup, before any other thread exists.
    unsafe { env::set_var("PATH", parts.join(":")) };
}

#[cfg(not(unix))]
pub fn complete_path() {}
