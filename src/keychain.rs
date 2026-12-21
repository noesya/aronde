// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! System keychain, service "aronde": API keys live here, never
//! displayed, never written to a file.
//! - macOS: `security` (Keychain Access). The write goes through the
//!   standard input of `security -i` so the value never shows up in
//!   the process list.
//! - Linux: `secret-tool` (Secret Service / libsecret), value passed on
//!   standard input.
//! - Windows: Credential Manager (PasswordVault) driven by PowerShell;
//!   the script arrives on the standard input of
//!   `powershell -Command -`, the value is never an argument.
//! Every write is read back and compared before being declared
//! successful.

use std::io::{self, Write};
use std::process::{Command, Stdio};

const SERVICE: &str = "aronde";

/// Name of the environment variable through which a recipe command can
/// reference a key: `$ARONDE_KEYCHAIN_ANYTHINGLLM` (Unix) or
/// `%ARONDE_KEYCHAIN_ANYTHINGLLM%` (Windows). Secrets travel through
/// the environment, never through the command line.
pub fn env_var(account: &str) -> String {
    format!(
        "ARONDE_KEYCHAIN_{}",
        account.to_uppercase().replace(['-', '.'], "_")
    )
}

/// Reads a key from the keychain (never displaying it).
pub fn read(account: &str) -> Result<String, String> {
    if cfg!(target_os = "windows") {
        let script = format!(
            "[Windows.Security.Credentials.PasswordVault,Windows.Security.Credentials,ContentType=WindowsRuntime] | Out-Null\n\
             $v = New-Object Windows.Security.Credentials.PasswordVault\n\
             try {{\n\
               $c = $v.Retrieve('{SERVICE}','{account}')\n\
               $c.RetrievePassword()\n\
               [Console]::Out.Write($c.Password)\n\
             }} catch {{ exit 1 }}"
        );
        return powershell_stdin(&script)
            .map_err(|_| format!("no key '{account}' in the system keychain"));
    }
    let output = if cfg!(target_os = "macos") {
        crate::process::command("security")
            .args(["find-generic-password", "-s", SERVICE, "-a", account, "-w"])
            .output()
    } else {
        crate::process::command("secret-tool")
            .args(["lookup", SERVICE, account])
            .output()
    };
    match output {
        Ok(o) if o.status.success() => {
            Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
        }
        _ => Err(format!("no key '{account}' in the system keychain")),
    }
}

/// Does the key already exist? (check before acting)
pub fn exists(account: &str) -> bool {
    read(account).is_ok()
}

/// Stores a key, then reads it back to make sure it is in place.
pub fn store(account: &str, value: &str) -> Result<(), String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("the entered key is empty".into());
    }
    if value.split_whitespace().count() > 1
        || value.contains(['\'', '"'])
    {
        return Err(
            "the key contains a forbidden character (space, quote, double quote), \
             the keychain cannot keep it"
                .into(),
        );
    }

    if cfg!(target_os = "windows") {
        let script = format!(
            "[Windows.Security.Credentials.PasswordVault,Windows.Security.Credentials,ContentType=WindowsRuntime] | Out-Null\n\
             $v = New-Object Windows.Security.Credentials.PasswordVault\n\
             try {{ $a = $v.Retrieve('{SERVICE}','{account}'); $a.RetrievePassword(); $v.Remove($a) }} catch {{ }}\n\
             try {{\n\
               $p = New-Object Windows.Security.Credentials.PasswordCredential('{SERVICE}','{account}','{value}')\n\
               $v.Add($p)\n\
               exit 0\n\
             }} catch {{ exit 1 }}"
        );
        powershell_stdin(&script)?;
    } else if cfg!(target_os = "macos") {
        // -i: the command comes on standard input (closed afterwards,
        // otherwise security waits forever for the stream to end), so
        // the value never shows up in the process list.
        let mut child = crate::process::command("security")
            .arg("-i")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot run 'security': {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = writeln!(
                stdin,
                "add-generic-password -U -s {SERVICE} -a {account} -w {value}"
            );
        }
        let output = child
            .wait_with_output()
            .map_err(|e| format!("cannot wait for 'security': {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "the keychain refused the write: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
    } else {
        let mut child = crate::process::command("secret-tool")
            .args([
                "store",
                "--label",
                &format!("aronde/{account}"),
                SERVICE,
                account,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot run 'secret-tool': {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(value.as_bytes());
        }
        let output = child
            .wait_with_output()
            .map_err(|e| format!("cannot wait for 'secret-tool': {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "the keychain refused the write: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
    }

    if read(account).map(|v| v == value).unwrap_or(false) {
        Ok(())
    } else {
        Err(format!(
            "the key '{account}' could not be verified in the keychain"
        ))
    }
}

/// Prompts the user for a key, masked input. Without a terminal (pipe),
/// the value is simply read from standard input.
pub fn prompt(label: &str) -> Result<String, String> {
    eprintln!("{label}");
    eprint!("Clé (saisie masquée, rien ne s'affichera) : ");
    let _ = io::stderr().flush();

    if cfg!(target_os = "windows") {
        // Masked read through PowerShell: each key is read without
        // echo (ReadKey), Enter ends; without a console, a plain line
        // read (scripted use). The script comes on standard input,
        // the value comes out on the process's standard output.
        let script = "\
$b = New-Object System.Text.StringBuilder\n\
while ($true) {\n\
  $k = $null\n\
  try { $k = [Console]::ReadKey($true) }\n\
  catch { [Console]::Out.Write([Console]::In.ReadLine()); exit }\n\
  if ($k.Key -eq [System.ConsoleKey]::Enter) { break }\n\
  if ($k.Key -eq [System.ConsoleKey]::Backspace) {\n\
    if ($b.Length -gt 0) { [void]$b.Remove($b.Length - 1, 1) }\n\
    continue\n\
  }\n\
  [void]$b.Append($k.KeyChar)\n\
}\n\
[Console]::Out.Write($b.ToString())";
        let value = powershell_stdin(script)
            .map_err(|_| "saisie vide, rien n'a été enregistré".to_string())?;
        eprintln!();
        if value.trim().is_empty() {
            Err("saisie vide, rien n'a été enregistré".into())
        } else {
            Ok(value)
        }
    } else {
        let _ = Command::new("stty")
            .arg("-echo")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let mut line = String::new();
        io::stdin()
            .read_line(&mut line)
            .map_err(|e| format!("cannot read: {e}"))?;
        let _ = Command::new("stty")
            .arg("echo")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        eprintln!();

        let value = line.trim().to_string();
        if value.is_empty() {
            Err("saisie vide, rien n'a été enregistré".into())
        } else {
            Ok(value)
        }
    }
}

/// Runs a PowerShell script passed on standard input
/// (`powershell -Command -`) and returns its standard output: the
/// value never appears in the process list.
fn powershell_stdin(script: &str) -> Result<String, String> {
    let mut child = crate::process::command("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot run 'powershell': {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(script.as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("cannot wait for 'powershell': {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err("credential manager error".into())
    }
}
