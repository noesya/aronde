// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! Install session: what actually runs the actions of a recipe, with
//! the engine's guarantees:
//! - every modified file is backed up as `<path>.aronde-<timestamp>`;
//! - every action (or simulation) is logged, secrets redacted;
//! - API keys reach commands through the environment
//!   (`$ARONDE_KEYCHAIN_ACCOUNT`), never in clear in a command line;
//! - HTTP requests ride on the system's curl; headers and bodies are
//!   written to temporary files (mode 600) erased after use, so
//!   nothing leaks into the process list.

use crate::keychain;
use crate::ui::{Tone, Ui};
use crate::journal::{self, Journal};
use crate::merge;
use crate::recipe::{Action, Extract, Framework, Recipe, Check};
use crate::sources::Sources;
use crate::substitution::{self, Context, home_dir};
use serde_json::Value;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

/// Current system: "macos", "linux" or "windows".
pub fn current_system() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

fn on_windows() -> bool {
    cfg!(target_os = "windows")
}

/// Picks the command for the system: the Windows variant
/// (`findstr`, `%VAR%`…) when provided, the base otherwise.
fn effective_command(command: &str, windows: Option<&str>) -> String {
    if on_windows() {
        windows.unwrap_or(command).to_string()
    } else {
        command.to_string()
    }
}

/// A framework loaded together with its tool's recipe.
pub struct Loaded {
    pub sources: Sources,
    pub framework: Framework,
    pub recipe: Recipe,
}

pub enum Conclusion {
    Done,
    AlreadyConform,
    Simulated,
}

pub struct Session {
    loaded: Loaded,
    journal: Journal,
    dry_run: bool,
    ui: Arc<dyn Ui>,
}

impl Session {
    pub fn new(loaded: Loaded, dry_run: bool, ui: Arc<dyn Ui>) -> Session {
        Session {
            journal: Journal::open(),
            loaded,
            dry_run,
            ui,
        }
    }

    /// Logs an event (interruptions, skips, engine messages).
    pub fn note(&self, text: &str, ctx: &Context) {
        self.log(text, ctx);
    }

    pub fn recipe(&self) -> &Recipe {
        &self.loaded.recipe
    }

    fn log(&self, text: &str, ctx: &Context) {
        self.journal.event(
            &self.loaded.framework.id,
            &self.loaded.recipe.tool,
            text,
            &ctx.secrets,
        );
    }

    /// Content of a template: path substituted, searched in the
    /// framework folder then the tool's, content itself substituted.
    fn template(&self, source: &str, ctx: &mut Context) -> Result<String, String> {
        let source = substitution::substitute(source, ctx)?;
        let raw = self
            .loaded
            .sources
            .framework_file(&self.loaded.framework.id, &source)
            .or_else(|_| {
                self.loaded
                    .sources
                    .tool_file(&self.loaded.recipe.tool, &source)
            })
            .map_err(|_| {
                format!("template not found: '{source}' (neither in the framework nor the tool)")
            })?;
        substitution::substitute(&raw, ctx)
    }

    /// Substituted and expanded target path ("~" becomes the home dir).
    fn target(&self, path: &str, ctx: &mut Context) -> Result<PathBuf, String> {
        Ok(expand(&substitution::substitute(path, ctx)?))
    }

    /// Backs a file up before modification; returns the copy's path.
    fn backup(&self, path: &Path) -> Option<String> {
        let mut copy = path.parent()?.to_path_buf();
        copy.push(format!(
            "{}.aronde-{}",
            path.file_name()?.to_string_lossy(),
            journal::compact_timestamp()
        ));
        if fs::copy(path, &copy).is_ok() {
            Some(copy.to_string_lossy().to_string())
        } else {
            None
        }
    }

    /// Runs the action of a step (or simulates it).
    pub fn run(&self, step: &str, action: &Action, ctx: &mut Context) -> Result<Conclusion, String> {
        if self.dry_run {
            let description = self.describe(action, ctx)?;
            self.log(&format!("DRY RUN step '{step}': {description}"), ctx);
            return Ok(Conclusion::Simulated);
        }
        let conclusion = self.execute(action, ctx)?;
        let description = self.describe(action, ctx).unwrap_or_default();
        match conclusion {
            Conclusion::Done => self.log(&format!("step '{step}' done: {description}"), ctx),
            Conclusion::AlreadyConform => self.log(
                &format!("step '{step}' already conform, nothing to do: {description}"),
                ctx,
            ),
            Conclusion::Simulated => {}
        }
        Ok(conclusion)
    }

    fn execute(&self, action: &Action, ctx: &mut Context) -> Result<Conclusion, String> {
        match action {
            Action::File { source, target } => {
                let content = self.template(source, ctx)?;
                let path = self.target(target, ctx)?;
                if let Some(folder) = path.parent() {
                    fs::create_dir_all(folder)
                        .map_err(|e| format!("cannot create the folder: {e}"))?;
                }
                if path.exists() {
                    if fs::read_to_string(&path).unwrap_or_default() == content {
                        return Ok(Conclusion::AlreadyConform);
                    }
                    if let Some(copy) = self.backup(&path) {
                        self.ui.line(Tone::Info, &format!("Copie de sauvegarde : {copy}"));
                    }
                }
                fs::write(&path, content)
                    .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
                Ok(Conclusion::Done)
            }

            Action::Command { command, command_windows } => {
                let model = effective_command(command, command_windows.as_deref());
                let command = substitution::substitute(&model, ctx)?;
                if run_command(&command, ctx, Some(self.ui.as_ref()))? {
                    Ok(Conclusion::Done)
                } else {
                    Err(format!("la commande a échoué : {}", ctx.redact(&command)))
                }
            }

            Action::Request {
                url,
                method,
                headers,
                body,
                extract,
            } => {
                let url = substitution::substitute(url, ctx)?;
                let method = method.clone().unwrap_or_else(|| "POST".into());
                let mut heads = Vec::new();
                for header in headers {
                    heads.push(substitution::substitute(header, ctx)?);
                }
                let body = match body {
                    Some(text) => Some(substitution::substitute(text, ctx)?),
                    None => None,
                };
                let response = send_request(&url, &method, &heads, body.as_deref())?;
                if let Some(extract) = extract {
                    extract_value(&response, extract, ctx)?;
                }
                Ok(Conclusion::Done)
            }

            Action::JsonMerge { source, target } => {
                let text = self.template(source, ctx)?;
                let input: Value = serde_json::from_str(&text).map_err(|e| {
                    format!("template '{source}' is not valid JSON: {e}")
                })?;
                let path = self.target(target, ctx)?;
                if let Some(folder) = path.parent() {
                    fs::create_dir_all(folder)
                        .map_err(|e| format!("cannot create the folder: {e}"))?;
                }
                let (merged, existing) = if path.exists() {
                    let raw = fs::read_to_string(&path)
                        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
                    let existing: Value = serde_json::from_str(&raw).map_err(|_| {
                        format!(
                            "{} is not valid JSON — out of caution, it is left untouched",
                            path.display()
                        )
                    })?;
                    (merge::merge(existing.clone(), &input), Some(existing))
                } else {
                    (input.clone(), None)
                };
                if existing.as_ref() == Some(&merged) {
                    return Ok(Conclusion::AlreadyConform);
                }
                if existing.is_some() {
                    if let Some(copy) = self.backup(&path) {
                        self.ui.line(Tone::Info, &format!("Copie de sauvegarde : {copy}"));
                    }
                }
                let text = serde_json::to_string_pretty(&merged)
                    .map_err(|e| format!("cannot serialize JSON: {e}"))?;
                fs::write(&path, format!("{text}\n"))
                    .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
                Ok(Conclusion::Done)
            }

            Action::Keychain { account, label } => {
                if keychain::exists(account) {
                    if !self.ui.confirm(&format!(
                        "Une clé « {account} » est déjà dans le trousseau. La remplacer ?"
                    )) {
                        if let Ok(value) = keychain::read(account) {
                            ctx.secrets.insert(account.clone(), value);
                        }
                        return Ok(Conclusion::AlreadyConform);
                    }
                    let value = self.ui.secret(label)?;
                    keychain::store(account, &value)?;
                    ctx.secrets.insert(account.clone(), value);
                    return Ok(Conclusion::Done);
                }
                let value = self.ui.secret(label)?;
                keychain::store(account, &value)?;
                ctx.secrets.insert(account.clone(), value);
                Ok(Conclusion::Done)
            }
        }
    }

    /// Short description of the action (simulation, journal).
    fn describe(&self, action: &Action, ctx: &mut Context) -> Result<String, String> {
        Ok(match action {
            Action::File { source, target } => {
                let source = substitution::substitute(source, ctx)?;
                let target = self.target(target, ctx)?;
                format!("write {} (template '{source}')", target.display())
            }
            Action::Command { command, command_windows } => {
                let model = effective_command(command, command_windows.as_deref());
                let text = substitution::substitute(&model, ctx)?;
                format!("run: {}", ctx.redact(&text))
            }
            Action::Request { url, method, body, .. } => {
                let url = substitution::substitute(url, ctx)?;
                let method = method.clone().unwrap_or_else(|| "POST".into());
                format!("request {method} {url}{}", if body.is_some() { " (with body)" } else { "" })
            }
            Action::JsonMerge { source, target } => {
                let target = self.target(target, ctx)?;
                format!("merge '{source}' into {}", target.display())
            }
            Action::Keychain { account, .. } => format!(
                "store the key '{account}' in the system keychain (masked prompt)"
            ),
        })
    }
}

/// A shell command ready to start: `sh -c` on Unix, `cmd /C` on
/// Windows, secrets in the environment, nothing on standard input.
fn shell(command: &str, ctx: &Context) -> std::process::Command {
    let mut child;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Canonical "/S /C "…"" pattern: cmd strips the outer quotes
        // and runs the rest as is.
        child = crate::process::command("cmd");
        child.raw_arg(format!("/S /C \"{}\"", command));
    }
    #[cfg(not(windows))]
    {
        child = crate::process::command("sh");
        child.arg("-c").arg(command);
    }
    for (account, value) in &ctx.secrets {
        child.env(keychain::env_var(account), value);
    }
    child.stdin(Stdio::null());
    child
}

/// Starts a command without waiting for it (opening a tool): the
/// answer only says whether it could start.
pub fn start_command(command: &str, ctx: &Context) -> Result<(), String> {
    let mut child = shell(command, ctx);
    child.stdout(Stdio::null()).stderr(Stdio::null());
    let mut running = child
        .spawn()
        .map_err(|e| format!("impossible de lancer la commande : {e}"))?;
    // Reaped in the background, so no finished process lingers.
    std::thread::spawn(move || {
        let _ = running.wait();
    });
    Ok(())
}

/// Runs a shell command: `sh -c` on Unix, `cmd /C` on Windows.
/// Known secrets are exported through the environment
/// (`$ARONDE_KEYCHAIN_ACCOUNT` / `%ARONDE_KEYCHAIN_ACCOUNT%`), never as
/// an argument. Without `out` (checks), the answer is the exit code
/// alone; with it, every printed line is passed on.
pub fn run_command(command: &str, ctx: &Context, out: Option<&dyn Ui>) -> Result<bool, String> {
    let mut child = shell(command, ctx);
    let Some(out) = out else {
        child.stdout(Stdio::null()).stderr(Stdio::null());
        return match child.status() {
            Ok(status) => Ok(status.success()),
            Err(e) => Err(format!("impossible de lancer la commande : {e}")),
        };
    };
    child.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut running = child
        .spawn()
        .map_err(|e| format!("impossible de lancer la commande : {e}"))?;
    let stdout = running.stdout.take();
    let stderr = running.stderr.take();
    std::thread::scope(|scope| {
        if let Some(stderr) = stderr {
            scope.spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    out.output(&ctx.redact(&line));
                }
            });
        }
        if let Some(stdout) = stdout {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                out.output(&ctx.redact(&line));
            }
        }
    });
    match running.wait() {
        Ok(status) => Ok(status.success()),
        Err(e) => Err(format!("impossible de lancer la commande : {e}")),
    }
}

/// Evaluates a check: `Ok(true)` = condition satisfied.
pub fn evaluate(check: &Check, ctx: &mut Context) -> Result<bool, String> {
    match check {
        Check::Command { command, command_windows } => {
            let model = effective_command(command, command_windows.as_deref());
            let command = substitution::substitute(&model, ctx)?;
            run_command(&command, ctx, None)
        }
        Check::File { path } => {
            let path = substitution::substitute(path, ctx)?;
            Ok(expand(&path).exists())
        }
        Check::Keychain { account } => Ok(keychain::exists(account)),
    }
}

/// HTTP request through the system's curl; returns the response body.
/// (Public: also serves the update check.)
pub fn send_request(
    url: &str,
    method: &str,
    headers: &[String],
    body: Option<&str>,
) -> Result<String, String> {
    let mut folder = home_dir();
    folder.push(".aronde");
    folder.push("tmp");
    fs::create_dir_all(&folder)
        .map_err(|e| format!("temporary folder unavailable: {e}"))?;
    let tag = format!("{}-{}", journal::compact_timestamp(), std::process::id());
    let headers_file = folder.join(format!("{tag}.headers"));
    let body_file = folder.join(format!("{tag}.body"));

    let mut arguments: Vec<String> = vec![
        "-fsS".into(),
        "--connect-timeout".into(),
        "5".into(),
        "--max-time".into(),
        "120".into(),
        "-X".into(),
        method.into(),
    ];
    if !headers.is_empty() {
        fs::write(&headers_file, headers.join("\n"))
            .map_err(|e| format!("cannot write the headers: {e}"))?;
        protect(&headers_file);
        arguments.push("-H".into());
        arguments.push(format!("@{}", headers_file.display()));
    }
    if let Some(text) = body {
        fs::write(&body_file, text)
            .map_err(|e| format!("cannot write the body: {e}"))?;
        protect(&body_file);
        arguments.push("--data-binary".into());
        arguments.push(format!("@{}", body_file.display()));
    }
    arguments.push(url.into());

    let output = crate::process::command("curl")
        .args(&arguments)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run curl: {e} (the HTTP engine is the system's curl)"))?;
    let _ = fs::remove_file(&headers_file);
    let _ = fs::remove_file(&body_file);

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        let mut hint = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if hint.is_empty() {
            hint = format!("exit code {}", output.status.code().unwrap_or(-1));
        }
        Err(format!("request {method} {url} failed: {hint}"))
    }
}

/// Pulls a value out of the JSON response for later steps.
fn extract_value(response: &str, extract: &Extract, ctx: &mut Context) -> Result<(), String> {
    let value: Value = serde_json::from_str(response)
        .map_err(|_| format!("non-JSON response: cannot extract '{}'", extract.from))?;
    let mut current = &value;
    for segment in extract.from.split('/').filter(|s| !s.is_empty()) {
        current = current.get(segment).ok_or_else(|| {
            format!(
                "extract '{}': segment '{segment}' missing from the response",
                extract.from
            )
        })?;
    }
    let text = match current {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => {
            return Err(format!(
                "extract '{}': the extracted value is not a scalar",
                extract.from
            ))
        }
    };
    if let Some(field) = extract.into.strip_prefix("item.") {
        ctx.set_in_item(field, &text);
    } else {
        ctx.set(&extract.into, &text);
    }
    Ok(())
}

fn expand(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        home_dir().join(rest)
    } else {
        PathBuf::from(path)
    }
}

#[cfg(unix)]
fn protect(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

#[cfg(windows)]
fn protect(_path: &Path) {
    // On Windows, files in the user's home are readable by that user's
    // account only by default; no simple equivalent of mode 600.
}
