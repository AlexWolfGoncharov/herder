use std::sync::{Arc, Mutex};

use herder_protocol::SecretValue;
use jiff::Timestamp;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::config::Mode;
use crate::hub::Replicator;
use crate::hub::{HubStore, SecretsKey};
use crate::service::Services;

const FINGERPRINT: &str = "abababababababababababababababababababababababababababababababab";

/// The files in `dir` whose names start with `prefix`.
fn named(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut found: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(prefix)
        })
        .collect();
    found.sort();
    found
}

#[test]
fn a_hosts_vault_table_becomes_its_hub_table_keeping_comments_and_a_backup() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("daemon.toml");
    let old = format!(
        "# my host\nlisten = \"127.0.0.1:7447\"\n\n# where it backs up\n[vault]\n\
         address = \"vault.lan:7448\" # the box upstairs\nfingerprint = \"{FINGERPRINT}\"\n\n\
         [log]\nlevel = \"debug\"\n"
    );
    std::fs::write(&path, &old).unwrap();

    let config = crate::Config::load_file(&path).unwrap();
    let hub = config.hub.as_ref().unwrap();
    assert_eq!(hub.address, "vault.lan:7448");
    assert_eq!(config.log.level, "debug");
    assert_eq!(config.migrated.len(), 1, "{:?}", config.migrated);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        old.replace("[vault]", "[hub]")
    );
    let backups = named(tmp.path(), "daemon.toml.bak-");
    assert_eq!(backups.len(), 1);
    assert_eq!(std::fs::read_to_string(&backups[0]).unwrap(), old);

    // Once rewritten, there is nothing more to do.
    let config = crate::Config::load_file(&path).unwrap();
    assert!(config.migrated.is_empty());
    assert_eq!(named(tmp.path(), "daemon.toml.bak-").len(), 1);
}

#[test]
fn a_vaults_own_config_runs_as_the_hub() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("vault.toml");
    std::fs::write(
        &path,
        "mode = \"vault\" # set by the installer\n[vault]\narchive_retention_days = 30\n",
    )
    .unwrap();
    let config = crate::Config::load_file(&path).unwrap();
    assert_eq!(config.mode, Mode::Hub);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "mode = \"hub\" # set by the installer\n[hub]\narchive_retention_days = 30\n"
    );
}

#[test]
fn a_config_with_both_tables_is_refused_untouched() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("daemon.toml");
    let text = "[vault]\nrelay = false\n[hub]\nrelay = false\n";
    std::fs::write(&path, text).unwrap();
    let err = crate::Config::load_file(&path).unwrap_err();
    assert!(
        format!("{err:#}").contains("both a [vault] and a [hub]"),
        "{err:#}"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
}

/// A hub database at `path` holding the secret `bot-x/BOT_TOKEN`, sealed under `key`.
fn hub_db_with_a_secret(path: &Path, key: &SecretsKey) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut store = HubStore::open(path).unwrap();
    assert!(store.create_secret_set("bot-x", Timestamp::now()).unwrap());
    let value = SecretValue::new("xoxb-1").unwrap();
    let sealed = key.seal("bot-x", "BOT_TOKEN", &value).unwrap();
    assert!(
        store
            .put_secret("bot-x", "BOT_TOKEN", "", &sealed, Timestamp::now())
            .unwrap()
    );
}

/// The value of `bot-x/BOT_TOKEN` in the hub database at `path`.
fn bot_token(path: &Path, key: &SecretsKey) -> Option<String> {
    let store = HubStore::open(path).unwrap();
    let sealed = store.sealed_secret("bot-x", "BOT_TOKEN").unwrap()?;
    Some(key.open("bot-x", "BOT_TOKEN", &sealed)?.expose().to_owned())
}

#[tokio::test]
async fn a_vault_from_before_the_rename_starts_as_the_hub_with_its_secrets() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let key = SecretsKey::new(&[7; 32]);
    hub_db_with_a_secret(&data.join("db/vault.db"), &key);
    // A start since the rename made an empty hub.db next to it.
    drop(HubStore::open(data.join("db/hub.db")).unwrap());
    let path = tmp.path().join("vault.toml");
    std::fs::write(
        &path,
        format!(
            "mode = \"vault\"\nlisten = \"127.0.0.1:0\"\ndata_dir = {:?}\n",
            data.to_str().unwrap()
        ),
    )
    .unwrap();

    let config = crate::Config::load_file(&path).unwrap();
    let shutdown = CancellationToken::new();
    shutdown.cancel();
    crate::hub::serve(&config, shutdown).await.unwrap();

    let db = data.join("db");
    assert_eq!(
        bot_token(&db.join("hub.db"), &key).as_deref(),
        Some("xoxb-1")
    );
    assert!(!db.join("vault.db").exists());
    let empty = named(&db, "hub.db.empty-");
    assert_eq!(empty.len(), 1, "{empty:?}");
    assert!(!holds_anything(&empty[0]).unwrap());
}

#[test]
fn a_hub_db_holding_data_is_kept_and_so_is_the_vaults() {
    let tmp = tempfile::tempdir().unwrap();
    let key = SecretsKey::new(&[7; 32]);
    hub_db_with_a_secret(&tmp.path().join("db/vault.db"), &key);
    hub_db_with_a_secret(&tmp.path().join("db/hub.db"), &key);
    let mut store = HubStore::open(tmp.path().join("db/hub.db")).unwrap();
    store.delete_secret("bot-x", "BOT_TOKEN").unwrap();
    drop(store);

    data_dir(tmp.path()).unwrap();
    // The hub's set stays, emptied, and the vault's database is not lost.
    assert_eq!(bot_token(&tmp.path().join("db/hub.db"), &key), None);
    assert_eq!(
        bot_token(&tmp.path().join("db/vault.db"), &key).as_deref(),
        Some("xoxb-1")
    );
}

/// A device key's PEM, made as a host makes it.
fn device_pem() -> String {
    let tmp = tempfile::tempdir().unwrap();
    Replicator::device_key(tmp.path()).unwrap();
    std::fs::read_to_string(tmp.path().join("hub-device.pem")).unwrap()
}

#[test]
fn a_host_pairs_with_its_hub_as_the_key_it_paired_as_a_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let paired = device_pem();
    std::fs::write(tmp.path().join("vault-device.pem"), &paired).unwrap();
    data_dir(tmp.path()).unwrap();
    assert!(!tmp.path().join("vault-device.pem").exists());
    let key = Replicator::device_key(tmp.path()).unwrap();
    assert_eq!(key.to_pem(), paired);

    // A start since the rename made a new key, which the hub never paired: the old one wins.
    let made = device_pem();
    std::fs::write(tmp.path().join("hub-device.pem"), &made).unwrap();
    std::fs::write(tmp.path().join("vault-device.pem"), &paired).unwrap();
    data_dir(tmp.path()).unwrap();
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("hub-device.pem")).unwrap(),
        paired
    );
    let aside = named(tmp.path(), "hub-device.pem.unpaired-");
    assert_eq!(aside.len(), 1);
    assert_eq!(std::fs::read_to_string(&aside[0]).unwrap(), made);

    // A copy made by hand is the same key: it goes.
    std::fs::write(tmp.path().join("vault-device.pem"), &paired).unwrap();
    data_dir(tmp.path()).unwrap();
    assert!(!tmp.path().join("vault-device.pem").exists());
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("hub-device.pem")).unwrap(),
        paired
    );
}

#[test]
fn the_hub_logins_config_dirs_move_without_overwriting_newer_ones() {
    let tmp = tempfile::tempdir().unwrap();
    let old = tmp.path().join("vault-accounts/vault-claude-1");
    std::fs::create_dir_all(old.join("projects/p")).unwrap();
    std::fs::write(old.join("projects/p/before.jsonl"), "old").unwrap();
    std::fs::write(old.join(".claude.json"), "old").unwrap();
    std::fs::create_dir_all(tmp.path().join("vault-accounts/vault-codex-2")).unwrap();
    let new = tmp.path().join("hub-accounts/vault-claude-1");
    std::fs::create_dir_all(new.join("projects/p")).unwrap();
    std::fs::write(new.join("projects/p/after.jsonl"), "new").unwrap();
    std::fs::write(new.join(".claude.json"), "new").unwrap();

    data_dir(tmp.path()).unwrap();
    let read = |path: &Path| std::fs::read_to_string(path).unwrap();
    assert_eq!(read(&new.join("projects/p/before.jsonl")), "old");
    assert_eq!(read(&new.join("projects/p/after.jsonl")), "new");
    assert_eq!(read(&new.join(".claude.json")), "new");
    assert!(tmp.path().join("hub-accounts/vault-codex-2").is_dir());
    // What the new dir had too is left where it was.
    assert_eq!(read(&old.join(".claude.json")), "old");
    assert!(!old.join("projects").exists());

    // With no hub-accounts yet, the whole dir moves.
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tmp.path().join("vault-accounts/a")).unwrap();
    data_dir(tmp.path()).unwrap();
    assert!(tmp.path().join("hub-accounts/a").is_dir());
    assert!(!tmp.path().join("vault-accounts").exists());
}

#[test]
fn a_secrets_key_under_the_vaults_variable_is_refused_saying_what_to_rename() {
    let env = |vars: &'static [(&'static str, &'static str)]| {
        move |key: &str| {
            vars.iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| OsString::from(value))
        }
    };
    let err = secrets_key_env(env(&[("HERDER_VAULT_SECRETS_KEY", "a2V5")])).unwrap_err();
    let message = err.to_string();
    assert!(
        message.contains("rename HERDER_VAULT_SECRETS_KEY to HERDER_HUB_SECRETS_KEY"),
        "{message}"
    );
    secrets_key_env(env(&[])).unwrap();
    secrets_key_env(env(&[
        ("HERDER_VAULT_SECRETS_KEY", "a2V5"),
        ("HERDER_HUB_SECRETS_KEY", "a2V5"),
    ]))
    .unwrap();
}

/// A service manager holding the services installed, by label.
#[derive(Default)]
struct Installed(Mutex<Vec<&'static str>>);

impl Services for Installed {
    fn install(&self, service: &Service) -> Result<()> {
        self.0.lock().unwrap().push(service.label);
        Ok(())
    }

    fn is_installed(&self, service: &Service) -> bool {
        self.0.lock().unwrap().contains(&service.label)
    }

    fn uninstall(&self, service: &Service) -> Result<()> {
        self.0
            .lock()
            .unwrap()
            .retain(|label| *label != service.label);
        Ok(())
    }

    fn log_hint(&self, _: &Service) -> String {
        "nowhere".into()
    }
}

#[test]
fn hub_install_moves_the_vault_herder_vault_install_set_up() {
    let tmp = tempfile::tempdir().unwrap();
    let old = tmp.path().join("herder-vault");
    let key = SecretsKey::new(&[7; 32]);
    hub_db_with_a_secret(&old.join("db/vault.db"), &key);
    std::fs::write(
        old.join("vault.toml"),
        format!(
            "# Written by `herder vault install`.\nmode = \"vault\"\nlisten = \"0.0.0.0:7448\"\n\
             data_dir = {:?}\n",
            old.to_str().unwrap()
        ),
    )
    .unwrap();
    std::fs::write(
        old.join("vault.env"),
        "# The vault's secrets key.\nHERDER_VAULT_SECRETS_KEY=a2V5\n",
    )
    .unwrap();
    let services = Arc::new(Installed::default());
    services.0.lock().unwrap().push("sh.herder.vault");
    let hub = LocalHub {
        dir: tmp.path().join("herder-hub"),
        port: None,
        services: Arc::clone(&services) as Arc<dyn Services>,
        cliproxyapi: None,
    };

    let mut steps = Vec::new();
    vault_install(&hub, &mut |step| steps.push(step)).unwrap();
    assert!(services.0.lock().unwrap().is_empty(), "{steps:?}");
    assert!(!old.exists());
    let config = crate::Config::load_file(&config_path(&hub.dir)).unwrap();
    assert_eq!(config.mode, Mode::Hub);
    assert_eq!(config.data_dir, hub.dir);
    assert!(config.migrated.is_empty());
    assert!(!hub.dir.join("vault.toml").exists());
    assert_eq!(
        std::fs::read_to_string(key_path(&hub.dir)).unwrap(),
        "# The vault's secrets key.\nHERDER_HUB_SECRETS_KEY=a2V5\n"
    );
    assert_eq!(named(&hub.dir, "vault.env.bak-").len(), 1);
    // The database moves at the hub's first start.
    data_dir(&hub.dir).unwrap();
    assert_eq!(
        bot_token(&hub.dir.join("db/hub.db"), &key).as_deref(),
        Some("xoxb-1")
    );

    // Nothing is left to move the next time.
    vault_install(&hub, &mut |_| {}).unwrap();
}

#[test]
fn hub_install_will_not_merge_a_vault_into_a_hub_set_up_since() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tmp.path().join("herder-vault")).unwrap();
    std::fs::write(
        tmp.path().join("herder-vault/vault.toml"),
        "mode = \"vault\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(tmp.path().join("herder-hub")).unwrap();
    let hub = LocalHub {
        dir: tmp.path().join("herder-hub"),
        port: None,
        services: Arc::new(Installed::default()),
        cliproxyapi: None,
    };
    let err = vault_install(&hub, &mut |_| {}).unwrap_err();
    assert!(err.to_string().contains("herder hub uninstall"), "{err:#}");
    assert!(tmp.path().join("herder-vault/vault.toml").exists());
}
