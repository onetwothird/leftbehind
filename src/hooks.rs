//! Connects leftbehind to Claude Code, so every session gets a receipt.

use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::ValueEnum;
use serde_json::{Map, Value, json};

use crate::compare::compare;
use crate::snapshot::{Snapshot, if_exists};
use crate::{home, report, store};

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Event {
    Start,
    End,
}

const EVENTS: [(&str, &str); 2] = [("SessionStart", "start"), ("SessionEnd", "end")];

fn settings_file() -> Result<PathBuf> {
    let folder = match std::env::var_os("CLAUDE_CONFIG_DIR").filter(|value| !value.is_empty()) {
        Some(folder) => PathBuf::from(folder),
        None => home()?.join(".claude"),
    };
    Ok(folder.join("settings.json"))
}

fn is_ours(hook: &Value) -> bool {
    let part = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let args = hook.get("args");
    let arg = |index: usize| part(args.and_then(|args| args.get(index)));
    // Both separators, because this can also see settings from another system.
    let file = |path: String| {
        path.rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_lowercase()
    };
    let command = file(part(hook.get("command")));
    let current = command.trim_end_matches(".exe") == "leftbehind" && arg(0) == "hook";
    let from_node_version = file(arg(0)) == "leftbehind.js" && arg(1) == "hook";
    current || from_node_version
}

fn remove_hooks(settings: &mut Map<String, Value>) {
    let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) else {
        return;
    };
    let mut removed = false;
    for (event, _) in EVENTS {
        let Some(groups) = hooks.get_mut(event).and_then(Value::as_array_mut) else {
            continue;
        };
        let before = groups.len();
        groups.retain_mut(|group| {
            let Some(list) = group.get_mut("hooks").and_then(Value::as_array_mut) else {
                return true;
            };
            let before = list.len();
            list.retain(|hook| !is_ours(hook));
            list.len() == before || !list.is_empty()
        });
        if groups.is_empty() && before > 0 {
            hooks.shift_remove(event);
            removed = true;
        }
    }
    if hooks.is_empty() && removed {
        settings.shift_remove("hooks");
    }
}

fn add_hooks(settings: &mut Map<String, Value>, program: &Path) -> Result<()> {
    remove_hooks(settings);
    let hooks = settings
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("\"hooks\" in the settings is not an object")?;
    for (event, action) in EVENTS {
        let groups = hooks
            .entry(event)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .with_context(|| format!("\"{event}\" in the settings is not a list"))?;
        // Claude Code allows only 1.5 seconds at the end of a session unless a hook asks for more.
        groups.push(json!({ "hooks": [{
            "type": "command",
            "command": program,
            "args": ["hook", action],
            "timeout": 30,
        }] }));
    }
    Ok(())
}

fn edit_settings(
    edit: impl FnOnce(&mut Map<String, Value>) -> Result<()>,
) -> Result<(PathBuf, bool)> {
    let file = settings_file()?;
    let show = file.display();
    let text = if_exists(fs::read(&file)).with_context(|| format!("could not read {show}"))?;
    let before: Map<String, Value> = match &text {
        Some(text) if !text.trim_ascii().is_empty() => serde_json::from_slice(text)
            .with_context(|| format!("{show} is not valid JSON, so I left it alone"))?,
        _ => Map::new(),
    };
    let mut after = before.clone();
    edit(&mut after)?;
    if after == before {
        return Ok((file, false));
    }
    if let Some(text) = &text {
        let mut backup = file.clone().into_os_string();
        backup.push(".before-leftbehind");
        store::write_private(Path::new(&backup), text).context("could not save a backup")?;
    }
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(&file, serde_json::to_string_pretty(&after)? + "\n")
        .with_context(|| format!("could not write {show}"))?;
    Ok((file, true))
}

pub fn install() -> Result<(PathBuf, bool)> {
    let program = std::env::current_exe().context("could not find where leftbehind is")?;
    if program
        .file_stem()
        .is_none_or(|name| !name.eq_ignore_ascii_case("leftbehind"))
    {
        bail!(
            "the program was renamed. Name it leftbehind again, so its hook can be removed later."
        );
    }
    edit_settings(|settings| add_hooks(settings, &program))
}

pub fn uninstall() -> Result<(PathBuf, bool)> {
    edit_settings(|settings| {
        remove_hooks(settings);
        Ok(())
    })
}

/// Runs inside Claude Code. It must never get in the way of a session, so problems are only noted.
pub fn handle(event: Event) -> i32 {
    respond(event).unwrap_or_else(|error| {
        eprintln!("leftbehind: {error:#}");
        0
    })
}

fn respond(event: Event) -> Result<i32> {
    if io::stdin().is_terminal() {
        return Ok(0);
    }
    let mut input = Vec::new();
    io::stdin().read_to_end(&mut input)?;
    let input: Value = serde_json::from_slice(&input).unwrap_or_default();
    let Some(session) = input["session_id"].as_str().filter(|id| !id.is_empty()) else {
        return Ok(0);
    };
    let name = format!("claude-{session}");
    match event {
        Event::Start => {
            // Resuming or compacting keeps the first snapshot, so the receipt covers it all.
            if store::load_snapshot(&name)?.is_some() {
                return Ok(0);
            }
            store::save_snapshot(&name, &Snapshot::take(&home()?))?;
            store::prune()?;
            let previous = store::last_receipt()?.filter(|receipt| receipt.agent.is_some());
            let count = previous.map_or(0, |receipt| receipt.changes.len());
            if count > 0 {
                let things = if count == 1 { "thing" } else { "things" };
                let message = format!(
                    "leftbehind: your last session changed {count} {things} outside the project. \
                     Run \"leftbehind last\" to see the receipt."
                );
                println!("{}", json!({ "systemMessage": message }));
            }
            Ok(0)
        }
        Event::End => {
            let Some(before) = store::load_snapshot(&name)? else {
                return Ok(0);
            };
            let mut receipt = compare(&before, &Snapshot::take(&home()?))?;
            receipt.agent = Some("claude-code".to_string());
            receipt.project = input["cwd"].as_str().map(str::to_string);
            store::save_receipt(&receipt)?;
            store::drop_snapshot(&name)?;
            if receipt.changes.is_empty() {
                return Ok(0);
            }
            anstream::eprint!("\n{}", report::text(&receipt));
            Ok(2) // For SessionEnd this only means "show this text to the user".
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn adding_keeps_your_hooks_and_removing_puts_everything_back() {
        let other = json!({ "hooks": [{ "type": "command", "command": "echo hi" }] });
        let settings = object(json!({
            "model": "opus",
            "hooks": { "SessionStart": [other], "Stop": [other] },
            "theme": "dark",
        }));
        let program = Path::new("/x/leftbehind");
        let mut once = settings.clone();
        add_hooks(&mut once, program).unwrap();
        assert_eq!(once["hooks"]["SessionStart"].as_array().unwrap().len(), 2);
        let mut twice = once.clone();
        add_hooks(&mut twice, program).unwrap();
        assert_eq!(twice, once);
        remove_hooks(&mut twice);
        assert_eq!(
            serde_json::to_string(&twice).unwrap(),
            serde_json::to_string(&settings).unwrap(),
            "the order is kept too"
        );
        let mut empty = Map::new();
        add_hooks(&mut empty, program).unwrap();
        remove_hooks(&mut empty);
        assert!(empty.is_empty());
    }

    #[test]
    fn replaces_hooks_from_the_node_version() {
        let old = |action: &str| {
            json!([{ "hooks": [{
                "type": "command",
                "command": "C:\\Program Files\\nodejs\\node.exe",
                "args": ["C:\\npm\\node_modules\\leftbehind\\bin\\leftbehind.js", "hook", action],
            }] }])
        };
        let mut settings =
            object(json!({ "hooks": { "SessionStart": old("start"), "SessionEnd": old("end") } }));
        add_hooks(&mut settings, Path::new("C:\\bin\\leftbehind.exe")).unwrap();
        for (event, action) in EVENTS {
            let groups = settings["hooks"][event].as_array().unwrap();
            assert_eq!(groups.len(), 1);
            assert_eq!(groups[0]["hooks"][0]["args"], json!(["hook", action]));
        }
    }

    #[test]
    fn unexpected_settings_are_refused() {
        let mut settings = object(json!({ "hooks": "nope" }));
        assert!(add_hooks(&mut settings, Path::new("/x/leftbehind")).is_err());
    }
}
