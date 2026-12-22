pub mod file_store;
pub mod json;
pub mod migration;
pub mod toml_store;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use tempfile::NamedTempFile;
use thiserror::Error;

use crate::shortcut::{Platform, Shortcut};

pub const MAX_HINT_TIMEOUT_SECS: f64 = 86_400.0 * 365.0;
pub const MAX_PERSISTENCE_FILE_BYTES: u64 = 1_048_576;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("invalid hint policy `{0}`")]
pub struct InvalidHintPolicyError(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HintPolicy {
    Always,
    #[default]
    OncePerSession,
    Timeout(Duration),
}

impl HintPolicy {
    pub fn try_timeout_secs(seconds: f64) -> Result<Self, InvalidHintPolicyError> {
        if !seconds.is_finite() || seconds <= 0.0 || seconds > MAX_HINT_TIMEOUT_SECS {
            return Err(InvalidHintPolicyError(format!("timeout:{seconds}")));
        }
        let duration = Duration::try_from_secs_f64(seconds)
            .map_err(|_| InvalidHintPolicyError(format!("timeout:{seconds}")))?;
        if duration.is_zero() {
            return Err(InvalidHintPolicyError(format!("timeout:{seconds}")));
        }
        Ok(Self::Timeout(duration))
    }

    pub fn to_persisted_string(self) -> String {
        match self {
            Self::Always => "always".to_string(),
            Self::OncePerSession => "once-per-session".to_string(),
            Self::Timeout(duration) => format!("timeout:{}", duration.as_secs_f64()),
        }
    }

    pub fn parse_persisted_string(input: &str) -> Result<Self, InvalidHintPolicyError> {
        match input {
            "always" => Ok(Self::Always),
            "once-per-session" => Ok(Self::OncePerSession),
            other => {
                let Some(raw_secs) = other.strip_prefix("timeout:") else {
                    return Err(InvalidHintPolicyError(other.to_string()));
                };
                let seconds = raw_secs
                    .parse::<f64>()
                    .map_err(|_| InvalidHintPolicyError(other.to_string()))?;
                Self::try_timeout_secs(seconds)
            }
        }
    }
}

impl Serialize for HintPolicy {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_persisted_string())
    }
}

impl<'de> Deserialize<'de> for HintPolicy {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse_persisted_string(&raw).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Preferences {
    pub hints_enabled: Option<bool>,
    pub hint_frequency: Option<HintPolicy>,
}

impl Preferences {
    pub fn is_default(&self) -> bool {
        self.hints_enabled.is_none() && self.hint_frequency.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawState {
    pub overrides: BTreeMap<String, BTreeMap<String, Vec<Shortcut>>>,
    pub preferences: Preferences,
}

impl RawState {
    pub fn is_empty(&self) -> bool {
        self.overrides.is_empty() && self.preferences.is_default()
    }

    pub fn context_ids(&self) -> Vec<&str> {
        self.overrides.keys().map(String::as_str).collect()
    }

    pub fn action_ids(&self, context_id: &str) -> Vec<&str> {
        self.overrides
            .get(context_id)
            .map(|actions| actions.keys().map(String::as_str).collect())
            .unwrap_or_default()
    }

    pub fn get(&self, context_id: &str, action_id: &str) -> Option<&[Shortcut]> {
        self.overrides
            .get(context_id)
            .and_then(|actions| actions.get(action_id))
            .map(Vec::as_slice)
    }

    pub fn set(
        &mut self,
        context_id: impl Into<String>,
        action_id: impl Into<String>,
        shortcuts: Vec<Shortcut>,
    ) {
        let context_id = context_id.into();
        let action_id = action_id.into();
        if shortcuts.is_empty() {
            self.remove(&context_id, &action_id);
            return;
        }
        self.overrides
            .entry(context_id)
            .or_default()
            .insert(action_id, shortcuts);
    }

    pub fn remove(&mut self, context_id: &str, action_id: &str) -> Option<Vec<Shortcut>> {
        let actions = self.overrides.get_mut(context_id)?;
        let removed = actions.remove(action_id);
        if actions.is_empty() {
            self.overrides.remove(context_id);
        }
        removed
    }

    pub fn remove_context(&mut self, context_id: &str) -> Option<BTreeMap<String, Vec<Shortcut>>> {
        self.overrides.remove(context_id)
    }

    pub fn debug_description(&self) -> String {
        self.debug_description_for(Platform::current())
    }

    pub fn debug_description_for(&self, platform: Platform) -> String {
        let mut lines = Vec::new();
        for (context_id, actions) in &self.overrides {
            lines.push(format!("[{context_id}]"));
            for (action_id, shortcuts) in actions {
                let rendered = shortcuts
                    .iter()
                    .map(|shortcut| shortcut.display_string(platform))
                    .collect::<Vec<_>>()
                    .join(", ");
                lines.push(format!("  {action_id} = {rendered}"));
            }
        }
        if !self.preferences.is_default() {
            lines.push("[preferences]".to_string());
            if let Some(enabled) = self.preferences.hints_enabled {
                lines.push(format!("  hints-enabled = {enabled}"));
            }
            if let Some(frequency) = self.preferences.hint_frequency {
                lines.push(format!(
                    "  hint-frequency = {}",
                    frequency.to_persisted_string()
                ));
            }
        }
        if lines.is_empty() {
            "(no overrides)".to_string()
        } else {
            lines.join("\n")
        }
    }
}

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("persistence write blocked because loading failed: {0}")]
    BlockedByLoadFailure(String),
    #[error("file was modified externally since it was last read: {path}")]
    StaleRevision { path: PathBuf },
    #[error("invalid persistence format: {0}")]
    InvalidFormat(String),
    #[error(
        "file exceeds maximum allowed size of {max_bytes} bytes: {path} ({actual_bytes} bytes)"
    )]
    FileTooLarge {
        path: PathBuf,
        actual_bytes: u64,
        max_bytes: u64,
    },
    #[error("unsupported persistence edit: {0}")]
    UnsupportedEdit(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

pub trait ShortcutBindingsStore: Send {
    fn load(&self) -> Result<RawState, StoreError>;
    fn save(&self, state: &RawState) -> Result<(), StoreError>;
    fn clear(&self) -> Result<(), StoreError> {
        self.save(&RawState::default())
    }
}

#[derive(Debug)]
struct MemoryStoreState {
    state: RawState,
    fail_load: Option<String>,
    fail_save: Option<String>,
    save_count: usize,
}

#[derive(Debug, Clone)]
pub struct MemoryStore {
    inner: Arc<Mutex<MemoryStoreState>>,
}

impl Default for MemoryStore {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::with_state(RawState::default())
    }

    pub fn with_state(state: RawState) -> Self {
        Self {
            inner: Arc::new(Mutex::new(MemoryStoreState {
                state,
                fail_load: None,
                fail_save: None,
                save_count: 0,
            })),
        }
    }

    pub fn snapshot(&self) -> RawState {
        self.inner.lock().expect("memory store lock").state.clone()
    }

    pub fn save_count(&self) -> usize {
        self.inner.lock().expect("memory store lock").save_count
    }

    pub fn set_fail_load(&self, message: Option<String>) {
        self.inner.lock().expect("memory store lock").fail_load = message;
    }

    pub fn set_fail_save(&self, message: Option<String>) {
        self.inner.lock().expect("memory store lock").fail_save = message;
    }
}

impl ShortcutBindingsStore for MemoryStore {
    fn load(&self) -> Result<RawState, StoreError> {
        let guard = self.inner.lock().expect("memory store lock");
        if let Some(message) = &guard.fail_load {
            return Err(StoreError::InvalidFormat(message.clone()));
        }
        Ok(guard.state.clone())
    }

    fn save(&self, state: &RawState) -> Result<(), StoreError> {
        let mut guard = self.inner.lock().expect("memory store lock");
        if let Some(message) = &guard.fail_save {
            return Err(StoreError::UnsupportedEdit(message.clone()));
        }
        guard.state = state.clone();
        guard.save_count += 1;
        Ok(())
    }

    fn clear(&self) -> Result<(), StoreError> {
        let mut guard = self.inner.lock().expect("memory store lock");
        guard.state = RawState::default();
        guard.save_count += 1;
        Ok(())
    }
}

#[derive(Debug)]
pub enum ShortcutSaveResult {
    Saved(RawState),
    Failed { state: RawState, error: StoreError },
}

impl ShortcutSaveResult {
    pub fn state(&self) -> &RawState {
        match self {
            Self::Saved(state) | Self::Failed { state, .. } => state,
        }
    }

    pub fn error(&self) -> Option<&StoreError> {
        match self {
            Self::Saved(_) => None,
            Self::Failed { error, .. } => Some(error),
        }
    }

    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Saved(_))
    }
}

#[derive(Debug)]
pub enum ShortcutReloadResult {
    Reloaded,
    PendingSaveFailed(StoreError),
    LoadFailed(StoreError),
    MigrationFailed(String),
    ReloadedWithWritebackFailure(StoreError),
}

impl ShortcutReloadResult {
    pub fn did_reload(&self) -> bool {
        matches!(self, Self::Reloaded | Self::ReloadedWithWritebackFailure(_))
    }

    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Reloaded)
    }
}

pub(crate) fn read_bytes_limited(
    path: &Path,
    max_bytes: u64,
) -> Result<Option<Vec<u8>>, StoreError> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(StoreError::Io(err)),
    };
    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_bytes {
        return Err(StoreError::FileTooLarge {
            path: path.to_path_buf(),
            actual_bytes: bytes.len() as u64,
            max_bytes,
        });
    }
    Ok(Some(bytes))
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let parent = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(parent)?;
    let mut temp = NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path)
        .map_err(|err| StoreError::Io(err.error))?;
    Ok(())
}

pub use file_store::{FileFormat, FileStore};
pub use json::{decode_json, encode_json};
pub use migration::{MigrationError, ShortcutMigration, apply_migrations};
pub use toml_store::{TomlFileStore, decode_toml, encode_toml};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint_policy_round_trips_and_rejects_invalid_durations() {
        assert_eq!(
            HintPolicy::parse_persisted_string(&HintPolicy::Always.to_persisted_string()),
            Ok(HintPolicy::Always)
        );
        assert_eq!(
            HintPolicy::parse_persisted_string(&HintPolicy::OncePerSession.to_persisted_string()),
            Ok(HintPolicy::OncePerSession)
        );
        let timeout = HintPolicy::Timeout(Duration::from_secs_f64(12.5));
        assert_eq!(
            HintPolicy::parse_persisted_string(&timeout.to_persisted_string()),
            Ok(timeout)
        );

        for invalid in [
            "never",
            "timeout:NaN",
            "timeout:inf",
            "timeout:-inf",
            "timeout:0",
            "timeout:1e-10",
            "timeout:-5",
            "timeout:999999999999",
            "timeout:abc",
        ] {
            assert!(
                HintPolicy::parse_persisted_string(invalid).is_err(),
                "expected error for {invalid}"
            );
        }
        assert!(HintPolicy::try_timeout_secs(f64::NAN).is_err());
        assert!(HintPolicy::try_timeout_secs(f64::INFINITY).is_err());
        assert!(HintPolicy::try_timeout_secs(-1.0).is_err());
        assert!(HintPolicy::try_timeout_secs(0.0).is_err());
        assert!(HintPolicy::try_timeout_secs(1e-10).is_err());
        assert!(HintPolicy::try_timeout_secs(MAX_HINT_TIMEOUT_SECS + 1.0).is_err());
    }

    #[test]
    fn raw_state_accessors_prune_empty_contexts_and_format_deterministically() {
        let mut state = RawState::default();
        assert!(state.is_empty());
        assert_eq!(state.debug_description(), "(no overrides)");

        let cmd_k = Shortcut::parse_ascii_for("cmd+k", Platform::MacOs).unwrap();
        let cmd_r = Shortcut::parse_ascii_for("cmd+r", Platform::MacOs).unwrap();
        state.set("zeta", "run", vec![cmd_r.clone()]);
        state.set("alpha", "palette", vec![cmd_k.clone()]);
        state.preferences.hints_enabled = Some(false);
        state.preferences.hint_frequency = Some(HintPolicy::Always);

        assert_eq!(state.context_ids(), vec!["alpha", "zeta"]);
        assert_eq!(state.action_ids("alpha"), vec!["palette"]);
        assert_eq!(
            state.get("alpha", "palette"),
            Some(std::slice::from_ref(&cmd_k))
        );

        let desc = state.debug_description_for(Platform::MacOs);
        assert_eq!(
            desc,
            "[alpha]\n  palette = ⌘K\n[zeta]\n  run = ⌘R\n[preferences]\n  hints-enabled = false\n  hint-frequency = always"
        );

        state.set("alpha", "palette", vec![]);
        assert_eq!(state.context_ids(), vec!["zeta"]);
        assert_eq!(state.remove("zeta", "run"), Some(vec![cmd_r]));
        assert!(state.overrides.is_empty());
    }
}
