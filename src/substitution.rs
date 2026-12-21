// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! Substitution of the `{{…}}` patterns in recipes and templates:
//! - `{{home}}`: the user's home directory;
//! - `{{system}}`: `macos`, `linux` or `windows`;
//! - `{{keychain:account}}`: API key read from the system keychain
//!   (the value is remembered so it can be redacted from the journal);
//! - `{{param}}` or `{{item.field}}`: framework parameter or current
//!   element of a `for_each` loop;
//! - suffix `_json` (`{{instruction_json}}`, `{{item.content_json}}`):
//!   the value is escaped for use inside a JSON body;
//! - suffix `_as_json` (`{{rule_paths_as_json}}`): a list parameter is
//!   serialized as a JSON array (each string being substituted).

use crate::keychain;
use std::collections::HashMap;
use std::path::PathBuf;

/// The user's home directory: `$HOME` (Unix) or `%USERPROFILE%`
/// (Windows, where `$HOME` is rarely set).
pub fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

pub struct Context {
    /// Table of the framework parameters (framework.toml) and extracted
    /// variables (results of `extract`, e.g. `{{slug}}`).
    pub params: toml::Value,
    /// Current element of a `for_each` loop (table with `title`, `path`,
    /// `content`…).
    pub item: Option<toml::Value>,
    /// Values read from the keychain (account → value), redacted
    /// everywhere.
    pub secrets: HashMap<String, String>,
}

impl Context {
    pub fn new(params: toml::Value) -> Self {
        Self { params, item: None, secrets: HashMap::new() }
    }

    /// Clones the context, giving it the current loop element.
    pub fn with_item(&self, item: &toml::Value) -> Self {
        Self {
            params: self.params.clone(),
            item: Some(item.clone()),
            secrets: self.secrets.clone(),
        }
    }

    /// Sets a variable (framework parameter or extraction result).
    pub fn set(&mut self, key: &str, value: &str) {
        if let Some(table) = self.params.as_table_mut() {
            table.insert(key.into(), toml::Value::String(value.into()));
        }
    }

    /// Sets a field of the current loop element.
    pub fn set_in_item(&mut self, key: &str, value: &str) {
        if let Some(table) = self.item.as_mut().and_then(|i| i.as_table_mut()) {
            table.insert(key.into(), toml::Value::String(value.into()));
        }
    }

    /// Replaces any secret value with "[keychain:account]".
    pub fn redact(&self, text: &str) -> String {
        let mut clean = text.to_string();
        for (account, value) in &self.secrets {
            if value.len() > 3 {
                clean = clean.replace(value.as_str(), &format!("[keychain:{account}]"));
            }
        }
        clean
    }
}

/// Escapes and quotes a string for a JSON document.
fn json_string(s: &str) -> String {
    serde_json::to_string(&serde_json::Value::String(s.to_string()))
        .unwrap_or_else(|_| "\"\"".to_string())
}

/// Escapes a string for insertion between quotes inside a JSON body.
fn to_json(s: &str) -> String {
    let enc = json_string(s);
    enc[1..enc.len() - 1].to_string()
}

/// Serializes a list of parameters as a JSON array, substituting each
/// string (for JSON templates: `{{rule_paths_as_json}}`).
fn list_as_json(list: &[toml::Value], ctx: &mut Context) -> String {
    let mut elements = Vec::with_capacity(list.len());
    for value in list {
        let element = match value {
            toml::Value::String(s) => match substitute(s, ctx) {
                Ok(sub) => json_string(&sub),
                Err(_) => json_string(s),
            },
            toml::Value::Integer(i) => i.to_string(),
            toml::Value::Float(f) => f.to_string(),
            toml::Value::Boolean(b) => b.to_string(),
            _ => "null".to_string(),
        };
        elements.push(element);
    }
    format!("[{}]", elements.join(", "))
}

/// Looks a value up by its path (`param` or `item.field`).
fn lookup(ctx: &Context, key: &str) -> Option<toml::Value> {
    if let Some((root, field)) = key.split_once('.') {
        if root != "item" {
            return None;
        }
        return ctx.item.as_ref()?.get(field).cloned();
    }
    ctx.params.get(key).cloned()
}

/// Replaces every `{{…}}` pattern of a text.
pub fn substitute(pattern: &str, ctx: &mut Context) -> Result<String, String> {
    let mut out = String::with_capacity(pattern.len() + 32);
    let mut rest = pattern;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        rest = &rest[start + 2..];
        let Some(end) = rest.find("}}") else {
            return Err(format!("unclosed \"{{{{\" pattern in \"{pattern}\""));
        };
        out.push_str(&resolve(ctx, rest[..end].trim())?);
        rest = &rest[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

fn resolve(ctx: &mut Context, key: &str) -> Result<String, String> {
    match key {
        "home" => return Ok(home_dir().to_string_lossy().to_string()),
        "system" => return Ok(crate::session::current_system().to_string()),
        _ => {}
    }
    if let Some(account) = key.strip_prefix("keychain:") {
        if let Some(value) = ctx.secrets.get(account) {
            return Ok(value.clone());
        }
        let value = keychain::read(account)
            .map_err(|_| format!("no key '{account}' in the system keychain"))?;
        ctx.secrets.insert(account.to_string(), value.clone());
        return Ok(value);
    }
    if let Some(name) = key.strip_suffix("_as_json") {
        if let Some(toml::Value::Array(list)) = lookup(ctx, name) {
            return Ok(list_as_json(&list, ctx));
        }
    }
    let (name, as_json) = match key.strip_suffix("_json") {
        Some(base) => (base, true),
        None => (key, false),
    };
    let raw = match lookup(ctx, name) {
        Some(toml::Value::String(s)) => s,
        Some(toml::Value::Integer(i)) => i.to_string(),
        Some(toml::Value::Float(f)) => f.to_string(),
        Some(toml::Value::Boolean(b)) => b.to_string(),
        Some(_) => {
            return Err(format!(
                "parameter '{name}': a list cannot be substituted here (use for_each)"
            ))
        }
        None => return Err(format!("unknown parameter '{name}'")),
    };
    Ok(if as_json { to_json(&raw) } else { raw })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simple_context() -> Context {
        let mut params = toml::Table::new();
        params.insert(
            "phrase".into(),
            toml::Value::String("say « hello »".into()),
        );
        params.insert(
            "numbers".into(),
            toml::Value::Array(vec![
                toml::Value::String("one".into()),
                toml::Value::String("two".into()),
            ]),
        );
        Context::new(toml::Value::Table(params))
    }

    #[test]
    fn escapes_for_json() {
        let mut ctx = simple_context();
        let result = substitute("{\"text\": \"{{phrase_json}}\"}", &mut ctx).unwrap();
        let value: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(value["text"], serde_json::json!("say « hello »"));
    }

    #[test]
    fn list_as_json_array() {
        let mut ctx = simple_context();
        let result = substitute("{{numbers_as_json}}", &mut ctx).unwrap();
        let value: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(value, serde_json::json!(["one", "two"]));
    }

    #[test]
    fn field_of_an_item() {
        let ctx = simple_context();
        let mut item = toml::Table::new();
        item.insert("title".into(), toml::Value::String("Method".into()));
        let mut with = ctx.with_item(&toml::Value::Table(item));
        assert_eq!(substitute("{{item.title}}", &mut with).unwrap(), "Method");
        assert_eq!(
            substitute("[\"{{item.title_json}}\"]", &mut with).unwrap(),
            "[\"Method\"]"
        );
    }

    #[test]
    fn unknown_parameter_reported() {
        let mut ctx = simple_context();
        assert!(substitute("{{missing}}", &mut ctx).is_err());
    }
}
