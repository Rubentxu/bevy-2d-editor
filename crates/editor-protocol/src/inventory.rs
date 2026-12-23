//! Executable capability inventory (TASK-171).
//!
//! Single canonical enumeration of the editor's functional capabilities
//! and their adapters, derived from the existing sources of truth:
//! - the capability traits in [`crate::capabilities`] (SceneApi, ...)
//! - the frontend workspace catalog (`frontend/src/commands/catalog.ts`)
//! - the TASK-45 semantic command catalog
//!   (`frontend/src/commands/editorCommands.ts`)
//!
//! Status semantics:
//! - `available`: callable today through the listed adapter (a WASM
//!   export in editor-wasm/editor-bevy, or a wired frontend handler).
//!   The protocol traits themselves have no implementations yet; the
//!   adapters are the free functions / handlers listed per entry.
//! - `ui-only`: implemented only in the frontend UI layer; no
//!   editor-protocol operation backs it.
//! - `not-implemented`: declared in the canonical protocol but with no
//!   working adapter today (`adapter` is `"none"`).
//!
//! Consumers (CLI, SDK, MCP) must read this inventory instead of
//! re-deriving capability lists. [`inventory_json`] renders the
//! machine-consumable envelope; the committed `capabilities.json`
//! next to this crate's `Cargo.toml` is the golden copy checked by
//! the `capability_inventory` integration test.

/// Schema version of the capability inventory envelope.
pub const INVENTORY_VERSION: u32 = 1;

/// Availability of a capability through an adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CapabilityStatus {
    /// Callable today via the listed adapter.
    Available,
    /// Frontend UI layer only; no protocol operation backs it.
    UiOnly,
    /// Declared in the protocol; no working adapter today.
    NotImplemented,
}

/// One inventoried capability operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CapabilityEntry {
    /// Stable identifier, unique within the inventory.
    pub id: &'static str,
    /// Owning surface: a protocol trait name, or a frontend catalog.
    pub api: &'static str,
    /// Operation name within `api`.
    pub operation: &'static str,
    /// Availability through `adapter`.
    pub status: CapabilityStatus,
    /// Adapter crate/layer: `"editor-wasm"`, `"editor-bevy"`,
    /// `"editor-application"` (native scene CLI, TASK-172),
    /// `"frontend"`, or `"none"` when `status` is `not-implemented`.
    pub adapter: &'static str,
}

const fn proto(
    api: &'static str,
    operation: &'static str,
    status: CapabilityStatus,
    adapter: &'static str,
) -> CapabilityEntry {
    CapabilityEntry {
        id: operation,
        api,
        operation,
        status,
        adapter,
    }
}

/// All inventoried capabilities. Trait-operation `id`s are
/// `"<Trait>.<operation>"`; frontend ids are the catalog kinds.
pub const CAPABILITIES: &[CapabilityEntry] = &[
    // SceneApi — no direct adapter yet (scene edits flow through
    // change-set submission, not the typed trait).
    CapabilityEntry {
        id: "SceneApi.create_entity",
        api: "SceneApi",
        operation: "create_entity",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "SceneApi.delete_entity",
        api: "SceneApi",
        operation: "delete_entity",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "SceneApi.duplicate_entity",
        api: "SceneApi",
        operation: "duplicate_entity",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "SceneApi.set_field",
        api: "SceneApi",
        operation: "set_field",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "SceneApi.get_field",
        api: "SceneApi",
        operation: "get_field",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    // SceneAssetApi
    CapabilityEntry {
        id: "SceneAssetApi.place_instance",
        api: "SceneAssetApi",
        operation: "place_instance",
        status: CapabilityStatus::Available,
        adapter: "editor-bevy",
    },
    CapabilityEntry {
        id: "SceneAssetApi.replace_asset",
        api: "SceneAssetApi",
        operation: "replace_asset",
        status: CapabilityStatus::Available,
        adapter: "editor-bevy",
    },
    CapabilityEntry {
        id: "SceneAssetApi.validate_overrides",
        api: "SceneAssetApi",
        operation: "validate_overrides",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "SceneAssetApi.get_override_status",
        api: "SceneAssetApi",
        operation: "get_override_status",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    // WorldApi
    CapabilityEntry {
        id: "WorldApi.get_workspace",
        api: "WorldApi",
        operation: "get_workspace",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "WorldApi.add_level_to_world",
        api: "WorldApi",
        operation: "add_level_to_world",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "WorldApi.remove_level_from_world",
        api: "WorldApi",
        operation: "remove_level_from_world",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "WorldApi.connect_levels",
        api: "WorldApi",
        operation: "connect_levels",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "WorldApi.place_level",
        api: "WorldApi",
        operation: "place_level",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "WorldApi.set_layout_policy",
        api: "WorldApi",
        operation: "set_layout_policy",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "WorldApi.find_unreachable",
        api: "WorldApi",
        operation: "find_unreachable",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "WorldApi.layout_world_proposal",
        api: "WorldApi",
        operation: "layout_world_proposal",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "WorldApi.set_streaming_policy",
        api: "WorldApi",
        operation: "set_streaming_policy",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "WorldApi.validate_topology",
        api: "WorldApi",
        operation: "validate_topology",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    // LogicApi
    CapabilityEntry {
        id: "LogicApi.add_node",
        api: "LogicApi",
        operation: "add_node",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "LogicApi.connect_ports",
        api: "LogicApi",
        operation: "connect_ports",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "LogicApi.set_node_field",
        api: "LogicApi",
        operation: "set_node_field",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "LogicApi.delete_node",
        api: "LogicApi",
        operation: "delete_node",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    // RuntimeApi
    CapabilityEntry {
        id: "RuntimeApi.enter_play_mode",
        api: "RuntimeApi",
        operation: "enter_play_mode",
        status: CapabilityStatus::Available,
        adapter: "editor-wasm",
    },
    CapabilityEntry {
        id: "RuntimeApi.exit_play_mode",
        api: "RuntimeApi",
        operation: "exit_play_mode",
        status: CapabilityStatus::Available,
        adapter: "editor-wasm",
    },
    CapabilityEntry {
        id: "RuntimeApi.get_runtime_deltas",
        api: "RuntimeApi",
        operation: "get_runtime_deltas",
        status: CapabilityStatus::Available,
        adapter: "editor-wasm",
    },
    CapabilityEntry {
        id: "RuntimeApi.rebuild_preview_world",
        api: "RuntimeApi",
        operation: "rebuild_preview_world",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    // CodeApi
    CapabilityEntry {
        id: "CodeApi.create_source_file",
        api: "CodeApi",
        operation: "create_source_file",
        status: CapabilityStatus::Available,
        adapter: "editor-bevy",
    },
    CapabilityEntry {
        id: "CodeApi.write_source_file",
        api: "CodeApi",
        operation: "write_source_file",
        status: CapabilityStatus::Available,
        adapter: "editor-bevy",
    },
    // ValidationApi
    CapabilityEntry {
        id: "ValidationApi.get_validation_issues",
        api: "ValidationApi",
        operation: "get_validation_issues",
        status: CapabilityStatus::Available,
        adapter: "editor-bevy",
    },
    CapabilityEntry {
        id: "ValidationApi.get_resync_reports",
        api: "ValidationApi",
        operation: "get_resync_reports",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    CapabilityEntry {
        id: "ValidationApi.get_topology_issues",
        api: "ValidationApi",
        operation: "get_topology_issues",
        status: CapabilityStatus::NotImplemented,
        adapter: "none",
    },
    // ChangeApi
    CapabilityEntry {
        id: "ChangeApi.submit_pending_change_set",
        api: "ChangeApi",
        operation: "submit_pending_change_set",
        status: CapabilityStatus::Available,
        adapter: "editor-wasm",
    },
    CapabilityEntry {
        id: "ChangeApi.approve_change_set",
        api: "ChangeApi",
        operation: "approve_change_set",
        status: CapabilityStatus::Available,
        adapter: "editor-wasm",
    },
    CapabilityEntry {
        id: "ChangeApi.reject_change_set",
        api: "ChangeApi",
        operation: "reject_change_set",
        status: CapabilityStatus::Available,
        adapter: "editor-wasm",
    },
    CapabilityEntry {
        id: "ChangeApi.get_change_history",
        api: "ChangeApi",
        operation: "get_change_history",
        status: CapabilityStatus::Available,
        adapter: "editor-wasm",
    },
    // Native scene CLI (TASK-172): the filesystem `ProjectStore`
    // adapter in `editor-application` behind the `editor-scene-cli`
    // binary. These operations have no protocol trait; the CLI is
    // their adapter.
    proto(
        "editor-cli",
        "scene.create",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "scene.save",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "scene.open",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "scene.get",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "scene.list",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "capabilities.list",
        CapabilityStatus::Available,
        "editor-application",
    ),
    // Native MCP stdio server (TASK-176): the `editor-mcp-server`
    // binary in `editor-application` (rmcp) over the same filesystem
    // store and error codes as the scene CLI above. Ids are namespaced
    // because the bare operation names collide with `editor-cli` ids.
    CapabilityEntry {
        id: "editor-mcp.discover",
        api: "editor-mcp",
        operation: "discover",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
    },
    CapabilityEntry {
        id: "editor-mcp.describe",
        api: "editor-mcp",
        operation: "describe",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
    },
    CapabilityEntry {
        id: "editor-mcp.inspect",
        api: "editor-mcp",
        operation: "inspect",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
    },
    CapabilityEntry {
        id: "editor-mcp.scene.create",
        api: "editor-mcp",
        operation: "scene.create",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
    },
    CapabilityEntry {
        id: "editor-mcp.scene.get",
        api: "editor-mcp",
        operation: "scene.get",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
    },
    CapabilityEntry {
        id: "editor-mcp.scene.save",
        api: "editor-mcp",
        operation: "scene.save",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
    },
    CapabilityEntry {
        id: "editor-mcp.scene.list",
        api: "editor-mcp",
        operation: "scene.list",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
    },
    // Context lenses (TASK-181): pure projections over a
    // `SceneDocument` in `editor_protocol::lenses`, exposed through
    // the `lens.list` / `lens.query` MCP tools of the same server.
    CapabilityEntry {
        id: "editor-lens.list",
        api: "editor-lens",
        operation: "list",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
    },
    CapabilityEntry {
        id: "editor-lens.query",
        api: "editor-lens",
        operation: "query",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
    },
    // Native Code Mode runner (TASK-177): the `editor-code-mode`
    // binary in `editor-application` executes one composed JS
    // program in an isolated child against the MCP tools above
    // (allowlist, budgets, timeout, scrubbed environment). The
    // runner CLI is the adapter; there is no MCP tool for it.
    CapabilityEntry {
        id: "editor-codemode.run",
        api: "editor-codemode",
        operation: "run",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
    },
    // Frontend workspace catalog (catalog.ts): UI commands with no
    // protocol operation behind them.
    proto(
        "frontend-workspace",
        "editor.openConfirmDialog",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.openPromptDialog",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.openSaveSceneModal",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.openExportRustModal",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.openValidationCenter",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.closeModal",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.setEditorMode",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.selectEntity",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.setSelection",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.clearSelection",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.selectAll",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.markClean",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.markDirty",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.requestSceneSwitch",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.sceneCreate",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.sceneSwitch",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.sceneDelete",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.sceneRename",
        CapabilityStatus::UiOnly,
        "frontend",
    ),
    // Frontend test bridge (catalog.ts @test-bridge).
    proto(
        "frontend-workspace",
        "editor.dispatchCommand",
        CapabilityStatus::Available,
        "frontend",
    ),
    proto(
        "frontend-workspace",
        "editor.getSceneSnapshot",
        CapabilityStatus::Available,
        "frontend",
    ),
    // TASK-45 semantic editor commands (editorCommands.ts).
    proto(
        "frontend-editor-commands",
        "edit.delete",
        CapabilityStatus::Available,
        "frontend",
    ),
    proto(
        "frontend-editor-commands",
        "edit.undo",
        CapabilityStatus::Available,
        "frontend",
    ),
    proto(
        "frontend-editor-commands",
        "edit.redo",
        CapabilityStatus::Available,
        "frontend",
    ),
];

/// JSON envelope rendered by [`inventory_json`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct CapabilityInventoryFile {
    /// Envelope schema version ([`INVENTORY_VERSION`]).
    pub version: u32,
    /// Every inventoried capability.
    pub capabilities: &'static [CapabilityEntry],
}

/// The inventory as a versioned envelope.
pub const INVENTORY_FILE: CapabilityInventoryFile = CapabilityInventoryFile {
    version: INVENTORY_VERSION,
    capabilities: CAPABILITIES,
};

/// Render the machine-consumable inventory JSON (pretty-printed).
pub fn inventory_json() -> String {
    serde_json::to_string_pretty(&INVENTORY_FILE)
        .expect("static capability inventory always serializes")
}
