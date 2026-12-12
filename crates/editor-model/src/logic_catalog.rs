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
    /// Monotonic mutation counter (TASK-44). Starts at 0 and increments
    /// once per actually-applied change: successful `register`,
    /// successful `unregister`, and per entry inserted by `seed`.
    /// Failed operations (duplicate register, unregister of a missing
    /// id) do not move it. The frontend polls this cheap scalar
    /// (focus/visibility/event paths) instead of re-listing the whole
    /// catalog on a timer, and treats any mismatch as "re-list".
    revision: u64,
}

impl LogicGraphCatalog {
    /// Construct an empty catalog.
    pub fn new() -> Self {
        Self::default()
    }

    /// Current catalog revision (see the `revision` field docs).
    pub fn revision(&self) -> u64 {
        self.revision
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
        self.revision += 1;
        Ok(())
    }

    /// Remove an entry by asset_id. Returns the removed entry.
    pub fn unregister(&mut self, asset_id: &str) -> Option<LogicGraphCatalogEntry> {
        if let Some(entry) = self.entries.remove(asset_id) {
            let normalized =
                crate::scene_asset_catalog::normalize_logical_path(&entry.logical_path);
            self.path_index.remove(&normalized);
            self.revision += 1;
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
            self.revision += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str) -> LogicGraphCatalogEntry {
        LogicGraphCatalogEntry {
            asset_id: id.to_string(),
            logical_path: format!("logic/{id}"),
            builtin: false,
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn revision_starts_at_zero_and_bumps_per_successful_mutation() {
        let mut cat = LogicGraphCatalog::new();
        assert_eq!(cat.revision(), 0);

        cat.register(entry("a")).expect("register a");
        assert_eq!(cat.revision(), 1);

        cat.register(entry("b")).expect("register b");
        assert_eq!(cat.revision(), 2);

        assert!(cat.unregister("a").is_some());
        assert_eq!(cat.revision(), 3);
    }

    #[test]
    fn failed_mutations_do_not_move_revision() {
        let mut cat = LogicGraphCatalog::new();
        cat.register(entry("a")).expect("register a");
        assert_eq!(cat.revision(), 1);

        // Duplicate register is rejected and must not bump.
        assert!(cat.register(entry("a")).is_err());
        assert_eq!(cat.revision(), 1);

        // Unregistering a missing id is a no-op and must not bump.
        assert!(cat.unregister("missing").is_none());
        assert_eq!(cat.revision(), 1);
    }

    #[test]
    fn seed_bumps_revision_per_inserted_entry() {
        let mut cat = LogicGraphCatalog::new();
        cat.seed(vec![entry("x"), entry("y"), entry("z")]);
        assert_eq!(cat.revision(), 3);
        assert_eq!(cat.list_all().len(), 3);
    }

    #[test]
    fn two_rapid_mutations_both_visible_in_revision() {
        // TASK-44 AC3 at the model level: back-to-back mutations must
        // not coalesce into one revision step — the frontend compares
        // equality, so a lost bump would hide the second change.
        let mut cat = LogicGraphCatalog::new();
        cat.register(entry("one")).expect("register one");
        let after_first = cat.revision();
        cat.register(entry("two")).expect("register two");
        assert_eq!(cat.revision(), after_first + 1);
        assert_eq!(cat.list_all().len(), 2);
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
