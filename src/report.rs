//! Turns a comparison into a receipt for the terminal or Markdown.

use std::fmt::Write;

use jiff::Timestamp;

use crate::compare::{Kind, Receipt};
use crate::snapshot::Section;

const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const YELLOW: &str = "\x1b[33m";
const RESET: &str = "\x1b[0m";
const NOTHING: &str = "Nothing left behind in the places checked.";

fn duration(from: Timestamp, to: Timestamp) -> String {
    let seconds = (to.as_millisecond() - from.as_millisecond() + 500).max(0) / 1000;
    let minutes = (seconds + 30) / 60;
    match (seconds, minutes) {
        (..60, _) => format!("{seconds} sec"),
        (_, ..60) => format!("{minutes} min"),
        (_, ..2880) => format!("{} h {} min", minutes / 60, minutes % 60),
        _ => format!("{} days", (minutes + 720) / 1440),
    }
}

fn unchecked(receipt: &Receipt) -> Option<String> {
    let titles: Vec<_> = receipt
        .unchecked
        .iter()
        .map(|section| section.title())
        .collect();
    (!titles.is_empty()).then(|| format!("Could not check: {}", titles.join(", ")))
}

/// The receipt with colors, which the caller removes when they are not wanted.
pub fn text(receipt: &Receipt) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{BOLD}leftbehind{RESET}{DIM}  changes outside your project, over {}{RESET}\n",
        duration(receipt.from, receipt.to)
    );
    if receipt.changes.is_empty() {
        let _ = writeln!(out, "{NOTHING}\n");
    }
    let mut current: Option<Section> = None;
    for change in &receipt.changes {
        if current != Some(change.section) {
            if current.is_some() {
                out.push('\n');
            }
            let _ = writeln!(out, "{BOLD}{}{RESET}", change.section.title());
            current = Some(change.section);
        }
        let sign = match change.kind {
            Kind::Added => "\x1b[32m+",
            Kind::Removed => "\x1b[31m-",
            Kind::Changed => "\x1b[33m~",
        };
        let _ = write!(out, "  {sign}{RESET} {}", change.name);
        if !change.detail.is_empty() {
            let _ = write!(out, "{DIM}  {}{RESET}", change.detail);
        }
        out.push('\n');
        if change.private {
            let _ = writeln!(
                out,
                "{DIM}      contents not shown: this file can hold secrets{RESET}"
            );
        }
        for line in &change.lines {
            let _ = writeln!(out, "{DIM}      + {line}{RESET}");
        }
        if change.more_lines > 0 {
            let _ = writeln!(out, "{DIM}      ...and {} more{RESET}", change.more_lines);
        }
        if let Some(warning) = &change.warning {
            let _ = writeln!(out, "{YELLOW}      ! {warning}{RESET}");
        }
    }
    if current.is_some() {
        out.push('\n');
    }
    let undo: Vec<&String> = receipt
        .changes
        .iter()
        .filter_map(|change| change.undo.as_ref())
        .collect();
    if !undo.is_empty() {
        let _ = writeln!(out, "{BOLD}To undo (check first, nothing was run){RESET}");
        for command in undo {
            let _ = writeln!(out, "  {command}");
        }
        out.push('\n');
    }
    if let Some(note) = unchecked(receipt) {
        let _ = writeln!(out, "{note}\n");
    }
    if !receipt.changes.is_empty() {
        let _ = writeln!(
            out,
            "{DIM}Another program may have made some of these changes during the same time.{RESET}"
        );
    }
    out
}

/// Wrap text as code, with a fence longer than any run of backticks inside it.
fn code(text: &str) -> String {
    let longest = text
        .split(|letter| letter != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let space = if longest > 0 { " " } else { "" };
    format!("{fence}{space}{text}{space}{fence}")
}

pub fn markdown(receipt: &Receipt) -> String {
    let count = receipt.changes.len();
    let word = if count == 1 { "change" } else { "changes" };
    let mut out = format!("### leftbehind: {count} {word} outside the project\n\n");
    for change in &receipt.changes {
        let _ = write!(
            out,
            "- **{}** {}: {}",
            change.section.title(),
            change.kind.name(),
            code(&change.name)
        );
        if !change.detail.is_empty() {
            let _ = write!(out, " ({})", change.detail);
        }
        if let Some(warning) = &change.warning {
            let _ = write!(out, ". **Check:** {warning}");
        }
        out.push('\n');
    }
    if receipt.changes.is_empty() {
        let _ = writeln!(out, "{NOTHING}");
    }
    if let Some(note) = unchecked(receipt) {
        let _ = writeln!(out, "\n{note}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_easy_to_read() {
        let after = |seconds| {
            duration(
                Timestamp::UNIX_EPOCH,
                Timestamp::from_second(seconds).unwrap(),
            )
        };
        assert_eq!(
            [0, 59, 60, 3540, 5400, 172_800, 864_000].map(after),
            [
                "0 sec",
                "59 sec",
                "1 min",
                "59 min",
                "1 h 30 min",
                "2 days",
                "10 days"
            ]
        );
    }

    #[test]
    fn names_cannot_break_out_of_markdown_code() {
        assert_eq!(code("plain"), "`plain`");
        assert_eq!(code("a``b"), "``` a``b ```");
    }
}
