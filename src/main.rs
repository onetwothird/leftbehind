//! See what changed on your computer outside your project.

mod command;
mod compare;
mod files;
mod hooks;
mod listeners;
mod packages;
mod report;
mod snapshot;
mod startup;
mod store;
mod text;

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};

use compare::Receipt;
use snapshot::Snapshot;

/// See what changed on your computer outside your project.
///
/// leftbehind only reads your system. It never undoes anything by itself and
/// never uses the network.
#[derive(Parser)]
#[command(version, about, max_term_width = 90)]
#[command(after_help = "Examples:
  leftbehind run -- claude
  leftbehind run -- npm install -g some-tool")]
struct Cli {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Run a command, then show what it left behind
    Run {
        /// The command and its arguments
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<OsString>,
    },
    /// Remember how things are now
    Start,
    /// Show what changed since "start"
    Receipt(Format),
    /// Show the latest saved receipt again
    Last(Format),
    /// Give every Claude Code session a receipt
    InstallHook,
    /// Stop giving Claude Code sessions a receipt
    UninstallHook,
    /// Called by Claude Code
    #[command(hide = true)]
    Hook { event: hooks::Event },
}

#[derive(Args)]
struct Format {
    /// Print JSON
    #[arg(long, conflicts_with = "md")]
    json: bool,
    /// Print Markdown
    #[arg(long)]
    md: bool,
}

impl Format {
    fn print(&self, receipt: &Receipt) -> Result<()> {
        if self.json {
            say(&(serde_json::to_string_pretty(receipt)? + "\n"))
        } else if self.md {
            say(&report::markdown(receipt))
        } else {
            say(&report::text(receipt))
        }
    }
}

/// Write to standard output. Colors are removed when it is not a terminal.
fn say(text: &str) -> Result<()> {
    let mut out = anstream::stdout();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(error.into()),
        _ => Ok(()),
    }
}

fn home() -> Result<PathBuf> {
    std::env::home_dir().context("could not find your home folder")
}

fn main() {
    let code = start(Cli::parse().task).unwrap_or_else(|error| {
        eprintln!("leftbehind: {error:#}");
        1
    });
    std::process::exit(code);
}

fn start(task: Task) -> Result<i32> {
    match task {
        Task::Run { command } => return run(&command),
        Task::Hook { event } => return Ok(hooks::handle(event)),
        Task::Start => {
            store::save_snapshot("manual", &Snapshot::take(&home()?))?;
            say("Ready. Run \"leftbehind receipt\" when you want to see what changed.\n")?;
        }
        Task::Receipt(format) => {
            let before =
                store::load_snapshot("manual")?.context("run \"leftbehind start\" first.")?;
            let receipt = compare::compare(&before, &Snapshot::take(&home()?))?;
            store::save_receipt(&receipt)?;
            format.print(&receipt)?;
        }
        Task::Last(format) => {
            let receipt =
                store::last_receipt()?.context("no receipts yet. Try: leftbehind run -- claude")?;
            format.print(&receipt)?;
        }
        Task::InstallHook => {
            let (file, _) = hooks::install()?;
            say(&format!(
                "Done. New Claude Code sessions will end with a receipt.\nSettings: {}\n",
                file.display()
            ))?;
        }
        Task::UninstallHook => {
            let (file, changed) = hooks::uninstall()?;
            say(&if changed {
                format!("Removed from {}\n", file.display())
            } else {
                "The hook was not installed.\n".to_string()
            })?;
        }
    }
    Ok(0)
}

fn run(command: &[OsString]) -> Result<i32> {
    let home = home()?;
    let before = Snapshot::take(&home);
    let code = match command::run(command) {
        Ok(code) => code,
        Err(failure) => {
            eprintln!("leftbehind: {failure}");
            return Ok(failure.code);
        }
    };
    // The command's exit code always wins, even if the receipt cannot be made.
    if let Err(error) = finish(&before, &home) {
        eprintln!("leftbehind: could not make the receipt: {error:#}");
    }
    Ok(code)
}

fn finish(before: &Snapshot, home: &std::path::Path) -> Result<()> {
    let receipt = compare::compare(before, &Snapshot::take(home))?;
    let saved = store::save_receipt(&receipt).and_then(|()| store::prune());
    write!(anstream::stderr(), "\n{}", report::text(&receipt))?;
    saved
}
