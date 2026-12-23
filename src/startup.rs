//! Finds things that start by themselves, and saved environment variables.

#[cfg(windows)]
pub use windows::{items, path, services, tasks, variables};

#[cfg(not(windows))]
pub use unix::{cron, items};

#[cfg(windows)]
mod windows {
    use std::io;
    use std::path::Path;
    use std::sync::LazyLock;

    use regex::Regex;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
    use winreg::types::FromRegValue;
    use winreg::{HKEY, RegKey};

    use super::parse_tasks;
    use crate::snapshot::{Items, Value, if_exists, join, list, name_of, output_of};
    use crate::text::{hash, regex};

    const ENVIRONMENT: [(&str, HKEY, &str); 2] = [
        ("user", HKEY_CURRENT_USER, "Environment"),
        (
            "machine",
            HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        ),
    ];

    /// Names ending in _1a2b3 are per-login copies that Windows makes itself.
    static LOGIN_COPY: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)_[0-9a-f]{4,8}$"));

    fn open(hive: HKEY, key: &str) -> io::Result<RegKey> {
        RegKey::predef(hive).open_subkey_with_flags(key, KEY_READ)
    }

    pub fn path(_: &Path) -> io::Result<Items> {
        let mut items = Items::new();
        for (scope, hive, key) in ENVIRONMENT {
            for value in open(hive, key)?.enum_values() {
                let (name, value) = value?;
                if !name.eq_ignore_ascii_case("path") {
                    continue;
                }
                for folder in String::from_reg_value(&value)?.split(';') {
                    let folder = folder.trim();
                    let short = folder.trim_end_matches(['\\', '/']);
                    let folder = if short.ends_with(':') { folder } else { short };
                    if !folder.is_empty() {
                        items.insert(format!("{folder} ({scope})"), Value::none());
                    }
                }
            }
        }
        Ok(items)
    }

    pub fn variables(_: &Path) -> io::Result<Items> {
        let mut items = Items::new();
        for (scope, hive, key) in ENVIRONMENT {
            for value in open(hive, key)?.enum_values() {
                let (name, value) = value?;
                if !name.eq_ignore_ascii_case("path") {
                    items.insert(format!("{name} ({scope})"), Value::Text(hash(&value.bytes)));
                }
            }
        }
        Ok(items)
    }

    pub fn items(_: &Path) -> io::Result<Items> {
        let mut items = Items::new();
        for (short, hive) in [("HKCU", HKEY_CURRENT_USER), ("HKLM", HKEY_LOCAL_MACHINE)] {
            for name in ["Run", "RunOnce"] {
                let key = format!(r"Software\Microsoft\Windows\CurrentVersion\{name}");
                let Some(opened) = if_exists(open(hive, &key))? else {
                    continue;
                };
                for value in opened.enum_values() {
                    let (name, value) = value?;
                    items.insert(
                        format!(r"{short}\{key}\{name}"),
                        Value::Text(hash(&value.bytes)),
                    );
                }
            }
        }
        for variable in ["APPDATA", "ProgramData"] {
            let Some(base) = std::env::var_os(variable) else {
                continue;
            };
            let folder = join(
                Path::new(&base),
                "Microsoft/Windows/Start Menu/Programs/Startup",
            );
            for entry in list(&folder)? {
                if !name_of(&entry).eq_ignore_ascii_case("desktop.ini") {
                    items.insert(entry.path().to_string_lossy().into_owned(), Value::none());
                }
            }
        }
        Ok(items)
    }

    pub fn tasks(_: &Path) -> io::Result<Items> {
        let output = output_of("schtasks", &["/query", "/fo", "csv", "/nh"], None)?;
        Ok(parse_tasks(&output))
    }

    pub fn services(_: &Path) -> io::Result<Items> {
        let mut items = Items::new();
        for name in open(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services")?.enum_keys() {
            let name = name?;
            if !LOGIN_COPY.is_match(&name) {
                items.insert(name, Value::none());
            }
        }
        Ok(items)
    }
}

/// Read the output of `schtasks`, leaving out the tasks that come with Windows.
#[cfg(any(windows, test))]
fn parse_tasks(output: &str) -> crate::snapshot::Items {
    output
        .lines()
        .filter_map(|line| line.strip_prefix('"')?.split('"').next())
        .filter(|task| task.starts_with('\\') && !task.starts_with(r"\Microsoft\"))
        .map(|task| (task.to_string(), crate::snapshot::Value::none()))
        .collect()
}

#[cfg(not(windows))]
mod unix {
    use std::io::{self, ErrorKind};
    use std::path::{Path, PathBuf};

    use crate::files::fingerprint;
    use crate::snapshot::{Items, Value, join, list, output_of};
    use crate::text::{hash, redact};

    pub fn items(home: &Path) -> io::Result<Items> {
        let folders = if cfg!(target_os = "macos") {
            vec![
                join(home, "Library/LaunchAgents"),
                PathBuf::from("/Library/LaunchAgents"),
                PathBuf::from("/Library/LaunchDaemons"),
            ]
        } else {
            vec![
                join(home, ".config/autostart"),
                join(home, ".config/systemd/user"),
                PathBuf::from("/etc/systemd/system"),
                PathBuf::from("/etc/cron.d"),
            ]
        };
        let mut items = Items::new();
        for folder in folders {
            for entry in list(&folder)? {
                // When a file cannot be read, its name is still useful.
                let print = match fingerprint(&entry.path()) {
                    Ok(Some(Value::File { hash, .. })) => hash,
                    _ => String::new(),
                };
                items.insert(
                    entry.path().to_string_lossy().into_owned(),
                    Value::Text(print),
                );
            }
        }
        Ok(items)
    }

    pub fn cron(_: &Path) -> io::Result<Items> {
        let output = match output_of("crontab", &["-l"], Some(1)) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Items::new()),
            other => other?,
        };
        Ok(output
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
            .map(|line| (redact(line), Value::Text(hash(line))))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn lists_scheduled_tasks_except_the_ones_windows_brings() {
        let output = "\"\\Updater\",\"1/1/2027\",\"Ready\"\r\n\"\\Microsoft\\Windows\\X\",\"N/A\",\"Ready\"\r\n";
        let tasks: Vec<String> = super::parse_tasks(output).into_keys().collect();
        assert_eq!(tasks, ["\\Updater"]);
    }
}
