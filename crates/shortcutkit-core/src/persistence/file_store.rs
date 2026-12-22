use std::path::{Path, PathBuf};

use crate::persistence::json::{decode_json, encode_json};
use crate::persistence::toml_store::TomlFileStore;
use crate::persistence::{
    MAX_PERSISTENCE_FILE_BYTES, RawState, ShortcutBindingsStore, StoreError, read_bytes_limited,
    write_atomic,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileFormat {
    Json,
    #[default]
    Toml,
}

enum FileStoreBackend {
    Json { path: PathBuf },
    Toml(TomlFileStore),
}

pub struct FileStore {
    backend: FileStoreBackend,
}

impl FileStore {
    pub fn new(path: impl Into<PathBuf>, format: FileFormat) -> Self {
        match format {
            FileFormat::Json => Self::json(path),
            FileFormat::Toml => Self::toml(path),
        }
    }

    pub fn json(path: impl Into<PathBuf>) -> Self {
        Self {
            backend: FileStoreBackend::Json { path: path.into() },
        }
    }

    pub fn toml(path: impl Into<PathBuf>) -> Self {
        Self {
            backend: FileStoreBackend::Toml(TomlFileStore::new(path)),
        }
    }

    pub fn namespaced_toml(path: impl Into<PathBuf>, namespace: Vec<String>) -> Self {
        Self {
            backend: FileStoreBackend::Toml(TomlFileStore::namespaced(path, namespace)),
        }
    }

    pub fn path(&self) -> &Path {
        match &self.backend {
            FileStoreBackend::Json { path } => path,
            FileStoreBackend::Toml(store) => store.path(),
        }
    }

    pub fn format(&self) -> FileFormat {
        match &self.backend {
            FileStoreBackend::Json { .. } => FileFormat::Json,
            FileStoreBackend::Toml(_) => FileFormat::Toml,
        }
    }

    pub fn namespace(&self) -> &[String] {
        match &self.backend {
            FileStoreBackend::Json { .. } => &[],
            FileStoreBackend::Toml(store) => store.namespace(),
        }
    }
}

impl ShortcutBindingsStore for FileStore {
    fn load(&self) -> Result<RawState, StoreError> {
        match &self.backend {
            FileStoreBackend::Json { path } => {
                let Some(bytes) = read_bytes_limited(path, MAX_PERSISTENCE_FILE_BYTES)? else {
                    return Ok(RawState::default());
                };
                decode_json(&bytes)
            }
            FileStoreBackend::Toml(store) => store.load(),
        }
    }

    fn save(&self, state: &RawState) -> Result<(), StoreError> {
        match &self.backend {
            FileStoreBackend::Json { path } => {
                let bytes = encode_json(state)?;
                write_atomic(path, &bytes)
            }
            FileStoreBackend::Toml(store) => store.save(state),
        }
    }

    fn clear(&self) -> Result<(), StoreError> {
        match &self.backend {
            FileStoreBackend::Json { .. } => self.save(&RawState::default()),
            FileStoreBackend::Toml(store) => store.clear(),
        }
    }
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;
    use crate::shortcut::{Platform, Shortcut};

    #[test]
    fn file_store_delegates_json_and_namespaced_toml() {
        let dir = tempdir().unwrap();
        let sc = Shortcut::parse_ascii_for("cmd+k", Platform::MacOs).unwrap();
        let mut state = RawState::default();
        state.set("app", "palette", vec![sc]);

        let json_store = FileStore::new(dir.path().join("bindings.json"), FileFormat::Json);
        assert_eq!(json_store.format(), FileFormat::Json);
        assert_eq!(json_store.load().unwrap(), RawState::default());
        json_store.save(&state).unwrap();
        assert_eq!(json_store.load().unwrap(), state);
        json_store.clear().unwrap();
        assert_eq!(json_store.load().unwrap(), RawState::default());

        let toml_path = dir.path().join("shared.toml");
        std::fs::write(&toml_path, "[other]\nvalue = 1\n").unwrap();
        let toml_store = FileStore::namespaced_toml(&toml_path, vec!["shortcuts".to_string()]);
        assert_eq!(toml_store.format(), FileFormat::Toml);
        assert_eq!(toml_store.namespace(), &["shortcuts"]);
        toml_store.save(&state).unwrap();
        assert_eq!(toml_store.load().unwrap(), state);
        toml_store.clear().unwrap();
        assert!(
            std::fs::read_to_string(&toml_path)
                .unwrap()
                .contains("[other]\nvalue = 1")
        );
    }
}
