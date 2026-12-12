//! Logic graph catalog (TASK-14, H2.4-parallel).
//!
//! Moved from `editor-bevy::logic_state` so that `LogicSessionState`
//! (in this crate) can own the catalog on the `EditorSession`.
//! Parallel to `scene_asset_catalog::SceneAssetCatalog`.

use std::collections::BTreeMap;

use crate::logic_graph::LogicGraphCatalogEntry;

/// Catalog of LogicGraphAssets — parallel to SceneAssetCatalog.
#[derive(Debug, Clone, Default)]
pub struct LogicGraphCatalog {
    entries: BTreeMap<String, LogicGraphCatalogEntry>,
    path_index: BTreeMap<String, String>,
}

impl LogicGraphCatalog {
    /// Construct an empty catalog.
    pub fn new() -> Self {
        Self::default()
    }

    /// List all catalog entries (owned copy).
    pub fn list_all(&self) -> Vec<LogicGraphCatalogEntry> {
        self.entries.values().cloned().collect()
    }

    /// Get a specific entry by asset_id.
    pub fn get(&self, asset_id: &str) -> Option<&LogicGraphCatalogEntry> {
        self.entries.get(asset_id)
    }

    /// Register a new entry. Returns error if asset_id already exists.
    pub fn register(
        &mut self,
        entry: LogicGraphCatalogEntry,
    ) -> Result<(), LogicGraphCatalogError> {
        if self.entries.contains_key(&entry.asset_id) {
            return Err(LogicGraphCatalogError::DuplicateAssetId {
                id: entry.asset_id.clone(),
            });
        }
        let normalized = crate::scene_asset_catalog::normalize_logical_path(&entry.logical_path);
        self.path_index.insert(normalized, entry.asset_id.clone());
        self.entries.insert(entry.asset_id.clone(), entry);
        Ok(())
    }

    /// Remove an entry by asset_id. Returns the removed entry.
    pub fn unregister(&mut self, asset_id: &str) -> Option<LogicGraphCatalogEntry> {
        if let Some(entry) = self.entries.remove(asset_id) {
            let normalized =
                crate::scene_asset_catalog::normalize_logical_path(&entry.logical_path);
            self.path_index.remove(&normalized);
            Some(entry)
        } else {
            None
        }
    }

    /// Seed the catalog from a list of entries (used during project load).
    pub fn seed(&mut self, entries: Vec<LogicGraphCatalogEntry>) {
        for entry in entries {
            let normalized =
                crate::scene_asset_catalog::normalize_logical_path(&entry.logical_path);
            self.path_index.insert(normalized, entry.asset_id.clone());
            self.entries.insert(entry.asset_id.clone(), entry);
        }
    }
}

/// Errors from LogicGraphCatalog operations.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LogicGraphCatalogError {
    /// An entry with the same asset_id already exists.
    #[error("duplicate asset_id '{id}'")]
    DuplicateAssetId {
        /// The duplicated asset_id.
        id: String,
    },
}
