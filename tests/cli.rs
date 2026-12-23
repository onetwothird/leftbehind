//! Runs the real program with a temporary home folder, so the real one is never touched.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};
use tempfile::TempDir;

const PROGRAM: &str = env!("CARGO_BIN_EXE_leftbehind");

struct Home(TempDir);

impl Home {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn packages(&self) -> PathBuf {
        let prefix = self.path().join("npm-global");
        let prefix = if cfg!(windows) {
            prefix
        } else {
            prefix.join("lib")
        };
        prefix.join("node_modules")
    }

    fn command(&self, args: &[impl AsRef<OsStr>]) -> Command {
        let mut command = Command::new(PROGRAM);
        command
            .args(args)
            .env("HOME", self.path())
            .env("USERPROFILE", self.path())
            .env("APPDATA", self.path().join("AppData").join("Roaming"))
            .env("LOCALAPPDATA", self.path().join("AppData").join("Local"))
            .env("CLAUDE_CONFIG_DIR", self.path().join(".claude"))
            .env("npm_config_prefix", self.path().join("npm-global"))
            .env_remove("LEFTBEHIND_DIR");
        command
    }

    fn run(&self, args: &[impl AsRef<OsStr>]) -> Output {
        self.command(args).stdin(Stdio::null()).output().unwrap()
    }

    fn text(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn hook(&self, event: &str, input: &str) -> Output {
        let mut child = self
            .command(&["hook", event])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
}

fn fake_agent() -> PathBuf {
    let name = format!("fake_agent{}", std::env::consts::EXE_SUFFIX);
    Path::new(PROGRAM).with_file_name("examples").join(name)
}

fn err(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn read_all(folder: &Path) -> String {
    let mut text = String::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        text += &if path.is_dir() {
            read_all(&path)
        } else {
            fs::read_to_string(path).unwrap()
        };
    }
    text
}

/// Stops the program the fake agent leaves running, even when a check fails.
struct Leftover(String);

impl Drop for Leftover {
    fn drop(&mut self) {
        let mut stop = if cfg!(windows) {
            let mut stop = Command::new("taskkill");
            stop.args(["/f", "/pid"]);
            stop
        } else {
            Command::new("kill")
        };
        let _ = stop.arg(&self.0).output();
    }
}

#[test]
fn run_shows_what_a_command_left_behind_and_keeps_its_output_and_exit_code() {
    let home = Home::new();
    fs::write(
        home.path().join(".gitconfig"),
        "[user]\n  name = PRIVATE-NAME\n",
    )
    .unwrap();
    // The agent's server would keep a pipe open, so collect the output in files.
    let logs = tempfile::tempdir().unwrap();
    let log = |name| logs.path().join(name);
    let status = home
        .command(&[
            OsStr::new("run"),
            OsStr::new("--"),
            fake_agent().as_os_str(),
            OsStr::new("work"),
            home.path().as_os_str(),
            home.packages().as_os_str(),
        ])
        .stdin(Stdio::null())
        .stdout(File::create(log("out")).unwrap())
        .stderr(File::create(log("err")).unwrap())
        .status()
        .unwrap();
    let out = fs::read_to_string(log("out")).unwrap();
    let receipt = fs::read_to_string(log("err")).unwrap();
    let pid = out.strip_prefix("agent output ").expect(&receipt).trim();
    let _leftover = Leftover(pid.to_string());

    assert_eq!(status.code(), Some(7));
    for expected in [
        "+ some-tool  1.2.3",
        "+ hooksPath = /tmp/hooks",
        "! can run a program or redirect Git in every repository",
        "+ helper (~/.cursor/mcp.json)",
        ".some-tool",
        "on port 18473",
        "npm rm -g some-tool",
    ] {
        assert!(
            receipt.contains(expected),
            "{expected} is missing from:\n{receipt}"
        );
    }
    assert!(!receipt.contains('\x1b'), "no colors outside a terminal");

    let last: Value = serde_json::from_str(&home.text(&["last", "--json"])).unwrap();
    assert!(last["changes"].as_array().unwrap().len() >= 5);
    assert!(home.text(&["last", "--md"]).contains("`some-tool` (1.2.3)"));
    let stored = read_all(&home.path().join(".leftbehind"));
    assert!(!stored.contains("PRIVATE-NAME") && !stored.contains("MCP-SECRET"));
}

#[test]
fn start_and_receipt_work_without_wrapping_a_command() {
    let home = Home::new();
    assert_eq!(home.run(&["receipt"]).status.code(), Some(1));
    home.text(&["start"]);
    fs::create_dir(home.path().join(".new-tool")).unwrap();
    assert!(home.text(&["receipt"]).contains(".new-tool"));
}

#[test]
fn every_area_can_be_checked_on_this_system() {
    let home = Home::new();
    home.text(&["start"]);
    let receipt: Value = serde_json::from_str(&home.text(&["receipt", "--json"])).unwrap();
    assert_eq!(receipt["unchecked"], json!([]));
}

#[test]
fn a_snapshot_from_the_node_version_asks_for_a_new_one() {
    let home = Home::new();
    let folder = home.path().join(".leftbehind").join("snapshots");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("manual.json"),
        r#"{"version":1,"platform":"win32"}"#,
    )
    .unwrap();
    assert!(err(&home.run(&["receipt"])).contains("leftbehind start"));
}

#[test]
fn shows_receipts_from_the_node_version() {
    let home = Home::new();
    let folder = home.path().join(".leftbehind").join("receipts");
    fs::create_dir_all(&folder).unwrap();
    let old = json!({
        "from": "2026-01-01T00:00:00.000Z",
        "to": "2026-01-01T00:02:00.000Z",
        "changes": [{
            "section": "npm", "kind": "added", "name": "tsx", "detail": "4.0.0", "lines": [],
            "moreLines": 0, "private": false, "warning": null, "undo": "npm rm -g tsx",
        }],
        "unchecked": [],
    });
    fs::write(
        folder.join("2026-01-01T00-02-00-000Z-1.json"),
        old.to_string(),
    )
    .unwrap();
    let text = home.text(&["last"]);
    assert!(
        text.contains("over 2 min") && text.contains("+ tsx  4.0.0"),
        "{text}"
    );
}

#[test]
fn a_missing_command_gives_a_clear_error() {
    let output = Home::new().run(&["run", "--", "no-such-command-here"]);
    assert_eq!(output.status.code(), Some(127));
    assert!(err(&output).contains("Command not found: no-such-command-here"));
}

#[test]
fn options_after_the_command_belong_to_the_command() {
    let agent = fake_agent();
    let agent = agent.to_str().unwrap();
    let output = Home::new().run(&["run", agent, "print", "--json", "--help", "--"]);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        r#"["--json", "--help", "--"]"#
    );
}

#[test]
fn installs_with_a_backup_and_refuses_a_broken_file() {
    let home = Home::new();
    let file = home.path().join(".claude").join("settings.json");
    fs::create_dir(file.parent().unwrap()).unwrap();
    fs::write(&file, r#"{"model":"opus"}"#).unwrap();
    let read = || -> Value { serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap() };

    home.text(&["install-hook"]);
    assert_eq!(read()["model"], "opus");
    let hook = &read()["hooks"]["SessionEnd"][0]["hooks"][0];
    assert_eq!(hook["args"], json!(["hook", "end"]));
    assert!(Path::new(hook["command"].as_str().unwrap()).is_file());
    let backup = file.with_file_name("settings.json.before-leftbehind");
    assert_eq!(fs::read_to_string(backup).unwrap(), r#"{"model":"opus"}"#);
    home.text(&["uninstall-hook"]);
    assert_eq!(read(), json!({ "model": "opus" }));

    fs::write(&file, "{ // comment\n}").unwrap();
    assert_eq!(home.run(&["install-hook"]).status.code(), Some(1));
    assert_eq!(fs::read_to_string(&file).unwrap(), "{ // comment\n}");
}

#[test]
fn a_session_gets_a_receipt_and_the_next_one_mentions_it() {
    let home = Home::new();
    let input = |id: &str| json!({ "session_id": id, "cwd": "/work" }).to_string();
    let first = home.hook("start", &input("one"));
    assert!(
        first.status.success() && first.stdout.is_empty(),
        "{first:?}"
    );

    let package = home.packages().join("left-pad");
    fs::create_dir_all(&package).unwrap();
    fs::write(package.join("package.json"), r#"{"version":"1.3.0"}"#).unwrap();
    assert!(home.hook("start", &input("one")).stdout.is_empty()); // resuming keeps the first

    let end = home.hook("end", &input("one"));
    assert_eq!(end.status.code(), Some(2));
    assert!(err(&end).contains("+ left-pad  1.3.0"), "{end:?}");
    let next = home.hook("start", &input("two"));
    let message: Value = serde_json::from_slice(&next.stdout).unwrap();
    assert!(
        message["systemMessage"]
            .as_str()
            .unwrap()
            .contains("leftbehind last")
    );
}

#[test]
fn a_hook_with_bad_input_stays_quiet() {
    let output = Home::new().hook("start", "nope");
    assert!(output.status.success());
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
}

#[cfg(windows)]
#[test]
fn cmd_files_receive_every_argument_unchanged() {
    let home = Home::new();
    let folder = home.path().join("a folder & more");
    fs::create_dir(&folder).unwrap();
    let script = format!("@echo off\r\n\"{}\" print %*\r\n", fake_agent().display());
    fs::write(folder.join("show.cmd"), script).unwrap();
    let args = [
        "plain",
        "two words",
        "a&b|c>d",
        "100%",
        "%PATH%",
        "say \"hi\"",
        "back\\slash\\",
        "^caret!",
        "",
    ];
    let show = folder.join("show"); // found without its ending, like npm and claude
    let output = home.run(&[&["run", "--", show.to_str().unwrap()], &args[..]].concat());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        format!("{args:?}"),
        "{}",
        err(&output)
    );
}

/// This one changes the real registry, so it only runs on throwaway CI machines.
#[cfg(windows)]
#[test]
fn finds_real_registry_and_task_changes() {
    if std::env::var_os("CI").is_none() {
        return;
    }
    let tool = |program: &str, args: &[&str]| {
        assert!(
            Command::new(program)
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        );
    };
    let home = Home::new();
    home.text(&["start"]);
    let run = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    tool(
        "reg",
        &["add", run, "/v", "LeftbehindTest", "/d", "calc.exe", "/f"],
    );
    tool(
        "reg",
        &[
            "add",
            r"HKCU\Environment",
            "/v",
            "LEFTBEHIND_TEST",
            "/d",
            "SECRET-VALUE",
            "/f",
        ],
    );
    tool(
        "schtasks",
        &[
            "/create",
            "/tn",
            "LeftbehindTest",
            "/tr",
            "calc.exe",
            "/sc",
            "once",
            "/st",
            "23:59",
            "/f",
        ],
    );
    let text = home.text(&["receipt"]);
    for expected in [
        r"Run\LeftbehindTest",
        "LEFTBEHIND_TEST (user)",
        r"+ \LeftbehindTest",
    ] {
        assert!(
            text.contains(expected),
            "{expected} is missing from:\n{text}"
        );
    }
    assert!(!text.contains("SECRET-VALUE"));
}
