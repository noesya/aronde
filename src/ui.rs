// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! What the engine needs from whoever shows it: the terminal (command
//! line) or the window (app). The engine never prints by itself, so
//! the same installation runs identically in both.

use std::io::{self, Write};

/// Nature of a line, shown as a symbol in the terminal and as a
/// colour and an icon in the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    /// Something was done.
    Done,
    /// Already in place: nothing to redo.
    Same,
    /// Simulated (dry run).
    Simulated,
    /// Not applicable, informational, skipped.
    Skipped,
    /// Still to do (status check).
    Todo,
    /// Error or unmet prerequisite.
    Problem,
    /// Neutral information.
    Info,
}

impl Tone {
    pub fn symbol(self) -> &'static str {
        match self {
            Tone::Done => "✓",
            Tone::Same => "=",
            Tone::Simulated => "~",
            Tone::Skipped => "—",
            Tone::Todo => "•",
            Tone::Problem => "✗",
            Tone::Info => "·",
        }
    }
}

pub trait Ui: Send + Sync {
    /// A new step starts: its explanation, shown before acting.
    fn step(&self, explanation: &str);
    /// A result or remark about the current step.
    fn line(&self, tone: Tone, text: &str);
    /// One line printed by a command of the recipe.
    fn output(&self, text: &str);
    /// A yes/no question; no answer means no.
    fn confirm(&self, question: &str) -> bool;
    /// Asks for a key, never displayed; `Err` when nothing was given.
    fn secret(&self, label: &str) -> Result<String, String>;
}

/// The command line.
pub struct Terminal;

impl Ui for Terminal {
    fn step(&self, explanation: &str) {
        println!();
        println!("— {explanation}");
    }

    fn line(&self, tone: Tone, text: &str) {
        println!("  {} {text}", tone.symbol());
    }

    fn output(&self, text: &str) {
        println!("    {text}");
    }

    fn confirm(&self, question: &str) -> bool {
        print!("{question} (o/N) ");
        let _ = io::stdout().flush();
        let mut answer = String::new();
        if io::stdin().read_line(&mut answer).is_err() {
            return false;
        }
        matches!(
            answer.trim().to_lowercase().as_str(),
            "o" | "oui" | "y" | "yes"
        )
    }

    fn secret(&self, label: &str) -> Result<String, String> {
        crate::keychain::prompt(label)
    }
}
