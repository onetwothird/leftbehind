//! Helpers for showing text safely: hide secrets, strip terminal control codes.

use std::sync::LazyLock;

use regex::{Captures, Regex};
use sha2::{Digest, Sha256};

const MAX_LINE: usize = 100;

pub fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("the pattern is valid")
}

static SECRET_NAME: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?i)token|secret|passw(?:or)?d|passphrase|api[_-]?key|access[_-]?key|private[_-]?key|_auth|authorization|bearer|credential",
    )
});
static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| regex(r#"^[\w-]*["']?\s*[:=\s]\s*"#));
static LOGIN_IN_URL: LazyLock<Regex> = LazyLock::new(|| regex(r"(\w+://)[^\s/@]+@"));
static KNOWN_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"\b(?:sk-|ghp_|gho_|ghs_|github_pat_|glpat-|npm_|xox[abpr]-|AKIA|AIza)[A-Za-z0-9_-]{8,}")
});
static LONG_WORD: LazyLock<Regex> = LazyLock::new(|| regex(r"[A-Za-z0-9_+=-]{24,}"));

/// A short fingerprint, so the content itself never has to be stored.
pub fn hash(value: impl AsRef<[u8]>) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for byte in Sha256::digest(value).iter().take(10) {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Remove control characters, so a file or registry name cannot drive the terminal.
pub fn clean(value: &str) -> String {
    value
        .chars()
        .map(|letter| match letter {
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => ' ',
            _ if letter.is_control() => ' ',
            _ => letter,
        })
        .collect()
}

/// Hide anything in a line that looks like a secret, then shorten it.
pub fn redact(line: &str) -> String {
    let mut out = clean(line).trim().to_string();
    let name = SECRET_NAME.find_iter(&out).find(|found| {
        // Git's "credential.helper" and "[credentials]" are not secrets themselves.
        let rest = out[found.end()..].to_lowercase();
        !(found.as_str().eq_ignore_ascii_case("credential")
            && [".helper", "]", "s]"]
                .iter()
                .any(|start| rest.starts_with(start)))
    });
    if let Some(end) = name.map(|found| found.end()) {
        let separator = SEPARATOR
            .find(&out[end..])
            .map_or(" ", |found| found.as_str());
        out = format!("{}{separator}[hidden]", &out[..end]);
    }
    let out = LOGIN_IN_URL.replace_all(&out, "${1}[hidden]@");
    let out = KNOWN_TOKEN.replace_all(&out, "[hidden]");
    let out = LONG_WORD.replace_all(&out, |word: &Captures| {
        let word = &word[0];
        let mixed = word.contains(|letter: char| letter.is_ascii_digit())
            && word.contains(|letter: char| letter.is_ascii_alphabetic());
        if mixed { "[hidden]" } else { word }.to_string()
    });
    if out.chars().count() > MAX_LINE {
        return out
            .chars()
            .take(MAX_LINE - 3)
            .chain("...".chars())
            .collect();
    }
    out.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_values_that_look_like_secrets() {
        for (line, secret) in [
            ("export OPENAI_API_KEY=abc123", "abc123"),
            ("  \"password\": \"hunter2\"", "hunter2"),
            ("token = short", "short"),
            ("Authorization: Bearer xyz", "xyz"),
            ("url = https://me:pa55@example.com/x", "pa55"),
            ("run ghp_abcdefghij1234567890", "ghp_abc"),
            ("value 9f8e7d6c5b4a39281706f5e4d3c2b1a0", "9f8e7d6c"),
            ("credential.helper = x --token=abc", "abc"),
        ] {
            let out = redact(line);
            assert!(!out.contains(secret), "{line} -> {out}");
            assert!(out.contains("[hidden]"), "{line} -> {out}");
        }
    }

    #[test]
    fn leaves_ordinary_lines_readable() {
        let path = "export PATH=\"$HOME/.bun/bin:$PATH\"";
        assert_eq!(redact(path), path);
        assert_eq!(
            redact("  hooksPath = C:/tools/hooks"),
            "hooksPath = C:/tools/hooks"
        );
        assert_eq!(redact("[credential]"), "[credential]");
        assert_eq!(redact(&"é ".repeat(90)).chars().count(), MAX_LINE);
    }

    #[test]
    fn removes_terminal_control_codes() {
        assert_eq!(clean("a\x1b[2Jb\nc"), "a [2Jb c");
    }
}
