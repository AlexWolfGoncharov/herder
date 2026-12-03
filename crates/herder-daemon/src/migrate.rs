//! One-time moves of what herder kept under the vault's names before the vault became the hub
//! in 0.25: its config, its data and its installed service. Each rewrites the old files to the
//! new names the first time it finds them; nothing reads an old name after that.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use tracing::{info, warn};

use crate::hub::install::{config_path, key_path, service};
use crate::hub::{SECRETS_KEY_ENV, install::LocalHub};
use crate::service::Service;

/// The secrets key's variable before 0.25.
const OLD_SECRETS_KEY_ENV: &str = "HERDER_VAULT_SECRETS_KEY";

/// The config file `path` holds, `text`, rewritten for the hub: its `[vault]` table as `[hub]`
/// and `mode = "vault"` as `mode = "hub"`, with comments and layout kept. The original is
/// kept as `<file>.bak-<unix seconds>`. Returns the text to read, and what was done.
pub(crate) fn config_file(path: &Path, text: String) -> Result<(String, Vec<String>)> {
    let Some(new) = config_text(&text, None)? else {
        return Ok((text, Vec::new()));
    };
    let backup = rewrite(path, &new)?;
    let note = format!(
        "rewrote {} for the hub: [vault] is [hub], mode \"vault\" is \"hub\"; the original is {}",
        path.display(),
        backup.display()
    );
    Ok((new, vec![note]))
}

/// `text`, a config file, with `[vault]` renamed `[hub]`, `mode = "vault"` made `"hub"`, and
/// every path under `moved.0` moved under `moved.1`; `None` when nothing changes, or it is not
/// TOML for the config loader to refuse.
fn config_text(text: &str, moved: Option<(&Path, &Path)>) -> Result<Option<String>> {
    let Ok(mut doc) = text.parse::<toml_edit::DocumentMut>() else {
        return Ok(None);
    };
    let mut changed = false;
    if let Some(table) = doc.remove("vault") {
        if doc.contains_key("hub") {
            bail!("the config has both a [vault] and a [hub] table; keep only [hub]");
        }
        // The table keeps its place in the file: it carries its own position.
        doc.insert("hub", table);
        changed = true;
    }
    if let Some(mode) = doc.get_mut("mode").and_then(toml_edit::Item::as_value_mut)
        && mode.as_str() == Some("vault")
    {
        let decor = mode.decor().clone();
        *mode = "hub".into();
        *mode.decor_mut() = decor;
        changed = true;
    }
    if let Some((from, to)) = moved {
        changed |= move_paths(doc.as_table_mut(), from, to);
    }
    Ok(changed.then(|| doc.to_string()))
}

/// Points every string in `table` naming `from` or a path under it at the same place under
/// `to`; whether any did.
fn move_paths(table: &mut dyn toml_edit::TableLike, from: &Path, to: &Path) -> bool {
    fn value(item: &mut toml_edit::Value, from: &Path, to: &Path) -> bool {
        match item {
            toml_edit::Value::String(s) => {
                let Ok(rest) = Path::new(s.value()).strip_prefix(from) else {
                    return false;
                };
                let decor = s.decor().clone();
                let mut moved = toml_edit::Formatted::new(to.join(rest).display().to_string());
                *moved.decor_mut() = decor;
                *s = moved;
                true
            }
            toml_edit::Value::Array(array) => array
                .iter_mut()
                .fold(false, |any, item| value(item, from, to) | any),
            toml_edit::Value::InlineTable(inline) => move_paths(inline, from, to),
            _ => false,
        }
    }
    let mut any = false;
    for (_, item) in table.iter_mut() {
        any |= match item {
            toml_edit::Item::Value(v) => value(v, from, to),
            toml_edit::Item::Table(t) => move_paths(t, from, to),
            toml_edit::Item::ArrayOfTables(tables) => tables
                .iter_mut()
                .fold(false, |any, t| move_paths(t, from, to) | any),
            toml_edit::Item::None => false,
        };
    }
    any
}

/// Replaces the file at `path` with `text`, keeping its permissions, after copying the
/// original to `<file>.bak-<unix seconds>`, which it returns.
fn rewrite(path: &Path, text: &str) -> Result<PathBuf> {
    let backup = aside(path, "bak");
    std::fs::copy(path, &backup)
        .with_context(|| format!("backing up {} to {}", path.display(), backup.display()))?;
    crate::config::write_atomically(path, text.as_bytes())
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(backup)
}

/// At a daemon's or hub's start, as `config` has it, with its data dir at `root`: logs what
/// reading its config rewrote, then moves its data ([`data_dir`]).
pub(crate) fn start(config: &crate::Config, root: &Path) -> Result<()> {
    for note in &config.migrated {
        info!("{note}");
    }
    data_dir(root)
}

/// Moves what a daemon or hub kept in its data dir `root` under the vault's names to the
/// hub's, logging each move: the key a host pairs with its hub as, the config dirs of the
/// hub's logins, and a hub's database.
pub(crate) fn data_dir(root: &Path) -> Result<()> {
    device_key(root)?;
    accounts(root)?;
    database(&root.join("db"))
}

/// `vault-device.pem` → `hub-device.pem`.
///
/// When both are there, a start since the rename found no `hub-device.pem` and made a new,
/// unpaired key. The old one is what the hub paired; pairing the new one later, by hand,
/// does not unpair the old. So the old key wins, and the new one is kept aside.
fn device_key(root: &Path) -> Result<()> {
    let old = root.join("vault-device.pem");
    let new = root.join("hub-device.pem");
    let Some(old_key) = read_if_there(&old)? else {
        return Ok(());
    };
    match read_if_there(&new)? {
        None => {}
        Some(new_key) if new_key == old_key => {
            std::fs::remove_file(&old).with_context(|| format!("removing {}", old.display()))?;
            info!(
                "removed {}: {} is the same key",
                old.display(),
                new.display()
            );
            return Ok(());
        }
        Some(_) => {
            let unpaired = aside(&new, "unpaired");
            rename(&new, &unpaired)?;
            warn!(
                "moved {} aside to {}: it was made after the vault became the hub, while the \
                 hub paired the key in {}",
                new.display(),
                unpaired.display(),
                old.display()
            );
        }
    }
    rename(&old, &new)?;
    info!(
        "moved {} to {}: the key this host pairs with its hub as",
        old.display(),
        new.display()
    );
    Ok(())
}

/// `vault-accounts` → `hub-accounts`: the config dirs the CLIs run on the hub's logins in,
/// with the transcripts sessions resume from. Into a `hub-accounts` a start since the rename
/// made, each file it lacks is moved; one it has too stays where it is, logged.
fn accounts(root: &Path) -> Result<()> {
    let old = root.join("vault-accounts");
    let new = root.join("hub-accounts");
    if !old.is_dir() {
        return Ok(());
    }
    if !new.exists() {
        rename(&old, &new)?;
        info!("moved {} to {}", old.display(), new.display());
        return Ok(());
    }
    let mut left = Vec::new();
    merge(&old, &new, &mut left)?;
    if left.is_empty() {
        info!("moved what {} held into {}", old.display(), new.display());
    } else {
        warn!(
            "moved what {} held into {}, but for {} files it has too, left where they are: {}",
            old.display(),
            new.display(),
            left.len(),
            left.iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    Ok(())
}

/// Moves everything under `from` that `to` lacks into it, collecting what it has too in
/// `left`, and removes the dirs it empties.
fn merge(from: &Path, to: &Path, left: &mut Vec<PathBuf>) -> Result<()> {
    let entries = std::fs::read_dir(from).with_context(|| format!("reading {}", from.display()))?;
    for entry in entries {
        let entry = entry.with_context(|| format!("reading {}", from.display()))?;
        let source = entry.path();
        let target = to.join(entry.file_name());
        match std::fs::symlink_metadata(&target) {
            Err(err) if err.kind() == ErrorKind::NotFound => rename(&source, &target)?,
            Ok(meta) if meta.is_dir() && entry.file_type()?.is_dir() => {
                merge(&source, &target, left)?;
            }
            _ => left.push(source),
        }
    }
    // Only an empty dir goes; one still holding what was left stays.
    let _ = std::fs::remove_dir(from);
    Ok(())
}

/// `vault.db` → `hub.db` in a hub's `db` dir, with its write-ahead log.
///
/// A start since the rename found no `hub.db` and made an empty one: that one is kept aside
/// and the vault's takes its place. A `hub.db` holding anything stays, as does `vault.db`.
fn database(db: &Path) -> Result<()> {
    let old = db.join("vault.db");
    let new = db.join("hub.db");
    if !old.exists() {
        return Ok(());
    }
    if new.exists() {
        if holds_anything(&new)? {
            warn!(
                "{} holds data, so {} stays where it is: move it over {} by hand, with the hub \
                 stopped, to use it",
                new.display(),
                old.display(),
                new.display()
            );
            return Ok(());
        }
        let empty = aside(&new, "empty");
        move_database(&new, &empty)?;
        info!(
            "moved the empty {} aside to {}: it was made after the vault became the hub",
            new.display(),
            empty.display()
        );
    }
    move_database(&old, &new)?;
    info!(
        "moved the vault's database {} to {}",
        old.display(),
        new.display()
    );
    Ok(())
}

/// Whether the hub database at `path` holds a host, a session, an event or a secret.
fn holds_anything(path: &Path) -> Result<bool> {
    let conn =
        rusqlite::Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
    for table in ["hosts", "sessions", "events", "secret_sets", "secrets"] {
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
                [table],
                |row| row.get(0),
            )
            .with_context(|| format!("reading {}", path.display()))?;
        if !exists {
            continue;
        }
        let rows: bool = conn
            .query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM {table})"),
                [],
                |row| row.get(0),
            )
            .with_context(|| format!("reading {}", path.display()))?;
        if rows {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Moves the SQLite database `from`, with its `-wal` and `-shm` files, to `to`.
fn move_database(from: &Path, to: &Path) -> Result<()> {
    rename(from, to)?;
    for suffix in ["-wal", "-shm"] {
        let side = with_suffix(from, suffix);
        if side.exists() {
            rename(&side, &with_suffix(to, suffix))?;
        }
    }
    Ok(())
}

/// Refuses a hub given its secrets key under the vault's variable, which it would otherwise
/// start without, keeping no secrets.
pub(crate) fn secrets_key_env(env: impl Fn(&str) -> Option<OsString>) -> Result<()> {
    if env(SECRETS_KEY_ENV).is_none() && env(OLD_SECRETS_KEY_ENV).is_some() {
        bail!(
            "the vault is now the hub, and its secrets key is read from {SECRETS_KEY_ENV}: rename \
             {OLD_SECRETS_KEY_ENV} to {SECRETS_KEY_ENV} where it is set. For a hub `herder vault \
             install` set up, run `herder hub install`, which moves it"
        );
    }
    Ok(())
}

/// Moves the vault `herder vault install` set up next to `hub.dir`, in `herder-vault`, to
/// the hub's dir before `hub` is installed: stops and removes its service, then moves its
/// dir, its config (with the paths in it) and its secrets key file to the hub's names.
/// `report` hears each step done. Its database moves when the hub first starts.
pub(crate) fn vault_install(hub: &LocalHub, report: &mut dyn FnMut(String)) -> Result<()> {
    let Some(parent) = hub.dir.parent() else {
        return Ok(());
    };
    let old = parent.join("herder-vault");
    let old_config = old.join("vault.toml");
    if !old_config.exists() {
        return Ok(());
    }
    if hub.dir.exists() {
        bail!(
            "{} holds the vault this machine ran before it became the hub, and {} a hub set up \
             since. To keep the vault's: run `herder hub uninstall`, move {} aside, then run \
             `herder hub install` again",
            old.display(),
            hub.dir.display(),
            hub.dir.display()
        );
    }
    let old_service = Service {
        label: "sh.herder.vault",
        unit: "herder-vault.service",
        log: "vault.log",
        ..service(&old)
    };
    if hub.services.is_installed(&old_service) {
        hub.services.uninstall(&old_service)?;
        report(format!("removed the vault's service {}", old_service.unit));
    }
    rename(&old, &hub.dir)?;
    report(format!("moved {} to {}", old.display(), hub.dir.display()));

    let moved = hub.dir.join("vault.toml");
    let config = config_path(&hub.dir);
    let text =
        std::fs::read_to_string(&moved).with_context(|| format!("reading {}", moved.display()))?;
    if let Some(text) = config_text(&text, Some((&old, &hub.dir)))? {
        let backup = rewrite(&moved, &text)?;
        report(format!(
            "rewrote {} for the hub; the original is {}",
            moved.display(),
            backup.display()
        ));
    }
    rename(&moved, &config)?;
    report(format!("renamed it {}", config.display()));

    let old_key = hub.dir.join("vault.env");
    if let Some(text) = read_if_there(&old_key)? {
        let key = key_path(&hub.dir);
        let text: String = text
            .lines()
            .map(|line| match line.strip_prefix(OLD_SECRETS_KEY_ENV) {
                Some(rest) if rest.starts_with('=') => format!("{SECRETS_KEY_ENV}{rest}\n"),
                _ => format!("{line}\n"),
            })
            .collect();
        let backup = aside(&old_key, "bak");
        rename(&old_key, &backup)?;
        // A new file is readable by this user only.
        crate::config::write_atomically(&key, text.as_bytes())
            .with_context(|| format!("writing {}", key.display()))?;
        report(format!(
            "moved the secrets key to {}, as {SECRETS_KEY_ENV}; the original is {}",
            key.display(),
            backup.display()
        ));
    }
    Ok(())
}

/// The file at `path`, or `None` when there is none.
fn read_if_there(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).with_context(|| format!("reading {}", path.display())),
    }
}

fn rename(from: &Path, to: &Path) -> Result<()> {
    std::fs::rename(from, to)
        .with_context(|| format!("moving {} to {}", from.display(), to.display()))
}

/// `path` with `suffix` added to its file name.
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Where to keep `path` aside: `<path>.<what>-<unix seconds>`.
fn aside(path: &Path, what: &str) -> PathBuf {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    with_suffix(path, &format!(".{what}-{now}"))
}

#[cfg(test)]
mod tests;
