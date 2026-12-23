//! Looks at settings files, MCP servers and the top of the home folder.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::UNIX_EPOCH;

use regex::Regex;

use crate::packages::app_folder;
use crate::snapshot::{Items, Value, if_exists, join, list, name_of};
use crate::text::{hash, regex};

const MAX_FILE_BYTES: u64 = 1024 * 1024;

const SETTINGS: &[&str] = &[
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".profile",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".config/fish/config.fish",
    ".gitconfig",
    ".config/git/config",
    ".gitignore_global",
    ".npmrc",
    ".yarnrc",
    ".yarnrc.yml",
    ".bunfig.toml",
    ".condarc",
    ".pypirc",
    ".netrc",
    "_netrc",
    ".config/pip/pip.conf",
    "pip/pip.ini",
    ".pip/pip.conf",
    ".cargo/config.toml",
    ".cargo/credentials.toml",
    ".docker/config.json",
    ".kube/config",
    ".aws/config",
    ".aws/credentials",
    ".git-credentials",
    ".ssh/config",
    ".ssh/authorized_keys",
    ".ssh/known_hosts",
    ".claude/settings.json",
    ".claude/CLAUDE.md",
    ".codex/config.toml",
    ".codex/AGENTS.md",
    ".gemini/settings.json",
    "Documents/PowerShell/Microsoft.PowerShell_profile.ps1",
    "Documents/PowerShell/profile.ps1",
    "Documents/WindowsPowerShell/Microsoft.PowerShell_profile.ps1",
    "Documents/WindowsPowerShell/profile.ps1",
    ".config/powershell/Microsoft.PowerShell_profile.ps1",
];

const MCP_FILES: &[&str] = &[
    ".claude.json",
    ".cursor/mcp.json",
    ".gemini/settings.json",
    ".codeium/windsurf/mcp_config.json",
];

/// Files that programs rewrite all the time.
static HOME_NOISE: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?i)^(ntuser\.|\.leftbehind$|\.claude\.json|\.DS_Store$|\.CFUserTextEncoding$|\.Trash$|\.viminfo|\.lesshst|\.wget-hsts|\..*history$|.*\.(lock|tmp|swp|log)$)",
    )
});

/// Describe a file by hashes, so its contents are never stored.
pub fn fingerprint(file: &Path) -> io::Result<Option<Value>> {
    let Some(about) = if_exists(fs::metadata(file))? else {
        return Ok(None);
    };
    if !about.is_file() {
        return Ok(None);
    }
    if about.len() > MAX_FILE_BYTES {
        let changed = about
            .modified()?
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        return Ok(Some(Value::File {
            hash: format!("{}:{}", about.len(), changed.as_millis()),
            lines: None,
        }));
    }
    let bytes = fs::read(file)?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(Some(Value::File {
        hash: hash(&bytes),
        lines: Some(
            text.lines()
                .filter(|line| !line.trim().is_empty())
                .map(hash)
                .collect(),
        ),
    }))
}

pub fn settings(home: &Path) -> io::Result<Items> {
    let mut files: BTreeSet<PathBuf> = SETTINGS.iter().map(|name| join(home, name)).collect();
    if cfg!(windows) {
        files.insert(join(
            &app_folder("APPDATA", home, "AppData/Roaming"),
            "pip/pip.ini",
        ));
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        files.insert(join(Path::new(&windows), "System32/drivers/etc/hosts"));
    } else {
        files.insert(PathBuf::from("/etc/hosts"));
    }
    for entry in list(&home.join(".ssh"))? {
        if entry.file_type()?.is_file() {
            files.insert(entry.path());
        }
    }
    let mut items = Items::new();
    for file in files {
        if let Some(print) = fingerprint(&file)? {
            items.insert(file.to_string_lossy().into_owned(), print);
        }
    }
    Ok(items)
}

pub fn home(home: &Path) -> io::Result<Items> {
    let mut items = Items::new();
    for entry in list(home)? {
        let name = name_of(&entry);
        if !HOME_NOISE.is_match(&name) && !SETTINGS.contains(&name.as_str()) {
            items.insert(entry.path().to_string_lossy().into_owned(), Value::none());
        }
    }
    Ok(items)
}

pub fn mcp_servers(home: &Path) -> io::Result<Items> {
    let mut items = Items::new();
    for name in MCP_FILES {
        let Some(text) = if_exists(fs::read(join(home, name)))? else {
            continue;
        };
        if text.trim_ascii().is_empty() {
            continue;
        }
        let json: serde_json::Value = serde_json::from_slice(&text)?;
        let servers = json
            .get("mcpServers")
            .and_then(|servers| servers.as_object());
        for (server, settings) in servers.into_iter().flatten() {
            items.insert(
                format!("{server} (~/{name})"),
                Value::Text(hash(settings.to_string())),
            );
        }
    }
    Ok(items)
}
