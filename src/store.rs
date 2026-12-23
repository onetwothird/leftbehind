//! Keeps snapshots and receipts in ~/.leftbehind, readable only by you.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Serialize, de::DeserializeOwned};

use crate::compare::Receipt;
use crate::snapshot::{Snapshot, if_exists, list};

const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);

fn folder(kind: &str) -> Result<PathBuf> {
    let base = match std::env::var_os("LEFTBEHIND_DIR").filter(|value| !value.is_empty()) {
        Some(folder) => PathBuf::from(folder),
        None => crate::home()?.join(".leftbehind"),
    };
    Ok(base.join(kind))
}

fn snapshot_file(name: &str) -> Result<PathBuf> {
    let safe: String = name
        .chars()
        .take(100)
        .map(|letter| match letter {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-' => letter,
            _ => '_',
        })
        .collect();
    Ok(folder("snapshots")?.join(safe + ".json"))
}

/// Write a file that only this user can read.
pub fn write_private(file: &Path, text: &[u8]) -> std::io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(file)?.write_all(text)
}

fn write_json(file: &Path, data: &impl Serialize) -> Result<()> {
    let save = || -> Result<()> {
        let mut builder = DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        if let Some(parent) = file.parent() {
            builder.create(parent)?;
        }
        // Write next to the file first, so a crash never leaves half of it.
        let temporary = file.with_extension(format!("{}.tmp", std::process::id()));
        write_private(&temporary, &serde_json::to_vec(data)?)?;
        fs::rename(&temporary, file)?;
        Ok(())
    };
    save().with_context(|| format!("could not save {}", file.display()))
}

fn read_json<T: DeserializeOwned>(file: &Path) -> Result<Option<T>> {
    let read = || -> Result<Option<T>> {
        let Some(text) = if_exists(fs::read(file))? else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_slice(&text)?))
    };
    read().with_context(|| format!("could not read {}", file.display()))
}

pub fn save_snapshot(name: &str, snapshot: &Snapshot) -> Result<()> {
    write_json(&snapshot_file(name)?, snapshot)
}

pub fn load_snapshot(name: &str) -> Result<Option<Snapshot>> {
    let file = snapshot_file(name)?;
    // Snapshots from version 0.1 have another shape, so they are treated as missing.
    let old = read_json::<serde_json::Value>(&file)?
        .is_some_and(|json| json["version"].as_u64() != Some(crate::snapshot::VERSION.into()));
    if old { Ok(None) } else { read_json(&file) }
}

pub fn drop_snapshot(name: &str) -> Result<()> {
    if_exists(fs::remove_file(snapshot_file(name)?))?;
    Ok(())
}

pub fn save_receipt(receipt: &Receipt) -> Result<()> {
    let time = receipt.to.strftime("%Y-%m-%dT%H-%M-%S-%3fZ");
    let name = format!("{time}-{}.json", std::process::id());
    write_json(&folder("receipts")?.join(name), receipt)
}

pub fn last_receipt() -> Result<Option<Receipt>> {
    let last = list(&folder("receipts")?)?
        .into_iter()
        .map(|entry| entry.path())
        .filter(|file| file.extension().is_some_and(|ending| ending == "json"))
        .max(); // names start with the time
    match last {
        Some(file) => read_json(&file),
        None => Ok(None),
    }
}

/// Delete snapshots and receipts that are more than 30 days old.
pub fn prune() -> Result<()> {
    for kind in ["snapshots", "receipts"] {
        for entry in list(&folder(kind)?)? {
            let file = entry.path();
            let ours = file
                .extension()
                .is_some_and(|ending| ending == "json" || ending == "tmp");
            let age = entry.metadata().and_then(|about| about.modified());
            let old = age.is_ok_and(|time| time.elapsed().is_ok_and(|age| age > KEEP));
            if ours && old {
                let _ = fs::remove_file(file);
            }
        }
    }
    Ok(())
}
