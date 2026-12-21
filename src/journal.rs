// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! Journal: every action, check, backup or skip is recorded in
//! `~/.aronde/journal/YYYY-MM-DD.log`, one line per event.
//! Timestamp computed without any external dependency (UTC).

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Journal {
    path: PathBuf,
}

impl Journal {
    pub fn open() -> Journal {
        let (date, _) = timestamp();
        let mut folder = crate::substitution::home_dir();
        folder.push(".aronde");
        folder.push("journal");
        let _ = fs::create_dir_all(&folder);
        folder.push(format!("{date}.log"));
        Journal { path: folder }
    }

    /// Records an event, redacting secret values.
    pub fn event(
        &self,
        framework: &str,
        tool: &str,
        text: &str,
        secrets: &HashMap<String, String>,
    ) {
        let (_, time) = timestamp();
        let mut clean = text.to_string();
        for (account, value) in secrets {
            if value.len() > 3 {
                clean = clean.replace(value.as_str(), &format!("[keychain:{account}]"));
            }
        }
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            let _ = writeln!(file, "{time}\t{framework}/{tool}\t{clean}");
        }
    }
}

/// Seconds since the epoch → (year, month, day, hour, minute, second).
/// "civil from days" algorithm (Howard Hinnant), no external library.
fn split_time(seconds: u64) -> (u32, u32, u32, u32, u32, u32) {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let (hour, minute, second) = (
        rest / 3_600,
        (rest % 3_600) / 60,
        rest % 60,
    );

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };

    (
        year as u32 + u32::from(month <= 2),
        month as u32,
        day as u32,
        hour as u32,
        minute as u32,
        second as u32,
    )
}

fn now() -> (u32, u32, u32, u32, u32, u32) {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => split_time(d.as_secs()),
        Err(_) => (1970, 1, 1, 0, 0, 0),
    }
}

/// ("YYYY-MM-DD" date, "HH:MM:SS" time).
pub fn timestamp() -> (String, String) {
    let (y, mo, d, h, mi, s) = now();
    (
        format!("{y:04}-{mo:02}-{d:02}"),
        format!("{h:02}:{mi:02}:{s:02}"),
    )
}

/// Compact timestamp "YYYY-MM-DD-HHMMSS" (names of backups).
pub fn compact_timestamp() -> String {
    let (y, mo, d, h, mi, s) = now();
    format!("{y:04}-{mo:02}-{d:02}-{h:02}{mi:02}{s:02}")
}

#[cfg(test)]
mod tests {
    use super::split_time;

    #[test]
    fn known_dates() {
        assert_eq!(split_time(0), (1970, 1, 1, 0, 0, 0));
        // December 19, 2026, 10:42:48 UTC (verified epoch)
        assert_eq!(split_time(1_797_676_968), (2026, 12, 19, 10, 42, 48));
        // March 1, 2024 (leap year): 1_709_251_200 s
        assert_eq!(split_time(1_709_251_200), (2024, 3, 1, 0, 0, 0));
    }
}
