//! SceneRegistry — in-memory multi-scene management with value-swap thread_locals.
//!
//! Design: Value-swap over accessor refactor (ADR-001).
//! Scene name = registry key = OPFS filename (Decision: Scene name as identifier).

use std::collections::HashMap;
use std::sync::Mutex;

use crate::document::SceneDocument;
use crate::lock_utils::lock_or_recover;
use crate::operation_log::OperationLog;

/// Maximum number of scenes allowed in a single project.
pub const MAX_SCENES: usize = 16;

/// An entry in the registry: holds the scene document, its operation log,
/// and the dirty flag for unsaved-changes indicator.
///
/// TASK-138: `baseline_scene` is the last-saved (or loaded/created)
/// document — the single source of truth for "dirty" and for a real
/// Discard. `is_dirty` is derived: `!ever_saved || scene != baseline`.
/// It must never be flipped by the preview-rebuild loop (that flag is
/// separate, see `scene_state::PREVIEW_DIRTY`).
#[derive(Clone)]
pub struct SceneEntry {
    pub scene: SceneDocument,
    pub log: OperationLog,
    pub is_dirty: bool,
    /// Last persisted document (created doc before the first save).
    pub baseline_scene: SceneDocument,
    /// Whether this scene has ever been persisted/loaded from OPFS.
    pub ever_saved: bool,
}

fn compute_dirty(scene: &SceneDocument, baseline: &SceneDocument, ever_saved: bool) -> bool {
    !ever_saved || scene != baseline
}

/// Public metadata for a scene, returned by `list_scenes_extended`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SceneInfo {
    pub id: String,
    pub name: String,
    pub is_active: bool,
    pub is_dirty: bool,
}

/// Outcome of [`SceneRegistry::mark_saved_baseline_for`] (TASK-504):
/// the registry key that received the persisted baseline, and whether
/// this save created the entry (first save) rather than updating one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedBaselineOutcome {
    pub key: String,
    pub created: bool,
}

/// Result of a switch attempt.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchResult {
    pub switched: bool,
    pub dirty_prompt_required: bool,
    pub source_name: String,
}

/// Errors that can occur during registry operations.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SceneRegistryError {
    pub code: String,
    pub message: String,
}

impl SceneRegistryError {
    pub fn new(code: &str, message: &str) -> Self {
        Self {
            code: code.to_string(),
            message: message.to_string(),
        }
    }

    pub fn to_js_value(&self) -> wasm_bindgen::JsValue {
        wasm_bindgen::JsValue::from_str(&serde_json::to_string(self).unwrap_or_default())
    }

    /// Typed JS error object `{ code, message }` (TASK-15 route b).
    ///
    /// Unlike `to_js_value` (a JSON *string* the caller must `JSON.parse`
    /// to recover the code), wasm-bindgen throws this verbatim, so TS
    /// reads `error.code` / `error.message` directly with no parse step.
    pub fn to_js_object(&self) -> wasm_bindgen::JsValue {
        serde_wasm_bindgen::to_value(self)
            .unwrap_or_else(|_| wasm_bindgen::JsValue::from_str(&self.message))
    }
}

/// Thread-local scene registry holding all scenes in memory.
pub struct SceneRegistry {
    entries: Mutex<HashMap<String, SceneEntry>>,
    current_scene_id: Mutex<Option<String>>,
}

impl SceneRegistry {
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            current_scene_id: Mutex::new(None),
        }
    }

    /// Create a new scene with the given name.
    /// If the name already exists, appends "-2", "-3", etc.
    /// Returns the actual name used (may differ from input due to deduplication).
    /// Returns Err if MAX_SCENES is reached.
    pub fn create(&self, name: &str) -> Result<String, SceneRegistryError> {
        self.create_with_document(name, Self::default_scene(""))
    }

    /// TASK-539: create a new scene seeded with `doc`'s contents
    /// (the explicit-copy path). The seeded document is renamed to
    /// the actual (deduplicated) scene name and gets a fresh
    /// `scene_id`; its entities are carried over as-is, exactly
    /// like duplicating a scene file. The new entry starts
    /// never-saved (`ever_saved: false`, dirty until first save),
    /// same as an empty `create`. Plain `create` stays empty:
    /// copying only ever happens when the caller explicitly asks
    /// for it here.
    pub fn create_with_document(
        &self,
        name: &str,
        mut doc: SceneDocument,
    ) -> Result<String, SceneRegistryError> {
        let mut entries = lock_or_recover(&self.entries, "scene_registry.entries");

        if entries.len() >= MAX_SCENES {
            return Err(SceneRegistryError::new(
                "MAX_SCENES",
                &format!("Cannot create more than {} scenes", MAX_SCENES),
            ));
        }

        let actual_name = Self::make_unique_name(name, &entries);
        doc.name = actual_name.clone();
        doc.scene_id = format!("scene-{}", crate::time::now_nanos());
        let entry = SceneEntry {
            baseline_scene: doc.clone(),
            scene: doc,
            log: OperationLog::new_const(),
            is_dirty: true, // new scenes are "dirty" until first save
            ever_saved: false,
        };
        entries.insert(actual_name.clone(), entry);

        // Set as current if first scene
        let mut current =
            lock_or_recover(&self.current_scene_id, "scene_registry.current_scene_id");
        if current.is_none() {
            *current = Some(actual_name.clone());
        }

        Ok(actual_name)
    }

    /// Switch the current scene. Returns `SwitchResult` indicating whether
    /// the switch happened and whether a dirty prompt is required.
    ///
    /// The caller is responsible for actually performing the value-swap in
    /// SCENE_DOC / OPERATION_LOG thread_locals after checking `dirty_prompt_required`.
    pub fn switch(&self, id: &str) -> Result<SwitchResult, SceneRegistryError> {
        let mut current =
            lock_or_recover(&self.current_scene_id, "scene_registry.current_scene_id");

        let source_name = current.as_ref().cloned().unwrap_or_else(|| "".to_string());

        if current.as_deref() == Some(id) {
            return Ok(SwitchResult {
                switched: false,
                dirty_prompt_required: false,
                source_name,
            });
        }

        // Check if source scene is dirty — if so, caller must prompt
        let dirty_prompt_required = if let Some(cur) = current.as_ref() {
            let entries = lock_or_recover(&self.entries, "scene_registry.entries");
            entries.get(cur).map(|e| e.is_dirty).unwrap_or(false)
        } else {
            false
        };

        if !dirty_prompt_required {
            // Safe to switch immediately
            let entries = lock_or_recover(&self.entries, "scene_registry.entries");
            if !entries.contains_key(id) {
                return Err(SceneRegistryError::new(
                    "NOT_FOUND",
                    &format!("Scene '{}' not found", id),
                ));
            }
            *current = Some(id.to_string());
            return Ok(SwitchResult {
                switched: true,
                dirty_prompt_required: false,
                source_name,
            });
        }

        // Dirty source — frontend must prompt; switch not yet performed
        Ok(SwitchResult {
            switched: false,
            dirty_prompt_required: true,
            source_name,
        })
    }

    /// Commit the switch after user resolves the dirty prompt.
    /// Call this only after confirming the source scene is saved or discarded.
    pub fn commit_switch(&self, target_id: &str) -> Result<(), SceneRegistryError> {
        let mut current =
            lock_or_recover(&self.current_scene_id, "scene_registry.current_scene_id");
        let entries = lock_or_recover(&self.entries, "scene_registry.entries");
        if !entries.contains_key(target_id) {
            return Err(SceneRegistryError::new(
                "NOT_FOUND",
                &format!("Scene '{}' not found", target_id),
            ));
        }
        *current = Some(target_id.to_string());
        Ok(())
    }

    /// Delete a scene. Returns Err if it's the last remaining scene.
    pub fn delete(&self, id: &str) -> Result<(), SceneRegistryError> {
        let mut entries = lock_or_recover(&self.entries, "scene_registry.entries");

        if entries.len() <= 1 {
            return Err(SceneRegistryError::new(
                "LAST_SCENE",
                "Cannot delete the last remaining scene",
            ));
        }

        if !entries.remove(id).is_some() {
            return Err(SceneRegistryError::new(
                "NOT_FOUND",
                &format!("Scene '{}' not found", id),
            ));
        }

        // If we deleted the current scene, switch to the first remaining
        let mut current =
            lock_or_recover(&self.current_scene_id, "scene_registry.current_scene_id");
        if current.as_deref() == Some(id) {
            *current = entries.keys().next().cloned();
        }

        Ok(())
    }

    /// Rename a scene. Returns the new name (may differ if the new name was taken).
    pub fn rename(&self, id: &str, new_name: &str) -> Result<String, SceneRegistryError> {
        if new_name == id {
            return Ok(id.to_string());
        }

        let actual_new_name = {
            let entries = lock_or_recover(&self.entries, "scene_registry.entries");
            // Check existence first (release lock before re-acquiring for mut ops)
            if !entries.contains_key(id) {
                return Err(SceneRegistryError::new(
                    "NOT_FOUND",
                    &format!("Scene '{}' not found", id),
                ));
            }
            Self::make_unique_name(new_name, &entries)
        };

        // Now acquire mutable access to perform the rename
        let mut entries = lock_or_recover(&self.entries, "scene_registry.entries");
        let entry = entries.get_mut(id).ok_or_else(|| {
            SceneRegistryError::new("NOT_FOUND", &format!("Scene '{}' not found", id))
        })?;

        // Update the scene's internal name (and its baseline, so a
        // rename alone never reads as a content change — TASK-138).
        entry.scene.name = actual_new_name.clone();
        entry.baseline_scene.name = actual_new_name.clone();

        // Re-key the HashMap
        let entry = entries.remove(id).unwrap();
        entries.insert(actual_new_name.clone(), entry);

        // Update current pointer if needed
        let mut current =
            lock_or_recover(&self.current_scene_id, "scene_registry.current_scene_id");
        if current.as_deref() == Some(id) {
            *current = Some(actual_new_name.clone());
        }

        Ok(actual_new_name)
    }

    /// List all scenes with metadata.
    pub fn list(&self) -> Vec<SceneInfo> {
        let entries = lock_or_recover(&self.entries, "scene_registry.entries");
        let current = lock_or_recover(&self.current_scene_id, "scene_registry.current_scene_id");

        entries
            .iter()
            .map(|(id, entry)| SceneInfo {
                id: id.clone(),
                name: entry.scene.name.clone(),
                is_active: current.as_deref() == Some(id),
                is_dirty: entry.is_dirty,
            })
            .collect()
    }

    /// Get the current scene entry (cloned).
    pub fn current(&self) -> Option<SceneEntry> {
        let entries = lock_or_recover(&self.entries, "scene_registry.entries");
        let current = lock_or_recover(&self.current_scene_id, "scene_registry.current_scene_id");
        current.as_ref().and_then(|id| entries.get(id).cloned())
    }

    /// Mark the current scene as dirty (unsaved changes).
    pub fn mark_current_dirty(&self) {
        if let Some(current) =
            lock_or_recover(&self.current_scene_id, "scene_registry.current_scene_id").clone()
        {
            if let Some(entry) =
                lock_or_recover(&self.entries, "scene_registry.entries").get_mut(&current)
            {
                entry.is_dirty = true;
            }
        }
    }

    /// Clear the dirty flag on the current scene (called after save).
    pub fn clear_current_dirty(&self) {
        if let Some(current) =
            lock_or_recover(&self.current_scene_id, "scene_registry.current_scene_id").clone()
        {
            if let Some(entry) =
                lock_or_recover(&self.entries, "scene_registry.entries").get_mut(&current)
            {
                entry.is_dirty = false;
            }
        }
    }

    /// Get the current scene ID.
    pub fn current_id(&self) -> Option<String> {
        lock_or_recover(&self.current_scene_id, "scene_registry.current_scene_id").clone()
    }

    /// Get the scene entry by id.
    pub fn get(&self, id: &str) -> Option<SceneEntry> {
        lock_or_recover(&self.entries, "scene_registry.entries")
            .get(id)
            .cloned()
    }

    /// Check if a scene with the given name exists.
    pub fn contains(&self, name: &str) -> bool {
        lock_or_recover(&self.entries, "scene_registry.entries").contains_key(name)
    }

    /// Number of scenes currently in the registry.
    pub fn len(&self) -> usize {
        lock_or_recover(&self.entries, "scene_registry.entries").len()
    }

    /// Load an existing scene into the registry (used during project load).
    pub fn load_scene(&self, name: String, scene: SceneDocument, log: OperationLog) {
        let mut entries = lock_or_recover(&self.entries, "scene_registry.entries");
        let entry = SceneEntry {
            baseline_scene: scene.clone(),
            scene,
            log,
            is_dirty: false, // loaded scenes are clean until edited
            ever_saved: true,
        };
        entries.insert(name.clone(), entry);
    }

    /// Set the current scene ID (used after loading project).
    pub fn set_current(&self, id: Option<String>) {
        let mut current =
            lock_or_recover(&self.current_scene_id, "scene_registry.current_scene_id");
        *current = id;
    }

    /// Take a snapshot of the current scene's doc+log for value-swap.
    /// Returns (scene, log) that should be stored back into registry[old_id].
    pub fn swap_out_current(&self) -> Option<(SceneDocument, OperationLog)> {
        let current =
            lock_or_recover(&self.current_scene_id, "scene_registry.current_scene_id").clone()?;
        let mut entries = lock_or_recover(&self.entries, "scene_registry.entries");
        let entry = entries.get_mut(&current)?;
        Some((entry.scene.clone(), entry.log.clone()))
    }

    /// Load a scene's doc+log into the active view (value-swap target).
    /// Takes (scene, log) from registry[new_id] and makes them active.
    pub fn swap_in(&self, id: &str) -> Option<(SceneDocument, OperationLog)> {
        let mut entries = lock_or_recover(&self.entries, "scene_registry.entries");
        let entry = entries.get_mut(id)?;
        Some((entry.scene.clone(), entry.log.clone()))
    }

    /// Store the active doc+log back into a specific scene entry (after editing).
    /// Recomputes `is_dirty` against the baseline (TASK-138).
    pub fn store_to(&self, id: &str, scene: SceneDocument, log: OperationLog) {
        if let Some(entry) = lock_or_recover(&self.entries, "scene_registry.entries").get_mut(id) {
            entry.is_dirty = compute_dirty(&scene, &entry.baseline_scene, entry.ever_saved);
            entry.scene = scene;
            entry.log = log;
        }
    }

    /// Record a successful save of `doc` for the entry addressed by
    /// `name` (registry key, else entry scene name). The baseline
    /// becomes `doc`, so the scene reads clean. Returns the resolved
    /// registry key, if any.
    ///
    /// TASK-504: the former fallback to the CURRENT entry is gone —
    /// when a deferred write lands after the user switched scenes,
    /// that fallback stamped the saved snapshot onto whichever scene
    /// was focused by then. Unresolved names now return `None` and
    /// touch nothing; the save path uses
    /// [`Self::mark_saved_baseline_for`] (strict destination +
    /// insert-on-first-save).
    pub fn mark_saved_for(&self, name: &str, doc: SceneDocument) -> Option<String> {
        let mut entries = lock_or_recover(&self.entries, "scene_registry.entries");
        let key = if entries.contains_key(name) {
            name.to_string()
        } else if let Some((k, _)) = entries.iter().find(|(_, e)| e.scene.name == name) {
            k.clone()
        } else {
            return None;
        };
        let entry = entries.get_mut(&key)?;
        entry.baseline_scene = doc.clone();
        entry.scene = doc;
        entry.ever_saved = true;
        entry.is_dirty = false;
        Some(key)
    }

    /// TASK-504 (R12-A): record the PERSISTED snapshot as the baseline
    /// of exactly the destination `name` — the receipt-scoped save
    /// confirmation. Strict by registry key: a missing destination is
    /// created (first save) instead of falling back to whichever
    /// entry is current. Only that entry is modified; every other
    /// entry keeps its scene, baseline, log and dirty flag intact.
    ///
    /// `sync_scene_doc` must be true only when the persisted revision
    /// is still the focused one: the entry's working scene then
    /// equals the snapshot. When the draft advanced during the write
    /// (or another scene is focused), the working scene is left
    /// untouched so post-snapshot edits survive, and `is_dirty` is
    /// recomputed against the new baseline.
    pub fn mark_saved_baseline_for(
        &self,
        name: &str,
        doc: SceneDocument,
        sync_scene_doc: bool,
    ) -> SavedBaselineOutcome {
        let mut entries = lock_or_recover(&self.entries, "scene_registry.entries");
        if let Some(entry) = entries.get_mut(name) {
            entry.baseline_scene = doc.clone();
            if sync_scene_doc {
                entry.scene = doc;
            }
            entry.ever_saved = true;
            entry.is_dirty = compute_dirty(&entry.scene, &entry.baseline_scene, true);
            return SavedBaselineOutcome {
                key: name.to_string(),
                created: false,
            };
        }
        entries.insert(
            name.to_string(),
            SceneEntry {
                baseline_scene: doc.clone(),
                scene: doc,
                log: OperationLog::new_const(),
                is_dirty: false,
                ever_saved: true,
            },
        );
        SavedBaselineOutcome {
            key: name.to_string(),
            created: true,
        }
    }

    /// Revert an entry to its baseline (created doc if never saved,
    /// last-saved doc otherwise) with a fresh log. Returns the
    /// baseline document. TASK-138 real Discard.
    pub fn discard_to_baseline(&self, id: &str) -> Option<SceneDocument> {
        let mut entries = lock_or_recover(&self.entries, "scene_registry.entries");
        let entry = entries.get_mut(id)?;
        entry.scene = entry.baseline_scene.clone();
        entry.log = OperationLog::new_const();
        entry.is_dirty = !entry.ever_saved;
        Some(entry.baseline_scene.clone())
    }

    /// Baseline (last-saved/created) document for `id`, if present.
    pub fn baseline_for(&self, id: &str) -> Option<SceneDocument> {
        let entries = lock_or_recover(&self.entries, "scene_registry.entries");
        entries.get(id).map(|e| e.baseline_scene.clone())
    }

    /// `(baseline, ever_saved)` for `id`, if present.
    pub fn baseline_info(&self, id: &str) -> Option<(SceneDocument, bool)> {
        let entries = lock_or_recover(&self.entries, "scene_registry.entries");
        entries
            .get(id)
            .map(|e| (e.baseline_scene.clone(), e.ever_saved))
    }

    /// Whether entry `id` exists and has ever been saved.
    pub fn ever_saved(&self, id: &str) -> Option<bool> {
        let entries = lock_or_recover(&self.entries, "scene_registry.entries");
        entries.get(id).map(|e| e.ever_saved)
    }

    /// Generate a unique name by appending "-2", "-3", etc. if needed.
    fn make_unique_name(base: &str, entries: &HashMap<String, SceneEntry>) -> String {
        if !entries.contains_key(base) {
            return base.to_string();
        }
        let mut counter = 2;
        loop {
            let candidate = format!("{}-{}", base, counter);
            if !entries.contains_key(&candidate) {
                return candidate;
            }
            counter += 1;
            if counter > 1000 {
                // Safety valve
                return candidate;
            }
        }
    }

    /// Create a default empty scene with the given name.
    fn default_scene(name: &str) -> SceneDocument {
        use std::collections::BTreeMap;
        SceneDocument {
            version: "0.1".to_string(),
            scene_id: format!("scene-{}", crate::time::now_nanos()),
            name: name.to_string(),
            entities: Vec::new(),
            instances: BTreeMap::new(),
            extension_data: BTreeMap::new(),
        }
    }
}

impl Default for SceneRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn make_doc(name: &str) -> SceneDocument {
        SceneDocument {
            version: "0.1".to_string(),
            scene_id: "test-id".to_string(),
            name: name.to_string(),
            entities: Vec::new(),
            instances: BTreeMap::new(),
            extension_data: BTreeMap::new(),
        }
    }

    #[test]
    fn test_create_first_scene() {
        let registry = SceneRegistry::new();
        let result = registry.create("Level 1");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "Level 1");
        assert_eq!(registry.len(), 1);
        assert_eq!(registry.current_id(), Some("Level 1".to_string()));
    }

    #[test]
    fn test_create_is_empty_by_default() {
        // TASK-539: plain create never inherits entities from any
        // existing scene — the new document starts empty.
        let registry = SceneRegistry::new();
        registry.create("Source").unwrap();
        let mut source = registry.get("Source").unwrap().scene.clone();
        source.entities.push(crate::document::Entity {
            id: crate::document::StableId::new("e1"),
            local_id: crate::document::LocalId::new("e1"),
            name: "Entity 1".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });
        registry.store_to("Source", source, OperationLog::new_const());

        registry.create("Fresh").unwrap();
        let fresh = registry.get("Fresh").unwrap();
        assert!(fresh.scene.entities.is_empty());
        assert_eq!(fresh.scene.name, "Fresh");
    }

    #[test]
    fn test_create_with_document_copies_entities_renamed() {
        // TASK-539: the explicit-copy path carries the source
        // entities into the new entry under the new scene's
        // name/identity, unsaved like any fresh scene.
        let registry = SceneRegistry::new();
        registry.create("Source").unwrap();
        let mut source = registry.get("Source").unwrap().scene.clone();
        source.entities.push(crate::document::Entity {
            id: crate::document::StableId::new("e1"),
            local_id: crate::document::LocalId::new("e1"),
            name: "Entity 1".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });

        let actual = registry
            .create_with_document("Copy", source.clone())
            .unwrap();
        assert_eq!(actual, "Copy");
        let copy = registry.get("Copy").unwrap();
        assert_eq!(copy.scene.name, "Copy");
        assert_ne!(copy.scene.scene_id, source.scene_id);
        assert_eq!(copy.scene.entities.len(), 1);
        assert_eq!(copy.scene.entities[0].name, "Entity 1");
        assert_eq!(copy.baseline_scene, copy.scene);
        assert!(!copy.ever_saved);
        assert!(copy.is_dirty);
        // The source entry is untouched by the copy.
        assert!(registry.get("Source").unwrap().scene.entities.is_empty());
    }

    #[test]
    fn test_create_duplicate_name_gets_suffix() {
        let registry = SceneRegistry::new();
        registry.create("Level").unwrap();
        let name2 = registry.create("Level").unwrap();
        assert_eq!(name2, "Level-2");
    }

    #[test]
    fn test_max_scenes_limit() {
        let registry = SceneRegistry::new();
        for i in 0..MAX_SCENES {
            registry.create(&format!("Scene {}", i)).unwrap();
        }
        let result = registry.create("Too Many");
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert_eq!(err.code, "MAX_SCENES");
    }

    #[test]
    fn test_delete_last_scene_fails() {
        let registry = SceneRegistry::new();
        registry.create("Solo").unwrap();
        let result = registry.delete("Solo");
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert_eq!(err.code, "LAST_SCENE");
    }

    #[test]
    fn test_delete_non_current_switches_remaining() {
        let registry = SceneRegistry::new();
        registry.create("A").unwrap();
        registry.create("B").unwrap();
        // Current is "A"
        registry.delete("B").unwrap();
        assert_eq!(registry.len(), 1);
        assert_eq!(registry.current_id(), Some("A".to_string()));
    }

    #[test]
    fn test_switch_to_dirty_source_requires_prompt() {
        let registry = SceneRegistry::new();
        registry.create("Clean").unwrap();
        registry.create("Dirty").unwrap();
        // After two creates, current is still "Clean" (first scene).
        // Mark it dirty so the next switch will be blocked.
        registry.mark_current_dirty();

        // Switch is blocked because current ("Clean") is dirty
        let switch_result = registry.switch("Dirty").unwrap();
        assert!(!switch_result.switched);
        assert!(switch_result.dirty_prompt_required);
        assert_eq!(switch_result.source_name, "Clean");
    }

    #[test]
    fn test_switch_clean_to_clean_succeeds() {
        let registry = SceneRegistry::new();
        registry.create("A").unwrap();
        registry.create("B").unwrap();
        // After two creates, current is still "A" (first scene).
        // Clear dirty flag so switch is allowed.
        registry.clear_current_dirty();

        let result = registry.switch("B").unwrap();
        assert!(result.switched);
        assert!(!result.dirty_prompt_required);
        assert_eq!(registry.current_id(), Some("B".to_string()));
    }

    #[test]
    fn test_commit_switch_after_dirty_resolution() {
        let registry = SceneRegistry::new();
        registry.create("A").unwrap();
        registry.create("B").unwrap();
        registry.mark_current_dirty();

        // Probe switch
        let probe = registry.switch("B").unwrap();
        assert!(!probe.switched);

        // Commit switch (after save/discard)
        registry.commit_switch("B").unwrap();
        assert_eq!(registry.current_id(), Some("B".to_string()));
    }

    #[test]
    fn test_rename() {
        let registry = SceneRegistry::new();
        registry.create("Old Name").unwrap();
        let new_name = registry.rename("Old Name", "New Name").unwrap();
        assert_eq!(new_name, "New Name");
        assert!(registry.contains("New Name"));
        assert!(!registry.contains("Old Name"));
        assert_eq!(registry.current_id(), Some("New Name".to_string()));
    }

    #[test]
    fn test_rename_duplicate_suffix() {
        let registry = SceneRegistry::new();
        registry.create("Level").unwrap();
        registry.create("Level-2").unwrap();
        let new_name = registry.rename("Level", "Level-2").unwrap();
        assert_eq!(new_name, "Level-2-2");
    }

    #[test]
    fn test_list_returns_metadata() {
        let registry = SceneRegistry::new();
        registry.create("A").unwrap();
        registry.create("B").unwrap();
        // After two creates, current is still "A" (first scene).
        // Switch to B so the current-is_dirty test makes sense for B.
        registry.clear_current_dirty(); // clear A's dirty flag
        registry.switch("B").unwrap();
        registry.mark_current_dirty(); // mark B dirty

        let list = registry.list();
        assert_eq!(list.len(), 2);
        let current = list.iter().find(|s| s.is_active).unwrap();
        assert_eq!(current.name, "B"); // B is current after switch
        assert!(current.is_dirty);
    }

    #[test]
    fn test_mark_and_clear_dirty() {
        let registry = SceneRegistry::new();
        registry.create("Test").unwrap();
        // New scenes are dirty by default (need first save to become clean)
        assert!(registry.current().unwrap().is_dirty);

        registry.mark_current_dirty();
        assert!(registry.current().unwrap().is_dirty);

        registry.clear_current_dirty();
        assert!(!registry.current().unwrap().is_dirty);
    }

    #[test]
    fn test_load_scene_populates_registry() {
        let registry = SceneRegistry::new();
        let doc = make_doc("Loaded Scene");
        registry.load_scene(
            "Loaded Scene".to_string(),
            doc.clone(),
            OperationLog::new_const(),
        );

        assert!(registry.contains("Loaded Scene"));
        assert_eq!(
            registry.get("Loaded Scene").unwrap().scene.name,
            "Loaded Scene"
        );
    }

    #[test]
    fn test_swap_out_and_store() {
        let registry = SceneRegistry::new();
        registry.create("Test").unwrap();

        let (scene, log) = registry.swap_out_current().unwrap();
        assert_eq!(scene.name, "Test");

        // Simulate edits and store back
        let mut edited_doc = scene.clone();
        edited_doc.name = "Edited".to_string();
        registry.store_to("Test", edited_doc, log);

        assert_eq!(registry.get("Test").unwrap().scene.name, "Edited");
    }

    #[test]
    fn test_mark_saved_cleans_and_discard_reverts_to_saved() {
        let registry = SceneRegistry::new();
        registry.create("A").unwrap();
        registry.create("B").unwrap();

        // Edit A (store back a doc that differs from the created baseline).
        let mut edited = registry.get("A").unwrap().scene.clone();
        edited.entities.push(crate::document::Entity {
            id: crate::document::StableId::new("e1"),
            local_id: crate::document::LocalId::new("e1"),
            name: "SavedEnt".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });
        registry.store_to("A", edited.clone(), OperationLog::new_const());
        assert!(registry.get("A").unwrap().is_dirty);

        // Save: baseline becomes the edited doc, scene reads clean.
        let key = registry.mark_saved_for("A", edited.clone()).unwrap();
        assert_eq!(key, "A");
        assert!(!registry.get("A").unwrap().is_dirty);
        assert!(registry.get("A").unwrap().ever_saved);

        // Post-save edit, then Discard: back to the saved doc.
        let mut edited2 = edited.clone();
        edited2.entities.push(crate::document::Entity {
            id: crate::document::StableId::new("e2"),
            local_id: crate::document::LocalId::new("e2"),
            name: "UnsavedEnt".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });
        registry.store_to("A", edited2, OperationLog::new_const());
        assert!(registry.get("A").unwrap().is_dirty);
        let reverted = registry.discard_to_baseline("A").unwrap();
        assert_eq!(reverted, edited);
        assert_eq!(registry.get("A").unwrap().scene, edited);
        assert!(!registry.get("A").unwrap().is_dirty);
    }

    #[test]
    fn task504_baseline_update_preserves_draft_and_other_entries() {
        // TASK-504 (R12-A): a persisted snapshot moves ONLY the
        // destination baseline. With sync=false (draft advanced
        // during the write, or another scene focused), the working
        // scene keeps its post-snapshot edits and reads dirty
        // against the new baseline; the other entry (scene, log
        // size, dirty) is untouched.
        let registry = SceneRegistry::new();
        registry.create("A").unwrap();
        registry.create("B").unwrap();
        let mut persisted = registry.get("A").unwrap().scene.clone();
        persisted.entities.push(crate::document::Entity {
            id: crate::document::StableId::new("saved-1"),
            local_id: crate::document::LocalId::new("saved-1"),
            name: "PersistedEnt".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });
        let mut draft = persisted.clone();
        draft.entities.push(crate::document::Entity {
            id: crate::document::StableId::new("draft-1"),
            local_id: crate::document::LocalId::new("draft-1"),
            name: "DraftEnt".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });
        registry.store_to("A", draft.clone(), OperationLog::new_const());
        let b_before = registry.get("B").unwrap();
        assert!(b_before.is_dirty);

        let outcome = registry.mark_saved_baseline_for("A", persisted.clone(), false);
        assert_eq!(
            outcome,
            SavedBaselineOutcome {
                key: "A".to_string(),
                created: false,
            }
        );
        let a = registry.get("A").unwrap();
        assert_eq!(a.baseline_scene, persisted);
        assert_eq!(a.scene, draft, "post-snapshot draft must survive");
        assert!(a.is_dirty, "draft ahead of the persisted baseline is dirty");
        assert!(a.ever_saved);

        let b_after = registry.get("B").unwrap();
        assert_eq!(b_after.scene, b_before.scene);
        assert_eq!(b_after.baseline_scene, b_before.baseline_scene);
        assert_eq!(b_after.is_dirty, b_before.is_dirty);
        assert_eq!(b_after.ever_saved, b_before.ever_saved);
    }

    #[test]
    fn task504_baseline_sync_marks_current_revision_clean() {
        // sync=true (persisted revision still focused): working
        // scene := persisted snapshot, entry reads clean.
        let registry = SceneRegistry::new();
        registry.create("A").unwrap();
        let mut edited = registry.get("A").unwrap().scene.clone();
        edited.entities.push(crate::document::Entity {
            id: crate::document::StableId::new("e1"),
            local_id: crate::document::LocalId::new("e1"),
            name: "SavedEnt".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });
        registry.store_to("A", edited.clone(), OperationLog::new_const());
        assert!(registry.get("A").unwrap().is_dirty);

        let outcome = registry.mark_saved_baseline_for("A", edited.clone(), true);
        assert!(!outcome.created);
        let a = registry.get("A").unwrap();
        assert_eq!(a.scene, edited);
        assert_eq!(a.baseline_scene, edited);
        assert!(!a.is_dirty);
        assert!(a.ever_saved);
    }

    #[test]
    fn task504_first_save_creates_only_the_destination_entry() {
        // First save of an unregistered destination INSERTS that
        // entry (clean, ever_saved) and leaves the existing dirty
        // entry — scene and dirty flag — exactly as it was. The old
        // fallback stamped the snapshot onto the CURRENT entry.
        let registry = SceneRegistry::new();
        registry.create("B").unwrap();
        registry.set_current(Some("B".to_string()));
        let b_before = registry.get("B").unwrap();
        let new_doc = make_doc("Fresh504");

        let outcome = registry.mark_saved_baseline_for("Fresh504", new_doc.clone(), true);
        assert_eq!(
            outcome,
            SavedBaselineOutcome {
                key: "Fresh504".to_string(),
                created: true,
            }
        );
        let fresh = registry.get("Fresh504").unwrap();
        assert_eq!(fresh.scene, new_doc);
        assert_eq!(fresh.baseline_scene, new_doc);
        assert!(!fresh.is_dirty);
        assert!(fresh.ever_saved);

        let b_after = registry.get("B").unwrap();
        assert_eq!(b_after.scene, b_before.scene);
        assert_eq!(b_after.baseline_scene, b_before.baseline_scene);
        assert_eq!(b_after.is_dirty, b_before.is_dirty);
        assert!(!b_after.ever_saved, "B was never persisted by A's save");
    }

    #[test]
    fn task504_mark_saved_for_never_falls_back_to_current() {
        // Unknown destination: `mark_saved_for` resolves nothing and
        // touches no entry — in particular not the current one.
        let registry = SceneRegistry::new();
        registry.create("B").unwrap();
        registry.set_current(Some("B".to_string()));
        let b_before = registry.get("B").unwrap();

        assert_eq!(
            registry.mark_saved_for("Nope504", make_doc("Nope504")),
            None
        );
        let b_after = registry.get("B").unwrap();
        assert_eq!(b_after.scene, b_before.scene);
        assert_eq!(b_after.baseline_scene, b_before.baseline_scene);
        assert_eq!(b_after.is_dirty, b_before.is_dirty);
        assert!(!b_after.ever_saved);
    }

    #[test]
    fn test_discard_never_saved_reverts_to_created_doc() {
        let registry = SceneRegistry::new();
        registry.create("New").unwrap();
        let created = registry.get("New").unwrap().scene.clone();
        let mut edited = created.clone();
        edited.entities.push(crate::document::Entity {
            id: crate::document::StableId::new("e1"),
            local_id: crate::document::LocalId::new("e1"),
            name: "UnsavedEnt".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });
        registry.store_to("New", edited, OperationLog::new_const());
        let reverted = registry.discard_to_baseline("New").unwrap();
        assert_eq!(reverted, created);
        // Never saved: still dirty (not on disk), but content reverted.
        let entry = registry.get("New").unwrap();
        assert!(entry.is_dirty);
        assert!(!entry.ever_saved);
    }
}
