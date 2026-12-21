// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! Types of the TOML files: business frameworks
//! (<id>/framework.toml) and tool recipes
//! (_tools/<id>/recipe.toml). The engine only runs what is described
//! here — it knows no tool by itself.

use serde::Deserialize;

/// Business framework: what a given trade expects from a tool, and the
/// parameters to pass it (instruction, documents, rules…).
#[derive(Deserialize)]
pub struct Framework {
    pub id: String,
    pub name: String,
    /// One-line summary (shown by `aronde list`).
    pub summary: String,
    #[serde(default)]
    pub description: Option<String>,
    /// License of the framework contents (e.g. "CC BY-SA 4.0").
    #[serde(default)]
    pub license: Option<String>,
    pub tool: Tool,
}

#[derive(Deserialize)]
pub struct Tool {
    /// Identifier of the recipe to use (_tools/<id>/recipe.toml).
    pub id: String,
    /// Parameters substituted inside the recipe ({{workspace_name}},
    /// {{instruction}}…).
    #[serde(default)]
    pub params: toml::Table,
    /// Framework documents (path relative to the framework folder):
    /// reachable in `for_each = "documents"` loops through
    /// {{item.title}}, {{item.path}} and {{item.content}}.
    #[serde(default)]
    pub documents: Vec<Document>,
}

#[derive(Deserialize, Clone)]
pub struct Document {
    pub title: String,
    pub path: String,
}

/// Recipe of a tool: a sequence of generic steps.
#[derive(Deserialize)]
pub struct Recipe {
    /// Identifier of the tool (must match the folder).
    pub tool: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Global prerequisite: if it fails, nothing runs.
    #[serde(default)]
    pub prerequisite: Option<Check>,
    /// How to open the tool (the app's "Ouvrir" button).
    #[serde(default)]
    pub launch: Option<Launch>,
    /// Is the tool on the machine? Used when the prerequisite fails,
    /// to tell "installed but not started" from "not installed".
    #[serde(default)]
    pub installed: Option<Check>,
    pub steps: Vec<Step>,
}

/// Opening the tool: one shell command per system (`command` serves
/// every system that has no variant of its own). Started without
/// waiting: a desktop app opens, a terminal tool opens in a terminal.
#[derive(Deserialize, Clone)]
pub struct Launch {
    /// Button text; "Ouvrir <name>" by default.
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub command_macos: Option<String>,
    #[serde(default)]
    pub command_linux: Option<String>,
    #[serde(default)]
    pub command_windows: Option<String>,
}

impl Launch {
    /// The command for this system, if the recipe gives one.
    pub fn command_here(&self) -> Option<&str> {
        let specific = match crate::session::current_system() {
            "macos" => &self.command_macos,
            "windows" => &self.command_windows,
            _ => &self.command_linux,
        };
        specific.as_deref().or(self.command.as_deref())
    }
}

#[derive(Deserialize, Clone)]
pub struct Step {
    pub id: String,
    /// Explanation shown before acting.
    pub explanation: String,
    /// Restrict to one system: "macos", "linux" or "windows".
    #[serde(default)]
    pub only_if: Option<String>,
    /// Must succeed for the step to run.
    #[serde(default)]
    pub prerequisite: Option<Check>,
    /// "Already done": if the check passes, the step is skipped
    /// (second run = nothing to do).
    #[serde(default)]
    pub already: Option<Check>,
    /// Name of a list parameter (e.g. "documents"): the step runs for
    /// each element, substituted through {{item.field}}.
    #[serde(default)]
    pub for_each: Option<String>,
    /// Action to take. A step without an action is information only
    /// (its explanation is shown, nothing runs).
    #[serde(default)]
    pub action: Option<Action>,
}

/// Check: a prerequisite (must pass) or an "already done" probe
/// (if it passes, the work is not redone).
#[derive(Deserialize, Clone)]
#[serde(untagged)]
pub enum Check {
    /// Shell command (`sh -c` on Unix, `cmd /C` on Windows): exit code 0
    /// = check passed. Check commands are silent; keys travel through
    /// `$ARONDE_KEYCHAIN_ACCOUNT` (Unix) or `%ARONDE_KEYCHAIN_ACCOUNT%`
    /// (Windows). When the syntax differs (`findstr` instead of
    /// `grep`…), `command_windows` replaces `command` on Windows.
    Command {
        command: String,
        #[serde(default)]
        command_windows: Option<String>,
    },
    /// The file exists (path substituted).
    File { path: String },
    /// A key for this account exists in the system keychain.
    Keychain { account: String },
}

#[derive(Deserialize, Clone)]
#[serde(tag = "type")]
pub enum Action {
    /// Write a file (template content substituted). Backs the target up
    /// as <path>.aronde-<timestamp> if it changes.
    #[serde(rename = "file")]
    File {
        /// Template path, relative to the framework or tool folder.
        source: String,
        target: String,
    },
    /// Shell command, visible output (`sh -c` on Unix, `cmd /C` on
    /// Windows; `command_windows` replaces `command` on Windows).
    #[serde(rename = "command")]
    Command {
        command: String,
        #[serde(default)]
        command_windows: Option<String>,
    },
    /// HTTP request through the system's curl.
    #[serde(rename = "request")]
    Request {
        url: String,
        /// GET, POST, PATCH… (POST by default).
        #[serde(default)]
        method: Option<String>,
        /// "Name: value" headers, one per entry.
        #[serde(default)]
        headers: Vec<String>,
        /// Body (substituted) — escape with the *_json variants.
        #[serde(default)]
        body: Option<String>,
        /// Pull a value out of the response for later steps.
        #[serde(default)]
        extract: Option<Extract>,
    },
    /// Merge a JSON template (substituted) into an existing file,
    /// losing neither the existing content nor the key order.
    #[serde(rename = "json_merge")]
    JsonMerge {
        /// Template path, relative to the framework or tool folder.
        source: String,
        target: String,
    },
    /// Store an API key in the system keychain (masked prompt if
    /// missing, never displayed).
    #[serde(rename = "keychain")]
    Keychain {
        account: String,
        /// What the key opens, shown when prompting.
        label: String,
    },
}

#[derive(Deserialize, Clone)]
pub struct Extract {
    /// Path within the JSON response, segments separated by "/"
    /// (e.g. "workspace/slug").
    pub from: String,
    /// Name of the variable to create ({{slug}}) or field of the
    /// current loop item (e.g. "item.location").
    pub into: String,
}
