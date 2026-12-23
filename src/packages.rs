//! Finds globally installed packages and tools by looking at their folders.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::snapshot::{Items, Value, join, list, name_of};
use crate::text::regex;

static NPM_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?m)^[ \t]*prefix[ \t]*=[ \t]*(.+?)\s*$"));
static VARIABLE: LazyLock<Regex> = LazyLock::new(|| regex(r"\$\{(\w+)\}"));
static DIST_INFO: LazyLock<Regex> = LazyLock::new(|| regex(r"^(.+?)-([^-]+)\.dist-info$"));

/// A folder from an environment variable, or its usual place in the home folder.
pub fn app_folder(variable: &str, home: &Path, usual: &str) -> PathBuf {
    env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map_or_else(|| join(home, usual), PathBuf::from)
}

fn npm_prefix_in(npmrc: &str, home: &Path) -> Option<PathBuf> {
    let value = NPM_PREFIX.captures(npmrc)?.get(1)?.as_str();
    let value = value.trim_matches(['"', '\'']);
    let value = VARIABLE.replace_all(value, |name: &Captures| {
        env::var(&name[1]).unwrap_or_default()
    });
    Some(match value.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            home.join(rest.trim_start_matches(['/', '\\']))
        }
        _ => PathBuf::from(value.as_ref()),
    })
}

/// Where npm keeps global packages. The order follows npm: environment, then .npmrc.
fn npm_prefixes(home: &Path) -> Vec<PathBuf> {
    let set = ["npm_config_prefix", "NPM_CONFIG_PREFIX"]
        .iter()
        .find_map(|name| env::var_os(name).filter(|value| !value.is_empty()));
    if let Some(prefix) = set {
        return vec![PathBuf::from(prefix)];
    }
    let npmrc = fs::read_to_string(home.join(".npmrc")).unwrap_or_default();
    if let Some(prefix) = npm_prefix_in(&npmrc, home) {
        return vec![prefix];
    }
    if cfg!(windows) {
        return vec![app_folder("APPDATA", home, "AppData/Roaming").join("npm")];
    }
    // Next to the folder with `node`, before and after following links.
    let mut prefixes = vec![PathBuf::from("/usr/local")];
    let node = env::var_os("PATH").and_then(|path| {
        env::split_paths(&path)
            .map(|folder| folder.join("node"))
            .find(|file| file.is_file())
    });
    if let Some(node) = node {
        let real = node.canonicalize().ok();
        for file in [Some(node), real].into_iter().flatten() {
            prefixes.extend(file.parent().and_then(Path::parent).map(Path::to_path_buf));
        }
    }
    prefixes
}

pub fn npm(home: &Path) -> io::Result<Items> {
    let mut items = Items::new();
    for prefix in npm_prefixes(home) {
        let root = join(
            &prefix,
            if cfg!(windows) {
                "node_modules"
            } else {
                "lib/node_modules"
            },
        );
        for entry in list(&root)? {
            let name = name_of(&entry);
            if name.starts_with('@') {
                for child in list(&entry.path())? {
                    items.insert(
                        format!("{name}/{}", name_of(&child)),
                        version(&child.path()),
                    );
                }
            } else if !name.starts_with('.') {
                items.insert(name, version(&entry.path()));
            }
        }
    }
    Ok(items)
}

fn version(package: &Path) -> Value {
    let version = fs::read(package.join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_slice::<serde_json::Value>(&text).ok())
        .and_then(|json| Some(json.get("version")?.as_str()?.to_string()));
    Value::Text(version.unwrap_or_default())
}

pub fn python(home: &Path) -> io::Result<Items> {
    let mut parents = Vec::new();
    if cfg!(windows) {
        parents.push((
            app_folder("APPDATA", home, "AppData/Roaming").join("Python"),
            "site-packages",
        ));
        parents.push((
            join(
                &app_folder("LOCALAPPDATA", home, "AppData/Local"),
                "Programs/Python",
            ),
            "Lib/site-packages",
        ));
    } else {
        parents.push((join(home, ".local/lib"), "site-packages"));
    }
    if cfg!(target_os = "macos") {
        parents.push((join(home, "Library/Python"), "lib/python/site-packages"));
    }
    let mut items = Items::new();
    for (parent, rest) in parents {
        for python in list(&parent)? {
            for entry in list(&join(&python.path(), rest))? {
                if let Some(found) = DIST_INFO.captures(&name_of(&entry)) {
                    items.insert(
                        format!("{} ({})", &found[1], name_of(&python)),
                        Value::Text(found[2].to_string()),
                    );
                }
            }
        }
    }
    Ok(items)
}

pub fn tools(home: &Path) -> io::Result<Items> {
    let mut folders: Vec<PathBuf> = [
        ".local/bin",
        "bin",
        ".cargo/bin",
        "go/bin",
        ".bun/bin",
        ".deno/bin",
        ".dotnet/tools",
    ]
    .iter()
    .map(|folder| join(home, folder))
    .collect();
    if cfg!(target_os = "macos") {
        folders.extend(
            [
                "/opt/homebrew/Cellar",
                "/opt/homebrew/Caskroom",
                "/usr/local/Cellar",
                "/usr/local/Caskroom",
            ]
            .map(PathBuf::from),
        );
    }
    if cfg!(unix) {
        folders.push(PathBuf::from("/usr/local/bin"));
    }
    let mut items = Items::new();
    for folder in folders {
        for entry in list(&folder)? {
            if !name_of(&entry).starts_with('.') {
                items.insert(entry.path().to_string_lossy().into_owned(), Value::none());
            }
        }
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_npm_prefix() {
        let home = Path::new("/home/me");
        let prefix = |text| npm_prefix_in(text, home);
        assert_eq!(
            prefix("a=1\r\n prefix = \"/opt/npm\" \r\n"),
            Some(PathBuf::from("/opt/npm"))
        );
        assert_eq!(
            prefix("prefix=~/.npm-global"),
            Some(home.join(".npm-global"))
        );
        assert_eq!(
            prefix("prefix=${LEFTBEHIND_NOT_SET}/x"),
            Some(PathBuf::from("/x"))
        );
        assert_eq!(prefix("save-prefix=~"), None);
    }
}
