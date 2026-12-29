//! Thread-local state for World Workspace (ADR-0037).
//!
//! Provides `WORLD_DOC` and `WORLD_CATALOG` thread-local accessors
//! for use within the WASM runtime. These mirror the existing
//! `SCENE_DOC` / `SCENE_CATALOG` pattern.
//!
//! # Lifetime model
//!
//! - `WORLD_DOC` — set once per editor session when a world is opened
//! - `WORLD_CATALOG` — set once per editor session when the session initializes
//!
//! Both are cleared when the editor session ends.

use editor_model::scene_asset_catalog::SceneAssetCatalog;
use editor_model::world::WorldDocument;
use std::cell::RefCell;

/// Thread-local handle for the active `WorldDocument`.
///
/// Set by the WASM boundary when a world is opened; cleared on session end.
thread_local! {
    static WORLD_DOC: RefCell<Option<WorldDocument>> = RefCell::new(None);
}

/// Thread-local handle for the active `SceneAssetCatalog`.
///
/// Set once during session initialization; shared across all worlds in the session.
thread_local! {
    static WORLD_CATALOG: RefCell<Option<SceneAssetCatalog>> = RefCell::new(None);
}

// ─────────────────────────────────────────────────────────────────────────────
// Accessors
// ─────────────────────────────────────────────────────────────────────────────

/// Get a reference to the currently active `WorldDocument`.
///
/// # Panics
///
/// Panics if no world document is currently set. Callers should check
/// `is_world_doc_set()` first if the document may not be loaded.
pub fn with_world_doc<F, R>(f: F) -> R
where
    F: FnOnce(&WorldDocument) -> R,
{
    WORLD_DOC.with(|cell| {
        let borrowed = cell.borrow();
        let doc = borrowed
            .as_ref()
            .expect("WORLD_DOC is not set; call set_world_doc() first");
        f(doc)
    })
}

/// Get a mutable reference to the currently active `WorldDocument`.
///
/// # Panics
///
/// Panics if no world document is currently set.
pub fn with_world_doc_mut<F, R>(f: F) -> R
where
    F: FnOnce(&mut WorldDocument) -> R,
{
    WORLD_DOC.with(|cell| {
        let mut borrowed = cell.borrow_mut();
        let doc = borrowed
            .as_mut()
            .expect("WORLD_DOC is not set; call set_world_doc() first");
        f(doc)
    })
}

/// Get a reference to the active `SceneAssetCatalog`.
pub fn with_world_catalog<F, R>(f: F) -> R
where
    F: FnOnce(&SceneAssetCatalog) -> R,
{
    WORLD_CATALOG.with(|cell| {
        let borrowed = cell.borrow();
        let catalog = borrowed
            .as_ref()
            .expect("WORLD_CATALOG is not set; call set_world_catalog() first");
        f(catalog)
    })
}

/// Get a mutable reference to the active `SceneAssetCatalog`.
pub fn with_world_catalog_mut<F, R>(f: F) -> R
where
    F: FnOnce(&mut SceneAssetCatalog) -> R,
{
    WORLD_CATALOG.with(|cell| {
        let mut borrowed = cell.borrow_mut();
        let catalog = borrowed
            .as_mut()
            .expect("WORLD_CATALOG is not set; call set_world_catalog() first");
        f(catalog)
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Setters
// ─────────────────────────────────────────────────────────────────────────────

/// Set the active `WorldDocument`, replacing any existing value.
pub fn set_world_doc(doc: WorldDocument) {
    WORLD_DOC.with(|cell| {
        *cell.borrow_mut() = Some(doc);
    });
}

/// Set the active `SceneAssetCatalog`, replacing any existing value.
pub fn set_world_catalog(catalog: SceneAssetCatalog) {
    WORLD_CATALOG.with(|cell| {
        *cell.borrow_mut() = Some(catalog);
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// Utility
// ─────────────────────────────────────────────────────────────────────────────

/// Returns `true` if a `WorldDocument` is currently set.
pub fn is_world_doc_set() -> bool {
    WORLD_DOC.with(|cell| cell.borrow().is_some())
}

/// Returns `true` if a `SceneAssetCatalog` is currently set.
pub fn is_world_catalog_set() -> bool {
    WORLD_CATALOG.with(|cell| cell.borrow().is_some())
}

/// Clear the active `WorldDocument` (e.g., when the world is closed).
pub fn clear_world_doc() {
    WORLD_DOC.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

/// Clear the active `SceneAssetCatalog`.
pub fn clear_world_catalog() {
    WORLD_CATALOG.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

/// Run a closure with a borrowed `WorldDocument`, returning `None` if no
/// document is currently set.
pub fn with_world_doc_opt<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&WorldDocument) -> R,
{
    WORLD_DOC.with(|cell| {
        let borrowed = cell.borrow();
        borrowed.as_ref().map(f)
    })
}

/// Run a closure with a borrowed `SceneAssetCatalog`, returning `None` if no
/// catalog is currently set.
pub fn with_world_catalog_opt<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&SceneAssetCatalog) -> R,
{
    WORLD_CATALOG.with(|cell| {
        let borrowed = cell.borrow();
        borrowed.as_ref().map(f)
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Domain cores (TASK-731, R26 b32)
//
// The typed, `JsValue`-free cores of the World workspace surface, moved
// from the `editor-bevy` root next to the thread-locals they mutate.
// Error texts are byte-identical to the historical root wrappers; the
// root `#[wasm_bindgen]` functions only delegate and serialize. The
// OPFS workflows (create/save/load/delete) live below under
// `#[cfg(target_arch = "wasm32")]`, mirroring `scene_session`.
// ─────────────────────────────────────────────────────────────────────────────

use editor_model::scene_asset_catalog::SceneAssetCatalogEntry;
use editor_protocol::{TopologyIssue, WorldSummary};

/// The `WorldSummary` wire shape for a document at a given catalog
/// version / modification stamp. The mutation cores below report the
/// document's own `version`/`updated_at`; the OPFS workflows report
/// the catalog's.
pub fn summary_of(doc: &WorldDocument, current_version: u32, updated_at: u64) -> WorldSummary {
    WorldSummary {
        id: doc.id.clone(),
        world_id: doc.id.as_str().to_string(),
        name: doc.name.clone(),
        layout_policy: doc.layout_policy.clone(),
        levels: doc.levels.clone(),
        links: doc.links.clone(),
        current_version,
        updated_at,
    }
}

/// Summary of the active document with its own version/stamp — the
/// shape every in-memory mutation below returns.
fn active_doc_summary(doc: &WorldDocument) -> WorldSummary {
    summary_of(doc, doc.version, doc.updated_at)
}

/// List all world catalog entries.
pub fn list_worlds() -> Vec<SceneAssetCatalogEntry> {
    with_world_catalog(|cat| cat.list_all().into_iter().cloned().collect())
}

/// Validate the topology of the active world by id and return its
/// issues. A world that is not loaded, or whose id does not match the
/// active document, is refused with the historical
/// `World not loaded: {id}` text (the root previously reached that
/// text only when no document was set at all and panicked on an id
/// mismatch; the message is unchanged).
pub fn validate_world_topology(world_id: &str) -> Result<Vec<TopologyIssue>, String> {
    let doc = with_world_doc_opt(|doc| {
        if doc.id.as_str() == world_id {
            Some(doc.clone())
        } else {
            None
        }
    })
    .flatten()
    .ok_or_else(|| format!("World not loaded: {}", world_id))?;

    let world_catalog = with_world_catalog(|cat| cat.clone());
    // TASK-770 AC3: level `asset_ref`s resolve against the session
    // scene-asset catalog, not the world catalog (which only holds
    // world entries for `listWorlds`). Validating against the world
    // catalog alone flagged every level `MissingLevelRef` forever,
    // so deleting a destination in another revision was invisible.
    // Merge both (session entries win conflicts); with no session
    // catalog the historical world-only behaviour is preserved.
    let session_catalog = crate::ports_bridge::with_session(|sess| {
        let path = editor_model::ids::DocumentPath::new(crate::asset_state::ACTIVE_ASSET_PATH);
        sess.asset_state(&path)
            .and_then(|state| state.catalog.clone())
    })
    .flatten();
    let catalog = merge_validation_catalog(&world_catalog, session_catalog.as_ref());
    Ok(crate::world_validation::validate_topology(&doc, &catalog))
}

/// Merge world-catalog entries into the session scene-asset catalog
/// for topology validation. Session entries are inserted first and
/// win id/path conflicts (`register` keeps the first entry); world
/// entries fill the rest. `None` session catalog degrades to the
/// world catalog alone.
pub(crate) fn merge_validation_catalog(
    world_catalog: &SceneAssetCatalog,
    session_catalog: Option<&SceneAssetCatalog>,
) -> SceneAssetCatalog {
    let mut merged = session_catalog.cloned().unwrap_or_default();
    for entry in world_catalog.list_all() {
        let _ = merged.register((*entry).clone());
    }
    merged
}

#[cfg(test)]
mod merge_tests {
    use super::merge_validation_catalog;
    use editor_model::scene_asset::SceneAssetRole;
    use editor_model::scene_asset_catalog::{SceneAssetCatalog, SceneAssetCatalogEntry};

    fn entry(asset_id: &str, logical_path: &str) -> SceneAssetCatalogEntry {
        SceneAssetCatalogEntry {
            asset_id: asset_id.to_string(),
            logical_path: logical_path.to_string(),
            role: SceneAssetRole::Level,
            current_version: 1,
            tags: Vec::new(),
            created_at: 0,
            updated_at: 0,
            preview_resource: None,
        }
    }

    fn catalog_with(entries: &[(&str, &str)]) -> SceneAssetCatalog {
        let mut catalog = SceneAssetCatalog::default();
        for (id, path) in entries {
            catalog
                .register(entry(id, path))
                .expect("fixture registers");
        }
        catalog
    }

    #[test]
    fn merged_catalog_resolves_session_levels_and_world_entries() {
        // TASK-770 AC3: a level asset registered only in the session
        // catalog resolves after the merge (so its later deletion is
        // observable), and world entries still resolve.
        let world_catalog = catalog_with(&[("world-770", "task770-world")]);
        let session_catalog = catalog_with(&[("lvl-b", "task770/dest-b")]);

        let merged = merge_validation_catalog(&world_catalog, Some(&session_catalog));
        assert_eq!(merged.resolve_path("task770/dest-b"), Some("lvl-b"));
        assert_eq!(merged.resolve_path("task770-world"), Some("world-770"));
    }

    #[test]
    fn merged_catalog_without_session_keeps_world_only_behaviour() {
        let world_catalog = catalog_with(&[("world-770", "task770-world")]);

        let merged = merge_validation_catalog(&world_catalog, None);
        assert_eq!(merged.resolve_path("task770-world"), Some("world-770"));
        assert_eq!(merged.resolve_path("task770/dest-b"), None);
    }

    #[test]
    fn merged_catalog_session_entry_wins_conflicts() {
        let world_catalog = catalog_with(&[("same-id", "world/path")]);
        let session_catalog = catalog_with(&[("same-id", "session/path")]);

        let merged = merge_validation_catalog(&world_catalog, Some(&session_catalog));
        assert_eq!(merged.resolve_path("session/path"), Some("same-id"));
        assert_eq!(merged.resolve_path("world/path"), None);
    }
}

/// Place a level already in the active world at the given position.
pub fn place_level_in_world(level_id: &str, x: f32, y: f32) -> Result<WorldSummary, String> {
    with_world_doc_mut(|doc| {
        let level = doc
            .levels
            .iter_mut()
            .find(|l| l.level_id == level_id)
            .ok_or_else(|| format!("Level not found in world: {}", level_id))?;

        level.position = editor_model::composition::WorldPoint::new(x, y);

        Ok(active_doc_summary(doc))
    })
}

/// Add a level (an existing Scene Asset) to the active world at the
/// given position. Duplicate level ids and the 100-level workspace
/// cap are errors, mirroring `WorldCommand::WorldPlaceLevel`
/// validation. The caller persists the mutation with `save_world`.
pub fn add_level_to_world(
    level_id: &str,
    asset_ref: &str,
    x: f32,
    y: f32,
) -> Result<WorldSummary, String> {
    use editor_model::world::{StreamingPolicy, WorldLevelRef};

    with_world_doc_mut(|doc| {
        if doc.levels.iter().any(|l| l.level_id == level_id) {
            return Err(format!("Duplicate level id: {}", level_id));
        }
        if doc.levels.len() >= 100 {
            return Err(format!(
                "Workspace too large: {} levels (max 100)",
                doc.levels.len()
            ));
        }

        doc.levels.push(WorldLevelRef {
            level_id: level_id.to_string(),
            asset_ref: editor_model::ids::DocumentPath::new(asset_ref),
            position: editor_model::composition::WorldPoint::new(x, y),
            dimensions: None,
            tags: Vec::new(),
            streaming: StreamingPolicy::AlwaysResident,
        });

        Ok(active_doc_summary(doc))
    })
}

/// Connect two levels in the active world with a directional link.
pub fn connect_levels(
    from: &str,
    to: &str,
    direction: &str,
    kind: &str,
) -> Result<WorldSummary, String> {
    use editor_model::world::{LinkDirection, WorldLink, WorldLinkKind};

    let direction = match direction {
        "north" => LinkDirection::North,
        "south" => LinkDirection::South,
        "east" => LinkDirection::East,
        "west" => LinkDirection::West,
        "undirected" => LinkDirection::Undirected,
        other => return Err(format!("Unknown direction: {}", other)),
    };

    let kind = match kind {
        "one_way" => WorldLinkKind::OneWay,
        "bidirectional" => WorldLinkKind::Bidirectional,
        other if other.starts_with("custom:") => {
            let value = other.strip_prefix("custom:").unwrap().to_string();
            WorldLinkKind::Custom { value }
        }
        other => return Err(format!("Unknown kind: {}", other)),
    };

    let link_id = format!("link-{}-{}", from, to);

    with_world_doc_mut(|doc| {
        doc.links.push(WorldLink {
            id: link_id.clone(),
            from: from.to_string(),
            to: to.to_string(),
            direction: direction.clone(),
            kind: kind.clone(),
            entrance: None,
            exit: None,
        });

        Ok(active_doc_summary(doc))
    })
}

/// Remove a link from the active world. Removing an unknown link id
/// is a no-op that still returns the current summary, as before.
pub fn remove_link(link_id: &str) -> Result<WorldSummary, String> {
    with_world_doc_mut(|doc| {
        doc.links.retain(|l| l.id != link_id);

        Ok(active_doc_summary(doc))
    })
}

/// Set the layout policy of the active world from its JSON encoding.
pub fn set_layout_policy(policy_json: &str) -> Result<WorldSummary, String> {
    use editor_model::world::LayoutPolicy;

    let policy: LayoutPolicy =
        serde_json::from_str(policy_json).map_err(|e| format!("Invalid policy JSON: {}", e))?;

    with_world_doc_mut(|doc| {
        doc.layout_policy = policy;

        Ok(active_doc_summary(doc))
    })
}

/// The asset reference of a level in the active world, so the caller
/// can navigate to it. `No world open` when no document is set.
pub fn open_level_from_world(level_id: &str) -> Result<String, String> {
    let opt_result: Option<Result<String, String>> = with_world_doc_opt(|doc| {
        let level = doc
            .levels
            .iter()
            .find(|l| l.level_id == level_id)
            .ok_or_else(|| format!("Level not found in world: {}", level_id))?;
        Ok::<String, String>(level.asset_ref.as_str().to_string())
    });

    opt_result.ok_or_else(|| "No world open".to_string())?
}

// ─────────────────────────────────────────────────────────────────────────────
// WASM workflows (TASK-731, R26 b32) — moved verbatim from the `editor-bevy`
// root. Bodies, error strings and serialization are unchanged; only crate
// paths were qualified. The root keeps the `#[wasm_bindgen]` wrappers with
// the historical signatures. OPFS access still goes through the existing
// `crate::js_*` ProjectStore port — no parallel store.
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;

/// Create a new World Document.
///
/// Body pattern mirrors `create_scene_asset`: body-write → catalog → project.json
/// with rollback on metadata failure (ADR-0019).
#[cfg(target_arch = "wasm32")]
pub(crate) async fn create_world(name: &str) -> Result<String, JsValue> {
    use crate::world_state::{self, with_world_catalog_mut};
    use editor_model::scene_asset::SceneAssetRole;
    use editor_model::scene_asset_catalog::SceneAssetCatalogEntry;
    use editor_model::world::{LayoutPolicy, WorldCatalogEntry, WorldDocument, WorldId};
    use editor_protocol::WorldSummary;

    let normalized_path = name.to_string();
    let world_id = WorldId::new(format!(
        "world-{}",
        normalized_path.to_lowercase().replace(' ', "-")
    ));
    let now = crate::time::now_millis();

    // Catalog entry for WORLD_CATALOG (SceneAssetCatalog)
    let catalog_entry = SceneAssetCatalogEntry {
        asset_id: world_id.as_str().to_string(),
        logical_path: normalized_path.clone(),
        role: SceneAssetRole::Level,
        current_version: 1,
        tags: Vec::new(),
        created_at: now,
        updated_at: now,
        preview_resource: None,
    };

    // WorldCatalogEntry for ProjectMetadata.worlds
    let entry = WorldCatalogEntry {
        world_id: world_id.clone(),
        logical_path: normalized_path.clone(),
        current_version: 1,
        updated_at: now,
        created_at: now,
    };

    // Create empty world document
    let doc = WorldDocument {
        id: world_id.clone(),
        name: name.to_string(),
        version: 1,
        layout_policy: LayoutPolicy::Free,
        levels: Vec::new(),
        links: Vec::new(),
        updated_at: now,
        extension_data: Default::default(),
    };

    let doc_json = serde_json::to_string(&doc).map_err(|e| JsValue::from_str(&e.to_string()))?;

    // Write body file first
    crate::js_save_file(&crate::persistence::world_path(&normalized_path), &doc_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Register in world catalog
    with_world_catalog_mut(|cat| cat.register(catalog_entry))
        .map_err(|e| JsValue::from_str(&e.to_string()))?;

    // Set as active doc
    world_state::set_world_doc(doc);

    // Update project.json (awaited). On failure roll back the in-memory
    // registration so we don't publish a ghost. ADR-0019.
    if let Err(e) = update_project_metadata_for_world(&entry, "create").await {
        with_world_catalog_mut(|cat| {
            let _ = cat.unregister(world_id.as_str());
        });
        world_state::clear_world_doc();
        return Err(e);
    }

    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&format!("world created: {}", world_id.as_str()).into());

    // Return WorldSummary
    let summary = WorldSummary {
        id: world_id.clone(),
        world_id: world_id.as_str().to_string(),
        name: name.to_string(),
        layout_policy: LayoutPolicy::Free,
        levels: Vec::new(),
        links: Vec::new(),
        current_version: 1,
        updated_at: now,
    };
    serde_json::to_string(&summary).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Save the active World Document: body-first, then catalog update.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn save_world() -> Result<String, JsValue> {
    use crate::world_state::{with_world_catalog_mut, with_world_doc};
    use editor_protocol::WorldSummary;

    let doc_json = with_world_doc(|doc| {
        serde_json::to_string(doc).map_err(|e| JsValue::from_str(&e.to_string()))
    })?;

    // Get world id and path from the doc
    let (world_id, path, name, layout_policy, levels, links) = with_world_doc(|doc| {
        Ok::<_, JsValue>((
            doc.id.clone(),
            doc.name.clone(),
            doc.name.clone(),
            doc.layout_policy.clone(),
            doc.levels.clone(),
            doc.links.clone(),
        ))
    })?;

    // Step 1: Write body file first
    crate::js_save_file(&crate::persistence::world_path(&path), &doc_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Step 2: Bump version in world catalog
    let new_version = with_world_catalog_mut(|cat| {
        let current = cat
            .get(world_id.as_str())
            .ok_or_else(|| JsValue::from_str(&format!("World not found: {}", world_id.as_str())))?
            .current_version;
        let new_ver = current + 1;
        cat.update_version(world_id.as_str(), new_ver, &crate::time::JsSysClock::new())
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        Ok::<_, JsValue>(new_ver)
    })?;

    // Step 3: Update project.json
    let mut project = crate::asset_state::load_project_metadata().await?;
    if let Some(existing) = project
        .worlds
        .iter_mut()
        .find(|e| e.world_id.as_str() == world_id.as_str())
    {
        existing.current_version = new_version;
        existing.updated_at = crate::time::now_millis();
    }
    let project_json =
        serde_json::to_string(&project).map_err(|e| JsValue::from_str(&e.to_string()))?;
    crate::js_save_file(crate::persistence::PROJECT_FILE, &project_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&format!("world saved: {} v{}", world_id.as_str(), new_version).into());

    // Return WorldSummary
    let summary = WorldSummary {
        id: world_id.clone(),
        world_id: world_id.as_str().to_string(),
        name,
        layout_policy,
        levels,
        links,
        current_version: new_version,
        updated_at: crate::time::now_millis(),
    };
    serde_json::to_string(&summary).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Load a World Document by name into WORLD_DOC thread-local.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn load_world(name: &str) -> Result<String, JsValue> {
    use crate::world_state;
    use editor_model::world::WorldDocument;
    use editor_protocol::WorldSummary;

    let path = name.to_string();

    // Load body
    let body_json = crate::js_load_file(&crate::persistence::world_path(&path))
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    let doc: WorldDocument = serde_json::from_str(&body_json)
        .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;

    // Get catalog entry for version info
    let (current_version, updated_at) = {
        let entry = crate::world_state::with_world_catalog(|cat| cat.get(doc.id.as_str()).cloned())
            .ok_or_else(|| {
                JsValue::from_str(&format!("World not in catalog: {}", doc.id.as_str()))
            })?;
        (entry.current_version, entry.updated_at)
    };

    // Store in thread-local
    world_state::set_world_doc(doc.clone());

    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&format!("world loaded: {}", doc.id.as_str()).into());

    // Return WorldSummary
    let summary = WorldSummary {
        id: doc.id.clone(),
        world_id: doc.id.as_str().to_string(),
        name: doc.name,
        layout_policy: doc.layout_policy,
        levels: doc.levels,
        links: doc.links,
        current_version,
        updated_at,
    };
    serde_json::to_string(&summary).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Delete a World Document.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn delete_world(world_id: &str) -> Result<(), JsValue> {
    use crate::world_state::{self, with_world_catalog, with_world_catalog_mut};
    use editor_model::world::WorldCatalogEntry;

    // Get entry
    let entry = with_world_catalog(|cat| cat.get(world_id).cloned())
        .ok_or_else(|| JsValue::from_str(&format!("World not found: {}", world_id)))?;

    let path = entry.logical_path.clone();
    let current_version = entry.current_version;
    let created_at = entry.created_at;

    // Delete body file
    crate::js_delete_file(&crate::persistence::world_path(&path))
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Unregister from world catalog
    with_world_catalog_mut(|cat| cat.unregister(&entry.asset_id))
        .map_err(|e| JsValue::from_str(&e.to_string()))?;

    // Clear active doc if it matches
    if world_state::is_world_doc_set() {
        let current_id = crate::world_state::with_world_doc(|doc| doc.id.as_str().to_string());
        if current_id == world_id {
            world_state::clear_world_doc();
        }
    }

    // Build WorldCatalogEntry for project metadata update
    let world_entry = WorldCatalogEntry {
        world_id: editor_model::world::WorldId::new(world_id.to_string()),
        logical_path: path,
        current_version,
        updated_at: entry.updated_at,
        created_at,
    };

    // Update project.json — awaited so subsequent reads observe the removal.
    update_project_metadata_for_world(&world_entry, "delete").await?;

    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&format!("world deleted: {}", world_id).into());
    Ok(())
}

/// Update project.json with a modified worlds list.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn update_project_metadata_for_world(
    entry: &editor_model::world::WorldCatalogEntry,
    _operation: &str,
) -> Result<(), JsValue> {
    let mut project = crate::asset_state::load_project_metadata().await?;

    // Find and replace or add entry
    if let Some(existing) = project
        .worlds
        .iter_mut()
        .find(|e| e.world_id == entry.world_id)
    {
        *existing = entry.clone();
    } else {
        project.worlds.push(entry.clone());
    }

    let json = serde_json::to_string(&project).map_err(|e| JsValue::from_str(&e.to_string()))?;
    crate::js_save_file(crate::persistence::PROJECT_FILE, &json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;
    Ok(())
}
