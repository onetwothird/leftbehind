//! Runs the wrapped command with its input, output and exit code unchanged.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::process::{Command, ExitStatus};

/// The command could not be started.
#[derive(Debug)]
pub struct Failure {
    pub code: i32,
    message: String,
}

impl fmt::Display for Failure {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.message)
    }
}

pub fn run(command: &[OsString]) -> Result<i32, Failure> {
    let (name, args) = command.split_first().expect("clap requires a command");
    let missing = || Failure {
        code: 127,
        message: format!("Command not found: {}", name.to_string_lossy()),
    };
    let program = find(name).ok_or_else(missing)?;
    // Ctrl+C reaches the command itself. Stay alive so the receipt still prints.
    let _ = ctrlc::set_handler(|| {});
    match Command::new(program).args(args).status() {
        Ok(status) => Ok(exit_code(status)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(missing()),
        Err(error) => Err(Failure {
            code: 126,
            message: format!("could not run {}: {error}", name.to_string_lossy()),
        }),
    }
}

#[cfg(unix)]
fn exit_code(status: ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}

#[cfg(not(unix))]
fn exit_code(status: ExitStatus) -> i32 {
    status.code().unwrap_or(1)
}

#[cfg(not(windows))]
#[allow(clippy::unnecessary_wraps)] // the Windows version can fail
fn find(name: &OsStr) -> Option<PathBuf> {
    Some(PathBuf::from(name))
}

/// On Windows, npm, claude and codex are .cmd files, which are only found by
/// trying every ending in PATHEXT. The standard library then quotes the
/// arguments safely for them.
#[cfg(windows)]
fn find(name: &OsStr) -> Option<PathBuf> {
    let endings = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string());
    let endings: Vec<&str> = endings.split(';').filter(|end| !end.is_empty()).collect();
    let text = name.to_string_lossy();
    let lower = text.to_lowercase();
    let names: Vec<OsString> = if endings
        .iter()
        .any(|end| lower.ends_with(&end.to_lowercase()))
    {
        vec![name.to_os_string()]
    } else {
        let with = |end: &&str| {
            let mut full = name.to_os_string();
            full.push(end);
            full
        };
        endings.iter().map(with).collect()
    };
    let folders: Vec<PathBuf> = if text.contains(['\\', '/']) {
        vec![std::env::current_dir().ok()?]
    } else {
        std::env::split_paths(&std::env::var_os("PATH")?)
            .filter(|folder| !folder.as_os_str().is_empty())
            .collect()
    };
    folders
        .iter()
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .find(|file| file.is_file())
}
