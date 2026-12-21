// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! Aronde — install, configure and check sovereign AI tools, business
//! framework by business framework. The engine knows no tool: every
//! installation is described in TOML recipes (`_tools/<id>/recipe.toml`)
//! tied to business frameworks (`<id>/framework.toml`), both kept in
//! the `aronde-metiers` repository and downloaded at startup.
//!
//! Principles: local first, fallback to a sovereign cloud; check before
//! acting and do only what is missing; back up every file before
//! modifying it; log every action; API keys go to the system keychain,
//! never displayed.

mod catalog;
mod engine;
mod journal;
mod keychain;
mod merge;
mod recipe;
mod session;
mod sources;
mod substitution;
mod update;

use std::process::exit;

const HELP: &str = "Aronde — install, configure and check sovereign AI tools.

Usage:
  aronde list                       List the available business frameworks
  aronde read <framework>           Read the guide of a framework (LISEZMOI)
  aronde check [<framework>]        Check the state of a framework, or all
  aronde install <framework>        Install and configure a framework
      [--dry-run]                     show everything, modify nothing
      [--yes]                         skip the confirmation

More:
  aronde version                    Version, platform and update status
  aronde help                       Show this help

Principles: check before acting, do only what is missing
(a second run has nothing to do), backup of every modified file,
journal of every action, API keys in the system keychain.

Update: Aronde and its business frameworks (aronde-metiers) are
checked at startup, at most once per day (ARONDE_NO_UPDATE=1 to
disable; ARONDE_SOURCES=<folder> to read local frameworks).
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first().map(String::as_str) else {
        print!("{HELP}");
        exit(2);
    };
    let rest = &args[1..];

    // Update at startup (silent unless a new version exists; never for
    // help).
    if !matches!(command, "help" | "--help" | "-h") {
        update::check_at_startup();
        catalog::sync_at_startup();
    }

    match command {
        "list" => engine::list(),
        "read" => match rest.first() {
            Some(framework) => engine::read(framework),
            None => usage_error("aronde read <framework>"),
        },
        "check" => engine::check(rest.first().map(String::as_str)),
        "install" => {
            let mut framework = None;
            let mut dry_run = false;
            let mut yes = false;
            for arg in rest {
                match arg.as_str() {
                    "--dry-run" => dry_run = true,
                    "--yes" => yes = true,
                    _ if arg.starts_with("--") => {
                        eprintln!("Unknown option: {arg}\n");
                        print!("{HELP}");
                        exit(2);
                    }
                    _ if framework.is_none() => framework = Some(arg.clone()),
                    _ => {
                        eprintln!("One framework at a time.\n");
                        exit(2);
                    }
                }
            }
            match framework {
                Some(f) => engine::install(&f, dry_run, yes),
                None => usage_error("aronde install <framework> [--dry-run] [--yes]"),
            }
        }
        "version" | "--version" => update::show(),
        "help" | "--help" | "-h" => print!("{HELP}"),
        _ => {
            eprintln!("Unknown command: {command}\n");
            print!("{HELP}");
            exit(2);
        }
    }
}

fn usage_error(example: &str) -> ! {
    eprintln!("Usage: {example}");
    exit(2);
}
