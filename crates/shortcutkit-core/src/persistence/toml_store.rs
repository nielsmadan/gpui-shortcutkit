use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use toml_edit::{Array, DocumentMut, InlineTable, Item, Key, Table, TableLike, Value};

use crate::persistence::{
    HintPolicy, MAX_PERSISTENCE_FILE_BYTES, Preferences, RawState, ShortcutBindingsStore,
    StoreError, read_bytes_limited, write_atomic,
};
use crate::shortcut::Shortcut;

const PREFERENCES_KEY: &str = "preferences";
const HINTS_ENABLED_KEY: &str = "hints-enabled";
const HINT_FREQUENCY_KEY: &str = "hint-frequency";

pub fn encode_toml(state: &RawState) -> Result<String, StoreError> {
    let mut doc = DocumentMut::new();
    apply_state_to_item(doc.as_item_mut(), state)?;
    Ok(doc.to_string())
}

pub fn decode_toml(text: &str) -> Result<RawState, StoreError> {
    let doc: DocumentMut = text
        .parse()
        .map_err(|err: toml_edit::TomlError| StoreError::InvalidFormat(err.to_string()))?;
    decode_table(doc.as_table())
}

pub struct TomlFileStore {
    path: PathBuf,
    namespace: Vec<String>,
    // Outer Option tracks whether load/save has established a baseline; inner Option tracks file existence.
    last_raw: Mutex<Option<Option<Vec<u8>>>>,
}

impl TomlFileStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            namespace: Vec::new(),
            last_raw: Mutex::new(None),
        }
    }

    pub fn namespaced(path: impl Into<PathBuf>, namespace: Vec<String>) -> Self {
        Self {
            path: path.into(),
            namespace,
            last_raw: Mutex::new(None),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn namespace(&self) -> &[String] {
        &self.namespace
    }

    fn verify_baseline(
        &self,
        expected: &Option<Option<Vec<u8>>>,
        current: Option<&[u8]>,
    ) -> Result<(), StoreError> {
        if let Some(baseline) = expected
            && baseline.as_deref() != current
        {
            return Err(StoreError::StaleRevision {
                path: self.path.clone(),
            });
        }
        Ok(())
    }
}

impl ShortcutBindingsStore for TomlFileStore {
    fn load(&self) -> Result<RawState, StoreError> {
        let mut last_raw = self.last_raw.lock().expect("toml store lock");
        let loaded = (|| -> Result<(Option<Vec<u8>>, RawState), StoreError> {
            let bytes = read_bytes_limited(&self.path, MAX_PERSISTENCE_FILE_BYTES)?;
            let state = match &bytes {
                None => RawState::default(),
                Some(raw) => {
                    let text = std::str::from_utf8(raw)
                        .map_err(|err| StoreError::InvalidFormat(err.to_string()))?;
                    let doc: DocumentMut = text.parse().map_err(|err: toml_edit::TomlError| {
                        StoreError::InvalidFormat(err.to_string())
                    })?;
                    match find_namespace_table(doc.as_table(), &self.namespace)? {
                        Some(table) => decode_table(table)?,
                        None => RawState::default(),
                    }
                }
            };
            Ok((bytes, state))
        })();
        match loaded {
            Ok((bytes, state)) => {
                *last_raw = Some(bytes);
                Ok(state)
            }
            Err(err) => {
                // Drop any stale baseline so whole-file clear() can recover after corruption or size growth.
                *last_raw = None;
                Err(err)
            }
        }
    }

    fn save(&self, state: &RawState) -> Result<(), StoreError> {
        let mut last_raw = self.last_raw.lock().expect("toml store lock");
        let current = read_bytes_limited(&self.path, MAX_PERSISTENCE_FILE_BYTES)?;
        self.verify_baseline(&last_raw, current.as_deref())?;

        if !self.namespace.is_empty() && state.is_empty() && current.is_none() {
            *last_raw = Some(None);
            return Ok(());
        }

        let mut doc = match &current {
            None => DocumentMut::new(),
            Some(raw) => {
                let text = std::str::from_utf8(raw)
                    .map_err(|err| StoreError::InvalidFormat(err.to_string()))?;
                text.parse().map_err(|err: toml_edit::TomlError| {
                    StoreError::InvalidFormat(err.to_string())
                })?
            }
        };

        if self.namespace.is_empty() {
            apply_state_to_item(doc.as_item_mut(), state)?;
        } else if state.is_empty() {
            if !remove_namespace_table(doc.as_item_mut(), &self.namespace)? {
                *last_raw = Some(current);
                return Ok(());
            }
        } else {
            let target = ensure_namespace_table(doc.as_item_mut(), &self.namespace)?;
            apply_state_to_item(target, state)?;
        }

        let output = doc.to_string().into_bytes();
        write_atomic(&self.path, &output)?;
        *last_raw = Some(Some(output));
        Ok(())
    }

    fn clear(&self) -> Result<(), StoreError> {
        let mut last_raw = self.last_raw.lock().expect("toml store lock");
        if self.namespace.is_empty() {
            if last_raw.is_some() {
                let current = read_bytes_limited(&self.path, MAX_PERSISTENCE_FILE_BYTES)?;
                self.verify_baseline(&last_raw, current.as_deref())?;
                if current.is_none() {
                    *last_raw = Some(None);
                    return Ok(());
                }
            } else if !self.path.try_exists()? {
                *last_raw = Some(None);
                return Ok(());
            }
            // Whole-file clear must be able to replace a corrupt or oversized file without parsing it.
            write_atomic(&self.path, b"")?;
            *last_raw = Some(Some(Vec::new()));
            return Ok(());
        }

        let current = read_bytes_limited(&self.path, MAX_PERSISTENCE_FILE_BYTES)?;
        self.verify_baseline(&last_raw, current.as_deref())?;

        let Some(raw) = current else {
            *last_raw = Some(None);
            return Ok(());
        };
        let text =
            std::str::from_utf8(&raw).map_err(|err| StoreError::InvalidFormat(err.to_string()))?;
        let mut doc: DocumentMut = text
            .parse()
            .map_err(|err: toml_edit::TomlError| StoreError::InvalidFormat(err.to_string()))?;
        if !remove_namespace_table(doc.as_item_mut(), &self.namespace)? {
            *last_raw = Some(Some(raw));
            return Ok(());
        }

        let output = doc.to_string().into_bytes();
        write_atomic(&self.path, &output)?;
        *last_raw = Some(Some(output));
        Ok(())
    }
}

fn find_namespace_table<'a>(
    root: &'a dyn TableLike,
    namespace: &[String],
) -> Result<Option<&'a dyn TableLike>, StoreError> {
    let mut current = root;
    for segment in namespace {
        let Some(item) = current.get(segment) else {
            return Ok(None);
        };
        let Some(table) = item.as_table_like() else {
            return Err(StoreError::InvalidFormat(format!(
                "expected table at namespace segment `{segment}`"
            )));
        };
        current = table;
    }
    Ok(Some(current))
}

fn ensure_subtable<'a>(
    parent: &'a mut Item,
    key: &str,
    implicit: bool,
    err_msg: impl FnOnce() -> String,
) -> Result<&'a mut Item, StoreError> {
    match parent {
        Item::Table(table) => {
            if !table.contains_key(key) {
                let mut sub = Table::new();
                sub.set_implicit(implicit);
                table.insert_formatted(&Key::new(key), Item::Table(sub));
            }
            let child = table.get_mut(key).expect("inserted key must exist");
            if let Some(sub) = child.as_table_mut()
                && !implicit
            {
                sub.set_implicit(false);
            }
            if child.as_table_like().is_none() {
                return Err(StoreError::UnsupportedEdit(err_msg()));
            }
            Ok(child)
        }
        Item::Value(Value::InlineTable(inline)) => {
            if !inline.contains_key(key) {
                inline.insert_formatted(&Key::new(key), Value::InlineTable(InlineTable::new()));
            }
            let child = TableLike::get_mut(inline, key).expect("inserted key must exist");
            if child.as_table_like().is_none() {
                return Err(StoreError::UnsupportedEdit(err_msg()));
            }
            Ok(child)
        }
        _ => Err(StoreError::UnsupportedEdit(err_msg())),
    }
}

fn ensure_namespace_table<'a>(
    root: &'a mut Item,
    namespace: &[String],
) -> Result<&'a mut Item, StoreError> {
    let mut current = root;
    for (idx, segment) in namespace.iter().enumerate() {
        let is_last = idx + 1 == namespace.len();
        current = ensure_subtable(current, segment, !is_last, || {
            format!("cannot insert namespace table at non-table key `{segment}`")
        })?;
    }
    Ok(current)
}

fn remove_namespace_table(root: &mut Item, namespace: &[String]) -> Result<bool, StoreError> {
    let Some((last, parents)) = namespace.split_last() else {
        return Ok(false);
    };
    let mut current = root;
    for segment in parents {
        let Some(table) = current.as_table_like_mut() else {
            return Err(StoreError::UnsupportedEdit(format!(
                "namespace segment `{segment}` is not a table"
            )));
        };
        let Some(item) = table.get_mut(segment) else {
            return Ok(false);
        };
        if item.as_table_like().is_none() {
            return Err(StoreError::UnsupportedEdit(format!(
                "namespace segment `{segment}` is not a table"
            )));
        }
        current = item;
    }
    let Some(table) = current.as_table_like_mut() else {
        return Err(StoreError::UnsupportedEdit(
            "namespace parent is not a table".to_string(),
        ));
    };
    Ok(table.remove(last).is_some())
}

fn decode_table(table: &dyn TableLike) -> Result<RawState, StoreError> {
    let mut overrides = BTreeMap::new();
    let mut preferences = Preferences::default();

    for (key, item) in table.iter() {
        if key == PREFERENCES_KEY {
            let Some(pref_table) = item.as_table_like() else {
                return Err(StoreError::InvalidFormat(
                    "expected table for `preferences`".to_string(),
                ));
            };
            preferences.hints_enabled = pref_table.get(HINTS_ENABLED_KEY).and_then(Item::as_bool);
            preferences.hint_frequency = pref_table
                .get(HINT_FREQUENCY_KEY)
                .and_then(Item::as_str)
                .and_then(|raw| HintPolicy::parse_persisted_string(raw).ok());
            continue;
        }

        let Some(context_table) = item.as_table_like() else {
            return Err(StoreError::InvalidFormat(format!(
                "expected table for context `{key}`"
            )));
        };
        let mut actions = BTreeMap::new();
        for (action_id, action_item) in context_table.iter() {
            let shortcuts = decode_shortcuts_item(key, action_id, action_item)?;
            actions.insert(action_id.to_string(), shortcuts);
        }
        overrides.insert(key.to_string(), actions);
    }

    Ok(RawState {
        overrides,
        preferences,
    })
}

fn decode_shortcuts_item(
    context_id: &str,
    action_id: &str,
    item: &Item,
) -> Result<Vec<Shortcut>, StoreError> {
    if let Some(raw) = item.as_str() {
        let shortcut = Shortcut::parse_ascii(raw).map_err(|err| {
            StoreError::InvalidFormat(format!(
                "invalid shortcut `{raw}` for {context_id}.{action_id}: {err}"
            ))
        })?;
        return Ok(vec![shortcut]);
    }
    let Some(array) = item.as_array() else {
        return Err(StoreError::InvalidFormat(format!(
            "expected string or array for {context_id}.{action_id}"
        )));
    };
    let mut shortcuts = Vec::with_capacity(array.len());
    for elem in array.iter() {
        let Some(raw) = elem.as_str() else {
            return Err(StoreError::InvalidFormat(format!(
                "expected string element in array for {context_id}.{action_id}"
            )));
        };
        let shortcut = Shortcut::parse_ascii(raw).map_err(|err| {
            StoreError::InvalidFormat(format!(
                "invalid shortcut `{raw}` for {context_id}.{action_id}: {err}"
            ))
        })?;
        shortcuts.push(shortcut);
    }
    Ok(shortcuts)
}

fn apply_state_to_item(target: &mut Item, state: &RawState) -> Result<(), StoreError> {
    if state.overrides.contains_key(PREFERENCES_KEY) {
        return Err(StoreError::UnsupportedEdit(
            "context id `preferences` is reserved in TOML persistence".to_string(),
        ));
    }

    let stale_keys: Vec<String> = {
        let target_table = target.as_table_like().ok_or_else(|| {
            StoreError::UnsupportedEdit("persistence target is not a table".to_string())
        })?;
        target_table
            .iter()
            .filter_map(|(key, _)| {
                if key == PREFERENCES_KEY || state.overrides.contains_key(key) {
                    None
                } else {
                    Some(key.to_string())
                }
            })
            .collect()
    };
    if let Some(target_table) = target.as_table_like_mut() {
        for key in stale_keys {
            target_table.remove(&key);
        }
    }

    for (context_id, desired_actions) in &state.overrides {
        // Insert via Key::new so dotted IDs such as "canvas.shared" stay single quoted keys.
        let context_item = ensure_subtable(target, context_id, false, || {
            format!("context key `{context_id}` collides with a non-table value")
        })?;

        let stale_actions: Vec<String> = context_item
            .as_table_like()
            .expect("context item verified as table-like")
            .iter()
            .filter(|&(action_id, _)| !desired_actions.contains_key(action_id))
            .map(|(action_id, _)| action_id.to_string())
            .collect();
        if let Some(context_table) = context_item.as_table_like_mut() {
            for action_id in stale_actions {
                context_table.remove(&action_id);
            }
        }

        for (action_id, shortcuts) in desired_actions {
            let unchanged = context_item
                .as_table_like()
                .and_then(|table| table.get(action_id))
                .and_then(|item| decode_shortcuts_item(context_id, action_id, item).ok())
                .is_some_and(|existing| &existing == shortcuts);
            if unchanged {
                continue;
            }
            let mut array = Array::new();
            for shortcut in shortcuts {
                array.push(shortcut.to_ascii());
            }
            set_value_preserving_decor(context_item, action_id, Value::Array(array));
        }
    }

    apply_preferences(target, &state.preferences)?;
    Ok(())
}

fn apply_preferences(target: &mut Item, prefs: &Preferences) -> Result<(), StoreError> {
    if prefs.is_default() {
        let should_remove_table = if let Some(pref_item) = target
            .as_table_like_mut()
            .and_then(|t| t.get_mut(PREFERENCES_KEY))
        {
            let Some(pref_table) = pref_item.as_table_like_mut() else {
                return Err(StoreError::UnsupportedEdit(
                    "`preferences` key collides with a non-table value".into(),
                ));
            };
            pref_table.remove(HINTS_ENABLED_KEY);
            pref_table.remove(HINT_FREQUENCY_KEY);
            pref_table.is_empty()
        } else {
            false
        };
        if should_remove_table && let Some(target_table) = target.as_table_like_mut() {
            target_table.remove(PREFERENCES_KEY);
        }
        return Ok(());
    }

    let pref_item = ensure_subtable(target, PREFERENCES_KEY, false, || {
        "`preferences` key collides with a non-table value".into()
    })?;

    match prefs.hints_enabled {
        Some(enabled) => {
            set_value_preserving_decor(pref_item, HINTS_ENABLED_KEY, Value::from(enabled))
        }
        None => {
            if let Some(pref_table) = pref_item.as_table_like_mut() {
                pref_table.remove(HINTS_ENABLED_KEY);
            }
        }
    }
    match prefs.hint_frequency {
        Some(frequency) => set_value_preserving_decor(
            pref_item,
            HINT_FREQUENCY_KEY,
            Value::from(frequency.to_persisted_string()),
        ),
        None => {
            if let Some(pref_table) = pref_item.as_table_like_mut() {
                pref_table.remove(HINT_FREQUENCY_KEY);
            }
        }
    }
    Ok(())
}

fn set_value_preserving_decor(parent: &mut Item, key: &str, mut value: Value) {
    if let Some(existing) = parent
        .as_table_like_mut()
        .and_then(|table| table.get_mut(key))
        .and_then(Item::as_value_mut)
    {
        *value.decor_mut() = existing.decor().clone();
        *existing = value;
        return;
    }
    match parent {
        Item::Table(table) => {
            table.insert_formatted(&Key::new(key), Item::Value(value));
        }
        Item::Value(Value::InlineTable(inline)) => {
            inline.insert_formatted(&Key::new(key), value);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tempfile::tempdir;

    use super::*;
    use crate::shortcut::Platform;

    fn sc(input: &str) -> Shortcut {
        Shortcut::parse_ascii_for(input, Platform::MacOs).unwrap()
    }

    #[test]
    fn lossless_namespaced_toml_preserves_comments_siblings_and_quoted_dotted_keys() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let initial = "\
# App header comment
[theme]
name = \"nord\" # keep inline comment

[shortcuts.\"canvas.shared\"]
# keep action comment
open = [\"cmd+o\"] # keep trailing comment
";
        std::fs::write(&path, initial).unwrap();

        let store = TomlFileStore::namespaced(&path, vec!["shortcuts".to_string()]);
        let mut state = store.load().unwrap();
        assert_eq!(state.get("canvas.shared", "open"), Some(&[sc("cmd+o")][..]));

        state.set("canvas.shared", "rect", vec![sc("r")]);
        state.preferences.hints_enabled = Some(false);
        state.preferences.hint_frequency = Some(HintPolicy::Timeout(Duration::from_secs(30)));
        store.save(&state).unwrap();

        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("# App header comment"));
        assert!(saved.contains("[theme]\nname = \"nord\" # keep inline comment"));
        assert!(saved.contains("# keep action comment"));
        assert!(saved.contains("# keep trailing comment"));
        assert!(saved.contains("[shortcuts.\"canvas.shared\"]"));
        assert!(!saved.contains("[shortcuts.canvas.shared]"));

        let reloaded = store.load().unwrap();
        assert_eq!(reloaded, state);

        store.clear().unwrap();
        let after_clear = std::fs::read_to_string(&path).unwrap();
        assert!(after_clear.contains("# App header comment"));
        assert!(after_clear.contains("[theme]\nname = \"nord\" # keep inline comment"));
        assert!(!after_clear.contains("shortcuts"));
    }

    #[test]
    fn whole_file_toml_quotes_dotted_context_and_rejects_stale_writes() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("bindings.toml");
        let store = TomlFileStore::new(&path);

        let mut state = RawState::default();
        state.set("canvas.shared", "draw", vec![sc("d")]);
        store.save(&state).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("[\"canvas.shared\"]"), "got:\n{text}");
        assert!(!text.contains("[canvas.shared]"), "got:\n{text}");

        std::fs::write(
            &path,
            "# external edit\n[\"canvas.shared\"]\ndraw = [\"x\"]\n",
        )
        .unwrap();
        state.set("canvas.shared", "draw", vec![sc("y")]);
        assert!(matches!(
            store.save(&state),
            Err(StoreError::StaleRevision { .. })
        ));
    }

    #[test]
    fn rejects_oversized_files_and_supports_legacy_scalar_values() {
        let dir = tempdir().unwrap();
        let big_path = dir.path().join("big.toml");
        let big = vec![b' '; (MAX_PERSISTENCE_FILE_BYTES + 1) as usize];
        std::fs::write(&big_path, big).unwrap();
        let big_store = TomlFileStore::new(&big_path);
        assert!(matches!(
            big_store.load(),
            Err(StoreError::FileTooLarge { .. })
        ));

        let legacy =
            "[\"app\"]\nopen = \"cmd+o\"\n[preferences]\nhint-frequency = \"timeout:bad\"\n";
        let decoded = decode_toml(legacy).unwrap();
        assert_eq!(decoded.get("app", "open"), Some(&[sc("cmd+o")][..]));
        assert!(decoded.preferences.is_default());
    }

    #[test]
    fn encodes_toml_preview_and_clears_nested_namespace_only() {
        let mut state = RawState::default();
        state.set("canvas.shared", "open", vec![sc("cmd+o")]);
        let preview = encode_toml(&state).unwrap();
        assert!(preview.contains("[\"canvas.shared\"]"));
        assert_eq!(decode_toml(&preview).unwrap(), state);

        let dir = tempdir().unwrap();
        let path = dir.path().join("nested.toml");
        std::fs::write(&path, "[app]\ntitle = \"Demo\"\n").unwrap();
        let store =
            TomlFileStore::namespaced(&path, vec!["app".to_string(), "shortcuts".to_string()]);
        store.save(&state).unwrap();
        let with_ns = std::fs::read_to_string(&path).unwrap();
        assert!(with_ns.contains("[app]\ntitle = \"Demo\""));
        assert!(with_ns.contains("[app.shortcuts.\"canvas.shared\"]"));

        store.clear().unwrap();
        let after_clear = std::fs::read_to_string(&path).unwrap();
        assert!(after_clear.contains("[app]\ntitle = \"Demo\""));
        assert!(!after_clear.contains("shortcuts"));
    }

    #[test]
    fn inline_tables_dotted_keys_and_preferences_preservation() {
        let dir = tempdir().unwrap();

        // Inline namespace + inline context + inline preferences
        let inline_path = dir.path().join("inline.toml");
        std::fs::write(
            &inline_path,
            "shortcuts = { editor = { save = [\"cmd+s\"] }, preferences = { hints-enabled = false, hint-frequency = \"always\" } }\n\n[theme]\nname = \"dark\"\n",
        )
        .unwrap();
        let store = TomlFileStore::namespaced(&inline_path, vec!["shortcuts".to_string()]);
        let mut state = store.load().unwrap();
        assert_eq!(state.get("editor", "save"), Some(&[sc("cmd+s")][..]));
        assert_eq!(state.preferences.hints_enabled, Some(false));
        assert_eq!(state.preferences.hint_frequency, Some(HintPolicy::Always));

        state.set("canvas.shared", "open", vec![sc("cmd+o")]);
        store.save(&state).unwrap();
        assert_eq!(store.load().unwrap(), state);

        store.clear().unwrap();
        let after_clear = std::fs::read_to_string(&inline_path).unwrap();
        assert!(after_clear.contains("[theme]\nname = \"dark\""));
        assert!(!after_clear.contains("shortcuts"));

        // Non-table preferences must fail format validation rather than be silently dropped.
        assert!(matches!(
            decode_toml("preferences = \"bogus\"\n"),
            Err(StoreError::InvalidFormat(_))
        ));

        // Unknown keys in [preferences] are preserved when ShortcutKit preferences reset to default.
        let pref_path = dir.path().join("prefs.toml");
        std::fs::write(
            &pref_path,
            "[preferences]\ncustom-flag = true\nhints-enabled = false\n",
        )
        .unwrap();
        let pref_store = TomlFileStore::new(&pref_path);
        let mut pref_state = pref_store.load().unwrap();
        assert_eq!(pref_state.preferences.hints_enabled, Some(false));
        pref_state.preferences = Preferences::default();
        pref_store.save(&pref_state).unwrap();
        let saved_prefs = std::fs::read_to_string(&pref_path).unwrap();
        assert!(
            saved_prefs.contains("custom-flag = true"),
            "got:\n{saved_prefs}"
        );
        assert!(
            !saved_prefs.contains("hints-enabled"),
            "got:\n{saved_prefs}"
        );

        // Dotted-key TOML table syntax loads, updates, and clears cleanly.
        let dotted_path = dir.path().join("dotted.toml");
        std::fs::write(&dotted_path, "\"canvas.shared\".open = [\"cmd+o\"]\n").unwrap();
        let dotted_store = TomlFileStore::new(&dotted_path);
        let mut dotted_state = dotted_store.load().unwrap();
        assert_eq!(
            dotted_state.get("canvas.shared", "open"),
            Some(&[sc("cmd+o")][..])
        );
        dotted_state.set("canvas.shared", "open", vec![sc("cmd+shift+o")]);
        dotted_store.save(&dotted_state).unwrap();
        assert_eq!(dotted_store.load().unwrap(), dotted_state);
        dotted_store.clear().unwrap();
        assert_eq!(dotted_store.load().unwrap(), RawState::default());
    }

    #[test]
    fn rejects_reserved_preferences_context_in_toml_encode_and_save() {
        let mut state = RawState::default();
        state.set("preferences", "open", vec![sc("cmd+o")]);
        assert!(matches!(
            encode_toml(&state),
            Err(StoreError::UnsupportedEdit(_))
        ));

        let dir = tempdir().unwrap();
        let store = TomlFileStore::new(dir.path().join("bindings.toml"));
        assert!(matches!(
            store.save(&state),
            Err(StoreError::UnsupportedEdit(_))
        ));
    }

    #[test]
    fn namespaced_empty_save_and_absent_clear_do_not_touch_disk() {
        let dir = tempdir().unwrap();
        let missing_dir = dir.path().join("nested_missing");
        let missing_path = missing_dir.join("config.toml");
        let store = TomlFileStore::namespaced(&missing_path, vec!["shortcuts".to_string()]);
        store.save(&RawState::default()).unwrap();
        assert!(!missing_path.exists());
        assert!(!missing_dir.exists());

        let shared_path = dir.path().join("shared.toml");
        std::fs::write(&shared_path, "[theme]\nname = \"nord\"\n").unwrap();
        let shared_store = TomlFileStore::namespaced(&shared_path, vec!["shortcuts".to_string()]);
        assert_eq!(shared_store.load().unwrap(), RawState::default());

        #[cfg(unix)]
        let inode_before = {
            use std::os::unix::fs::MetadataExt;
            std::fs::metadata(&shared_path).unwrap().ino()
        };
        shared_store.clear().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(std::fs::metadata(&shared_path).unwrap().ino(), inode_before);
        }
        assert_eq!(
            std::fs::read_to_string(&shared_path).unwrap(),
            "[theme]\nname = \"nord\"\n"
        );
    }

    #[test]
    fn stale_revision_on_clear_and_namespaced_save_and_corrupt_namespaced_clear() {
        let dir = tempdir().unwrap();

        // Whole-file clear rejects stale revision when file was externally edited after load.
        let whole_path = dir.path().join("whole.toml");
        std::fs::write(&whole_path, "[app]\nopen = [\"cmd+o\"]\n").unwrap();
        let whole_store = TomlFileStore::new(&whole_path);
        whole_store.load().unwrap();
        std::fs::write(&whole_path, "[app]\nopen = [\"cmd+p\"]\n").unwrap();
        assert!(matches!(
            whole_store.clear(),
            Err(StoreError::StaleRevision { .. })
        ));

        // Namespaced save and clear reject stale revision; corrupt shared file refuses clear.
        let ns_path = dir.path().join("ns.toml");
        std::fs::write(
            &ns_path,
            "[theme]\nname = \"nord\"\n[shortcuts.app]\nopen = [\"cmd+o\"]\n",
        )
        .unwrap();
        let ns_store = TomlFileStore::namespaced(&ns_path, vec!["shortcuts".to_string()]);
        let mut state = ns_store.load().unwrap();
        std::fs::write(
            &ns_path,
            "[theme]\nname = \"light\"\n[shortcuts.app]\nopen = [\"cmd+o\"]\n",
        )
        .unwrap();
        state.set("app", "open", vec![sc("cmd+j")]);
        assert!(matches!(
            ns_store.save(&state),
            Err(StoreError::StaleRevision { .. })
        ));
        assert!(matches!(
            ns_store.clear(),
            Err(StoreError::StaleRevision { .. })
        ));

        let corrupt = "[theme]\nname = [[[";
        std::fs::write(&ns_path, corrupt).unwrap();
        assert!(matches!(ns_store.load(), Err(StoreError::InvalidFormat(_))));
        assert!(matches!(
            ns_store.clear(),
            Err(StoreError::InvalidFormat(_))
        ));
        assert_eq!(std::fs::read_to_string(&ns_path).unwrap(), corrupt);
    }
}
