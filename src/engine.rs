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
use crate::ui::{Terminal, Tone, Ui};
use std::process::exit;
use std::sync::Arc;

// ------------------------------------------------------------------ loading

pub fn load_framework(sources: &Sources, id: &str) -> Result<(Framework, Recipe), String> {
    if !sources.frameworks().iter().any(|c| c == id) {
        return Err(format!("métier inconnu : « {id} »"));
    }
    let text = sources.framework(id).map_err(|e| format!("métier « {id} » : {e}"))?;
    let framework: Framework =
        toml::from_str(&text).map_err(|e| format!("métier « {id} » illisible : {e}"))?;
    let text = sources
        .recipe(&framework.tool.id)
        .map_err(|e| format!("outil « {} » : {e}", framework.tool.id))?;
    let recipe: Recipe = toml::from_str(&text)
        .map_err(|e| format!("recette « {} » illisible : {e}", framework.tool.id))?;
    if recipe.tool != framework.tool.id {
        return Err(format!(
            "la recette « {} » décrit l'outil « {} », le métier attend « {} »",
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
            .map_err(|e| format!("document « {} » du métier : {e}", document.path))?;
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

// ------------------------------------------------------------ shared logic

/// What the window and `aronde list` show about a framework.
pub struct Entry {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub description: Option<String>,
    pub license: Option<String>,
    pub tool_name: String,
    pub tool_description: Option<String>,
    /// Text of the "open the tool" button, when the recipe says how to
    /// open it on this system.
    pub launch: Option<String>,
    /// What the framework hands the tool, to show it: the instruction
    /// (if any), then each document (title, Markdown text).
    pub rules: Vec<(String, String)>,
}

/// Every framework available, readable or not (`Err` carries the
/// framework id and the reason).
pub fn entries(sources: &Sources) -> Vec<Result<Entry, (String, String)>> {
    sources
        .frameworks()
        .into_iter()
        .map(|id| match load_framework(sources, &id) {
            Ok((framework, recipe)) => Ok(Entry {
                launch: launch_label(&recipe),
                rules: rules(sources, &framework),
                id: framework.id,
                name: framework.name,
                summary: framework.summary,
                description: framework.description,
                license: framework.license,
                tool_name: recipe.name,
                tool_description: recipe.description,
            }),
            Err(e) => Err((id, e)),
        })
        .collect()
}

fn rules(sources: &Sources, framework: &crate::recipe::Framework) -> Vec<(String, String)> {
    let mut rules = Vec::new();
    if let Some(instruction) = framework.tool.params.get("instruction").and_then(|v| v.as_str()) {
        rules.push(("Consigne de l'assistant".to_string(), instruction.to_string()));
    }
    for document in &framework.tool.documents {
        let text = sources
            .framework_file(&framework.id, &document.path)
            .unwrap_or_else(|e| format!("Document illisible : {e}"));
        rules.push((document.title.clone(), text));
    }
    rules
}

fn launch_label(recipe: &Recipe) -> Option<String> {
    let launch = recipe.launch.as_ref()?;
    launch.command_here()?;
    Some(
        launch
            .label
            .clone()
            .unwrap_or_else(|| format!("Ouvrir {}", recipe.name)),
    )
}

/// Opens the tool of a framework, as its recipe describes; does not
/// wait for it.
pub fn open_tool(sources: &Sources, id: &str) -> Result<String, String> {
    let (framework, recipe) = load_framework(sources, id)?;
    let Some(command) = recipe.launch.as_ref().and_then(|l| l.command_here()) else {
        return Err(format!(
            "la recette de {} ne dit pas comment l'ouvrir sur ce système",
            recipe.name
        ));
    };
    let mut ctx = framework_context(&framework, &recipe, sources)?;
    let command = crate::substitution::substitute(command, &mut ctx)?;
    session::start_command(&command, &ctx)?;
    crate::journal::Journal::open().event(
        &framework.id,
        &recipe.tool,
        &format!("open the tool: {}", ctx.redact(&command)),
        &ctx.secrets,
    );
    Ok(format!("{} s'ouvre.", recipe.name))
}

/// State of a framework on this machine, without modifying anything.
pub struct Inspection {
    pub lines: Vec<(Tone, String)>,
    /// The tool itself is missing (not installed, not started).
    pub blocked: Option<String>,
    /// The tool is installed, only not started.
    pub closed: bool,
    pub done: usize,
    pub total: usize,
}

impl Inspection {
    pub fn complete(&self) -> bool {
        self.blocked.is_none() && self.done >= self.total
    }
}

/// The prerequisite failed: why, in words a beginner can act on, and
/// whether the tool is installed (only not started).
fn missing_tool(recipe: &Recipe, ctx: &mut Context) -> (String, bool) {
    let name = &recipe.name;
    match recipe.installed.as_ref().map(|check| session::evaluate(check, ctx)) {
        Some(Ok(true)) => (
            format!("{name} est installé mais pas ouvert. Ouvrez-le, puis vérifiez à nouveau."),
            true,
        ),
        Some(Ok(false)) => (
            format!("{name} n'est pas installé sur cet ordinateur. Installez-le, puis vérifiez à nouveau."),
            false,
        ),
        _ => (
            format!("{name} n'est pas installé, ou pas ouvert. Installez-le ou ouvrez-le, puis vérifiez à nouveau."),
            false,
        ),
    }
}

pub fn inspect(sources: &Sources, id: &str) -> Result<Inspection, String> {
    let (framework, recipe) = load_framework(sources, id)?;
    let mut ctx = framework_context(&framework, &recipe, sources)?;
    let mut result = Inspection { lines: Vec::new(), blocked: None, closed: false, done: 0, total: 0 };

    if let Some(check) = &recipe.prerequisite {
        match session::evaluate(check, &mut ctx) {
            Ok(true) => {}
            Ok(false) => {
                let (problem, closed) = missing_tool(&recipe, &mut ctx);
                result.blocked = Some(problem);
                result.closed = closed;
                return Ok(result);
            }
            Err(e) => {
                result.blocked = Some(e);
                return Ok(result);
            }
        }
    }

    for step in &recipe.steps {
        if !applies_here(&step.only_if) {
            result
                .lines
                .push((Tone::Skipped, format!("{} : ne concerne pas ce système", step.id)));
            continue;
        }
        if step.action.is_none() {
            result
                .lines
                .push((Tone::Info, format!("{} : étape d'information", step.id)));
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
                let title = item_title(&item);
                result.total += 1;
                let done_already = match &step.already {
                    Some(check) => {
                        matches!(session::evaluate(check, &mut item_context), Ok(true))
                    }
                    None => false,
                };
                if done_already {
                    result.done += 1;
                    result
                        .lines
                        .push((Tone::Same, format!("{} — « {title} » : déjà fait", step.id)));
                } else {
                    result
                        .lines
                        .push((Tone::Todo, format!("{} — « {title} » : à faire", step.id)));
                }
            }
            continue;
        }
        result.total += 1;
        if let Some(check) = &step.prerequisite {
            match session::evaluate(check, &mut ctx) {
                Ok(true) => {}
                Ok(false) => {
                    result
                        .lines
                        .push((Tone::Problem, format!("{} : prérequis manquant", step.id)));
                    continue;
                }
                Err(e) => {
                    result.lines.push((Tone::Problem, format!("{} : {e}", step.id)));
                    continue;
                }
            }
        }
        match &step.already {
            Some(check) => match session::evaluate(check, &mut ctx) {
                Ok(true) => {
                    result.done += 1;
                    result.lines.push((Tone::Same, format!("{} : déjà fait", step.id)));
                }
                Ok(false) => result.lines.push((Tone::Todo, format!("{} : à faire", step.id))),
                // The check needs a value only known during the
                // installation (an id returned by an earlier step).
                Err(_) => result.lines.push((
                    Tone::Todo,
                    format!("{} : à faire (vérifié pendant l'installation)", step.id),
                )),
            },
            None => result.lines.push((
                Tone::Todo,
                format!("{} : à faire (vérifié pendant l'installation)", step.id),
            )),
        }
    }
    Ok(result)
}

fn item_title(item: &toml::Value) -> String {
    text_value(item, "title")
        .or_else(|| text_value(item, "path"))
        .unwrap_or_else(|| "élément".into())
}

fn applies_here(only_if: &Option<String>) -> bool {
    match only_if {
        Some(system) => system == current_system(),
        None => true,
    }
}

pub enum Ending {
    /// Every step went through (or was already in place).
    Complete,
    /// Dry run: nothing was modified.
    Simulated,
    /// The tool is missing: nothing was attempted.
    Blocked(String),
    /// A step failed: what follows was not attempted.
    Interrupted,
}

pub struct Report {
    pub ending: Ending,
    pub done: usize,
    pub already: usize,
    pub skipped: usize,
}

/// Installs a framework, step by step, through `ui`.
pub fn install(sources: Sources, id: &str, dry_run: bool, ui: Arc<dyn Ui>) -> Result<Report, String> {
    let (framework, recipe) = load_framework(&sources, id)?;
    let mut ctx = framework_context(&framework, &recipe, &sources)?;
    let session = Session::new(Loaded { sources, framework, recipe }, dry_run, ui.clone());
    let recipe = session.recipe();
    let mut report = Report { ending: Ending::Complete, done: 0, already: 0, skipped: 0 };

    if let Some(check) = &recipe.prerequisite {
        let problem = match session::evaluate(check, &mut ctx) {
            Ok(true) => None,
            Ok(false) => Some(missing_tool(recipe, &mut ctx).0),
            Err(e) => Some(e),
        };
        if let Some(problem) = problem {
            session.note(&format!("global prerequisite not met: {problem} — nothing was attempted"), &ctx);
            report.ending = Ending::Blocked(problem);
            return Ok(report);
        }
    }

    let mut interrupted = false;
    for step in &recipe.steps {
        ui.step(&step.explanation);

        if let Some(system) = &step.only_if {
            if system != current_system() {
                ui.line(Tone::Skipped, &format!("Ne concerne pas ce système ({system} seulement)."));
                session.note(&format!("step '{}' not applicable ({system})", step.id), &ctx);
                report.skipped += 1;
                continue;
            }
        }

        if let Some(check) = &step.prerequisite {
            let problem = match session::evaluate(check, &mut ctx) {
                Ok(true) => None,
                Ok(false) => Some("Prérequis manquant".to_string()),
                Err(e) => Some(e),
            };
            if let Some(problem) = problem {
                ui.line(Tone::Problem, &format!("{problem} : l'installation s'arrête ici."));
                session.note(&format!("step '{}': {problem} — interruption", step.id), &ctx);
                interrupted = true;
                break;
            }
        }

        let step_already = if step.for_each.is_some() { None } else { step.already.as_ref() };
        if let Some(check) = step_already {
            match session::evaluate(check, &mut ctx) {
                Ok(true) => {
                    ui.line(Tone::Same, "Déjà fait, rien à refaire.");
                    session.note(&format!("step '{}' already done — skipped", step.id), &ctx);
                    report.already += 1;
                    continue;
                }
                Ok(false) => {}
                Err(e) => {
                    ui.line(Tone::Problem, &format!("{e} : l'installation s'arrête ici."));
                    session.note(&format!("step '{}': {e} — interruption", step.id), &ctx);
                    interrupted = true;
                    break;
                }
            }
        }

        let Some(action) = &step.action else {
            ui.line(Tone::Skipped, "Étape d'information, rien à lancer.");
            session.note(&format!("step '{}' informational", step.id), &ctx);
            report.skipped += 1;
            continue;
        };

        match &step.for_each {
            Some(list) => {
                let Some(items) = ctx.params.get(list).and_then(|v| v.as_array()).cloned() else {
                    ui.line(
                        Tone::Problem,
                        &format!("La liste « {list} » manque dans le métier : l'installation s'arrête ici."),
                    );
                    session.note(&format!("step '{}': list '{list}' missing", step.id), &ctx);
                    interrupted = true;
                    break;
                };
                if items.is_empty() {
                    ui.line(Tone::Skipped, "Rien à faire : la liste est vide.");
                    session.note(&format!("step '{}': list '{list}' empty", step.id), &ctx);
                    report.skipped += 1;
                    continue;
                }
                for item in items {
                    let mut item_context = ctx.with_item(&item);
                    let title = item_title(&item);
                    if let Some(check) = &step.already {
                        match session::evaluate(check, &mut item_context) {
                            Ok(true) => {
                                ui.line(Tone::Same, &format!("« {title} » : déjà fait."));
                                session.note(
                                    &format!("step '{}' — '{title}' already done", step.id),
                                    &item_context,
                                );
                                report.already += 1;
                                continue;
                            }
                            Ok(false) => {}
                            Err(e) => {
                                ui.line(Tone::Problem, &format!("« {title} » : {e}"));
                                session.note(
                                    &format!("step '{}' — '{title}': {e} — interruption", step.id),
                                    &item_context,
                                );
                                interrupted = true;
                                break;
                            }
                        }
                    }
                    match session.run(&step.id, action, &mut item_context) {
                        Ok(Conclusion::Done) => {
                            ui.line(Tone::Done, &format!("« {title} » : fait."));
                            report.done += 1;
                        }
                        Ok(Conclusion::AlreadyConform) => {
                            ui.line(Tone::Same, &format!("« {title} » : déjà conforme."));
                            report.already += 1;
                        }
                        Ok(Conclusion::Simulated) => {
                            ui.line(Tone::Simulated, &format!("« {title} » : simulé."));
                        }
                        Err(e) => {
                            ui.line(Tone::Problem, &format!("« {title} » : {e}"));
                            session.note(
                                &format!("step '{}' — '{title}': {e} — interruption", step.id),
                                &item_context,
                            );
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
                    ui.line(Tone::Done, "Fait.");
                    report.done += 1;
                }
                Ok(Conclusion::AlreadyConform) => {
                    ui.line(Tone::Same, "Déjà conforme, rien à faire.");
                    report.already += 1;
                }
                Ok(Conclusion::Simulated) => {
                    ui.line(Tone::Simulated, "Simulé : rien n'a été modifié.");
                }
                Err(e) => {
                    ui.line(Tone::Problem, &format!("{e} : l'installation s'arrête ici."));
                    session.note(&format!("step '{}': {e} — interruption", step.id), &ctx);
                    interrupted = true;
                    break;
                }
            },
        }
    }

    report.ending = if interrupted {
        Ending::Interrupted
    } else if dry_run {
        Ending::Simulated
    } else {
        Ending::Complete
    };
    Ok(report)
}

/// One sentence summing up a report, for the terminal and the window.
pub fn conclusion(report: &Report, name: &str) -> String {
    let counts = format!(
        "{} action(s) faite(s), {} déjà en place, {} sautée(s)",
        report.done, report.already, report.skipped
    );
    match &report.ending {
        Ending::Complete => format!("« {name} » est prêt : {counts}. Relancer ne refera rien."),
        Ending::Simulated => "Simulation terminée : rien n'a été modifié.".to_string(),
        Ending::Blocked(problem) => format!("Rien n'a été tenté. {problem}"),
        Ending::Interrupted => format!(
            "« {name} » est incomplet : {counts}. Corrigez le problème signalé et relancez : l'installation reprendra là où elle s'est arrêtée."
        ),
    }
}

// --------------------------------------------------------- command line

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    exit(1);
}

pub fn list() {
    let sources = sources::load();
    let entries = entries(&sources);
    if entries.is_empty() {
        println!("Aucun métier disponible.");
        println!(
            "Les métiers se téléchargent au lancement depuis {} (réseau nécessaire une fois), \
             ou se lisent dans ARONDE_SOURCES=<dossier>.",
            crate::catalog::origin()
        );
        return;
    }
    println!("Métiers disponibles :");
    println!();
    for entry in entries {
        match entry {
            Ok(entry) => {
                println!("  {} — {}", entry.name, entry.summary);
                println!("      outil : {} · fiche : aronde read {}", entry.tool_name, entry.id);
                if let Some(license) = &entry.license {
                    println!("      contenus sous licence {license}");
                }
                println!("      installer : aronde install {}", entry.id);
                println!();
            }
            Err((id, e)) => {
                println!("  {id} — illisible : {e}");
                println!();
            }
        }
    }
}

pub fn read(id: &str) {
    let sources = sources::load();
    if !sources.frameworks().iter().any(|c| c == id) {
        eprintln!("Métier inconnu : « {id} » (voir : aronde list)");
        exit(2);
    }
    match sources.readme(id) {
        Ok(text) => print!("{text}"),
        Err(e) => fail(&e),
    }
}

pub fn check(id: Option<&str>) {
    let sources = sources::load();
    let frameworks: Vec<String> = match id {
        Some(id) => {
            if !sources.frameworks().iter().any(|c| c == id) {
                eprintln!("Métier inconnu : « {id} » (voir : aronde list)");
                exit(2);
            }
            vec![id.to_string()]
        }
        None => sources.frameworks(),
    };
    let mut all_done = true;
    for id in frameworks {
        let (framework, recipe) = load_framework(&sources, &id).unwrap_or_else(|e| fail(&e));
        let inspection = inspect(&sources, &id).unwrap_or_else(|e| fail(&e));
        println!("Métier « {} » — outil : {}", framework.name, recipe.name);
        if let Some(problem) = &inspection.blocked {
            println!("  {} {problem}", Tone::Problem.symbol());
        }
        for (tone, text) in &inspection.lines {
            println!("  {} {text}", tone.symbol());
        }
        if inspection.complete() {
            println!("  → complet : rien à installer.");
        } else {
            all_done = false;
            println!("  → reste à faire : aronde install {}", framework.id);
        }
        println!();
    }
    if !all_done {
        exit(1);
    }
}

pub fn open_cli(id: &str) {
    let sources = sources::load();
    match open_tool(&sources, id) {
        Ok(message) => println!("{message}"),
        Err(e) => fail(&e),
    }
}

pub fn install_cli(id: &str, dry_run: bool, yes: bool) {
    let sources = sources::load();
    let (framework, recipe) = load_framework(&sources, id).unwrap_or_else(|e| fail(&e));
    println!("Métier « {} » — outil : {}", framework.name, recipe.name);
    if let Some(description) = &recipe.description {
        println!("Outil : {description}");
    }
    if let Some(description) = &framework.description {
        println!("{description}");
    }
    println!("La fiche, avant d'agir : aronde read {}", framework.id);

    if !dry_run && !yes {
        println!();
        if !Terminal.confirm(&format!("Appliquer ces {} étapes ?", recipe.steps.len())) {
            println!("Annulé : rien n'a été modifié.");
            return;
        }
    }

    let report = install(sources, id, dry_run, Arc::new(Terminal)).unwrap_or_else(|e| fail(&e));
    println!();
    println!("{}", conclusion(&report, &framework.name));
    match report.ending {
        Ending::Blocked(_) | Ending::Interrupted => exit(1),
        Ending::Simulated => {
            println!("Pour appliquer : aronde install {} (confirmation demandée, ou --yes).", framework.id)
        }
        Ending::Complete => {}
    }
}
