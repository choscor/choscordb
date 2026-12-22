use choscordb_storage::{ShortcutCommand, Storage};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::Read,
    path::{Path, PathBuf},
};

fn samples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/released")
}

fn released_tags() -> BTreeSet<String> {
    std::fs::read_dir(samples())
        .unwrap()
        .filter_map(|entry| {
            let name = entry.unwrap().file_name().into_string().unwrap();
            name.strip_suffix(".sqlite.gz").map(str::to_owned)
        })
        .collect()
}

fn open_sample(tag: &str, folder: &Path) -> (Storage, Value) {
    let packed = std::fs::File::open(samples().join(format!("{tag}.sqlite.gz"))).unwrap();
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(packed)
        .read_to_end(&mut bytes)
        .unwrap();
    let path = folder.join("choscordb.sqlite");
    std::fs::write(&path, bytes).unwrap();
    let saved = std::fs::read(samples().join(format!("{tag}.json"))).unwrap();
    (
        Storage::open(path).unwrap_or_else(|error| panic!("{tag}: {error}")),
        serde_json::from_slice(&saved).unwrap(),
    )
}

fn read(storage: &Storage, tag: &str) -> Value {
    let read = || -> choscordb_storage::Result<Value> {
        let workspace = storage.restore_workspace_tabs()?;
        Ok(json!({
            "profiles": storage.profiles()?,
            "tabs": workspace.tabs,
            "active_tab": workspace.active_index,
            "history": storage.history(100, 0)?,
            "history_policy": storage.history_policy()?,
            "editor_preferences": storage.editor_preferences()?,
            "query_preferences": storage.query_preferences()?,
            "appearance": storage.appearance_layout()?,
        }))
    };
    read().unwrap_or_else(|error| panic!("{tag}: {error}"))
}

fn remove(value: &mut Value, keys: &[&str]) {
    if let Some(object) = value.as_object_mut() {
        object.retain(|key, _| !keys.contains(&key.as_str()));
    }
}

fn without_retired_settings(mut saved: Value) -> Value {
    remove(&mut saved["appearance"], &["version", "density", "accent"]);
    remove(&mut saved["editor_preferences"], &["version"]);
    for profile in saved["profiles"].as_array_mut().unwrap() {
        remove(profile, &["authentication"]);
        if profile["configuration"]["user"] == "" {
            profile["configuration"]["user"] = "postgres".into();
        }
    }
    saved["editor_preferences"]["shortcuts"]
        .as_array_mut()
        .unwrap()
        .retain_mut(|shortcut| {
            let command = ShortcutCommand::deserialize(&shortcut["command"]);
            let known = command.is_ok();
            shortcut["command"] = json!(command.ok());
            known
        });
    saved
}

fn lost(saved: &Value, now: &Value, path: &str) -> Vec<String> {
    match (saved, now) {
        (Value::Object(saved), Value::Object(now)) => saved
            .iter()
            .flat_map(|(key, value)| {
                lost(
                    value,
                    now.get(key).unwrap_or(&Value::Null),
                    &format!("{path}/{key}"),
                )
            })
            .collect(),
        (Value::Array(saved), Value::Array(now)) if saved.len() == now.len() => saved
            .iter()
            .zip(now)
            .enumerate()
            .flat_map(|(index, (saved, now))| lost(saved, now, &format!("{path}/{index}")))
            .collect(),
        _ if saved == now => Vec::new(),
        _ => vec![format!("{path}: saved {saved}, read {now}")],
    }
}

#[test]
fn each_released_version_opens_with_all_its_work() {
    for tag in released_tags() {
        let folder = tempfile::tempdir().unwrap();
        let (storage, saved) = open_sample(&tag, folder.path());
        let saved = without_retired_settings(saved);
        for (key, count) in [("profiles", 4), ("tabs", 7), ("history", 4)] {
            assert!(
                saved[key].as_array().unwrap().len() >= count,
                "{tag}: {key}"
            );
        }
        let first = read(&storage, &tag);
        assert_eq!(lost(&saved, &first, ""), Vec::<String>::new(), "{tag}");
        drop(storage);
        let storage = Storage::open(folder.path().join("choscordb.sqlite")).unwrap();
        assert_eq!(
            read(&storage, &tag),
            first,
            "{tag} changed on the second start"
        );
    }
}

#[test]
fn each_connection_of_a_released_version_can_be_saved_again() {
    for tag in released_tags() {
        let folder = tempfile::tempdir().unwrap();
        let (mut storage, _) = open_sample(&tag, folder.path());
        let profiles = storage.profiles().unwrap();
        for profile in &profiles {
            storage
                .save_profile(profile)
                .unwrap_or_else(|error| panic!("{tag}: {}: {error}", profile.id));
        }
        assert_eq!(storage.profiles().unwrap(), profiles, "{tag}");
        assert!(storage.pending_credential_cleanup().unwrap().is_empty());
    }
}

#[test]
fn each_released_version_in_the_changelog_has_a_sample() {
    let changelog = include_str!("../../../CHANGELOG.md");
    let released: BTreeSet<String> = changelog
        .lines()
        .filter_map(|line| line.strip_prefix("## [")?.split_once(']'))
        .filter(|(version, _)| *version != "Unreleased")
        .map(|(version, _)| format!("v{version}"))
        .collect();
    let missing: Vec<_> = released.difference(&released_tags()).cloned().collect();
    assert!(
        missing.is_empty(),
        "write the samples with scripts/release/write_storage_sample.py: {missing:?}"
    );
}
