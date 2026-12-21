// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! Execution engine: it knows no tool. It loads a framework
//! (<id>/framework.toml), the recipe of its tool
//! (_tools/<id>/recipe.toml), then runs the described steps.
//! Principles:
//! - every step carries an explanation, shown before acting;
//! - check before acting, do only what is missing
//!   (a second run does nothing);
//! - every modified file is backed up before being touched;
//! - every action is logged;
//! - API keys go to the system keychain, never displayed.

use crate::keychain;
use crate::recipe::{Action, Check, Framework, Recipe};
use crate::session::{self, Conclusion, Loaded, Session, current_system};
use crate::sources::{self, Sources};
use crate::substitution::Context;
use std::io::{self, Write};
use std::process::exit;

// ------------------------------------------------------------------ loading

fn load_framework(sources: &Sources, id: &str) -> Result<(Framework, Recipe), String> {
    if !sources.frameworks().iter().any(|c| c == id) {
        return Err(format!("unknown framework '{id}' — see: aronde list"));
    }
    let text = sources.framework(id).map_err(|e| format!("framework '{id}': {e}"))?;
    let framework: Framework =
        toml::from_str(&text).map_err(|e| format!("framework '{id}' unreadable: {e}"))?;
    let text = sources
        .recipe(&framework.tool.id)
        .map_err(|e| format!("tool '{}': {e}", framework.tool.id))?;
    let recipe: Recipe = toml::from_str(&text)
        .map_err(|e| format!("recipe '{}' unreadable: {e}", framework.tool.id))?;
    if recipe.tool != framework.tool.id {
        return Err(format!(
            "recipe '{}' declares tool '{}', framework expects '{}'",
            framework.tool.id, recipe.tool, framework.tool.id
        ));
    }
    Ok((framework, recipe))
}

/// Framework parameters + documents (with their content) + preloading of
/// the keychain accounts declared by the recipe (for the commands that
/// reference them through $ARONDE_KEYCHAIN_ACCOUNT).
fn framework_context(
    framework: &Framework,
    recipe: &Recipe,
    sources: &Sources,
) -> Result<Context, String> {
    let mut params = framework.tool.params.clone();
    let mut documents = Vec::new();
    for document in &framework.tool.documents {
        let content = sources
            .framework_file(&framework.id, &document.path)
            .map_err(|e| format!("document '{}' of the framework: {e}", document.path))?;
        let mut item = toml::Table::new();
        item.insert("title".into(), toml::Value::String(document.title.clone()));
        item.insert("path".into(), toml::Value::String(document.path.clone()));
        item.insert("content".into(), toml::Value::String(content));
        documents.push(toml::Value::Table(item));
    }
    if !documents.is_empty() {
        params.insert("documents".into(), toml::Value::Array(documents));
    }
    let mut ctx = Context::new(toml::Value::Table(params));
    for step in &recipe.steps {
        if let Some(Check::Keychain { account }) = &step.prerequisite {
            load_secret(&mut ctx, account);
        }
        if let Some(Check::Keychain { account }) = &step.already {
            load_secret(&mut ctx, account);
        }
        if let Some(Action::Keychain { account, .. }) = &step.action {
            load_secret(&mut ctx, account);
        }
    }
    if let Some(Check::Keychain { account }) = &recipe.prerequisite {
        load_secret(&mut ctx, account);
    }
    Ok(ctx)
}

fn load_secret(ctx: &mut Context, account: &str) {
    if ctx.secrets.contains_key(account) {
        return;
    }
    if let Ok(value) = keychain::read(account) {
        ctx.secrets.insert(account.to_string(), value);
    }
}

fn text_value(value: &toml::Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

// ----------------------------------------------------------------- commands

pub fn list() {
    let sources = sources::load();
    let frameworks = sources.frameworks();
    if frameworks.is_empty() {
        println!("No framework available.");
        println!(
            "The business frameworks are downloaded at startup from \
             codeberg.org/noesya/aronde-metiers (network needed once), \
             or read from ARONDE_SOURCES=<folder>."
        );
        return;
    }
    println!("Available frameworks:");
    println!();
    for id in frameworks {
        match load_framework(&sources, &id) {
            Ok((framework, recipe)) => {
                println!("  {} — {}", framework.name, framework.summary);
                println!(
                    "      tool: {} · guide: aronde read {}",
                    recipe.name, framework.id
                );
                if let Some(license) = &framework.license {
                    println!("      contents under {license} license");
                }
                println!("      install: aronde install {}", framework.id);
                println!();
            }
            Err(e) => {
                println!("  {id} — unreadable: {e}");
                println!();
            }
        }
    }
}

pub fn read(id: &str) {
    let sources = sources::load();
    if !sources.frameworks().iter().any(|c| c == id) {
        eprintln!("Unknown framework '{id}' — see: aronde list");
        exit(2);
    }
    match sources.readme(id) {
        Ok(text) => print!("{text}"),
        Err(e) => {
            eprintln!("{e}");
            exit(1);
        }
    }
}

pub fn check(id: Option<&str>) {
    let sources = sources::load();
    let frameworks: Vec<String> = match id {
        Some(id) => {
            if !sources.frameworks().iter().any(|c| c == id) {
                eprintln!("Unknown framework '{id}' — see: aronde list");
                exit(2);
            }
            vec![id.to_string()]
        }
        None => sources.frameworks(),
    };
    let mut all_done = true;
    for id in frameworks {
        let (framework, recipe) = match load_framework(&sources, &id) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("{e}");
                exit(1);
            }
        };
        let mut ctx = match framework_context(&framework, &recipe, &sources) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("{e}");
                exit(1);
            }
        };
        println!("Framework '{}' — tool: {}", framework.name, recipe.name);

        let mut blocking = false;
        if let Some(check) = &recipe.prerequisite {
            match session::evaluate(check, &mut ctx) {
                Ok(true) => {}
                Ok(false) => {
                    println!(
                        "  ✗ Tool prerequisite not met — install or start {} first.",
                        recipe.name
                    );
                    blocking = true;
                }
                Err(e) => {
                    println!("  ✗ {e}");
                    blocking = true;
                }
            }
        }

        let (mut done, mut total) = (0usize, 0usize);
        if !blocking {
            for step in &recipe.steps {
                if !applies_here(&step.only_if) {
                    println!("  — {}: not applicable on this system", step.id);
                    continue;
                }
                if step.action.is_none() {
                    println!("  · {}: informational step", step.id);
                    continue;
                }
                if let Some(list) = &step.for_each {
                    // Loop step: the check runs per element.
                    let items = ctx
                        .params
                        .get(list)
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    for item in items {
                        let mut item_context = ctx.with_item(&item);
                        let title = text_value(&item, "title")
                            .or_else(|| text_value(&item, "path"))
                            .unwrap_or_else(|| "element".into());
                        total += 1;
                        let done_already = match &step.already {
                            Some(check) => {
                                matches!(session::evaluate(check, &mut item_context), Ok(true))
                            }
                            None => false,
                        };
                        if done_already {
                            done += 1;
                            println!("  ✓ {} — '{title}': already done", step.id);
                        } else {
                            println!("  • {} — '{title}': to do", step.id);
                        }
                    }
                    continue;
                }
                total += 1;
                if let Some(check) = &step.prerequisite {
                    match session::evaluate(check, &mut ctx) {
                        Ok(true) => {}
                        Ok(false) => {
                            println!("  ! {}: missing prerequisite", step.id);
                            continue;
                        }
                        Err(e) => {
                            println!("  ? {}: {e}", step.id);
                            continue;
                        }
                    }
                }
                match &step.already {
                    Some(check) => match session::evaluate(check, &mut ctx) {
                        Ok(true) => {
                            done += 1;
                            println!("  ✓ {}: already done", step.id);
                        }
                        Ok(false) => println!("  • {}: to do", step.id),
                        Err(e) => println!("  ? {}: {e}", step.id),
                    },
                    None => println!("  • {}: to do (verified at install time)", step.id),
                }
            }
        }

        if blocking || done < total {
            all_done = false;
            println!("  → remaining: aronde install {}", framework.id);
        } else {
            println!("  → complete: nothing to install.");
        }
        println!();
    }
    if !all_done {
        exit(1);
    }
}

fn applies_here(only_if: &Option<String>) -> bool {
    match only_if {
        Some(system) => system == current_system(),
        None => true,
    }
}

pub fn install(id: &str, dry_run: bool, yes: bool) {
    let sources = sources::load();
    let (framework, recipe) = match load_framework(&sources, id) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{e}");
            exit(1);
        }
    };
    let mut ctx = match framework_context(&framework, &recipe, &sources) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{e}");
            exit(1);
        }
    };
    let session = Session::new(Loaded { sources, framework, recipe }, dry_run);
    let framework = session.framework();
    let recipe = session.recipe();

    println!("Framework '{}' — tool: {}", framework.name, recipe.name);
    if let Some(description) = &recipe.description {
        println!("Tool: {description}");
    }
    if let Some(description) = &framework.description {
        println!("{description}");
    }
    println!("Guide, before acting: aronde read {}", framework.id);
    println!();

    if let Some(check) = &recipe.prerequisite {
        match session::evaluate(check, &mut ctx) {
            Ok(true) => {}
            Ok(false) => {
                println!("✗ Tool prerequisite not met — nothing was attempted.");
                println!("  Install or start {} first, then run again.", recipe.name);
                session.note("global prerequisite not met — nothing was attempted", &ctx);
                exit(1);
            }
            Err(e) => {
                println!("✗ {e} — nothing was attempted.");
                session.note(&format!("global prerequisite: {e}"), &ctx);
                exit(1);
            }
        }
    }

    if !dry_run && !yes {
        print!("Apply these {} steps (y/N)? ", recipe.steps.len());
        let _ = io::stdout().flush();
        let mut answer = String::new();
        let _ = io::stdin().read_line(&mut answer);
        let answer = answer.trim().to_lowercase();
        if !matches!(answer.as_str(), "y" | "yes") {
            println!("Cancelled — nothing was modified.");
            println!(
                "Status: aronde check {} · guide: aronde read {}",
                framework.id, framework.id
            );
            return;
        }
    }

    let mut done = 0usize;
    let mut already_done = 0usize;
    let mut skipped = 0usize;
    let mut errors = 0usize;
    let mut interrupted = false;

    for step in &recipe.steps {
        println!();
        println!("— {}", step.explanation);

        if let Some(system) = &step.only_if {
            if system != current_system() {
                println!("  (not applicable here: {system} only, skipped)");
                session.note(
                    &format!("step '{}' not applicable ({system})", step.id),
                    &ctx,
                );
                skipped += 1;
                continue;
            }
        }

        if let Some(check) = &step.prerequisite {
            match session::evaluate(check, &mut ctx) {
                Ok(true) => {}
                Ok(false) => {
                    println!("  ✗ Prerequisite not met — install interrupted, nothing further is attempted.");
                    session.note(
                        &format!("step '{}': prerequisite not met — interruption", step.id),
                        &ctx,
                    );
                    errors += 1;
                    interrupted = true;
                    break;
                }
                Err(e) => {
                    println!("  ✗ {e} — install interrupted.");
                    session.note(
                        &format!("step '{}': {e} — interruption", step.id),
                        &ctx,
                    );
                    errors += 1;
                    interrupted = true;
                    break;
                }
            }
        }

        let step_already = if step.for_each.is_some() {
            None
        } else {
            step.already.as_ref()
        };
        if let Some(check) = step_already {
            match session::evaluate(check, &mut ctx) {
                Ok(true) => {
                    println!("  ✓ Already done — nothing to redo.");
                    session.note(&format!("step '{}' already done — skipped", step.id), &ctx);
                    already_done += 1;
                    continue;
                }
                Ok(false) => {}
                Err(e) => {
                    println!("  ✗ {e} — install interrupted.");
                    session.note(
                        &format!("step '{}': {e} — interruption", step.id),
                        &ctx,
                    );
                    errors += 1;
                    interrupted = true;
                    break;
                }
            }
        }

        let Some(action) = &step.action else {
            println!("  (informational step — nothing to run)");
            session.note(&format!("step '{}' informational", step.id), &ctx);
            skipped += 1;
            continue;
        };

        match &step.for_each {
            Some(list) => {
                let items = ctx.params.get(list).and_then(|v| v.as_array()).cloned();
                let Some(items) = items else {
                    println!("  ✗ list '{list}' missing from the framework parameters — interruption.");
                    session.note(
                        &format!("step '{}': list '{list}' missing", step.id),
                        &ctx,
                    );
                    errors += 1;
                    interrupted = true;
                    break;
                };
                if items.is_empty() {
                    println!("  (no element in '{list}' — nothing to do)");
                    session.note(
                        &format!("step '{}': list '{list}' empty", step.id),
                        &ctx,
                    );
                    skipped += 1;
                    continue;
                }
                for item in items {
                    let mut item_context = ctx.with_item(&item);
                    let title = text_value(&item, "title")
                        .or_else(|| text_value(&item, "path"))
                        .unwrap_or_else(|| "element".into());
                    if let Some(check) = &step.already {
                        match session::evaluate(check, &mut item_context) {
                            Ok(true) => {
                                println!("  ✓ '{title}': already done");
                                session.note(
                                    &format!("step '{}' — '{title}' already done", step.id),
                                    &item_context,
                                );
                                already_done += 1;
                                continue;
                            }
                            Ok(false) => {}
                            Err(e) => {
                                println!("  ✗ '{title}': {e} — interruption.");
                                session.note(
                                    &format!("step '{}' — '{title}': {e} — interruption", step.id),
                                    &item_context,
                                );
                                errors += 1;
                                interrupted = true;
                                break;
                            }
                        }
                    }
                    match session.run(&step.id, action, &mut item_context) {
                        Ok(Conclusion::Done) => {
                            println!("  ✓ '{title}': done.");
                            done += 1;
                        }
                        Ok(Conclusion::AlreadyConform) => {
                            println!("  = '{title}': already conform, nothing to do.");
                            already_done += 1;
                        }
                        Ok(Conclusion::Simulated) => {
                            println!("  ~ '{title}': simulated.");
                        }
                        Err(e) => {
                            println!("  ✗ '{title}': {e} — interruption.");
                            session.note(
                                &format!("step '{}' — '{title}': {e} — interruption", step.id),
                                &item_context,
                            );
                            errors += 1;
                            interrupted = true;
                            break;
                        }
                    }
                }
                if interrupted {
                    break;
                }
            }
            None => match session.run(&step.id, action, &mut ctx) {
                Ok(Conclusion::Done) => {
                    println!("  ✓ Done.");
                    done += 1;
                }
                Ok(Conclusion::AlreadyConform) => {
                    println!("  = Already conform, nothing to do.");
                    already_done += 1;
                }
                Ok(Conclusion::Simulated) => {
                    println!("  ~ Simulated — no real modification.");
                }
                Err(e) => {
                    println!("  ✗ {e} — install interrupted.");
                    session.note(&format!("step '{}': {e} — interruption", step.id), &ctx);
                    errors += 1;
                    interrupted = true;
                    break;
                }
            },
        }
    }

    println!();
    if interrupted || errors > 0 {
        println!(
            "Framework '{}' incomplete: {done} action(s) taken, {already_done} already conform, {skipped} skipped.",
            framework.name
        );
        println!(
            "Fix the reported issue and run again — it will resume where it stopped: aronde install {}",
            framework.id
        );
        exit(1);
    }
    if dry_run {
        println!("Simulation over — nothing was modified.");
        println!(
            "To apply: aronde install {} (confirmation asked, or --yes).",
            framework.id
        );
    } else {
        println!(
            "Framework '{}': {done} action(s) taken, {already_done} already conform, {skipped} skipped.",
            framework.name
        );
        println!(
            "A second run will do nothing: aronde check {} · guide: aronde read {}",
            framework.id, framework.id
        );
    }
}
