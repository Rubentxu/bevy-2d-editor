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

/// Schema version of the capability inventory envelope. v2 (TASK-187)
/// adds the derived [`CapabilityPassport`] list next to the v1
/// capability entries.
pub const INVENTORY_VERSION: u32 = 2;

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
    // TASK-192 authoring operations (`SceneService` in
    // `editor-application`, exposed by `editor-scene-cli` and the TS
    // SDK): semantic entity/component/instance mutations plus Scene
    // Asset create/import/list/open, asset-entity add, and tile
    // paint/erase. TASK-195 derives MCP tools and the Code Mode
    // allowlist for these from the passports below (WebMCP stays
    // out: B10 is a separate surface). GUI operations with no
    // service equivalent stay declared exceptions on their existing
    // entries: `SceneApi.duplicate_entity` (no processor command;
    // copy/paste is session state), `SceneAssetApi.replace_asset`
    // (override resync needs the session asset-body context),
    // override upsert/revert and asset-internal component edits
    // (no standalone inventory entries; GUI session flows).
    proto(
        "editor-cli",
        "scene.rename",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "entity.create",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "entity.rename",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "entity.delete",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "entity.get",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "entity.list",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "entity.reparent",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "component.add",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "component.remove",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "component.set_field",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "component.set_field_multiple",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "component.schemas",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "instance.place",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "instance.remove",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "asset.import",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "asset.create",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "asset.list",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "asset.open",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "asset.add_entity",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "asset.paint_tile",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "asset.erase_tile",
        CapabilityStatus::Available,
        "editor-application",
    ),

    // TASK-193 logic/animation authoring (`SceneService` logic and
    // animation operations, exposed by `editor-scene-cli` and the
    // TS SDK): Logic Graph bodies under `logic_graphs/` mutated via
    // the model's `LogicCommand` apply (inverses returned for undo
    // replay), entity `editor.LogicBinding` binds, and scene
    // animation clips with markers and Sprite2D assignment. As with
    // TASK-192, TASK-195 derives MCP/CodeMode exposure from the
    // passports. Declared exceptions: clip *transitions*
    // have no model representation (runtime switching is the
    // `actuator.set_animation` node), and the trait-level `LogicApi`
    // entries above stay not-implemented (no trait adapter).
    proto(
        "editor-cli",
        "logic.create",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "logic.open",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "logic.list",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "logic.node_types",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "logic.validate",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "logic.add_node",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "logic.remove_node",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "logic.set_node_field",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "logic.connect",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "logic.disconnect",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "logic.apply_command",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "logic.bind",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "logic.unbind",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "anim.clip_upsert",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "anim.clip_remove",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "anim.clip_rename",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "anim.clip_list",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "anim.marker_add",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "anim.marker_remove",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "anim.assign",
        CapabilityStatus::Available,
        "editor-application",
    ),
    // TASK-215 procedural-generator discovery (C09): read-only
    // list/describe over installed generator packages, served by
    // the shared scene-CLI dispatch (`generator-list` /
    // `generator-describe`), so CLI, the SDK persistent server's
    // CLI-parity transport and the derived MCP tools all carry
    // the same envelopes. Execution/publication stays a library
    // seam (C02 `RecipeRegistry` is session-local state with no
    // CLI/MCP persistence yet) and is not inventoried here.
    proto(
        "editor-cli",
        "generator.list",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "generator.describe",
        CapabilityStatus::Available,
        "editor-application",
    ),
    // TASK-238 rigging parity (R05): the shared semantic rig service
    // (`RigService` in `editor-application`, contract `RigOp` /
    // `RigOutcome` / `RigServiceError` in `editor-model`, TASK-236)
    // exposed through the native scene-CLI dispatch (`rig-*`
    // subcommands, guarded by the rig content revision) — so CLI,
    // the SDK persistent transport (same in-process dispatch), the
    // derived MCP tools and the Code Mode allowlist all execute the
    // one service. GUI parity is the WASM rig bridge
    // (`wasm_rig_studio`, TASK-236) over `RigServicePort`; it covers
    // every op below except the TASK-235 instance ops
    // (`rig.add_instance` / `rig.select_instance` /
    // `rig.set_instance_bone_rotation`), which have no bridge
    // handler yet (declared gap, no `Gui` surface). No `WebMcp`
    // surface: rig ops run on the native project store / rig bridge,
    // not the graphic-session dispatcher the derived WebMCP tools
    // execute through (same declared exception as logic/animation,
    // TASK-196). `rig.create` is the slug form
    // (`CreateFromTemplateSlug`, seed defaulting to 42 like the
    // bridge); the full-params `CreateFromTemplate` form stays a
    // service-level entry point with no CLI spelling.
    proto(
        "editor-cli",
        "rig.get",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "rig.create",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "rig.set_bone_rotation",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "rig.set_bone_translation",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "rig.set_ik_target",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "rig.set_vertex_weight",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "rig.set_active_skin",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "rig.generate_walk_clip",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "rig.set_active_clip",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "rig.edit_clip_rotation_key",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "rig.add_instance",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "rig.select_instance",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "rig.set_instance_bone_rotation",
        CapabilityStatus::Available,
        "editor-application",
    ),
    // TASK-247: semantic intent/selection contract. Resolution
    // is the pure `editor_model::semantic_selection` function;
    // the CLI spells it `selection-resolve`, and annotation
    // creation (ephemeral by contract — never persisted into
    // the project) is `selection-annotate`. No `WebMcp`
    // surface, same declared exception as the rig ops above;
    // the GUI reaches resolution through the
    // `SelectionServicePort` cell (browser execution NOT_RUN
    // in the headless inventory tests).
    proto(
        "editor-cli",
        "selection.resolve",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "selection.annotate",
        CapabilityStatus::Available,
        "editor-application",
    ),
    // TASK-248: transactional ChangeSet proposals (preview read,
    // apply write, reject discard; GUI approval keeps its
    // existing lane — no second apply path).
    proto(
        "editor-cli",
        "change_set.preview",
        CapabilityStatus::Available,
        "editor-application",
    ),
    // TASK-249: contextual discovery + composition plans over
    // the same passports (no parallel catalog).
    proto(
        "editor-cli",
        "discovery.query",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "change_set.apply",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "change_set.reject",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "discovery.plan",
        CapabilityStatus::Available,
        "editor-application",
    ),
    // TASK-255 local composition gallery (shared core in
    // `editor_application::gallery`): list/describe/preview are
    // reads; instantiate/remix write through the C09 registries
    // and the canonical scene bytes after a ready preview.
    proto(
        "editor-cli",
        "gallery.list",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "gallery.describe",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "gallery.preview",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "gallery.instantiate",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "gallery.remix",
        CapabilityStatus::Available,
        "editor-application",
    ),
    // TASK-256 playground workspace (shared core in
    // `editor_application::playground`): one composed flow over
    // discovery/experiments/ChangeSet/annotation/playtest, or a
    // workspace snapshot. Gui/WebMcp surfaces added by TASK-269
    // via the graphic lane (`playground_graphic` + WASM bridge)
    // over the same cores and flow JSON contract.
    proto(
        "editor-cli",
        "playground.run",
        CapabilityStatus::Available,
        "editor-application",
    ),
    proto(
        "editor-cli",
        "playground.snapshot",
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
    // Persistent SDK transport + programmable runtime (TASK-194):
    // the `editor-sdk-server` binary in `editor-application` speaks
    // newline-delimited JSON over stdio; `args` requests execute the
    // exact `editor-scene-cli` dispatch in-process (other `editor-cli`
    // entries above), and `runtime.*` methods drive a stateful
    // headless session over the shared gameplay runtime.
    CapabilityEntry {
        id: "editor-sdk.persistent-transport",
        api: "editor-sdk",
        operation: "persistent-transport",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
    },
    CapabilityEntry {
        id: "editor-sdk.runtime-session",
        api: "editor-sdk",
        operation: "runtime-session",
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
    // Playtest copilot (TASK-254): replay verification and
    // first-divergence inspection over the shared
    // `gameplay-runtime` replay core, exposed through the
    // `editor-playtest-cli` binary, the persistent SDK server
    // (`playtest.*` methods) and the MCP `playtest.*` tools.
    // Correction proposals are staged PendingChangeSets only —
    // never applied by these surfaces.
    CapabilityEntry {
        id: "editor-playtest.verify",
        api: "editor-playtest",
        operation: "verify",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
    },
    CapabilityEntry {
        id: "editor-playtest.inspect",
        api: "editor-playtest",
        operation: "inspect",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
    },
    CapabilityEntry {
        id: "editor-playtest.propose_correction",
        api: "editor-playtest",
        operation: "propose_correction",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
    },
    // Native Code Mode runner (TASK-177; TASK-189: real
    // OpenSandbox provider, fail-closed): the `editor-code-mode`
    // binary in `editor-application` executes one composed JS
    // program INSIDE an OpenSandbox sandbox against the MCP
    // tools above (allowlist, budgets, timeout, deny-all egress,
    // host/provider credentials kept out). Without a configured,
    // reachable provider the run is rejected
    // (`provider_unavailable`) and nothing executes — there is
    // no host execution path any more. The runner CLI is the
    // adapter; there is no MCP tool for it. Local deployment:
    // docs/code-mode-opensandbox.md.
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
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CapabilityInventoryFile {
    /// Envelope schema version ([`INVENTORY_VERSION`]).
    pub version: u32,
    /// Every inventoried capability.
    pub capabilities: &'static [CapabilityEntry],
    /// Derived TASK-187 passports, one per capability, same order.
    pub passports: Vec<CapabilityPassport>,
}

/// The inventory as a versioned envelope.
pub fn inventory_file() -> CapabilityInventoryFile {
    CapabilityInventoryFile {
        version: INVENTORY_VERSION,
        capabilities: CAPABILITIES,
        passports: passports(),
    }
}

/// Render the machine-consumable inventory JSON (pretty-printed).
pub fn inventory_json() -> String {
    serde_json::to_string_pretty(&inventory_file())
        .expect("static capability inventory always serializes")
}

// ─────────────────────────────────────────────────────────────────────────────
// Capability Passport (TASK-187, proposal B01)
// ─────────────────────────────────────────────────────────────────────────────
//
// Per capability: contract, effect, required permission, applicable
// surfaces, explicit context exception, and the four separate
// predicates declared / implemented / authorized / verified. Every
// field is *derived* from the inventory entry above (api, operation,
// status, adapter) by [`passport_for`] — no hand-edited booleans.
// Derivation sources:
// - contract: trait signatures in `capabilities.rs` for trait ops;
//   the registered entry point (CLI subcommand / MCP tool / frontend
//   catalog kind) for the rest.
// - effect: trait receiver (`&self` = read, `&mut self` = write) and
//   the native filesystem surfaces for external writes.
// - surfaces: the same classification the parity-matrix generator
//   encodes (TASK-185); the generator cross-checks against it.
// - implemented: `status != not-implemented`.
// - authorized: implemented AND at least one applicable surface
//   exposes the operation under that surface's permission model.
// - verified: implemented AND exercised by a contract test — the
//   stub dispatch in this crate's tests for trait ops, the
//   `editor-application` binary tests for native CLI/MCP/lens/
//   code-mode ops. Frontend ops are not verified here (their tests
//   live in the frontend suite, outside this crate's gate).

/// Side-effect class of a capability operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CapabilityEffect {
    /// Reads state; mutates nothing.
    Read,
    /// Mutates editor/session state.
    Write,
    /// Writes outside the process (native project filesystem).
    ExternalWrite,
}

/// Public surface a capability can be reached through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CapabilitySurface {
    Gui,
    Cli,
    Sdk,
    Mcp,
    WebMcp,
    CodeMode,
}

/// Derived contract passport for one inventory capability (TASK-187).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CapabilityPassport {
    /// Inventory id ([`CapabilityEntry::id`]).
    pub id: &'static str,
    /// Contract source: trait signature for trait ops, registered
    /// entry point (`editor-scene-cli scene.create`, MCP tool name,
    /// frontend catalog kind) otherwise.
    pub contract: &'static str,
    /// Side-effect class.
    pub effect: CapabilityEffect,
    /// Permission an authorizing surface must hold.
    pub required_permission: &'static str,
    /// Surfaces with an applicable adapter for this operation.
    pub surfaces: &'static [CapabilitySurface],
    /// Explicit, justified context exception when the operation has
    /// no applicable surface (or is live only off-trait); `None`
    /// otherwise. The gate fails when this is missing where required.
    pub exception: Option<&'static str>,
    /// Declared in the canonical inventory.
    pub declared: bool,
    /// A working adapter backs the operation somewhere.
    pub implemented: bool,
    /// Implemented AND exposed on at least one applicable surface.
    pub authorized: bool,
    /// Implemented AND exercised by a contract test (see module note).
    pub verified: bool,
}

const TRAIT_APIS: &[&str] = &[
    "SceneApi",
    "SceneAssetApi",
    "WorldApi",
    "LogicApi",
    "RuntimeApi",
    "CodeApi",
    "ValidationApi",
    "ChangeApi",
];

fn is_trait_api_name(api: &str) -> bool {
    TRAIT_APIS.contains(&api)
}

/// Trait-signature contract for trait ops; `None` for non-trait ops.
fn trait_contract(api: &str, operation: &str) -> Option<&'static str> {
    Some(match (api, operation) {
        ("SceneApi", "create_entity") => {
            "SceneApi.create_entity() -> Result<StableId, DispatchError>"
        }
        ("SceneApi", "delete_entity") => "SceneApi.delete_entity() -> Result<(), DispatchError>",
        ("SceneApi", "duplicate_entity") => {
            "SceneApi.duplicate_entity() -> Result<StableId, DispatchError>"
        }
        ("SceneApi", "set_field") => "SceneApi.set_field() -> Result<(), DispatchError>",
        ("SceneApi", "get_field") => {
            "SceneApi.get_field() -> Result<serde_json::Value, DispatchError>"
        }
        ("SceneAssetApi", "place_instance") => {
            "SceneAssetApi.place_instance() -> Result<StableId, DispatchError>"
        }
        ("SceneAssetApi", "replace_asset") => {
            "SceneAssetApi.replace_asset() -> Result<(), DispatchError>"
        }
        ("SceneAssetApi", "validate_overrides") => {
            "SceneAssetApi.validate_overrides() -> Result<ValidationReport, DispatchError>"
        }
        ("SceneAssetApi", "get_override_status") => {
            "SceneAssetApi.get_override_status() -> Result<OverrideStatus, DispatchError>"
        }
        ("WorldApi", "get_workspace") => {
            "WorldApi.get_workspace() -> Result<WorldSummary, DispatchError>"
        }
        ("WorldApi", "add_level_to_world") => {
            "WorldApi.add_level_to_world() -> Result<String, DispatchError>"
        }
        ("WorldApi", "remove_level_from_world") => {
            "WorldApi.remove_level_from_world() -> Result<(), DispatchError>"
        }
        ("WorldApi", "connect_levels") => {
            "WorldApi.connect_levels() -> Result<String, DispatchError>"
        }
        ("WorldApi", "place_level") => "WorldApi.place_level() -> Result<(), DispatchError>",
        ("WorldApi", "set_layout_policy") => {
            "WorldApi.set_layout_policy() -> Result<(), DispatchError>"
        }
        ("WorldApi", "find_unreachable") => {
            "WorldApi.find_unreachable() -> Result<Vec<String>, DispatchError>"
        }
        ("WorldApi", "layout_world_proposal") => {
            "WorldApi.layout_world_proposal() -> Result<Vec<[f32; 2]>, DispatchError>"
        }
        ("WorldApi", "set_streaming_policy") => {
            "WorldApi.set_streaming_policy() -> Result<(), DispatchError>"
        }
        ("WorldApi", "validate_topology") => {
            "WorldApi.validate_topology() -> Result<Vec<TopologyIssue>, DispatchError>"
        }
        ("LogicApi", "add_node") => "LogicApi.add_node() -> Result<StableId, DispatchError>",
        ("LogicApi", "connect_ports") => "LogicApi.connect_ports() -> Result<(), DispatchError>",
        ("LogicApi", "set_node_field") => "LogicApi.set_node_field() -> Result<(), DispatchError>",
        ("LogicApi", "delete_node") => "LogicApi.delete_node() -> Result<(), DispatchError>",
        ("RuntimeApi", "enter_play_mode") => {
            "RuntimeApi.enter_play_mode() -> Result<(), DispatchError>"
        }
        ("RuntimeApi", "exit_play_mode") => {
            "RuntimeApi.exit_play_mode() -> Result<(), DispatchError>"
        }
        ("RuntimeApi", "get_runtime_deltas") => {
            "RuntimeApi.get_runtime_deltas() -> Result<Vec<RuntimeDelta>, DispatchError>"
        }
        ("RuntimeApi", "rebuild_preview_world") => {
            "RuntimeApi.rebuild_preview_world() -> Result<RebuildReport, DispatchError>"
        }
        ("CodeApi", "create_source_file") => {
            "CodeApi.create_source_file() -> Result<(), DispatchError>"
        }
        ("CodeApi", "write_source_file") => {
            "CodeApi.write_source_file() -> Result<(), DispatchError>"
        }
        ("ValidationApi", "get_validation_issues") => {
            "ValidationApi.get_validation_issues() -> Result<ValidationReport, DispatchError>"
        }
        ("ValidationApi", "get_resync_reports") => {
            "ValidationApi.get_resync_reports() -> Result<Vec<ResyncReport>, DispatchError>"
        }
        ("ValidationApi", "get_topology_issues") => {
            "ValidationApi.get_topology_issues() -> Result<Vec<TopologyIssue>, DispatchError>"
        }
        ("ChangeApi", "submit_pending_change_set") => {
            "ChangeApi.submit_pending_change_set() -> Result<ChangeSetSummary, DispatchError>"
        }
        ("ChangeApi", "approve_change_set") => {
            "ChangeApi.approve_change_set() -> Result<ApplyReceipt, DispatchError>"
        }
        ("ChangeApi", "reject_change_set") => {
            "ChangeApi.reject_change_set() -> Result<(), DispatchError>"
        }
        ("ChangeApi", "get_change_history") => {
            "ChangeApi.get_change_history() -> Result<Vec<ChangeSetSummary>, DispatchError>"
        }
        _ => return None,
    })
}

fn non_trait_contract(entry: &CapabilityEntry) -> &'static str {
    match entry.api {
        "editor-cli" => match entry.id {
            "scene.create" => "editor-scene-cli create",
            "scene.save" => "editor-scene-cli save",
            "scene.open" => "editor-scene-cli open",
            "scene.get" => "editor-scene-cli get",
            "scene.list" => "editor-scene-cli list",
            "capabilities.list" => "editor-scene-cli capabilities.list",
            "scene.rename" => "editor-scene-cli scene-rename",
            "entity.create" => "editor-scene-cli entity-create",
            "entity.rename" => "editor-scene-cli entity-rename",
            "entity.delete" => "editor-scene-cli entity-delete",
            "entity.get" => "editor-scene-cli entity-get",
            "entity.list" => "editor-scene-cli entity-list",
            "entity.reparent" => "editor-scene-cli entity-reparent",
            "component.add" => "editor-scene-cli component-add",
            "component.remove" => "editor-scene-cli component-remove",
            "component.set_field" => "editor-scene-cli component-set-field",
            "component.set_field_multiple" => "editor-scene-cli component-set-field-multiple",
            "component.schemas" => "editor-scene-cli schemas-list",
            "instance.place" => "editor-scene-cli instance-place",
            "instance.remove" => "editor-scene-cli instance-remove",
            "asset.import" => "editor-scene-cli asset-import",
            "asset.create" => "editor-scene-cli asset-create",
            "asset.list" => "editor-scene-cli asset-list",
            "asset.open" => "editor-scene-cli asset-open",
            "asset.add_entity" => "editor-scene-cli asset-add-entity",
            "asset.paint_tile" => "editor-scene-cli asset-paint-tile",
            "asset.erase_tile" => "editor-scene-cli asset-erase-tile",
            "logic.create" => "editor-scene-cli logic-create",
            "logic.open" => "editor-scene-cli logic-open",
            "logic.list" => "editor-scene-cli logic-list",
            "logic.node_types" => "editor-scene-cli logic-node-types",
            "logic.validate" => "editor-scene-cli logic-validate",
            "logic.add_node" => "editor-scene-cli logic-add-node",
            "logic.remove_node" => "editor-scene-cli logic-remove-node",
            "logic.set_node_field" => "editor-scene-cli logic-set-node-field",
            "logic.connect" => "editor-scene-cli logic-connect",
            "logic.disconnect" => "editor-scene-cli logic-disconnect",
            "logic.apply_command" => "editor-scene-cli logic-apply",
            "logic.bind" => "editor-scene-cli logic-bind",
            "logic.unbind" => "editor-scene-cli logic-unbind",
            "anim.clip_upsert" => "editor-scene-cli anim-clip-upsert",
            "anim.clip_remove" => "editor-scene-cli anim-clip-remove",
            "anim.clip_rename" => "editor-scene-cli anim-clip-rename",
            "anim.clip_list" => "editor-scene-cli anim-clip-list",
            "anim.marker_add" => "editor-scene-cli anim-marker-add",
            "anim.marker_remove" => "editor-scene-cli anim-marker-remove",
            "anim.assign" => "editor-scene-cli anim-assign",
            "generator.list" => "editor-scene-cli generator-list",
            "generator.describe" => "editor-scene-cli generator-describe",
            // TASK-238 rigging (RigService contract in editor-model):
            // `rig.create` is the slug form; the full-params create
            // has no CLI spelling (service-level only).
            "rig.get" => "editor-scene-cli rig-get",
            "rig.create" => "RigOp::CreateFromTemplateSlug via editor-scene-cli rig-create",
            "rig.set_bone_rotation" => {
                "RigOp::SetBoneRotation via editor-scene-cli rig-set-bone-rotation"
            }
            "rig.set_bone_translation" => {
                "RigOp::SetBoneTranslation via editor-scene-cli rig-set-bone-translation"
            }
            "rig.set_ik_target" => "RigOp::SetIkTarget via editor-scene-cli rig-set-ik-target",
            "rig.set_vertex_weight" => {
                "RigOp::SetVertexWeight via editor-scene-cli rig-set-vertex-weight"
            }
            "rig.set_active_skin" => {
                "RigOp::SetActiveSkin via editor-scene-cli rig-set-active-skin"
            }
            "rig.generate_walk_clip" => {
                "RigOp::GenerateWalkClip via editor-scene-cli rig-generate-walk-clip"
            }
            "rig.set_active_clip" => {
                "RigOp::SetActiveClip via editor-scene-cli rig-set-active-clip"
            }
            "rig.edit_clip_rotation_key" => {
                "RigOp::EditClipRotationKey via editor-scene-cli rig-edit-clip-rotation-key"
            }
            "rig.add_instance" => "RigOp::AddInstance via editor-scene-cli rig-add-instance",
            "rig.select_instance" => {
                "RigOp::SelectInstance via editor-scene-cli rig-select-instance"
            }
            "rig.set_instance_bone_rotation" => {
                "RigOp::SetInstanceBoneRotation via editor-scene-cli rig-set-instance-bone-rotation"
            }
            // TASK-249 discovery/plan (shared core in
            // `editor_application::discovery`).
            "discovery.query" => "editor-scene-cli discovery-query",
            "discovery.plan" => "editor-scene-cli discovery-plan",
            // TASK-255 gallery (shared core in
            // `editor_application::gallery`).
            "gallery.list" => "editor-scene-cli gallery-list",
            "gallery.describe" => "editor-scene-cli gallery-describe",
            "gallery.preview" => "editor-scene-cli gallery-preview",
            "gallery.instantiate" => "editor-scene-cli gallery-instantiate",
            "gallery.remix" => "editor-scene-cli gallery-remix",
            // TASK-256 playground (shared core in
            // `editor_application::playground`).
            "playground.run" => "editor-scene-cli playground-run",
            "playground.snapshot" => "editor-scene-cli playground-snapshot",
            _ => "editor-scene-cli subcommand",
        },
        "editor-mcp" => match entry.operation {
            "discover" => "MCP tool discover",
            "describe" => "MCP tool describe",
            "inspect" => "MCP tool inspect",
            "scene.create" => "MCP tool scene.create",
            "scene.get" => "MCP tool scene.get",
            "scene.save" => "MCP tool scene.save",
            "scene.list" => "MCP tool scene.list",
            _ => "MCP tool",
        },
        "editor-lens" => match entry.operation {
            "list" => "MCP tool lens.list",
            "query" => "MCP tool lens.query",
            _ => "MCP lens tool",
        },
        // TASK-254 playtest (shared core in `editor_application::playtest`).
        "editor-playtest" => match entry.operation {
            "verify" => "editor-playtest-cli verify / SDK playtest.verify / MCP tool playtest.verify",
            "inspect" => {
                "editor-playtest-cli inspect|render-window / SDK playtest.inspect / MCP tool playtest.inspect"
            }
            "propose_correction" => {
                "editor-playtest-cli propose-correction / SDK playtest.propose_correction / MCP tool playtest.propose_correction"
            }
            _ => "playtest operation",
        },
        "editor-codemode" => "editor-code-mode run",
        "frontend-workspace" => "frontend workspace catalog command",
        "frontend-editor-commands" => "TASK-45 semantic editor command",
        _ => "registered entry point",
    }
}

fn effect_of(entry: &CapabilityEntry) -> CapabilityEffect {
    if entry.api == "editor-codemode" || entry.operation == "run" && entry.api == "editor-codemode"
    {
        return CapabilityEffect::ExternalWrite;
    }
    // TASK-254: replay playback/inspection are reads over the
    // supplied replay document; only the correction proposal
    // stages a write (a PendingChangeSet — applied elsewhere,
    // with authorization, never here).
    if entry.api == "editor-playtest" && matches!(entry.operation, "verify" | "inspect") {
        return CapabilityEffect::Read;
    }
    if (entry.api == "editor-cli" || entry.api == "editor-mcp")
        && matches!(entry.operation, "scene.create" | "scene.save")
    {
        return CapabilityEffect::ExternalWrite;
    }
    // TASK-192 native authoring mutations write the project
    // filesystem through the shared service (single operations,
    // guarded writes), like scene.create/scene.save.
    if entry.api == "editor-cli"
        && matches!(
            entry.operation,
            "scene.rename"
                | "entity.create"
                | "entity.rename"
                | "entity.delete"
                | "entity.reparent"
                | "component.add"
                | "component.remove"
                | "component.set_field"
                | "component.set_field_multiple"
                | "instance.place"
                | "instance.remove"
                | "asset.import"
                | "asset.create"
                | "asset.add_entity"
                | "asset.paint_tile"
                | "asset.erase_tile"
                | "logic.create"
                | "logic.add_node"
                | "logic.remove_node"
                | "logic.set_node_field"
                | "logic.connect"
                | "logic.disconnect"
                | "logic.apply_command"
                | "logic.bind"
                | "logic.unbind"
                | "anim.clip_upsert"
                | "anim.clip_remove"
                | "anim.clip_rename"
                | "anim.marker_add"
                | "anim.marker_remove"
                | "anim.assign"
                // TASK-238: rig mutations write the project
                // filesystem through the shared rig service
                // (rig-revision-guarded), like the authoring ops.
                | "rig.create"
                | "rig.set_bone_rotation"
                | "rig.set_bone_translation"
                | "rig.set_ik_target"
                | "rig.set_vertex_weight"
                | "rig.set_active_skin"
                | "rig.generate_walk_clip"
                | "rig.set_active_clip"
                | "rig.edit_clip_rotation_key"
                | "rig.add_instance"
                | "rig.select_instance"
                | "rig.set_instance_bone_rotation"
        )
    {
        return CapabilityEffect::ExternalWrite;
    }
    // `&self` trait reads plus the bounded native/frontend reads.
    if entry.operation.starts_with("get_")
        || matches!(
            entry.operation,
            "validate_overrides"
                | "find_unreachable"
                | "layout_world_proposal"
                | "validate_topology"
                | "scene.get"
                | "scene.list"
                | "scene.open"
                | "entity.get"
                | "entity.list"
                | "component.schemas"
                | "asset.list"
                | "asset.open"
                | "capabilities.list"
                | "logic.open"
                | "logic.list"
                | "logic.node_types"
                | "logic.validate"
                | "anim.clip_list"
                | "generator.list"
                | "generator.describe"
                | "rig.get"
                // TASK-247: selection resolution is a pure read
                // of the parsed document/catalog, and annotation
                // creation is ephemeral service state — neither
                // writes the project (the annotation contract
                // forbids a persist path), so both classify as
                // project reads.
                | "selection.resolve"
                | "selection.annotate"
                // TASK-248: preview/reject are reads; only apply writes.
                | "change_set.preview"
                | "change_set.reject"
                // TASK-249: discovery/plan validation are reads.
                | "discovery.query"
                | "discovery.plan"
                // TASK-255: gallery list/describe/preview are reads;
                // only instantiate/remix write.
                | "gallery.list"
                | "gallery.describe"
                | "gallery.preview"
                // TASK-256: playground snapshot is a read; only
                // the composed run writes (through its steps'
                // own gated lanes).
                | "playground.snapshot"
                | "discover"
                | "describe"
                | "inspect"
                | "list"
                | "query"
                | "editor.getSceneSnapshot"
        )
    {
        return CapabilityEffect::Read;
    }
    CapabilityEffect::Write
}

fn required_permission_of(entry: &CapabilityEntry, effect: CapabilityEffect) -> &'static str {
    match effect {
        CapabilityEffect::Read => "project.read",
        CapabilityEffect::ExternalWrite => "project.external-write",
        CapabilityEffect::Write => {
            if entry.api.starts_with("frontend") {
                "session.write"
            } else {
                "project.write"
            }
        }
    }
}

fn surfaces_of(entry: &CapabilityEntry) -> &'static [CapabilitySurface] {
    use CapabilitySurface::*;
    match entry.api {
        "editor-mcp" => match entry.operation {
            "discover" | "describe" | "inspect" => &[Mcp, WebMcp, CodeMode],
            // GUI reaches the equivalent operation through the
            // browser web store (ui-only cell in the parity matrix).
            "scene.get" => &[Gui, Cli, Sdk, Mcp, WebMcp, CodeMode],
            _ => &[Gui, Cli, Sdk, Mcp, CodeMode],
        },
        "editor-lens" => &[Mcp, CodeMode],
        // TASK-254 playtest: native CLI/SDK/MCP surfaces over the
        // shared replay core. No Gui (replay scrub viewer NOT_RUN)
        // and no WebMcp (native Bevy playback, not a browser
        // session op) — declared context exceptions.
        "editor-playtest" => &[Cli, Sdk, Mcp, CodeMode],
        "editor-codemode" => &[CodeMode],
        // TASK-194 persistent SDK transport + runtime session: the
        // SDK surface only. MCP/CodeMode not-applicable reasons are
        // declared per entry in `exception_of` (TASK-195).
        "editor-sdk" => &[Sdk],
        "editor-cli" => match entry.id {
            "scene.open" => &[Gui, Cli, Sdk],
            "scene.get" => &[Gui, Cli, Sdk, Mcp, WebMcp, CodeMode],
            "capabilities.list" => &[Cli, Sdk, Mcp, WebMcp, CodeMode],
            // TASK-196 WebMCP session ops: executable on the open
            // graphic session through the scene dispatcher
            // (`EditorGateway.dispatchCommand`, TASK-180 pattern) —
            // entity/component authoring plus schema listing (the
            // bridge `list_schemas` read). Registered in the browser
            // from these passports (see `derived_webmcp_tools`).
            "entity.create"
            | "entity.rename"
            | "entity.delete"
            | "entity.get"
            | "entity.list"
            | "entity.reparent"
            | "component.add"
            | "component.remove"
            | "component.set_field"
            | "component.set_field_multiple"
            | "component.schemas" => &[Gui, Cli, Sdk, Mcp, WebMcp, CodeMode],
            // TASK-192 authoring ops: GUI (dispatcher parity), CLI,
            // TS SDK, and — since TASK-195 — MCP stdio tools plus
            // the Code Mode bridge allowlist, both derived from
            // these passports. No WebMcp surface (TASK-196 declared
            // exceptions): `scene.rename` renames the native scene
            // document (no session command); instance/asset ops run
            // on the asset workspace bridge and logic/animation ops
            // on their own bridges — none ride the scene dispatcher
            // the WebMCP session tools execute through. Agents reach
            // them over MCP/Code Mode.
            "scene.rename"
            | "instance.place"
            | "instance.remove"
            | "asset.import"
            | "asset.create"
            | "asset.list"
            | "asset.open"
            | "asset.add_entity"
            | "asset.paint_tile"
            | "asset.erase_tile"
            // TASK-193 logic/animation ops: GUI (processor parity),
            // CLI, TS SDK, and — since TASK-195 — MCP/CodeMode as
            // for the TASK-192 ops above.
            | "logic.create"
            | "logic.open"
            | "logic.list"
            | "logic.node_types"
            | "logic.validate"
            | "logic.add_node"
            | "logic.remove_node"
            | "logic.set_node_field"
            | "logic.connect"
            | "logic.disconnect"
            | "logic.apply_command"
            | "logic.bind"
            | "logic.unbind"
            | "anim.clip_upsert"
            | "anim.clip_remove"
            | "anim.clip_rename"
            | "anim.clip_list"
            | "anim.marker_add"
            | "anim.marker_remove"
            | "anim.assign" => &[Gui, Cli, Sdk, Mcp, CodeMode],
            // TASK-215 generator discovery: CLI + SDK (shared
            // dispatch) + derived MCP/CodeMode tools. No Gui
            // surface yet (no GUI session seam for generators)
            // and no WebMcp (browser registry is scene-session
            // ops only) — both declared NOT_RUN for this slice.
            "generator.list" | "generator.describe" => &[Cli, Sdk, Mcp, CodeMode],
            // TASK-238 rigging: GUI parity through the WASM rig
            // bridge (TASK-236, `RigServicePort`) for the ops the
            // bridge exposes; the TASK-235 instance ops have no
            // bridge handler yet and carry no `Gui` surface.
            // CLI/SDK/MCP/CodeMode execute the same `RigService`
            // through the scene-CLI dispatch. No `WebMcp` surface
            // (native-store ops, not graphic-session dispatcher ops;
            // declared exception like logic/animation in TASK-196).
            "rig.get"
            | "rig.create"
            | "rig.set_bone_rotation"
            | "rig.set_bone_translation"
            | "rig.set_ik_target"
            | "rig.set_vertex_weight"
            | "rig.set_active_skin"
            | "rig.generate_walk_clip"
            | "rig.set_active_clip"
            | "rig.edit_clip_rotation_key" => &[Gui, Cli, Sdk, Mcp, CodeMode],
            "rig.add_instance" | "rig.select_instance" | "rig.set_instance_bone_rotation" =>
                &[Cli, Sdk, Mcp, CodeMode],
            // TASK-247 selection ops: CLI/SDK execute the pure
            // model resolution through the scene-CLI dispatch.
            // No `Gui` surface yet: the GUI reaches resolution
            // through the `SelectionServicePort` cell, but no
            // browser bridge handler is wired (NOT_RUN, like the
            // TASK-235 rig instance ops above). No `WebMcp`
            // (native-store reads, not graphic-session ops).
            // TASK-271 audit: no `Mcp`/`CodeMode` surface either —
            // `editor-mcp-server` wires no native/generic handler
            // for these ops, so the derived tools/list advertised
            // dead tools that answered `unknown tool`. The
            // passport exception declares MCP/CodeMode
            // not-applicable until a handler exists.
            "selection.resolve" | "selection.annotate" => &[Cli, Sdk],
            // TASK-248 ChangeSet ops via scene-CLI dispatch (no
            // Gui/WebMcp yet; GUI approval keeps its existing
            // lane). MCP/CodeMode NOT_RUN for the same TASK-271
            // reason as the selection ops above: no handler is
            // wired in `editor-mcp-server`.
            "change_set.preview" | "change_set.apply" | "change_set.reject" => &[Cli, Sdk],
            // TASK-249 discovery/plan via the same dispatch
            // core (no Gui/WebMcp yet).
            "discovery.query" | "discovery.plan" => &[Cli, Sdk, Mcp, CodeMode],
            // TASK-255 gallery via the same dispatch core. No Gui
            // surface yet: no browser bridge handler is wired for
            // the gallery (NOT_RUN, like TASK-249 discovery). No
            // WebMcp (native-store ops, not graphic-session
            // dispatcher ops).
            "gallery.list"
            | "gallery.describe"
            | "gallery.preview"
            | "gallery.instantiate"
            | "gallery.remix" => &[Cli, Sdk, Mcp, CodeMode],
            // TASK-256 playground via the same dispatch core;
            // TASK-269 adds the graphic lane: Gui (Playground
            // panel over the WASM bridge) and WebMcp (session
            // tools over the same bridge) run the identical
            // flow/snapshot contract against the open document
            // (`GraphicPlaygroundSession`, same shared cores).
            "playground.run" | "playground.snapshot" => {
                &[Gui, Cli, Sdk, Mcp, WebMcp, CodeMode]
            }
            _ => &[Gui, Cli, Sdk, Mcp, CodeMode],
        },
        "frontend-workspace" | "frontend-editor-commands" => {
            if entry.id == "edit.undo" {
                &[Gui, WebMcp]
            } else {
                &[Gui]
            }
        }
        api if is_trait_api_name(api) => {
            if entry.status == CapabilityStatus::Available {
                &[Gui]
            } else if entry.id == "SceneApi.set_field" {
                // GUI via change-set flow (ui-only) plus live on
                // WebMCP as scene.set_component_field (TASK-180).
                &[Gui, WebMcp]
            } else if entry.api == "SceneApi" {
                // Entity editing exists in the GUI through the
                // change-set/dispatcher flow, not the typed trait.
                &[Gui]
            } else {
                &[]
            }
        }
        _ => &[],
    }
}

fn exception_of(entry: &CapabilityEntry, surfaces: &[CapabilitySurface]) -> Option<&'static str> {
    // TASK-195: surface-specific not-applicable declarations. The
    // `MCP/CodeMode not applicable:` prefix is the machine-readable
    // marker the MCP/Code Mode derivations (and their parity tests)
    // use to exclude an implemented, otherwise applicable entry.
    if entry.id == "scene.open" {
        return Some(
            "MCP/CodeMode not applicable: open returns the full scene document; \
             MCP/CodeMode responses stay bounded (TASK-176) — compose \
             scene.get/inspect with entity.get instead",
        );
    }
    // TASK-271 audit: selection/ChangeSet ops execute on the
    // native dispatch (CLI/SDK) but `editor-mcp-server` wires no
    // handler for them, so MCP/CodeMode must not advertise them.
    if matches!(
        entry.id,
        "selection.resolve"
            | "selection.annotate"
            | "change_set.preview"
            | "change_set.apply"
            | "change_set.reject"
    ) {
        return Some(
            "MCP/CodeMode not applicable: no MCP handler is wired for this op \
             in editor-mcp-server (TASK-271 audit); CLI and the SDK persistent \
             transport execute the shared scene-CLI dispatch",
        );
    }
    if entry.api == "editor-sdk" {
        return Some(match entry.operation {
            "runtime-session" => {
                "MCP/CodeMode not applicable: stateful runtime session on the \
                 persistent SDK transport (TASK-194); MCP tools are stateless \
                 operations over the project store"
            }
            _ => {
                "MCP/CodeMode not applicable: this entry is the persistent SDK \
                 transport itself (TASK-194); MCP serves the same operations as tools"
            }
        });
    }
    let implemented = entry.status != CapabilityStatus::NotImplemented;
    if surfaces.is_empty() {
        return Some(match entry.api {
            "SceneApi" => {
                "entity editing exists in the GUI through the change-set/dispatcher flow; \
                 the typed SceneApi trait has no working adapter on any surface yet"
            }
            api if is_trait_api_name(api) => {
                "declared in the editor-protocol trait; no working adapter on any surface (adapter work is out of TASK-187 scope)"
            }
            _ => "no applicable surface adapter; explicit context exception",
        });
    }
    if !implemented {
        return Some(match entry.id {
            "SceneApi.set_field" => {
                "implemented live on WebMCP as component.set_field (TASK-196 catalog-derived tools); the typed trait adapter is still pending"
            }
            _ => {
                "entity editing exists in the GUI through the change-set/dispatcher flow; the typed SceneApi trait has no working adapter yet"
            }
        });
    }
    if entry.status == CapabilityStatus::UiOnly {
        return Some(
            "frontend-only by design: widget/session state with no protocol operation (GUI context exception)",
        );
    }
    None
}

fn verified_of(entry: &CapabilityEntry, implemented: bool) -> bool {
    if !implemented {
        return false;
    }
    // Trait ops: stub dispatch contract test in this crate. Native
    // ops: editor-application binary tests. Frontend ops: frontend
    // suite only — not claimed verified by this gate.
    is_trait_api_name(entry.api)
        || matches!(
            entry.api,
            "editor-cli"
                | "editor-mcp"
                | "editor-lens"
                | "editor-playtest"
                | "editor-sdk"
                | "editor-codemode"
        )
}

/// Derive the passport for one inventory entry. Pure function of the
/// entry; [`validate_passports`] re-derives and compares, so a
/// hand-edited or divergent passport is caught by the gate.
pub fn passport_for(entry: &CapabilityEntry) -> CapabilityPassport {
    let implemented = entry.status != CapabilityStatus::NotImplemented;
    let surfaces = surfaces_of(entry);
    let effect = effect_of(entry);
    CapabilityPassport {
        id: entry.id,
        contract: trait_contract(entry.api, entry.operation)
            .unwrap_or_else(|| non_trait_contract(entry)),
        effect,
        required_permission: required_permission_of(entry, effect),
        surfaces,
        exception: exception_of(entry, surfaces),
        declared: true,
        implemented,
        authorized: implemented && !surfaces.is_empty(),
        verified: verified_of(entry, implemented),
    }
}

/// Derive passports for the whole canonical inventory, in order.
pub fn passports() -> Vec<CapabilityPassport> {
    CAPABILITIES.iter().map(passport_for).collect()
}

// ─────────────────────────────────────────────────────────────────────────────
// MCP / Code Mode derivation (TASK-195)
// ─────────────────────────────────────────────────────────────────────────────
//
// The MCP tool list and the Code Mode default allowlist are DERIVED
// from the passports above — never hand-listed in the servers:
// - an entry yields an MCP tool when it is implemented, its
//   passport surfaces include `Mcp`, and its exception does not
//   declare MCP not-applicable (the `MCP_NOT_APPLICABLE_PREFIX`
//   marker, e.g. `scene.open` and the TASK-194 runtime session);
// - Code Mode additionally requires the `CodeMode` surface (the
//   bridge forwards to MCP, so both must apply);
// - tool names deduplicate by first occurrence in inventory order
//   (`editor-cli` `scene.create` and `editor-mcp` `scene.create`
//   are the same operation on two adapters: one tool).

/// Exception prefix declaring an entry not applicable to MCP and
/// Code Mode (see [`exception_of`]).
pub const MCP_NOT_APPLICABLE_PREFIX: &str = "MCP/CodeMode not applicable:";

/// Whether a passport declares itself not applicable to MCP/Code
/// Mode despite listing other applicable surfaces.
pub fn passport_mcp_not_applicable(passport: &CapabilityPassport) -> bool {
    passport
        .exception
        .is_some_and(|e| e.starts_with(MCP_NOT_APPLICABLE_PREFIX))
}

/// MCP tool name for one inventory entry, when it backs a tool
/// directly (`editor-mcp` operation, `lens.<op>`, or the
/// `editor-cli` operation id).
pub fn mcp_tool_name_for(entry: &CapabilityEntry) -> Option<String> {
    match entry.api {
        "editor-mcp" => Some(entry.operation.to_string()),
        "editor-lens" => Some(format!("lens.{}", entry.operation)),
        "editor-playtest" => Some(format!("playtest.{}", entry.operation)),
        "editor-cli" => Some(entry.operation.to_string()),
        _ => None,
    }
}

/// Derived `(tool name, passport id)` pairs for one surface set,
/// deduplicated by tool name (first entry in inventory order wins).
fn derived_tools(want_codemode: bool) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = Vec::new();
    for (entry, passport) in CAPABILITIES.iter().zip(passports().iter()) {
        if !passport.implemented
            || !passport.surfaces.contains(&CapabilitySurface::Mcp)
            || (want_codemode
                && !passport.surfaces.contains(&CapabilitySurface::CodeMode))
            || passport_mcp_not_applicable(passport)
        {
            continue;
        }
        let Some(tool) = mcp_tool_name_for(entry) else {
            continue;
        };
        if out.iter().any(|(name, _)| *name == tool) {
            continue;
        }
        out.push((tool, passport.id));
    }
    out
}

/// MCP tools derived from the catalog (TASK-195): `(tool name,
/// passport id)` in inventory order, deduplicated.
pub fn derived_mcp_tools() -> Vec<(String, &'static str)> {
    derived_tools(false)
}

/// Code Mode default allowlist derived from the catalog
/// (TASK-195): `(tool name, passport id)` for tools applicable to
/// both MCP and Code Mode, deduplicated.
pub fn derived_codemode_tools() -> Vec<(String, &'static str)> {
    derived_tools(true)
}

// ─────────────────────────────────────────────────────────────────────────────
// WebMCP derivation (TASK-196)
//
// The browser WebMCP tool list is DERIVED from the same passports —
// never hand-listed in the frontend adapter:
// - an entry yields a WebMCP tool when it is implemented and its
//   passport surfaces include `WebMcp` (session-executable ops are
//   classified in `surfaces_of` above; external-write, asset-bridge
//   and logic/animation ops deliberately carry no WebMcp surface);
// - tool names deduplicate by first occurrence in inventory order,
//   exactly as MCP does (`editor-cli` `scene.get` and
//   `editor-mcp` `scene.get` are one tool);
// - the frontend-only `edit.undo` passport registers under its
//   session name `scene.undo` (the TASK-180 name; MCP has no undo).
// The frontend catalog (`webmcp-catalog.ts`) is generated from the
// committed `capabilities.json` golden with the same rule; the
// parity test in `capability_passport.rs` pins this derivation.
// ─────────────────────────────────────────────────────────────────────────────

/// WebMCP tool name for one inventory entry, when it backs a tool
/// directly (`editor-mcp` operation, the `editor-cli` operation id,
/// or the frontend undo under its session name).
pub fn webmcp_tool_name_for(entry: &CapabilityEntry) -> Option<String> {
    match entry.api {
        "editor-mcp" => Some(entry.operation.to_string()),
        "editor-cli" => Some(entry.operation.to_string()),
        "frontend-editor-commands" if entry.id == "edit.undo" => Some("scene.undo".to_string()),
        _ => None,
    }
}

/// WebMCP tools derived from the catalog (TASK-196): `(tool name,
/// passport id)` in inventory order, deduplicated.
pub fn derived_webmcp_tools() -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = Vec::new();
    for (entry, passport) in CAPABILITIES.iter().zip(passports().iter()) {
        if !passport.implemented || !passport.surfaces.contains(&CapabilitySurface::WebMcp) {
            continue;
        }
        let Some(tool) = webmcp_tool_name_for(entry) else {
            continue;
        };
        if out.iter().any(|(name, _)| *name == tool) {
            continue;
        }
        out.push((tool, passport.id));
    }
    out
}

/// TASK-187 parity gate over a passport set. Fails when:
/// (a) a canonical capability is missing/duplicated, or a passport
///     has no applicable surface and no explicit exception;
/// (b) a passport field diverges from the source-derived passport
///     (contract/effect/permission/surfaces/predicates);
/// (c) an exception is required (no surface, not-implemented with a
///     surface, or ui-only) but absent, or predicates are incoherent
///     (authorized/verified without implemented).
pub fn validate_passports(passports: &[CapabilityPassport]) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for passport in passports {
        if seen.contains(&passport.id) {
            errors.push(format!("{}: duplicate passport", passport.id));
        }
        seen.push(passport.id);
        let Some(entry) = CAPABILITIES.iter().find(|e| e.id == passport.id) else {
            errors.push(format!(
                "{}: passport id not in canonical inventory",
                passport.id
            ));
            continue;
        };
        let expected = passport_for(entry);
        if passport.contract != expected.contract
            || passport.effect != expected.effect
            || passport.required_permission != expected.required_permission
        {
            errors.push(format!(
                "{}: contract/effect/permission diverges from source (passport {:?}/{:?}/{:?}, derived {:?}/{:?}/{:?})",
                passport.id,
                passport.contract, passport.effect, passport.required_permission,
                expected.contract, expected.effect, expected.required_permission,
            ));
        }
        if passport.surfaces != expected.surfaces {
            errors.push(format!(
                "{}: applicable surfaces diverge (passport {:?}, derived {:?})",
                passport.id, passport.surfaces, expected.surfaces
            ));
        }
        if (
            passport.declared,
            passport.implemented,
            passport.authorized,
            passport.verified,
        ) != (
            expected.declared,
            expected.implemented,
            expected.authorized,
            expected.verified,
        ) {
            errors.push(format!(
                "{}: predicates diverge (declared/implemented/authorized/verified = {:?}/{:?}/{:?}/{:?}, derived {:?}/{:?}/{:?}/{:?})",
                passport.id,
                passport.declared, passport.implemented, passport.authorized, passport.verified,
                expected.declared, expected.implemented, expected.authorized, expected.verified,
            ));
        }
        let needs_exception = passport.surfaces.is_empty()
            || !passport.implemented && !passport.surfaces.is_empty()
            || entry.status == CapabilityStatus::UiOnly;
        if needs_exception && passport.exception.is_none() {
            errors.push(format!(
                "{}: operation without applicable adapter or justified context exception",
                passport.id
            ));
        }
        if passport.authorized && !passport.implemented {
            errors.push(format!("{}: authorized without implemented", passport.id));
        }
        if passport.verified && !passport.implemented {
            errors.push(format!("{}: verified without implemented", passport.id));
        }
        if passport.implemented && passport.surfaces.is_empty() {
            errors.push(format!(
                "{}: implemented but no applicable surface",
                passport.id
            ));
        }
    }
    for entry in CAPABILITIES {
        if !seen.contains(&entry.id) {
            errors.push(format!(
                "{}: capability missing from passport set",
                entry.id
            ));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}
