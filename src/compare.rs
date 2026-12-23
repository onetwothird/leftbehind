//! Compares two snapshots and explains each difference.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{MAIN_SEPARATOR, Path};
use std::sync::LazyLock;

use anyhow::{Result, bail};
use jiff::Timestamp;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::snapshot::{Section, Snapshot, Value};
use crate::text::{clean, hash, redact, regex};

const MAX_LINES: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Added,
    Removed,
    Changed,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Removed => "removed",
            Self::Changed => "changed",
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub section: Section,
    pub kind: Kind,
    pub name: String,
    pub detail: String,
    /// New lines in a settings file, with secrets hidden.
    pub lines: Vec<String>,
    pub more_lines: usize,
    /// The file is meant for secrets, so its lines are never shown.
    pub private: bool,
    pub warning: Option<String>,
    pub undo: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Receipt {
    pub from: Timestamp,
    pub to: Timestamp,
    pub changes: Vec<Change>,
    /// Areas that could not be read at least once.
    pub unchecked: Vec<Section>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

// Only suggest a command when the name is plain, so a hostile name cannot become part of it.
static PLAIN: LazyLock<Regex> = LazyLock::new(|| regex(r"^[A-Za-z0-9@][A-Za-z0-9@._/-]*$"));
static PLAIN_WINDOWS: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^[A-Za-z0-9\\][A-Za-z0-9\\ ._-]*$"));
static RISKY_GIT: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)hookspath|sshcommand|fsmonitor|insteadof|helper|^\s*pager"));
static DOWNLOAD_AND_RUN: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)\b(curl|wget|iwr|irm|Invoke-WebRequest|Invoke-RestMethod)\b.*\|"));

pub fn compare(before: &Snapshot, after: &Snapshot) -> Result<Receipt> {
    if before.version != after.version || before.platform != after.platform {
        bail!("the first snapshot was made by another version of leftbehind. Take a new one.");
    }
    let mut receipt = Receipt {
        from: before.taken_at,
        to: after.taken_at,
        changes: Vec::new(),
        unchecked: Vec::new(),
        agent: None,
        project: None,
    };
    let sections: BTreeSet<Section> = before
        .sections
        .keys()
        .chain(after.sections.keys())
        .copied()
        .collect();
    for section in sections {
        let areas = (before.sections.get(&section), after.sections.get(&section));
        // A half-read area would look like things were added or removed, so say so instead.
        let (Some(old), Some(new)) = areas else {
            receipt.unchecked.push(section);
            continue;
        };
        if old.error.is_some() || new.error.is_some() {
            receipt.unchecked.push(section);
            continue;
        }
        let names: BTreeSet<&String> = old.items.keys().chain(new.items.keys()).collect();
        for name in names {
            let values = (old.items.get(name), new.items.get(name));
            receipt
                .changes
                .extend(describe(section, name, values, &after.home));
        }
    }
    Ok(receipt)
}

fn describe(
    section: Section,
    name: &str,
    values: (Option<&Value>, Option<&Value>),
    home: &Path,
) -> Option<Change> {
    let kind = match values {
        (None, _) => Kind::Added,
        (_, None) => Kind::Removed,
        (Some(old), Some(new)) if old == new => return None,
        _ => Kind::Changed,
    };
    match (section, kind, values) {
        (Section::Home, Kind::Changed | Kind::Removed, _)
        | (Section::Listeners, Kind::Removed, _) => return None,
        // Only its process id changed.
        (
            Section::Listeners,
            _,
            (Some(Value::Listener { open: old, .. }), Some(Value::Listener { open: new, .. })),
        ) if old == new => return None,
        _ => {}
    }

    let (old, new) = values;
    let mut detail = String::new();
    let mut lines = Vec::new();
    match section {
        Section::Files if kind != Kind::Removed => {
            let (added, removed) = changed_lines(Path::new(name), old, new);
            if kind == Kind::Changed {
                let comparable =
                    old.and_then(Value::lines).is_some() && new.and_then(Value::lines).is_some();
                let count = added.len() + removed;
                if comparable && count == 0 {
                    return None; // only blank lines or their order changed
                }
                detail = if comparable {
                    let word = if count == 1 { "line" } else { "lines" };
                    format!("+{} -{removed} {word}", added.len())
                } else {
                    "changed".to_string()
                };
            }
            lines = added;
        }
        Section::Npm | Section::Python => {
            let version = |value: Option<&Value>| {
                let text = value.map_or("", Value::text);
                if text.is_empty() { "?" } else { text }.to_string()
            };
            detail = match kind {
                Kind::Changed => format!("{} -> {}", version(old), version(new)),
                _ => new.or(old).map_or("", Value::text).to_string(),
            };
        }
        _ => {}
    }

    let private = section == Section::Files && is_private(name);
    Some(Change {
        section,
        kind,
        name: clean(&shorten(name, home)),
        detail: clean(&detail),
        warning: warning_for(section, kind, name, new, &lines).map(str::to_string),
        undo: undo_for(section, kind, name, old, new),
        more_lines: if private {
            0
        } else {
            lines.len().saturating_sub(MAX_LINES)
        },
        lines: if private {
            Vec::new()
        } else {
            lines
                .iter()
                .take(MAX_LINES)
                .map(|line| redact(line))
                .collect()
        },
        private,
    })
}

fn shorten(name: &str, home: &Path) -> String {
    match name.strip_prefix(home.to_string_lossy().as_ref()) {
        Some(rest) if rest.starts_with(MAIN_SEPARATOR) => format!("~{rest}"),
        _ => name.to_string(),
    }
}

/// Files that hold keys or passwords: report that they changed, never show a line.
fn is_private(name: &str) -> bool {
    let name = name.replace('\\', "/").to_lowercase();
    if let Some((_, file)) = name.rsplit_once("/.ssh/") {
        return !["config", "authorized_keys", "known_hosts"].contains(&file);
    }
    [
        ".git-credentials",
        ".netrc",
        "_netrc",
        ".npmrc",
        ".pypirc",
        ".yarnrc",
        ".yarnrc.yml",
        ".aws/credentials",
        "credentials.toml",
        ".docker/config.json",
        ".kube/config",
    ]
    .iter()
    .any(|ending| name.ends_with(ending))
}

/// Find which lines are new by comparing the current file with the stored line hashes.
fn changed_lines(file: &Path, old: Option<&Value>, new: Option<&Value>) -> (Vec<String>, usize) {
    let Some(new) = new.and_then(Value::lines) else {
        return (Vec::new(), 0);
    };
    let mut left: HashMap<&str, usize> = HashMap::new();
    for line in old.and_then(Value::lines).unwrap_or_default() {
        *left.entry(line).or_default() += 1;
    }
    let mut wanted: HashMap<&str, usize> = HashMap::new();
    for line in new {
        match left.get_mut(line.as_str()) {
            Some(count) if *count > 0 => *count -= 1,
            _ => *wanted.entry(line).or_default() += 1,
        }
    }
    let removed = left.values().sum();
    if wanted.is_empty() {
        return (Vec::new(), removed);
    }
    let bytes = fs::read(file).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    // Walk backwards: when a line was duplicated, the later copy is the likely new one.
    let mut added: Vec<String> = text
        .lines()
        .rev()
        .filter(|line| match wanted.get_mut(hash(line).as_str()) {
            Some(count) if *count > 0 => {
                *count -= 1;
                true
            }
            _ => false,
        })
        .map(str::to_string)
        .collect();
    added.reverse();
    (added, removed)
}

fn warning_for(
    section: Section,
    kind: Kind,
    name: &str,
    new: Option<&Value>,
    lines: &[String],
) -> Option<&'static str> {
    if kind == Kind::Removed {
        return None;
    }
    match section {
        Section::Startup | Section::Tasks | Section::Services | Section::Cron => {
            Some("runs again without you starting it")
        }
        Section::Mcp => Some("your AI agents can use this in later sessions"),
        Section::Listeners if matches!(new, Some(Value::Listener { open: true, .. })) => {
            Some("other devices on your network may be able to reach it")
        }
        Section::Files => {
            let name = name.replace('\\', "/");
            let any = |pattern: &Regex| lines.iter().any(|line| pattern.is_match(line));
            if name.ends_with("authorized_keys") {
                Some("controls who can log in to this computer")
            } else if name.ends_with("/etc/hosts") {
                Some("controls where website names lead")
            } else if (name.ends_with(".gitconfig") || name.ends_with("git/config"))
                && any(&RISKY_GIT)
            {
                Some("can run a program or redirect Git in every repository")
            } else if any(&DOWNLOAD_AND_RUN) {
                Some("downloads and runs code when your shell opens")
            } else {
                None
            }
        }
        _ => None,
    }
}

fn undo_for(
    section: Section,
    kind: Kind,
    name: &str,
    old: Option<&Value>,
    new: Option<&Value>,
) -> Option<String> {
    if section == Section::Npm && PLAIN.is_match(name) {
        if kind == Kind::Added {
            return Some(format!("npm rm -g {name}"));
        }
        let version = old.map_or("", Value::text);
        return PLAIN
            .is_match(version)
            .then(|| format!("npm i -g {name}@{version}"));
    }
    if kind != Kind::Added {
        return None;
    }
    match (section, new) {
        (Section::Tasks, _) if PLAIN_WINDOWS.is_match(name) => {
            Some(format!("schtasks /delete /tn \"{name}\""))
        }
        (Section::Startup, _)
            if (name.starts_with(r"HKCU\") || name.starts_with(r"HKLM\"))
                && PLAIN_WINDOWS.is_match(name) =>
        {
            let (key, value) = name.rsplit_once('\\')?;
            Some(format!("reg delete \"{key}\" /v \"{value}\""))
        }
        (Section::Listeners, Some(Value::Listener { pid: Some(pid), .. })) => {
            Some(if cfg!(windows) {
                format!("taskkill /pid {pid}")
            } else {
                format!("kill {pid}")
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::fingerprint;
    use crate::report;
    use crate::snapshot::{Area, Items, VERSION};
    use std::path::PathBuf;

    fn snapshot(areas: Vec<(Section, Area)>) -> Snapshot {
        Snapshot {
            version: VERSION,
            platform: "test".to_string(),
            home: PathBuf::from("/home/me"),
            taken_at: Timestamp::UNIX_EPOCH,
            sections: areas.into_iter().collect(),
        }
    }

    fn area(items: &[(&str, Value)]) -> Area {
        let items: Items = items
            .iter()
            .map(|(name, value)| (name.to_string(), value.clone()))
            .collect();
        Area { error: None, items }
    }

    fn text(value: &str) -> Value {
        Value::Text(value.to_string())
    }

    #[test]
    fn reports_packages_with_an_undo_command() {
        let old = area(&[("tsx", text("4.0.0")), ("old", text("1.0.0"))]);
        let new = area(&[("tsx", text("4.1.0")), ("@a/b", text("2.0.0"))]);
        let receipt = compare(
            &snapshot(vec![(Section::Npm, old)]),
            &snapshot(vec![(Section::Npm, new)]),
        )
        .unwrap();
        let found: Vec<_> = receipt
            .changes
            .iter()
            .map(|change| {
                (
                    change.name.as_str(),
                    change.kind,
                    change.undo.as_deref().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("@a/b", Kind::Added, "npm rm -g @a/b"),
                ("old", Kind::Removed, "npm i -g old@1.0.0"),
                ("tsx", Kind::Changed, "npm i -g tsx@4.0.0"),
            ]
        );
    }

    #[test]
    fn never_builds_an_undo_command_from_a_strange_name() {
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        let (bad, good) = (format!("{key}\\a\" & calc"), format!("{key}\\Good App"));
        let sections = [Section::Npm, Section::Startup, Section::Tasks];
        let old = sections.map(|section| (section, Area::default())).into();
        let new = vec![
            (Section::Npm, area(&[("x; rm -rf ~", text("1"))])),
            (
                Section::Startup,
                area(&[(&bad, text("h")), (&good, text("h"))]),
            ),
            (Section::Tasks, area(&[("\\a\"&b", text(""))])),
        ];
        let receipt = compare(&snapshot(old), &snapshot(new)).unwrap();
        assert_eq!(receipt.changes.len(), 4);
        let undo: Vec<_> = receipt
            .changes
            .iter()
            .filter_map(|change| change.undo.clone())
            .collect();
        assert_eq!(undo, [format!("reg delete \"{key}\" /v \"Good App\"")]);
    }

    #[test]
    fn a_check_that_failed_is_not_mistaken_for_removals() {
        let failed = Area {
            error: Some("no access".to_string()),
            items: Items::new(),
        };
        let receipt = compare(
            &snapshot(vec![(Section::Services, area(&[("a", text(""))]))]),
            &snapshot(vec![(Section::Services, failed)]),
        )
        .unwrap();
        assert!(receipt.changes.is_empty());
        assert!(report::text(&receipt).contains("Could not check: Windows services"));
    }

    #[test]
    fn a_restart_is_not_a_change_but_opening_to_the_network_is() {
        let listener = |open, pid| Value::Listener {
            open,
            pid: Some(pid),
        };
        let old = area(&[("a", listener(false, 1)), ("b", listener(false, 2))]);
        let new = area(&[("a", listener(false, 9)), ("b", listener(true, 2))]);
        let receipt = compare(
            &snapshot(vec![(Section::Listeners, old)]),
            &snapshot(vec![(Section::Listeners, new)]),
        )
        .unwrap();
        assert_eq!(receipt.changes.len(), 1);
        assert!(
            receipt.changes[0]
                .warning
                .as_deref()
                .unwrap()
                .contains("network")
        );
    }

    #[test]
    fn snapshots_from_another_version_are_refused() {
        let mut old = snapshot(Vec::new());
        old.version -= 1;
        assert!(compare(&old, &snapshot(Vec::new())).is_err());
    }

    #[test]
    fn knows_which_files_are_private() {
        for name in [
            r"C:\Users\me\.npmrc",
            "/home/me/.ssh/id_ed25519",
            "/h/.aws/credentials",
        ] {
            assert!(is_private(name), "{name}");
        }
        for name in [
            "/home/me/.ssh/config",
            "/home/me/.bashrc",
            "/home/me/.aws/config",
        ] {
            assert!(!is_private(name), "{name}");
        }
    }

    #[test]
    fn shows_new_lines_hides_secrets_and_warns_about_risky_ones() {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().to_path_buf();
        let files = [
            (
                ".bashrc",
                "alias a=b\nalias a=b\n",
                "alias a=b\nalias a=b\nalias a=b\nexport MY_TOKEN=s3cr3t\n",
            ),
            (
                ".gitconfig",
                "[user]\n name = Me\n",
                "[user]\n name = Me\n[core]\n hooksPath = /tmp/hooks\n",
            ),
            (
                ".npmrc",
                "a=1\n",
                "a=1\n//registry/:_authToken=npm_verysecretvalue\n",
            ),
            (".zshrc", "x\n", "x\n\n\n"),
        ];
        let take = |texts: [&str; 4]| {
            let mut items = Items::new();
            for ((name, ..), text) in files.iter().zip(texts) {
                let file = home.join(name);
                fs::write(&file, text).unwrap();
                let print = fingerprint(&file).unwrap().unwrap();
                items.insert(file.to_string_lossy().into_owned(), print);
            }
            let mut taken = snapshot(vec![(Section::Files, Area { error: None, items })]);
            taken.home.clone_from(&home);
            taken
        };
        let before = take(files.map(|(_, old, _)| old));
        let after = take(files.map(|(_, _, new)| new));
        let receipt = compare(&before, &after).unwrap();

        let [bash, git, npm] = &receipt.changes[..] else {
            panic!("{receipt:?}");
        };
        assert_eq!(bash.lines, ["alias a=b", "export MY_TOKEN=[hidden]"]);
        assert_eq!(bash.detail, "+2 -0 lines");
        assert_eq!(git.lines, ["[core]", "hooksPath = /tmp/hooks"]);
        assert!(git.warning.as_deref().unwrap().contains("every repository"));
        assert!(npm.private && npm.lines.is_empty());
        for text in [
            report::text(&receipt),
            report::markdown(&receipt),
            serde_json::to_string(&receipt).unwrap(),
            serde_json::to_string(&before).unwrap(),
        ] {
            assert!(
                !text.contains("s3cr3t") && !text.contains("verysecret"),
                "{text}"
            );
        }
    }
}
