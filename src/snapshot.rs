//! Records the places agents, installers and scripts change outside a project.
//!
//! Reads only. File contents are never stored: each line is kept as a hash.
//! Cron lines are the one exception, and they are stored with secrets hidden.

use std::collections::BTreeMap;
use std::fs::{self, DirEntry};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{files, listeners, packages, startup};

/// Raised when snapshots from an older version can no longer be compared.
pub const VERSION: u32 = 2;
const COMMAND_LIMIT: Duration = Duration::from_secs(15);

pub type Items = BTreeMap<String, Value>;
type Collector = fn(&Path) -> io::Result<Items>;

/// The areas that are checked, in the order a receipt shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Section {
    Startup,
    Tasks,
    Services,
    Cron,
    Listeners,
    Path,
    Env,
    Mcp,
    Files,
    Npm,
    Python,
    Tools,
    Home,
}

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Self::Startup => "Starts by itself",
            Self::Tasks => "Scheduled tasks",
            Self::Services => "Windows services",
            Self::Cron => "Cron jobs",
            Self::Listeners => "Still running",
            Self::Path => "PATH",
            Self::Env => "Environment variables",
            Self::Mcp => "MCP servers",
            Self::Files => "Settings files",
            Self::Npm => "Global npm packages",
            Self::Python => "Python packages",
            Self::Tools => "Command-line tools",
            Self::Home => "New in your home folder",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    /// A settings file. `lines` is missing when the file is too large to compare.
    File {
        hash: String,
        lines: Option<Vec<String>>,
    },
    Listener {
        /// Reachable from other devices.
        open: bool,
        pid: Option<u32>,
    },
    /// A version, a hash, or nothing when only the name matters.
    Text(String),
}

impl Value {
    pub fn none() -> Self {
        Self::Text(String::new())
    }

    pub fn text(&self) -> &str {
        match self {
            Self::Text(text) => text,
            _ => "",
        }
    }

    pub fn lines(&self) -> Option<&[String]> {
        match self {
            Self::File { lines, .. } => lines.as_deref(),
            _ => None,
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Area {
    /// Set when the area could not be read, so it is not mistaken for empty.
    pub error: Option<String>,
    pub items: Items,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub version: u32,
    pub platform: String,
    pub home: PathBuf,
    pub taken_at: Timestamp,
    pub sections: BTreeMap<Section, Area>,
}

fn collectors() -> Vec<(Section, Collector)> {
    let mut all: Vec<(Section, Collector)> = vec![
        (Section::Npm, packages::npm),
        (Section::Python, packages::python),
        (Section::Tools, packages::tools),
        (Section::Files, files::settings),
        (Section::Home, files::home),
        (Section::Mcp, files::mcp_servers),
        (Section::Listeners, listeners::collect),
        (Section::Startup, startup::items),
    ];
    #[cfg(windows)]
    all.extend([
        (Section::Path, startup::path as Collector),
        (Section::Env, startup::variables),
        (Section::Tasks, startup::tasks),
        (Section::Services, startup::services),
    ]);
    #[cfg(not(windows))]
    all.push((Section::Cron, startup::cron));
    all
}

impl Snapshot {
    /// Read every area at the same time.
    pub fn take(home: &Path) -> Self {
        let sections = thread::scope(|scope| {
            let running: Vec<_> = collectors()
                .into_iter()
                .map(|(section, collect)| (section, scope.spawn(move || collect(home))))
                .collect();
            running
                .into_iter()
                .map(|(section, thread)| {
                    let area = match thread.join() {
                        Ok(Ok(items)) => Area { error: None, items },
                        Ok(Err(error)) => failed(error.to_string()),
                        Err(_) => failed("stopped unexpectedly".to_string()),
                    };
                    (section, area)
                })
                .collect()
        });
        Self {
            version: VERSION,
            platform: std::env::consts::OS.to_string(),
            home: home.to_path_buf(),
            taken_at: Timestamp::now(),
            sections,
        }
    }
}

fn failed(error: String) -> Area {
    Area {
        error: Some(error),
        items: Items::new(),
    }
}

/// Treat a missing file or folder as nothing. Any other problem is a real failure.
pub fn if_exists<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

pub fn list(folder: &Path) -> io::Result<Vec<DirEntry>> {
    match if_exists(fs::read_dir(folder))? {
        Some(entries) => entries.collect(),
        None => Ok(Vec::new()),
    }
}

pub fn name_of(entry: &DirEntry) -> String {
    entry.file_name().to_string_lossy().into_owned()
}

/// Join a path written with `/`, using the separator of this system.
pub fn join(base: &Path, rest: &str) -> PathBuf {
    rest.split('/')
        .fold(base.to_path_buf(), |path, part| path.join(part))
}

/// Get the output of a system tool. `no_results` is the exit code it uses for "found nothing".
pub fn output_of(program: &str, args: &[&str], no_results: Option<i32>) -> io::Result<String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn()?;
    let mut pipe = child.stdout.take().expect("the output is piped");
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).map(|_| bytes)
    });
    let deadline = Instant::now() + COMMAND_LIMIT;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(
                ErrorKind::TimedOut,
                format!("{program} took too long"),
            ));
        }
        thread::sleep(Duration::from_millis(5));
    };
    let bytes = reader
        .join()
        .map_err(|_| io::Error::other("could not read the output"))??;
    if status.success() || (no_results.is_some() && status.code() == no_results) {
        return Ok(String::from_utf8_lossy(&bytes).into_owned());
    }
    Err(io::Error::other(format!("{program} failed: {status}")))
}
