//! Executable capability inventory (TASK-171).
//!
//! Single canonical enumeration of the editor's functional capabilities
//! and their adapters, derived from the real dispatch entry points —
//! the one contract per operation:
//! - the `SceneService` scene-CLI dispatch in `editor-application`
//!   (`editor-cli` entries; the same in-process dispatch backs the
//!   SDK persistent transport and the derived MCP tools)
//! - the native MCP/lens/playtest/code-mode servers in
//!   `editor-application`
//! - the frontend workspace catalog (`frontend/src/commands/catalog.ts`)
//! - the TASK-45 semantic command catalog
//!   (`frontend/src/commands/editorCommands.ts`)
//!
//! The former `*Api` capability traits and their inventory entries
//! are deleted (TASK-277): they had no production implementation, so
//! the trait rows duplicated operations whose real contract is the
//! dispatch entry point listed here.
//!
//! Status semantics (availability axis of [`EvidenceStatus`],
//! TASK-290 — the single status vocabulary of this crate):
//! - `available`: callable today through the listed adapter (the
//!   scene-CLI/MCP dispatch in `editor-application`, or a wired
//!   frontend handler).
//! - `ui-only`: implemented only in the frontend UI layer; no
//!   dispatch operation backs it.
//! - `not-implemented`: declared with no working adapter today
//!   (`adapter` is `"none"`).
//!
//! The execution-evidence axis of the same enum (`pass` /
//! `not-run` / `wired`) is what the parity matrix's TASK-238/271
//! evidence cells and the graphic lane's `not_run` error code
//! speak; passports derive their `evidence` field (and the four
//! boolean predicates) from it. No other status vocabulary is
//! minted in this crate or in the matrix generator.
//!
//! Consumers (CLI, SDK, MCP) must read this inventory instead of
//! re-deriving capability lists. [`inventory_json`] renders the
//! machine-consumable envelope; the committed `capabilities.json`
//! next to this crate's `Cargo.toml` is the golden copy checked by
//! the `capability_inventory` integration test.

/// Schema version of the capability inventory envelope. v2 (TASK-187)
/// adds the derived [`CapabilityPassport`] list next to the v1
/// capability entries. v3 (TASK-287) carries each entry's passport
/// classification (`contract`, `effect`, `surfaces`,
/// `ui_only_surfaces`) as literal fields of the entry itself.
/// v4 (TASK-290) unifies the status vocabulary in [`EvidenceStatus`]:
/// entries keep the availability axis and each passport gains the
/// derived `evidence` field from the same enum.
pub const INVENTORY_VERSION: u32 = 4;

/// The single status vocabulary for capability availability and
/// execution evidence (TASK-290). Two axes share this enum so no
/// parallel vocabulary is minted anywhere:
///
/// - Availability axis — what a [`CapabilityEntry`] declares and
///   what a parity-matrix cell shows: [`Self::Available`],
///   [`Self::UiOnly`], [`Self::NotImplemented`].
/// - Execution-evidence axis — what actually ran, per surface:
///   [`Self::Pass`] (the adapter executed in its named gate),
///   [`Self::NotRun`] (declared not executed, cause named, never
///   upgraded by inventory presence), [`Self::Wired`] (a handler
///   exists in code but its dedicated execution gate has not run).
///
/// Passport predicates and the derived `evidence` field are pure
/// functions of the entry's availability variant (see
/// `evidence_of`); the matrix generator reads the wire names from
/// the golden JSON and keeps only the honest per-cell cause texts
/// (test names, declared gaps) that no enum variant can carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EvidenceStatus {
    /// Callable today via the listed adapter.
    Available,
    /// Frontend UI layer only; no protocol operation backs it.
    UiOnly,
    /// Declared in the protocol; no working adapter today.
    NotImplemented,
    /// Executed in the named gate (passport `verified`).
    Pass,
    /// Declared not executed on this lane/surface; cause is named
    /// next to the status, never hidden by it.
    NotRun,
    /// Handler wired in code; dedicated execution gate not run.
    Wired,
}

impl EvidenceStatus {
    /// Kebab-case wire name — identical to the serde rendering
    /// (`available`, `ui-only`, `not-implemented`, `pass`,
    /// `not-run`, `wired`). The matrix generator only ever reads
    /// these spellings from the golden JSON.
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::UiOnly => "ui-only",
            Self::NotImplemented => "not-implemented",
            Self::Pass => "pass",
            Self::NotRun => "not-run",
            Self::Wired => "wired",
        }
    }

    /// Snake-case machine code for error surfaces that speak
    /// `not_run`-style codes (e.g. the graphic lane's typed
    /// `NotRun` step failure in `editor-application`).
    pub const fn machine_code(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::UiOnly => "ui_only",
            Self::NotImplemented => "not_implemented",
            Self::Pass => "pass",
            Self::NotRun => "not_run",
            Self::Wired => "wired",
        }
    }

    /// Whether this variant belongs to the availability axis an
    /// inventory entry may declare (`available` / `ui-only` /
    /// `not-implemented`). The execution-evidence variants are
    /// derived passport/matrix states, never entry declarations.
    pub const fn is_availability(self) -> bool {
        matches!(self, Self::Available | Self::UiOnly | Self::NotImplemented)
    }

    /// Whether a working implementation backs the operation:
    /// every variant except `NotImplemented` (declared only) and
    /// `NotRun` (declared not executed on this lane).
    pub const fn is_implemented(self) -> bool {
        matches!(
            self,
            Self::Available | Self::UiOnly | Self::Pass | Self::Wired
        )
    }
}

/// Availability spelling of [`EvidenceStatus`], kept as the name
/// existing consumers (`editor-bevy` MCP discover filter, discovery
/// test helpers) already use. The type is one and the same enum —
/// there is no second status vocabulary behind the alias.
pub type CapabilityStatus = EvidenceStatus;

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

/// One inventoried capability operation.
///
/// TASK-287: the passport classification that used to be re-derived
/// by giant `match` tables over `api`/`operation` strings
/// (`effect_of`, `surfaces_of`, `contract_of` — all deleted) now
/// lives as literal fields of each entry, readable next to the
/// operation it classifies. [`passport_for`] only adds the small
/// derivations that genuinely follow from those fields (permission
/// from `effect`, exception, verified).
///
/// Serialization only (no `Deserialize`): the `&'static` slice
/// fields cannot borrow-deserialize, and no consumer ever
/// deserialized this type — they read the static table or the
/// committed `capabilities.json` golden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct CapabilityEntry {
    /// Stable identifier, unique within the inventory.
    pub id: &'static str,
    /// Owning surface: the dispatch surface name (`editor-cli`,
    /// `editor-mcp`, ...), or a frontend catalog.
    pub api: &'static str,
    /// Operation name within `api`.
    pub operation: &'static str,
    /// Availability through `adapter` (availability axis of
    /// [`EvidenceStatus`]; the entry never declares an
    /// execution-evidence variant).
    pub status: EvidenceStatus,
    /// Adapter crate/layer: `"editor-wasm"`, `"editor-bevy"`,
    /// `"editor-application"` (native scene CLI, TASK-172),
    /// `"frontend"`, or `"none"` when `status` is `not-implemented`.
    pub adapter: &'static str,
    /// Contract source: the registered entry point
    /// (`editor-scene-cli scene.create`, MCP tool name, frontend
    /// catalog kind) — the real dispatch backing the operation.
    pub contract: &'static str,
    /// Side-effect class of the operation.
    pub effect: CapabilityEffect,
    /// Surfaces with an applicable adapter for this operation.
    pub surfaces: &'static [CapabilitySurface],
    /// Surfaces whose parity-matrix cell is `ui-only` rather than
    /// `available` even though the surface applies (the GUI reaches
    /// native scene-document ops only through the browser web store;
    /// frontend `ui-only` ops reach only the GUI widget layer).
    /// Empty for ordinary entries.
    pub ui_only_surfaces: &'static [CapabilitySurface],
}

const fn proto(
    api: &'static str,
    operation: &'static str,
    status: EvidenceStatus,
    adapter: &'static str,
    contract: &'static str,
    effect: CapabilityEffect,
    surfaces: &'static [CapabilitySurface],
    ui_only_surfaces: &'static [CapabilitySurface],
) -> CapabilityEntry {
    CapabilityEntry {
        id: operation,
        api,
        operation,
        status,
        adapter,
        contract,
        effect,
        surfaces,
        ui_only_surfaces,
    }
}

// Surface sets as literal values (TASK-287): each capability entry
// names one of these sets directly, next to its effect and contract,
// instead of being matched by api/operation strings (`surfaces_of`
// deleted). New sets are added here with their explicit members.
const SURFACES_ALL: &[CapabilitySurface] = &[
    CapabilitySurface::Gui,
    CapabilitySurface::Cli,
    CapabilitySurface::Sdk,
    CapabilitySurface::Mcp,
    CapabilitySurface::WebMcp,
    CapabilitySurface::CodeMode,
];
const SURFACES_CLI_SDK: &[CapabilitySurface] = &[CapabilitySurface::Cli, CapabilitySurface::Sdk];
const SURFACES_CLI_SDK_MCP_CODEMODE: &[CapabilitySurface] = &[
    CapabilitySurface::Cli,
    CapabilitySurface::Sdk,
    CapabilitySurface::Mcp,
    CapabilitySurface::CodeMode,
];
const SURFACES_CLI_SDK_MCP_WEBMCP_CODEMODE: &[CapabilitySurface] = &[
    CapabilitySurface::Cli,
    CapabilitySurface::Sdk,
    CapabilitySurface::Mcp,
    CapabilitySurface::WebMcp,
    CapabilitySurface::CodeMode,
];
const SURFACES_CODEMODE_ONLY: &[CapabilitySurface] = &[CapabilitySurface::CodeMode];
const SURFACES_GUI_CLI_SDK: &[CapabilitySurface] = &[
    CapabilitySurface::Gui,
    CapabilitySurface::Cli,
    CapabilitySurface::Sdk,
];
const SURFACES_GUI_CLI_SDK_MCP_CODEMODE: &[CapabilitySurface] = &[
    CapabilitySurface::Gui,
    CapabilitySurface::Cli,
    CapabilitySurface::Sdk,
    CapabilitySurface::Mcp,
    CapabilitySurface::CodeMode,
];
const SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE: &[CapabilitySurface] = &[
    CapabilitySurface::Gui,
    CapabilitySurface::Cli,
    CapabilitySurface::Sdk,
    CapabilitySurface::Mcp,
    CapabilitySurface::WebMcp,
    CapabilitySurface::CodeMode,
];
const SURFACES_GUI_ONLY: &[CapabilitySurface] = &[CapabilitySurface::Gui];
const SURFACES_GUI_WEBMCP: &[CapabilitySurface] =
    &[CapabilitySurface::Gui, CapabilitySurface::WebMcp];
const SURFACES_MCP_CODEMODE: &[CapabilitySurface] =
    &[CapabilitySurface::Mcp, CapabilitySurface::CodeMode];
const SURFACES_MCP_WEBMCP_CODEMODE: &[CapabilitySurface] = &[
    CapabilitySurface::Mcp,
    CapabilitySurface::WebMcp,
    CapabilitySurface::CodeMode,
];
const SURFACES_SDK_ONLY: &[CapabilitySurface] = &[CapabilitySurface::Sdk];

/// All inventoried capabilities. `id`s are `"<api>.<operation>"`
/// for dispatch surfaces and the catalog kinds for frontend entries.
pub const CAPABILITIES: &[CapabilityEntry] = &[
    // Native scene CLI (TASK-172): the filesystem `ProjectStore`
    // adapter in `editor-application` behind the `editor-scene-cli`
    // binary. The CLI dispatch is their adapter — the single
    // contract per operation (TASK-277).
    proto(
        "editor-cli",
        "scene.create",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli create",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "editor-cli",
        "scene.save",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli save",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "editor-cli",
        "scene.open",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli open",
        CapabilityEffect::Read,
        SURFACES_GUI_CLI_SDK,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "editor-cli",
        "scene.get",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli get",
        CapabilityEffect::Read,
        SURFACES_ALL,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "editor-cli",
        "scene.list",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli list",
        CapabilityEffect::Read,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "editor-cli",
        "capabilities.list",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli capabilities.list",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    // TASK-192 authoring operations (`SceneService` in
    // `editor-application`, exposed by `editor-scene-cli` and the TS
    // SDK): semantic entity/component/instance mutations plus Scene
    // Asset create/import/list/open, asset-entity add, and tile
    // paint/erase. TASK-195 derives MCP tools and the Code Mode
    // allowlist for these from the passports below (WebMCP stays
    // out: B10 is a separate surface). GUI operations with no
    // service equivalent have no standalone inventory entries and
    // ride GUI session flows: entity duplicate (no processor
    // command; copy/paste is session state), asset override resync
    // (needs the session asset-body context), override upsert/revert
    // and asset-internal component edits.
    proto(
        "editor-cli",
        "scene.rename",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli scene-rename",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "editor-cli",
        "entity.create",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli entity-create",
        CapabilityEffect::ExternalWrite,
        SURFACES_ALL,
        &[],
    ),
    proto(
        "editor-cli",
        "entity.rename",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli entity-rename",
        CapabilityEffect::ExternalWrite,
        SURFACES_ALL,
        &[],
    ),
    proto(
        "editor-cli",
        "entity.delete",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli entity-delete",
        CapabilityEffect::ExternalWrite,
        SURFACES_ALL,
        &[],
    ),
    proto(
        "editor-cli",
        "entity.get",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli entity-get",
        CapabilityEffect::Read,
        SURFACES_ALL,
        &[],
    ),
    proto(
        "editor-cli",
        "entity.list",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli entity-list",
        CapabilityEffect::Read,
        SURFACES_ALL,
        &[],
    ),
    // TASK-810: canonical entity creation templates resolved in Rust
    // (composition + schema defaults), consulted by every surface
    // instead of copying defaults into TypeScript.
    proto(
        "editor-cli",
        "entity.templates",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli entity-templates",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "entity.reparent",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli entity-reparent",
        CapabilityEffect::ExternalWrite,
        SURFACES_ALL,
        &[],
    ),
    proto(
        "editor-cli",
        "component.add",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli component-add",
        CapabilityEffect::ExternalWrite,
        SURFACES_ALL,
        &[],
    ),
    proto(
        "editor-cli",
        "component.remove",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli component-remove",
        CapabilityEffect::ExternalWrite,
        SURFACES_ALL,
        &[],
    ),
    proto(
        "editor-cli",
        "component.set_field",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli component-set-field",
        CapabilityEffect::ExternalWrite,
        SURFACES_ALL,
        &[],
    ),
    proto(
        "editor-cli",
        "component.set_field_multiple",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli component-set-field-multiple",
        CapabilityEffect::ExternalWrite,
        SURFACES_ALL,
        &[],
    ),
    proto(
        "editor-cli",
        "component.schemas",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli schemas-list",
        CapabilityEffect::Read,
        SURFACES_ALL,
        &[],
    ),
    proto(
        "editor-cli",
        "instance.place",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli instance-place",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "instance.remove",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli instance-remove",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "asset.import",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli asset-import",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "asset.create",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli asset-create",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "asset.list",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli asset-list",
        CapabilityEffect::Read,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    // TASK-796 narrows the no-`WebMcp` exception for the level lane:
    // `asset.open`,
    // `asset.create_tile_layer`, `asset.paint_tile` and
    // `asset.erase_tile` gain the `WebMcp` surface so the derived
    // WebMCP catalog can open a level in the graphic session and
    // create/paint/erase on its focused document through the Rust
    // level bridge; `asset.import` / `asset.create` / `asset.list` /
    // `asset.add_entity` keep the declared exception (TASK-196).
    proto(
        "editor-cli",
        "asset.open",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli asset-open",
        CapabilityEffect::Read,
        SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "asset.add_entity",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli asset-add-entity",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "asset.create_tile_layer",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli asset-create-tile-layer",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "asset.paint_tile",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli asset-paint-tile",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "asset.erase_tile",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli asset-erase-tile",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    // TASK-193 logic/animation authoring (`SceneService` logic and
    // animation operations, exposed by `editor-scene-cli` and the
    // TS SDK): Logic Graph bodies under `logic_graphs/` mutated via
    // the model's `LogicCommand` apply (inverses returned for undo
    // replay), entity `editor.LogicBinding` binds, and scene
    // animation clips with markers and Sprite2D assignment. As with
    // TASK-192, TASK-195 derives MCP/CodeMode exposure from the
    // passports. Declared exception: clip *transitions* have no
    // model representation (runtime switching is the
    // `actuator.set_animation` node).
    proto(
        "editor-cli",
        "logic.create",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli logic-create",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    // TASK-797 narrows the no-`WebMcp` exception for the logic
    // lane: `logic.open`, `logic.validate`, `logic.apply_command`
    // and `logic.bind` gain the `WebMcp` surface so the derived
    // WebMCP catalog can operate logic graphs on the open graphic
    // session through the Rust logic bridge; the remaining
    // `logic.*` ops (`create` / `list` / `node_types` / `add_node` /
    // `remove_node` / `set_node_field` / `connect` / `disconnect` /
    // `unbind`) keep the declared exception (TASK-196).
    proto(
        "editor-cli",
        "logic.open",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli logic-open",
        CapabilityEffect::Read,
        SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "logic.list",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli logic-list",
        CapabilityEffect::Read,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "logic.node_types",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli logic-node-types",
        CapabilityEffect::Read,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "logic.validate",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli logic-validate",
        CapabilityEffect::Read,
        SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "logic.add_node",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli logic-add-node",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "logic.remove_node",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli logic-remove-node",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "logic.set_node_field",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli logic-set-node-field",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "logic.connect",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli logic-connect",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "logic.disconnect",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli logic-disconnect",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "logic.apply_command",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli logic-apply",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "logic.bind",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli logic-bind",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "logic.unbind",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli logic-unbind",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    // TASK-795 narrows the no-`WebMcp` exception for the animation
    // lane: `anim.clip_upsert`, `anim.clip_list`, `anim.marker_add`
    // and `anim.assign` gain the `WebMcp` surface so the derived
    // WebMCP catalog can operate sprite clips on the open graphic
    // session through the Rust animation bridge;
    // `anim.clip_remove` / `anim.clip_rename` / `anim.marker_remove`
    // keep the declared exception (TASK-196).
    proto(
        "editor-cli",
        "anim.clip_upsert",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli anim-clip-upsert",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "anim.clip_remove",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli anim-clip-remove",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "anim.clip_rename",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli anim-clip-rename",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "anim.clip_list",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli anim-clip-list",
        CapabilityEffect::Read,
        SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "anim.marker_add",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli anim-marker-add",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "anim.marker_remove",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli anim-marker-remove",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "anim.assign",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli anim-assign",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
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
        "editor-scene-cli generator-list",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "generator.describe",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli generator-describe",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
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
    // every op below including the TASK-235 instance ops
    // (`rig.add_instance` / `rig.select_instance` /
    // `rig.set_instance_bone_rotation`), whose bridge handlers and
    // RigStudioPanel surface landed in TASK-351 (`Gui` surface).
    // TASK-794 narrows the no-`WebMcp` exception: `rig.get`,
    // `rig.edit_clip_rotation_key` and `rig.set_instance_bone_rotation`
    // gain the `WebMcp` surface so the derived WebMCP catalog can
    // read the rig, edit a clip rotation key and rotate an instance
    // bone in the correct graphic session; every other rig op keeps
    // the declared exception (logic/animation, TASK-196).
    // `rig.create` is the slug form
    // (`CreateFromTemplateSlug`, seed defaulting to 42 like the
    // bridge); the full-params `CreateFromTemplate` form stays a
    // service-level entry point with no CLI spelling.
    proto(
        "editor-cli",
        "rig.get",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli rig-get",
        CapabilityEffect::Read,
        SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "rig.create",
        CapabilityStatus::Available,
        "editor-application",
        "RigOp::CreateFromTemplateSlug via editor-scene-cli rig-create",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "rig.set_bone_rotation",
        CapabilityStatus::Available,
        "editor-application",
        "RigOp::SetBoneRotation via editor-scene-cli rig-set-bone-rotation",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "rig.set_bone_translation",
        CapabilityStatus::Available,
        "editor-application",
        "RigOp::SetBoneTranslation via editor-scene-cli rig-set-bone-translation",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "rig.set_ik_target",
        CapabilityStatus::Available,
        "editor-application",
        "RigOp::SetIkTarget via editor-scene-cli rig-set-ik-target",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "rig.set_vertex_weight",
        CapabilityStatus::Available,
        "editor-application",
        "RigOp::SetVertexWeight via editor-scene-cli rig-set-vertex-weight",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "rig.set_active_skin",
        CapabilityStatus::Available,
        "editor-application",
        "RigOp::SetActiveSkin via editor-scene-cli rig-set-active-skin",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "rig.generate_walk_clip",
        CapabilityStatus::Available,
        "editor-application",
        "RigOp::GenerateWalkClip via editor-scene-cli rig-generate-walk-clip",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "rig.set_active_clip",
        CapabilityStatus::Available,
        "editor-application",
        "RigOp::SetActiveClip via editor-scene-cli rig-set-active-clip",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "rig.edit_clip_rotation_key",
        CapabilityStatus::Available,
        "editor-application",
        "RigOp::EditClipRotationKey via editor-scene-cli rig-edit-clip-rotation-key",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "rig.add_instance",
        CapabilityStatus::Available,
        "editor-application",
        "RigOp::AddInstance via editor-scene-cli rig-add-instance",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "rig.select_instance",
        CapabilityStatus::Available,
        "editor-application",
        "RigOp::SelectInstance via editor-scene-cli rig-select-instance",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "rig.set_instance_bone_rotation",
        CapabilityStatus::Available,
        "editor-application",
        "RigOp::SetInstanceBoneRotation via editor-scene-cli rig-set-instance-bone-rotation",
        CapabilityEffect::ExternalWrite,
        SURFACES_GUI_CLI_SDK_MCP_WEBMCP_CODEMODE,
        &[],
    ),
    // TASK-798: the composed sprite case as ONE Rust operation —
    // a single atomic `SpriteOp::Batch` transform over a frame
    // selector plus the flattened export of one frame, guarded by
    // the sidecar content revision and verified by an independent
    // read-back (`sprite_cli::compose_export_sprite_frame` in
    // `editor-application`, the same pure sprite core the WASM
    // studio bridge drives, here headless over project files).
    // No `WebMcp` surface: the operation reads/writes native
    // project files, so in a browser session it is delivered to
    // the host and never gains a filesystem capability (declared
    // NOT_RUN on that surface, verified by channel view); the GUI
    // composes through the existing `wasm_sprite_studio` bridge.
    proto(
        "editor-cli",
        "sprite.compose_export",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli sprite-compose-export",
        CapabilityEffect::ExternalWrite,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    // TASK-800: simplify one collision contour and recalculate
    // its baked geometry as ONE Rust domain operation
    // (`PhysicsStudioState::simplify_and_rebake` in
    // `editor-model::physics`, over the TASK-223 bake/decompose
    // core and the TASK-773 baked-contour discipline): the
    // simplified source is rebaked atomically and the footprint
    // (convex piece areas + bake hash) is verified by an
    // independent read-back. No `WebMcp` surface: the operation
    // reads/writes native project files, so in a browser session
    // it is delivered to the host and never gains a filesystem
    // capability (declared NOT_RUN on that surface, verified by
    // channel view); the GUI simplifies through the existing
    // `wasm_physics_studio` bridge.
    proto(
        "editor-cli",
        "physics.simplify_rebake",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli physics-simplify-rebake",
        CapabilityEffect::ExternalWrite,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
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
        "editor-scene-cli subcommand",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK,
        &[],
    ),
    proto(
        "editor-cli",
        "selection.annotate",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli subcommand",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK,
        &[],
    ),
    // TASK-248: transactional ChangeSet proposals (preview read,
    // apply write, reject discard; GUI approval keeps its
    // existing lane — no second apply path).
    proto(
        "editor-cli",
        "change_set.preview",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli subcommand",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK,
        &[],
    ),
    // TASK-249: contextual discovery + composition plans over
    // the same passports (no parallel catalog).
    proto(
        "editor-cli",
        "discovery.query",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli discovery-query",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "change_set.apply",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli subcommand",
        CapabilityEffect::Write,
        SURFACES_CLI_SDK,
        &[],
    ),
    proto(
        "editor-cli",
        "change_set.reject",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli subcommand",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK,
        &[],
    ),
    proto(
        "editor-cli",
        "discovery.plan",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli discovery-plan",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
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
        "editor-scene-cli gallery-list",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "gallery.describe",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli gallery-describe",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "gallery.preview",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli gallery-preview",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "gallery.instantiate",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli gallery-instantiate",
        CapabilityEffect::Write,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-cli",
        "gallery.remix",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli gallery-remix",
        CapabilityEffect::Write,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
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
        "editor-scene-cli playground-run",
        CapabilityEffect::Write,
        SURFACES_ALL,
        &[],
    ),
    proto(
        "editor-cli",
        "playground.snapshot",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli playground-snapshot",
        CapabilityEffect::Read,
        SURFACES_ALL,
        &[],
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
        contract: "MCP tool discover",
        effect: CapabilityEffect::Read,
        surfaces: SURFACES_MCP_WEBMCP_CODEMODE,
        ui_only_surfaces: &[],
    },
    CapabilityEntry {
        id: "editor-mcp.describe",
        api: "editor-mcp",
        operation: "describe",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
        contract: "MCP tool describe",
        effect: CapabilityEffect::Read,
        surfaces: SURFACES_MCP_WEBMCP_CODEMODE,
        ui_only_surfaces: &[],
    },
    CapabilityEntry {
        id: "editor-mcp.inspect",
        api: "editor-mcp",
        operation: "inspect",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
        contract: "MCP tool inspect",
        effect: CapabilityEffect::Read,
        surfaces: SURFACES_MCP_WEBMCP_CODEMODE,
        ui_only_surfaces: &[],
    },
    CapabilityEntry {
        id: "editor-mcp.scene.create",
        api: "editor-mcp",
        operation: "scene.create",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
        contract: "MCP tool scene.create",
        effect: CapabilityEffect::ExternalWrite,
        surfaces: SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        ui_only_surfaces: &[CapabilitySurface::Gui],
    },
    CapabilityEntry {
        id: "editor-mcp.scene.get",
        api: "editor-mcp",
        operation: "scene.get",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
        contract: "MCP tool scene.get",
        effect: CapabilityEffect::Read,
        surfaces: SURFACES_ALL,
        ui_only_surfaces: &[CapabilitySurface::Gui],
    },
    CapabilityEntry {
        id: "editor-mcp.scene.save",
        api: "editor-mcp",
        operation: "scene.save",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
        contract: "MCP tool scene.save",
        effect: CapabilityEffect::ExternalWrite,
        surfaces: SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        ui_only_surfaces: &[CapabilitySurface::Gui],
    },
    CapabilityEntry {
        id: "editor-mcp.scene.list",
        api: "editor-mcp",
        operation: "scene.list",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
        contract: "MCP tool scene.list",
        effect: CapabilityEffect::Read,
        surfaces: SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        ui_only_surfaces: &[CapabilitySurface::Gui],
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
        contract: "registered entry point",
        effect: CapabilityEffect::Write,
        surfaces: SURFACES_SDK_ONLY,
        ui_only_surfaces: &[],
    },
    CapabilityEntry {
        id: "editor-sdk.runtime-session",
        api: "editor-sdk",
        operation: "runtime-session",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
        contract: "registered entry point",
        effect: CapabilityEffect::Write,
        surfaces: SURFACES_SDK_ONLY,
        ui_only_surfaces: &[],
    },
    // TASK-628 (AF-03): the same runtime-session contract
    // (`RuntimeService`, TASK-627) behind thin session adapters on
    // MCP, WebMCP and Code Mode — one entry per operation, derived
    // into tools on all three surfaces (never a second API).
    // WebMCP executes them only against a linked loopback host
    // (no host in the page => typed blocked result, never a
    // simulated success). `runtime.tape` is the bounded wait
    // (`wait_for_kind` + tick bound); `runtime.batch` is the
    // validated data batch executed in Rust.
    CapabilityEntry {
        id: "editor-mcp.runtime.launch",
        api: "editor-mcp",
        operation: "runtime.launch",
        status: CapabilityStatus::Available,
        adapter: "editor-bevy",
        contract: "MCP tool runtime.launch",
        effect: CapabilityEffect::Write,
        surfaces: SURFACES_MCP_WEBMCP_CODEMODE,
        ui_only_surfaces: &[],
    },
    CapabilityEntry {
        id: "editor-mcp.runtime.inspect",
        api: "editor-mcp",
        operation: "runtime.inspect",
        status: CapabilityStatus::Available,
        adapter: "editor-bevy",
        contract: "MCP tool runtime.inspect",
        effect: CapabilityEffect::Read,
        surfaces: SURFACES_MCP_WEBMCP_CODEMODE,
        ui_only_surfaces: &[],
    },
    CapabilityEntry {
        id: "editor-mcp.runtime.step",
        api: "editor-mcp",
        operation: "runtime.step",
        status: CapabilityStatus::Available,
        adapter: "editor-bevy",
        contract: "MCP tool runtime.step",
        effect: CapabilityEffect::Write,
        surfaces: SURFACES_MCP_WEBMCP_CODEMODE,
        ui_only_surfaces: &[],
    },
    CapabilityEntry {
        id: "editor-mcp.runtime.tape",
        api: "editor-mcp",
        operation: "runtime.tape",
        status: CapabilityStatus::Available,
        adapter: "editor-bevy",
        contract: "MCP tool runtime.tape",
        effect: CapabilityEffect::Write,
        surfaces: SURFACES_MCP_WEBMCP_CODEMODE,
        ui_only_surfaces: &[],
    },
    CapabilityEntry {
        id: "editor-mcp.runtime.batch",
        api: "editor-mcp",
        operation: "runtime.batch",
        status: CapabilityStatus::Available,
        adapter: "editor-bevy",
        contract: "MCP tool runtime.batch",
        effect: CapabilityEffect::Write,
        surfaces: SURFACES_MCP_WEBMCP_CODEMODE,
        ui_only_surfaces: &[],
    },
    CapabilityEntry {
        id: "editor-mcp.runtime.cancel",
        api: "editor-mcp",
        operation: "runtime.cancel",
        status: CapabilityStatus::Available,
        adapter: "editor-bevy",
        contract: "MCP tool runtime.cancel",
        effect: CapabilityEffect::Write,
        surfaces: SURFACES_MCP_WEBMCP_CODEMODE,
        ui_only_surfaces: &[],
    },
    CapabilityEntry {
        id: "editor-mcp.runtime.close",
        api: "editor-mcp",
        operation: "runtime.close",
        status: CapabilityStatus::Available,
        adapter: "editor-bevy",
        contract: "MCP tool runtime.close",
        effect: CapabilityEffect::Write,
        surfaces: SURFACES_MCP_WEBMCP_CODEMODE,
        ui_only_surfaces: &[],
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
        contract: "MCP tool lens.list",
        effect: CapabilityEffect::Read,
        surfaces: SURFACES_MCP_CODEMODE,
        ui_only_surfaces: &[],
    },
    CapabilityEntry {
        id: "editor-lens.query",
        api: "editor-lens",
        operation: "query",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
        contract: "MCP tool lens.query",
        effect: CapabilityEffect::Read,
        surfaces: SURFACES_MCP_CODEMODE,
        ui_only_surfaces: &[],
    },
    // Playtest copilot (TASK-254): replay verification and
    // first-divergence inspection over the shared
    // `gameplay-runtime` replay core, exposed through the
    // `editor-playtest-cli` binary, the persistent SDK server
    // (`playtest.*` methods) and the MCP `playtest.*` tools.
    // Correction proposals are staged PendingChangeSets only —
    // never applied by these surfaces.
    //
    // GUI surface (TASK-369 bridge, declared TASK-374): the
    // browser exports `playground_playtest_verify` /
    // `playground_playtest_inspect` / `playground_playtest_diagnose`
    // in `editor-wasm` (gateway `verify/inspect/diagnosePlaygroundReplay`,
    // PlaygroundPanel visor over a pasted replay) cover `verify`
    // and `inspect` in the GUI. Declared limits: browser
    // verification runs against the reference Lab world only —
    // document-backed playback (`DocumentPlayback`, user worlds)
    // stays native; recordings are not project documents, so
    // there is no replay selector and pasting replay JSON is the
    // declared advanced escape in the panel.
    // `propose_correction` keeps no `Gui` surface: the diagnose
    // export returns the correction unstaged (staging nothing);
    // staging a correction in the GUI rides the playground flow
    // playtest step (`playground.*` rows), not a playtest bridge
    // op.
    CapabilityEntry {
        id: "editor-playtest.verify",
        api: "editor-playtest",
        operation: "verify",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
        contract: "editor-playtest-cli verify / SDK playtest.verify / MCP tool playtest.verify",
        effect: CapabilityEffect::Read,
        surfaces: SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        ui_only_surfaces: &[],
    },
    CapabilityEntry {
        id: "editor-playtest.inspect",
        api: "editor-playtest",
        operation: "inspect",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
        contract: "editor-playtest-cli inspect|render-window / SDK playtest.inspect / MCP tool playtest.inspect",
        effect: CapabilityEffect::Read,
        surfaces: SURFACES_GUI_CLI_SDK_MCP_CODEMODE,
        ui_only_surfaces: &[],
    },
    CapabilityEntry {
        id: "editor-playtest.propose_correction",
        api: "editor-playtest",
        operation: "propose_correction",
        status: CapabilityStatus::Available,
        adapter: "editor-application",
        contract: "editor-playtest-cli propose-correction / SDK playtest.propose_correction / MCP tool playtest.propose_correction",
        effect: CapabilityEffect::Write,
        surfaces: SURFACES_CLI_SDK_MCP_CODEMODE,
        ui_only_surfaces: &[],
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
        contract: "editor-code-mode run",
        effect: CapabilityEffect::ExternalWrite,
        surfaces: SURFACES_CODEMODE_ONLY,
        ui_only_surfaces: &[],
    },
    // Frontend workspace catalog (catalog.ts): UI commands with no
    // protocol operation behind them.
    proto(
        "frontend-workspace",
        "editor.openConfirmDialog",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.openPromptDialog",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.openSaveSceneModal",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.openExportRustModal",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.openValidationCenter",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.closeModal",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.setEditorMode",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.selectEntity",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.setSelection",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.clearSelection",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.selectAll",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.markClean",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.markDirty",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.requestSceneSwitch",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.sceneCreate",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.sceneSwitch",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.sceneDelete",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    proto(
        "frontend-workspace",
        "editor.sceneRename",
        CapabilityStatus::UiOnly,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[CapabilitySurface::Gui],
    ),
    // Frontend test bridge (catalog.ts @test-bridge).
    proto(
        "frontend-workspace",
        "editor.dispatchCommand",
        CapabilityStatus::Available,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[],
    ),
    proto(
        "frontend-workspace",
        "editor.getSceneSnapshot",
        CapabilityStatus::Available,
        "frontend",
        "frontend workspace catalog command",
        CapabilityEffect::Read,
        SURFACES_GUI_ONLY,
        &[],
    ),
    // TASK-45 semantic editor commands (editorCommands.ts).
    proto(
        "frontend-editor-commands",
        "edit.delete",
        CapabilityStatus::Available,
        "frontend",
        "TASK-45 semantic editor command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[],
    ),
    proto(
        "frontend-editor-commands",
        "edit.undo",
        CapabilityStatus::Available,
        "frontend",
        "TASK-45 semantic editor command",
        CapabilityEffect::Write,
        SURFACES_GUI_WEBMCP,
        &[],
    ),
    proto(
        "frontend-editor-commands",
        "edit.redo",
        CapabilityStatus::Available,
        "frontend",
        "TASK-45 semantic editor command",
        CapabilityEffect::Write,
        SURFACES_GUI_ONLY,
        &[],
    ),
    // TASK-587 unified typed game operation (`game_build_cli`;
    // TASK-588 adds the Mcp/CodeMode surfaces (not WebMcp) so the
    // derived MCP tools and Code Mode allowlist pick these up.
    // dispatch in `editor-application` behind the
    // `editor-build-cli` binary; the TS SDK `GameSdk` drives the
    // same binary). One entry per operation; `runtime.launch`
    // (simulation, TASK-194) and `play-scene` (regression) remain
    // their separate surfaces and are not redeclared here.
    proto(
        "editor-build-cli",
        "game.plan",
        CapabilityStatus::Available,
        "editor-application",
        "editor-build-cli plan",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-build-cli",
        "game.play",
        CapabilityStatus::Available,
        "editor-application",
        "editor-build-cli play",
        CapabilityEffect::ExternalWrite,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-build-cli",
        "game.stop",
        CapabilityStatus::Available,
        "editor-application",
        "editor-build-cli stop",
        CapabilityEffect::ExternalWrite,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-build-cli",
        "game.build",
        CapabilityStatus::Available,
        "editor-application",
        "editor-build-cli build",
        CapabilityEffect::ExternalWrite,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-build-cli",
        "game.status",
        CapabilityStatus::Available,
        "editor-application",
        "editor-build-cli status",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-build-cli",
        "game.cancel",
        CapabilityStatus::Available,
        "editor-application",
        "editor-build-cli cancel",
        CapabilityEffect::ExternalWrite,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-build-cli",
        "game.export",
        CapabilityStatus::Available,
        "editor-application",
        "editor-build-cli export",
        CapabilityEffect::ExternalWrite,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    proto(
        "editor-build-cli",
        "game.verify",
        CapabilityStatus::Available,
        "editor-application",
        "editor-build-cli verify",
        CapabilityEffect::Read,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    // TASK-799: batch atlas packing (`atlas_cli::pack_directory`
    // over the pure `editor-model` packer, TASK-220) as the single
    // inventoried contract behind the existing `atlas-pack`
    // subcommand — no new domain operation. The batch reads PNG
    // files and writes `plan.json` + sheet PNGs on the native host,
    // so it is `ExternalWrite` (`project.external-write`) and
    // carries no WebMcp surface: in the browser the case is
    // delivered to the host instead of gaining filesystem access.
    proto(
        "editor-cli",
        "atlas.pack",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli atlas-pack",
        CapabilityEffect::ExternalWrite,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    // TASK-801: batch illumination maps (`pack_illuminated_set_directory`
    // over the pure `generate_illuminated_maps` service, TASK-224/774)
    // as the single inventoried contract behind the existing
    // `illuminator-pack-set` subcommand — no new domain operation.
    // The batch reads colour PNG files and writes `plan.json` plus
    // color/normal/emissive sheets on the native host, so it is
    // `ExternalWrite` (`project.external-write`) and carries no
    // WebMcp surface: in the browser the case is delivered to the
    // host instead of gaining filesystem access.
    proto(
        "editor-cli",
        "illuminator.pack_set",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli illuminator-pack-set",
        CapabilityEffect::ExternalWrite,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    // TASK-803: procedural sound-effect render (`SoundRecipe::export`
    // over the pure `render_audio` synth, TASK-226/776) as the single
    // inventoried contract behind the existing `audio-render`
    // subcommand — no new domain operation. The contract exports the
    // canonical PCM16 mono WAV to the host `--out` path, so it is
    // `ExternalWrite` (`project.external-write`) and carries no
    // WebMcp surface: in the browser the case is delivered to the
    // host instead of gaining filesystem access. Synthesis is never
    // listening (declared `NOT_RUN` audible).
    proto(
        "editor-cli",
        "audio.render",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli audio-render",
        CapabilityEffect::ExternalWrite,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    // TASK-802: validate and apply one bilingual localization
    // batch (variables included) as the single inventoried
    // contract behind the `localization-apply-batch` verb, which
    // drives the existing `LocalizationService` batch operation
    // (TASK-227) over catalog files — no new domain operation.
    // The verb reads/writes host files, so it is `ExternalWrite`
    // (`project.external-write`) and carries no WebMcp surface:
    // in the browser the case is delivered to the host instead of
    // gaining filesystem access.
    proto(
        "editor-cli",
        "localization.apply_batch",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli localization-apply-batch",
        CapabilityEffect::ExternalWrite,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    // TASK-804: procedural world generation (`world_studio::generate`
    // over the pure seeded generator, TASK-225; canonical artifact
    // per the `world.generate` recipe, TASK-771 region regeneration
    // included) as the single inventoried contract behind the
    // `world-generate` subcommand — no new domain operation. The
    // contract writes the canonical world JSON to the host `--out`
    // path, so it is `ExternalWrite` (`project.external-write`) and
    // carries no WebMcp surface: in the browser the case is
    // delivered to the host instead of gaining filesystem access.
    proto(
        "editor-cli",
        "world.generate",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli world-generate",
        CapabilityEffect::ExternalWrite,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
    ),
    // TASK-805: validate and change one declared screen-flow
    // transition (the settings-over-pause escape edge) in a flow
    // config file as the single inventoried contract behind the
    // `screen-flow-set-transition` verb, which drives the pure
    // `editor_model::screen_flow::validate_config` gate
    // (TASK-630/778) — no new domain operation. The verb
    // reads/writes host files, so it is `ExternalWrite`
    // (`project.external-write`) and carries no WebMcp surface:
    // in the browser the case is delivered to the host instead of
    // gaining filesystem access.
    proto(
        "editor-cli",
        "screen_flow.set_transition",
        CapabilityStatus::Available,
        "editor-application",
        "editor-scene-cli screen-flow-set-transition",
        CapabilityEffect::ExternalWrite,
        SURFACES_CLI_SDK_MCP_CODEMODE,
        &[],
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
// predicates declared / implemented / authorized / verified.
// TASK-287: contract/effect/surfaces are literal fields of each
// inventory entry above (no derivation tables); [`passport_for`]
// adds only the small derivations that follow from them:
// - required_permission: from `effect` (frontend writes need
//   `session.write`, other writes `project.write`).
// - exception: the few justified context exceptions (see
//   `exception_of`).
// - implemented: `status != not-implemented`.
// - authorized: implemented AND at least one applicable surface
//   exposes the operation under that surface's permission model.
// - verified: implemented AND exercised by a contract test in the
//   adapter crate (`editor-application` binary tests for native
//   CLI/MCP/lens/code-mode ops). Frontend ops are not verified here
//   (their tests live in the frontend suite, outside this gate).
// - evidence (TASK-290): the [`EvidenceStatus`] the predicates
//   collapse to — `not-implemented` when not implemented,
//   `ui-only` for UI-only entries, `pass` when verified,
//   `available` otherwise. The booleans stay for the TASK-187
//   gate; `evidence` is their single-vocabulary rendering.

/// Derived contract passport for one inventory capability (TASK-187).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CapabilityPassport {
    /// Inventory id ([`CapabilityEntry::id`]).
    pub id: &'static str,
    /// Contract source: the registered entry point
    /// (`editor-scene-cli scene.create`, MCP tool name, frontend
    /// catalog kind) — the real dispatch backing the operation.
    pub contract: &'static str,
    /// Side-effect class.
    pub effect: CapabilityEffect,
    /// Permission an authorizing surface must hold.
    pub required_permission: &'static str,
    /// Surfaces with an applicable adapter for this operation.
    pub surfaces: &'static [CapabilitySurface],
    /// Explicit, justified context exception when the operation has
    /// no applicable surface; `None` otherwise. The gate fails when
    /// this is missing where required.
    pub exception: Option<&'static str>,
    /// Unified status (TASK-290): [`EvidenceStatus`] derived from
    /// the entry's availability variant and the verified predicate
    /// — the one spelling the inventory, this passport and the
    /// parity-matrix notes all share.
    pub evidence: EvidenceStatus,
    /// Declared in the canonical inventory.
    pub declared: bool,
    /// A working adapter backs the operation somewhere.
    pub implemented: bool,
    /// Implemented AND exposed on at least one applicable surface.
    pub authorized: bool,
    /// Implemented AND exercised by a contract test (see module note).
    pub verified: bool,
}

fn required_permission_of(entry: &CapabilityEntry, effect: CapabilityEffect) -> &'static str {
    // TASK-588: the unified game operations carry SEPARATE
    // permissions per mutating verb (generar/lanzar/detener/
    // cancelar/exportar are distinct grants, never one shared
    // external-write bucket): an MCP/Code Mode surface must be
    // able to authorize `game.build` without also authorizing
    // `game.play` or `game.export`. Reads keep `project.read`.
    if entry.api == "editor-build-cli" {
        return match entry.operation {
            "game.build" => "project.game.build",
            "game.play" => "project.game.play",
            "game.stop" => "project.game.stop",
            "game.cancel" => "project.game.cancel",
            "game.export" => "project.game.export",
            _ => "project.read",
        };
    }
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
    let implemented = entry.status != EvidenceStatus::NotImplemented;
    if surfaces.is_empty() {
        return Some("no applicable surface adapter; explicit context exception");
    }
    if !implemented {
        return Some("declared in the inventory; no working adapter on any surface yet");
    }
    if entry.status == EvidenceStatus::UiOnly {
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
    // Native ops: editor-application binary tests exercised the
    // real dispatch. Frontend ops: frontend suite only — not
    // claimed verified by this gate.
    matches!(
        entry.api,
        "editor-cli"
            | "editor-mcp"
            | "editor-lens"
            | "editor-playtest"
            | "editor-sdk"
            | "editor-codemode"
            | "editor-build-cli"
    )
}

/// Collapse an entry's availability variant plus its verified
/// predicate into the passport's single [`EvidenceStatus`]
/// (TASK-290). `pass` is claimed only where the contract gate in
/// the adapter crate exercised the dispatch (`verified_of`);
/// frontend `available` ops stay `available` here because their
/// tests live in the frontend suite, outside this gate.
fn evidence_of(entry: &CapabilityEntry, implemented: bool, verified: bool) -> EvidenceStatus {
    if !implemented {
        EvidenceStatus::NotImplemented
    } else if entry.status == EvidenceStatus::UiOnly {
        EvidenceStatus::UiOnly
    } else if verified {
        EvidenceStatus::Pass
    } else {
        EvidenceStatus::Available
    }
}

/// Derive the passport for one inventory entry. Pure function of the
/// entry; [`validate_passports`] re-derives and compares, so a
/// hand-edited or divergent passport is caught by the gate.
pub fn passport_for(entry: &CapabilityEntry) -> CapabilityPassport {
    let implemented = entry.status != EvidenceStatus::NotImplemented;
    let verified = verified_of(entry, implemented);
    CapabilityPassport {
        id: entry.id,
        contract: entry.contract,
        effect: entry.effect,
        required_permission: required_permission_of(entry, entry.effect),
        surfaces: entry.surfaces,
        exception: exception_of(entry, entry.surfaces),
        evidence: evidence_of(entry, implemented, verified),
        declared: true,
        implemented,
        authorized: implemented && !entry.surfaces.is_empty(),
        verified,
    }
}

/// Derive passports for the whole canonical inventory, in order.
pub fn passports() -> Vec<CapabilityPassport> {
    CAPABILITIES.iter().map(passport_for).collect()
}

// ─────────────────────────────────────────────────────────────────────────────
// Pure projections over the derived passports (TASK-714)
//
// The inventory above is the single contract source; consumers
// (discovery, servers, the WASM lane) *project* it instead of
// re-deriving capability names, schemas or surface sets. These
// helpers are pure functions of the inventory spelling and of a
// derived passport slice: they register nothing and mutate
// nothing, and every projection preserves the input order
// (inventory order for [`passports`] output).
// ─────────────────────────────────────────────────────────────────────────────

/// Family of a capability id: the segment before the first `.`
/// (`scene.create` → `scene`, `editor-playtest.verify` →
/// `editor-playtest`); an id without a dot is its own family.
/// Derived from the id spelling alone — no family table exists
/// anywhere to keep in sync.
pub fn capability_family(id: &str) -> &str {
    id.split('.').next().unwrap_or(id)
}

/// Look one passport up by inventory id in a derived set.
pub fn passport_by_id<'a>(
    passports: &'a [CapabilityPassport],
    id: &str,
) -> Option<&'a CapabilityPassport> {
    passports.iter().find(|passport| passport.id == id)
}

/// Project a derived passport set onto one surface, in input
/// (inventory) order. Pure surface-membership projection: it
/// does not filter by availability — [`capability_absence`]
/// names why a passport is absent from a surface, and callers
/// apply their own implemented/authorized/verified selectors.
pub fn passports_on_surface<'a>(
    passports: &'a [CapabilityPassport],
    surface: CapabilitySurface,
) -> Vec<&'a CapabilityPassport> {
    passports
        .iter()
        .filter(|passport| passport.surfaces.contains(&surface))
        .collect()
}

/// Why a capability is absent — from the inventory, or from one
/// named surface of it. The typed counterpart of an empty
/// projection result: discovery and plan validation cite the
/// absence variant instead of dropping the capability silently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityAbsence {
    /// No passport with that id exists in the derived set.
    NotInInventory,
    /// Declared in the inventory; no working adapter exists yet.
    NotImplemented,
    /// Frontend widget layer only; no protocol operation backs it.
    UiOnly,
    /// The passport declares itself not applicable to MCP/Code
    /// Mode (see [`passport_mcp_not_applicable`]) even though it
    /// lists other applicable surfaces.
    McpNotApplicable,
    /// Implemented nowhere the surface permission model can
    /// authorize (no applicable surface exposes it).
    NotAuthorized,
    /// Implemented and authorized, but not on the named surface.
    NotOnSurface,
    /// TASK-826: the consulted session does not hold the
    /// passport's `required_permission` (consultation axis
    /// only — [`capability_absence`] never reports this because
    /// it takes no granted set).
    PermissionNotGranted,
    /// TASK-826: the passport does not match the operation
    /// (exact id or family) named by the consultation.
    OperationMismatch,
}

impl CapabilityAbsence {
    /// Every variant, in the priority order [`capability_absence`]
    /// reports them (most specific cause first).
    pub const ALL: [CapabilityAbsence; 8] = [
        CapabilityAbsence::NotInInventory,
        CapabilityAbsence::NotImplemented,
        CapabilityAbsence::UiOnly,
        CapabilityAbsence::McpNotApplicable,
        CapabilityAbsence::NotAuthorized,
        CapabilityAbsence::NotOnSurface,
        CapabilityAbsence::PermissionNotGranted,
        CapabilityAbsence::OperationMismatch,
    ];

    /// Kebab-case wire name — the spelling absence notes cite.
    pub const fn wire_name(self) -> &'static str {
        match self {
            CapabilityAbsence::NotInInventory => "not-in-inventory",
            CapabilityAbsence::NotImplemented => "not-implemented",
            CapabilityAbsence::UiOnly => "ui-only",
            CapabilityAbsence::McpNotApplicable => "mcp-not-applicable",
            CapabilityAbsence::NotAuthorized => "not-authorized",
            CapabilityAbsence::NotOnSurface => "not-on-surface",
            CapabilityAbsence::PermissionNotGranted => "permission-not-granted",
            CapabilityAbsence::OperationMismatch => "operation-mismatch",
        }
    }
}

/// The absence reason for one capability on one surface, or
/// `None` when the capability is present there. `passport` is
/// the derived-set lookup result (`None` → [`CapabilityAbsence::NotInInventory`]);
/// `surface: None` asks only whether the capability is usable
/// on any surface. Causes are reported most-specific first:
/// not implemented and ui-only outrank surface membership, and
/// the MCP/CodeMode not-applicable exception outranks
/// not-on-surface (the passport *does* declare other surfaces —
/// the exception is the reason this one is absent).
pub fn capability_absence(
    passport: Option<&CapabilityPassport>,
    surface: Option<CapabilitySurface>,
) -> Option<CapabilityAbsence> {
    let Some(passport) = passport else {
        return Some(CapabilityAbsence::NotInInventory);
    };
    if !passport.implemented {
        return Some(CapabilityAbsence::NotImplemented);
    }
    if passport.evidence == EvidenceStatus::UiOnly {
        return Some(CapabilityAbsence::UiOnly);
    }
    if matches!(
        surface,
        Some(CapabilitySurface::Mcp | CapabilitySurface::CodeMode)
    ) && passport_mcp_not_applicable(passport)
    {
        return Some(CapabilityAbsence::McpNotApplicable);
    }
    if !passport.authorized {
        return Some(CapabilityAbsence::NotAuthorized);
    }
    if surface.is_some_and(|surface| !passport.surfaces.contains(&surface)) {
        return Some(CapabilityAbsence::NotOnSurface);
    }
    None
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
        // TASK-588: the typed game operation (`editor-build-cli`,
        // TASK-587) backs one MCP tool per operation (`game.plan`,
        // `game.build`, ...), exactly like `editor-cli` ops.
        "editor-build-cli" => Some(entry.operation.to_string()),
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
            || (want_codemode && !passport.surfaces.contains(&CapabilitySurface::CodeMode))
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

/// Code Mode tools derived from the catalog (TASK-195):
/// `(tool name, passport id)` for tools applicable to both MCP
/// and Code Mode, deduplicated. This is the FULL derivation,
/// including `external-write`-effect tools; the
/// `editor-code-mode` default allowlist filters those out unless
/// `--allow-external-write` is passed (TASK-305).
pub fn derived_codemode_tools() -> Vec<(String, &'static str)> {
    derived_tools(true)
}

// ─────────────────────────────────────────────────────────────────────────────
// WebMCP derivation (TASK-196)
//
// The browser WebMCP tool list is DERIVED from the same passports —
// never hand-listed in the frontend adapter:
// - an entry yields a WebMCP tool when it is implemented and its
//   passport surfaces include `WebMcp` (session-executable ops carry
//   the `WebMcp` surface as a literal entry field, TASK-287;
//   external-write, asset-bridge and logic/animation ops
//   deliberately carry no WebMcp surface, except the TASK-794 rig
//   ops, the TASK-796 level lane, the TASK-795 animation lane and
//   the TASK-797 logic lane);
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
        if passport.evidence != expected.evidence {
            errors.push(format!(
                "{}: evidence diverges (passport {:?}, derived {:?})",
                passport.id, passport.evidence, expected.evidence
            ));
        }
        let needs_exception = passport.surfaces.is_empty()
            || !passport.implemented && !passport.surfaces.is_empty()
            || entry.status == EvidenceStatus::UiOnly;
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

// ─────────────────────────────────────────────────────────────────────────────
// Channel view (TASK-793)
//
// A derived passport is a *published contract*: it names the entry
// point and the surfaces that may expose it, but inventory presence
// alone credits neither reachability in a concrete session nor an
// executed effect. This projection keeps the three axes separate so
// no consumer has to guess which one a `pass` came from:
//
// - published: the passport fields verbatim (contract, effect,
//   required permission, surfaces, static evidence). The required
//   permission is *reported, never granted* here — appearing in the
//   inventory attributes no permission to any session.
// - session availability: whether the operation is reachable in
//   this session, from [`capability_absence`] plus the caller's
//   `surface_reachable` evidence (real discovery / a wired handler
//   in the running session). UI-only entries stay `visual-only`
//   even though their contract text is published: there is no
//   protocol operation to dispatch.
// - last checked effect: an explicit caller-supplied record of the
//   last execution observed in this session, with its document
//   revision and cause. Absent means `not-run` — never upgraded by
//   the static passport evidence.
// ─────────────────────────────────────────────────────────────────────────────

/// Session reachability of one capability, derived by
/// [`channel_view`] from its passport plus caller-supplied session
/// evidence. Distinct from the passport's static predicates: a
/// `verified` passport can still be absent, visual-only or simply
/// unreachable in the session being consulted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SessionAvailability {
    /// Declared on the consulted surface and reachable in this
    /// session (discovery/handler evidence supplied by the caller).
    Available,
    /// Frontend widget layer only; no protocol operation backs it
    /// in any session (visual-only action).
    VisualOnly,
    /// Declared in the inventory; no working adapter exists yet.
    NotImplemented,
    /// Implemented and authorized, but not on the consulted surface.
    NotOnSurface,
    /// Declared not applicable to MCP/Code Mode by passport exception.
    McpNotApplicable,
    /// No applicable surface can authorize the operation.
    NotAuthorized,
    /// Declared on the consulted surface, but the caller supplied
    /// no discovery/handler evidence that this session reaches it.
    SurfaceAbsent,
}

impl SessionAvailability {
    /// Kebab-case wire name — the spelling channel views cite.
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::VisualOnly => "visual-only",
            Self::NotImplemented => "not-implemented",
            Self::NotOnSurface => "not-on-surface",
            Self::McpNotApplicable => "mcp-not-applicable",
            Self::NotAuthorized => "not-authorized",
            Self::SurfaceAbsent => "surface-absent",
        }
    }
}

/// Outcome of the last effect a session actually checked for one
/// capability (see [`CheckedEffect`]). Execution-evidence axis of
/// [`EvidenceStatus`] with the denial outcome spelled out; an
/// absent record reads as `NotRun`, never as `Pass`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckedOutcome {
    /// The operation executed and its effect was read back.
    Pass,
    /// The operation executed and failed; `cause` names why.
    Failed,
    /// The exposing surface refused the operation (permission);
    /// `cause` names the required permission/flag.
    Denied,
    /// Not executed (or not supplied) in this session.
    NotRun,
}

impl CheckedOutcome {
    /// Kebab-case wire name.
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Failed => "failed",
            Self::Denied => "denied",
            Self::NotRun => "not-run",
        }
    }
}

/// The last effect one session checked for a capability, supplied
/// by the caller from real execution (a dispatch response read
/// back against the stored document, a step outcome, ...). The
/// inventory never fabricates this record: `None` in
/// [`channel_view`] means no effect was checked.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CheckedEffect {
    /// Surface the effect was observed on.
    pub surface: CapabilitySurface,
    /// Document revision the effect was checked against/after,
    /// when the channel reports one.
    pub revision: Option<String>,
    /// What happened.
    pub outcome: CheckedOutcome,
    /// Human-readable cause: read-back proof on pass, typed
    /// failure/denial reason otherwise.
    pub cause: String,
}

/// Three-axis view of one capability for one consultation
/// (TASK-793): published contract, session availability and last
/// checked effect, kept separate by construction.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CapabilityChannelView {
    /// Inventory id ([`CapabilityPassport::id`]).
    pub id: &'static str,
    /// Published contract source, verbatim from the passport.
    pub contract: &'static str,
    /// Published side-effect class.
    pub effect: CapabilityEffect,
    /// Permission an authorizing surface must hold. Reported,
    /// never granted by this view.
    pub required_permission: &'static str,
    /// Surfaces the passport declares applicable.
    pub surfaces: &'static [CapabilitySurface],
    /// Static passport evidence (declaration signal from the
    /// adapter crate's contract gate) — *not* a session effect.
    pub published_evidence: EvidenceStatus,
    /// Passport predicates, verbatim.
    pub declared: bool,
    pub implemented: bool,
    pub authorized: bool,
    /// Static verified predicate; see [`Self::published_evidence`].
    pub verified_static: bool,
    /// Always `false`: inventory derivation cannot grant a
    /// permission to any session. Surfaces authorize separately.
    pub permission_granted: bool,
    /// Session reachability (see [`SessionAvailability`]).
    pub session_availability: SessionAvailability,
    /// Cause naming why the session axis reads as it does.
    pub session_cause: String,
    /// Last effect this session checked, when the caller supplied
    /// one. `None` reads as not-run (see [`Self::last_effect_outcome`]).
    pub last_effect: Option<CheckedEffect>,
}

impl CapabilityChannelView {
    /// Whether this consultation is a visual-only action: published
    /// in the inventory, but backed by no protocol operation in any
    /// session.
    pub const fn is_visual_only(&self) -> bool {
        matches!(self.session_availability, SessionAvailability::VisualOnly)
    }

    /// Outcome of the last checked effect; `NotRun` when the caller
    /// supplied none. Static passport evidence never substitutes.
    pub const fn last_effect_outcome(&self) -> CheckedOutcome {
        match &self.last_effect {
            Some(effect) => effect.outcome,
            None => CheckedOutcome::NotRun,
        }
    }

    /// Cause of the last checked effect, or the standing not-run
    /// explanation when none was supplied.
    pub fn last_effect_cause(&self) -> String {
        match &self.last_effect {
            Some(effect) => effect.cause.clone(),
            None => "no checked effect supplied for this session; inventory \
                     presence and static passport evidence are not execution \
                     evidence (not-run)"
                .to_string(),
        }
    }
}

/// Project one passport onto the three TASK-793 axes for a single
/// consultation. `surface` names the consulted surface (`None`
/// asks about any surface); `surface_reachable` is the caller's
/// real discovery/handler evidence for this session and is only
/// consulted when the passport declares the surface applicable;
/// `last_effect` is the caller's record of the last execution it
/// actually observed, if any. Pure: registers nothing, grants
/// nothing, and never upgrades inventory presence into an effect.
pub fn channel_view(
    passport: &CapabilityPassport,
    surface: Option<CapabilitySurface>,
    surface_reachable: bool,
    last_effect: Option<CheckedEffect>,
) -> CapabilityChannelView {
    let (session_availability, session_cause) = match capability_absence(Some(passport), surface) {
        Some(CapabilityAbsence::UiOnly) => (
            SessionAvailability::VisualOnly,
            format!(
                "ui-only: '{}' lives in the frontend widget layer; no protocol \
                 operation backs it in this or any session (visual-only action){}",
                passport.id,
                passport
                    .exception
                    .map(|e| format!(" — declared exception: {e}"))
                    .unwrap_or_default(),
            ),
        ),
        Some(CapabilityAbsence::NotImplemented) => (
            SessionAvailability::NotImplemented,
            format!(
                "'{}' is declared in the inventory but not implemented; no \
                 session can dispatch it",
                passport.id
            ),
        ),
        Some(CapabilityAbsence::McpNotApplicable) => (
            SessionAvailability::McpNotApplicable,
            format!(
                "'{}' declares itself not applicable to MCP/Code Mode{}",
                passport.id,
                passport
                    .exception
                    .map(|e| format!(": {e}"))
                    .unwrap_or_default(),
            ),
        ),
        Some(CapabilityAbsence::NotAuthorized) => (
            SessionAvailability::NotAuthorized,
            format!(
                "'{}' is implemented nowhere a surface permission model can \
                 authorize it (no applicable surface)",
                passport.id
            ),
        ),
        Some(CapabilityAbsence::NotOnSurface) => (
            SessionAvailability::NotOnSurface,
            format!(
                "passport '{}' does not expose surface {:?} (surfaces: {:?}); \
                 the published contract applies on its declared surfaces only",
                passport.id, surface, passport.surfaces
            ),
        ),
        Some(CapabilityAbsence::NotInInventory) => (
            SessionAvailability::SurfaceAbsent,
            format!(
                "'{}' has no passport in the derived set; nothing is published \
                 for this consultation",
                passport.id
            ),
        ),
        // Consultation-only causes (TASK-826): `capability_absence`
        // never returns them, so this arm is defensive only — a
        // consultation verdict travels on `ConsultedCapability`,
        // not on the session axis.
        Some(CapabilityAbsence::PermissionNotGranted | CapabilityAbsence::OperationMismatch) => (
            SessionAvailability::SurfaceAbsent,
            format!(
                "'{}' is absent from this consultation by a cause \
                 capability_absence does not report",
                passport.id
            ),
        ),
        None if surface_reachable => (
            SessionAvailability::Available,
            match surface {
                Some(surface) => format!(
                    "declared on surface {surface:?} and reachable in this \
                     session (caller-supplied discovery/handler evidence)"
                ),
                None => "declared on at least one surface and reachable in this \
                         session (caller-supplied discovery/handler evidence)"
                    .to_string(),
            },
        ),
        None => (
            SessionAvailability::SurfaceAbsent,
            match surface {
                Some(surface) => format!(
                    "declared on surface {surface:?}, but no discovery/handler \
                     evidence for this session was supplied; inventory presence \
                     alone does not make '{}' reachable here",
                    passport.id
                ),
                None => format!(
                    "declared on surfaces {:?}, but no discovery/handler \
                     evidence for this session was supplied; inventory presence \
                     alone does not make '{}' reachable here",
                    passport.surfaces, passport.id
                ),
            },
        ),
    };
    CapabilityChannelView {
        id: passport.id,
        contract: passport.contract,
        effect: passport.effect,
        required_permission: passport.required_permission,
        surfaces: passport.surfaces,
        published_evidence: passport.evidence,
        declared: passport.declared,
        implemented: passport.implemented,
        authorized: passport.authorized,
        verified_static: passport.verified,
        permission_granted: false,
        session_availability,
        session_cause,
        last_effect,
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Pre-context consultation (TASK-826)
//
// Clients (SDK, CLI, MCP) consult capabilities BEFORE any
// context is delivered to a caller. This pure filter is that
// gate over the derived passports — the one contract every
// client surface reads instead of re-deriving its own list:
//
// - operation: an exact passport id, or a family name
//   (`capability_family`) when the caller asks for a whole
//   family; `None` asks for every operation. A requested
//   operation that matches nothing offers nothing — the
//   filter never broadens past the request.
// - destination: the consulted surface (`Cli`/`Sdk`/`Mcp`/…),
//   via the same typed absence causes as `capability_absence`.
// - permission: the session's granted permissions, when the
//   caller supplies them. A passport whose
//   `required_permission` is not granted is excluded with
//   `PermissionNotGranted` (or listed with
//   `permission_granted == false` when unavailable entries are
//   requested). `None` means the permission axis was not
//   supplied (legacy callers): nothing is granted and nothing
//   is filtered out on this axis. Grants here are the
//   *consulting session's own* grants, asserted by the surface
//   that owns the session; the dispatch gate of that surface
//   remains the only authority that can refuse an execution.
// - selection: deliberately NOT an axis of this filter —
//   passports carry no per-selection applicability, and
//   inventing one would diverge from the inventory. Callers
//   resolve the selection first (discovery fails typed on a
//   stale ref before consulting), so a stale selection never
//   reaches this gate and no context is delivered for it.
//
// The consultation delivers passport metadata only: no images
// or traces are embedded or promised by a hit. Media loads
// on demand through the explicit lens/asset operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapabilityConsultationRequest<'a> {
    /// Exact passport id, or a family name (`entity`) for the
    /// whole family; `None` requests every operation.
    pub operation: Option<&'a str>,
    /// Destination surface; `None` asks about any surface.
    pub surface: Option<CapabilitySurface>,
    /// Permissions the consulted session holds; `None` when
    /// the caller supplies no permission axis (nothing is
    /// granted, nothing is permission-filtered).
    pub granted_permissions: Option<&'a [&'a str]>,
    /// List unavailable passports that apply to the consulted
    /// destination (not implemented, ui-only, or
    /// permission-not-granted) flagged instead of excluding
    /// them. Operation mismatch and not-on-destination
    /// absences are never listed: they are outside the
    /// request itself.
    pub include_unavailable: bool,
}

/// One passport a consultation offers, with the consulted
/// session's permission verdict for it (TASK-826).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConsultedCapability<'a> {
    /// The offered passport (borrowed from the consulted set).
    pub passport: &'a CapabilityPassport,
    /// Whether the consulted session's granted set (when
    /// supplied) contains this passport's required permission.
    pub permission_granted: bool,
}

impl ConsultedCapability<'_> {
    /// The three-axis channel view ([`channel_view`]) for this
    /// consulted passport, with `permission_granted` carrying
    /// the consultation verdict instead of `channel_view`'s
    /// standing `false`.
    pub fn channel_view(
        &self,
        surface: Option<CapabilitySurface>,
        surface_reachable: bool,
        last_effect: Option<CheckedEffect>,
    ) -> CapabilityChannelView {
        let mut view = channel_view(self.passport, surface, surface_reachable, last_effect);
        view.permission_granted = self.permission_granted;
        view
    }
}

/// Result of one [`consult_capabilities`] call (TASK-826):
/// offered passports in inventory order, plus every excluded
/// passport with its typed cause — an exclusion is explained,
/// never silently dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityConsultation<'a> {
    /// Passports matching the operation, destination and
    /// permission axes (plus unavailable ones when requested).
    pub offered: Vec<ConsultedCapability<'a>>,
    /// `(passport id, cause)` for every passport not offered.
    pub excluded: Vec<(&'static str, CapabilityAbsence)>,
}

/// The consultation absence cause for one passport, or `None`
/// when the passport is offered. Causes are reported most
/// specific to the request first: operation mismatch (outside
/// the request), then the surface axes of
/// [`capability_absence`], then the missing permission.
pub fn capability_consultation_absence(
    passport: &CapabilityPassport,
    request: &CapabilityConsultationRequest<'_>,
) -> Option<CapabilityAbsence> {
    if let Some(operation) = request.operation
        && passport.id != operation
        && capability_family(passport.id) != operation
    {
        return Some(CapabilityAbsence::OperationMismatch);
    }
    if let Some(absence) = capability_absence(Some(passport), request.surface) {
        return Some(absence);
    }
    if let Some(granted) = request.granted_permissions
        && !granted.contains(&passport.required_permission)
    {
        return Some(CapabilityAbsence::PermissionNotGranted);
    }
    None
}

/// Filter a derived passport set by operation, destination
/// and granted permission before any context is delivered
/// (TASK-826 AC4). Pure: registers nothing, grants nothing
/// beyond reporting the caller-supplied session grants, and
/// preserves inventory order in both halves.
pub fn consult_capabilities<'a>(
    passports: &'a [CapabilityPassport],
    request: &CapabilityConsultationRequest<'_>,
) -> CapabilityConsultation<'a> {
    let mut offered = Vec::new();
    let mut excluded = Vec::new();
    for passport in passports {
        let permission_granted = request
            .granted_permissions
            .is_some_and(|granted| granted.contains(&passport.required_permission));
        match capability_consultation_absence(passport, request) {
            None => offered.push(ConsultedCapability {
                passport,
                permission_granted,
            }),
            Some(CapabilityAbsence::OperationMismatch) => {
                excluded.push((passport.id, CapabilityAbsence::OperationMismatch));
            }
            // Listing unavailable entries shows the ones that
            // apply to the consulted destination but fail an
            // availability/permission axis — never entries the
            // destination does not expose at all (not-on-surface,
            // mcp-not-applicable and not-authorized stay
            // excluded, as the discovery projection always did).
            Some(
                CapabilityAbsence::NotImplemented
                | CapabilityAbsence::UiOnly
                | CapabilityAbsence::PermissionNotGranted,
            ) if request.include_unavailable
                && request
                    .surface
                    .is_none_or(|surface| passport.surfaces.contains(&surface)) =>
            {
                offered.push(ConsultedCapability {
                    passport,
                    permission_granted,
                });
            }
            Some(cause) => excluded.push((passport.id, cause)),
        }
    }
    CapabilityConsultation { offered, excluded }
}

/// Contrast one channel's derived (published) tool surface with
/// what the real channel actually does (TASK-793 AC2/AC3). Pure
/// validator over caller-supplied lists; an empty result is the
/// only success, and every defect is named explicitly:
///
/// - published but absent from real discovery;
/// - announced by real discovery but never published (uncontracted
///   surface — no derived catalog may silently grow one);
/// - published/discovered with no wired handler (announced tools
///   whose dispatch cannot execute them);
/// - exercised tools whose handler returned an empty response
///   (`exercised` pairs carry `nonempty_effect == false`): an empty
///   success credits no effect.
///
/// `exercised` claims an effect for exactly the listed tools, so
/// claiming one for a tool with no handler is itself an error.
/// No success is recorded anywhere else: producing zero errors
/// here is the whole verdict, and no manual catalog stands in for
/// the derived lists the callers pass in.
pub fn channel_coverage_errors(
    published: &[String],
    discovered: &[String],
    handled: &[String],
    exercised: &[(String, bool)],
) -> Vec<String> {
    let mut errors: Vec<String> = Vec::new();
    let mut seen_discovered: Vec<&str> = Vec::new();
    for tool in discovered {
        if seen_discovered.contains(&tool.as_str()) {
            errors.push(format!(
                "{tool}: duplicate entry in real discovery on this channel"
            ));
        }
        seen_discovered.push(tool.as_str());
    }
    for tool in published {
        if !discovered.iter().any(|d| d == tool) {
            errors.push(format!(
                "{tool}: published by the derived passport surface but absent \
                 from real discovery on this channel"
            ));
            continue;
        }
        if !handled.iter().any(|h| h == tool) {
            errors.push(format!(
                "{tool}: published/discovered without a wired handler on this \
                 channel; dispatch cannot execute it"
            ));
        }
    }
    for tool in discovered {
        if !published.iter().any(|p| p == tool) {
            errors.push(format!(
                "{tool}: announced by real discovery but not published by any \
                 derived passport (uncontracted surface)"
            ));
        }
    }
    for (tool, nonempty_effect) in exercised {
        if !handled.iter().any(|h| h == tool) {
            errors.push(format!(
                "{tool}: an exercised effect is claimed for a tool with no \
                 wired handler on this channel"
            ));
        } else if !nonempty_effect {
            errors.push(format!(
                "{tool}: handler exercised but returned an empty response; no \
                 effect can be credited (empty success is not coverage)"
            ));
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_entry(
        id: &'static str,
        api: &'static str,
        status: EvidenceStatus,
        surfaces: &'static [CapabilitySurface],
    ) -> CapabilityEntry {
        CapabilityEntry {
            id,
            api,
            operation: id,
            status,
            adapter: "editor-application",
            contract: "synthetic-cli op",
            effect: CapabilityEffect::Read,
            surfaces,
            ui_only_surfaces: &[],
        }
    }

    #[test]
    fn family_derives_from_id_spelling() {
        assert_eq!(capability_family("scene.create"), "scene");
        assert_eq!(
            capability_family("editor-playtest.verify"),
            "editor-playtest"
        );
        assert_eq!(capability_family("change_set.apply"), "change_set");
        assert_eq!(capability_family("nodot"), "nodot");
        assert_eq!(capability_family(""), "");
        // Every inventoried id has a non-empty family and the
        // family is a prefix of the id (no table to drift).
        for entry in CAPABILITIES {
            let family = capability_family(entry.id);
            assert!(!family.is_empty(), "{} family must be non-empty", entry.id);
            assert!(
                entry.id.starts_with(family),
                "{} must start with its family {family}",
                entry.id
            );
        }
    }

    #[test]
    fn surface_projection_preserves_inventory_order() {
        let derived = passports();
        for surface in [
            CapabilitySurface::Gui,
            CapabilitySurface::Cli,
            CapabilitySurface::Sdk,
            CapabilitySurface::Mcp,
            CapabilitySurface::WebMcp,
            CapabilitySurface::CodeMode,
        ] {
            let projected = passports_on_surface(&derived, surface);
            let expected: Vec<&str> = CAPABILITIES
                .iter()
                .filter(|entry| entry.surfaces.contains(&surface))
                .map(|entry| entry.id)
                .collect();
            let actual: Vec<&str> = projected.iter().map(|passport| passport.id).collect();
            assert_eq!(
                actual, expected,
                "{surface:?} projection must follow inventory order"
            );
            for passport in &projected {
                assert!(
                    passport.surfaces.contains(&surface),
                    "{} projected without its surface",
                    passport.id
                );
            }
        }
    }

    #[test]
    fn surface_sets_keep_cli_sdk_and_mcp_codemode_parity() {
        // TASK-714 AC2: the surfaces sharing one dispatch (CLI/SDK)
        // and the MCP/CodeMode pair (bridge forwards to MCP) project
        // equivalently — this pins the relations the current
        // inventory declares, derived from the data itself.
        let derived = passports();
        let ids_on = |surface: CapabilitySurface| -> Vec<&'static str> {
            passports_on_surface(&derived, surface)
                .iter()
                .map(|passport| passport.id)
                .collect()
        };
        let cli = ids_on(CapabilitySurface::Cli);
        let sdk = ids_on(CapabilitySurface::Sdk);
        for id in &cli {
            assert!(
                sdk.contains(id),
                "CLI capability {id} must also project on SDK"
            );
        }
        let mcp = ids_on(CapabilitySurface::Mcp);
        let codemode = ids_on(CapabilitySurface::CodeMode);
        for id in &mcp {
            assert!(
                codemode.contains(id),
                "MCP capability {id} must also project on CodeMode"
            );
        }
        // The derived tool lists obey the same relation: every
        // CodeMode tool is an MCP tool (CodeMode adds no surface
        // of its own beyond the bridge to MCP).
        let mcp_derived = derived_mcp_tools();
        let mcp_tools: Vec<&str> = mcp_derived.iter().map(|(name, _)| name.as_str()).collect();
        for (name, _) in derived_codemode_tools() {
            assert!(
                mcp_tools.contains(&name.as_str()),
                "CodeMode tool {name} must also derive as an MCP tool"
            );
        }
    }

    #[test]
    fn absence_reason_names_each_cause() {
        use CapabilitySurface::{Cli, Gui, Mcp, Sdk};
        // Not in the derived set at all.
        assert_eq!(
            capability_absence(None, Some(Mcp)),
            Some(CapabilityAbsence::NotInInventory)
        );
        assert_eq!(
            capability_absence(None, None),
            Some(CapabilityAbsence::NotInInventory)
        );
        // Declared, not implemented (synthetic in-memory entry).
        let declared = passport_for(&synthetic_entry(
            "future.thing",
            "editor-cli",
            EvidenceStatus::NotImplemented,
            &[Cli, Sdk],
        ));
        assert_eq!(
            capability_absence(Some(&declared), Some(Cli)),
            Some(CapabilityAbsence::NotImplemented)
        );
        // UI-only outranks surface membership.
        let ui_only = passport_for(&synthetic_entry(
            "edit.synthetic",
            "frontend-workspace",
            EvidenceStatus::UiOnly,
            &[Gui],
        ));
        assert_eq!(
            capability_absence(Some(&ui_only), Some(Mcp)),
            Some(CapabilityAbsence::UiOnly)
        );
        // The MCP/CodeMode exception outranks not-on-surface:
        // selection.resolve declares Cli/Sdk and is explicitly
        // not applicable to MCP (TASK-271).
        let derived = passports();
        let selection = passport_by_id(&derived, "selection.resolve").expect("inventoried");
        assert_eq!(
            capability_absence(Some(selection), Some(Mcp)),
            Some(CapabilityAbsence::McpNotApplicable)
        );
        assert_eq!(capability_absence(Some(selection), Some(Cli)), None);
        // Implemented elsewhere, absent on the named surface.
        let edit_delete = passport_by_id(&derived, "edit.delete").expect("inventoried");
        assert_eq!(
            capability_absence(Some(edit_delete), Some(Mcp)),
            Some(CapabilityAbsence::NotOnSurface)
        );
        assert_eq!(capability_absence(Some(edit_delete), None), None);
        // Wire names are the spellings absence notes cite.
        let names: Vec<&str> = CapabilityAbsence::ALL
            .iter()
            .map(|a| a.wire_name())
            .collect();
        assert_eq!(
            names,
            [
                "not-in-inventory",
                "not-implemented",
                "ui-only",
                "mcp-not-applicable",
                "not-authorized",
                "not-on-surface",
                "permission-not-granted",
                "operation-mismatch"
            ]
        );
    }

    #[test]
    fn channel_view_keeps_the_three_axes_separate() {
        let entry = synthetic_entry(
            "entity.create",
            "editor-cli",
            EvidenceStatus::Available,
            SURFACES_ALL,
        );
        let passport = passport_for(&entry);
        // No session effect supplied: static evidence must not
        // upgrade the last-effect axis, and no permission is granted.
        let view = channel_view(&passport, Some(CapabilitySurface::Mcp), true, None);
        assert_eq!(view.session_availability, SessionAvailability::Available);
        assert_eq!(view.last_effect_outcome(), CheckedOutcome::NotRun);
        assert!(
            view.last_effect_cause().contains("no checked effect"),
            "not-run cause must be explicit: {}",
            view.last_effect_cause()
        );
        assert!(!view.permission_granted, "inventory grants no permission");
        assert_eq!(view.required_permission, passport.required_permission);
        assert_eq!(view.contract, passport.contract);
        // Declared but unreachable in this session: surface-absent,
        // cause named — never silently available.
        let absent = channel_view(&passport, Some(CapabilitySurface::Mcp), false, None);
        assert_eq!(
            absent.session_availability,
            SessionAvailability::SurfaceAbsent
        );
        assert!(
            absent.session_cause.contains("no discovery/handler"),
            "absent cause: {}",
            absent.session_cause
        );
        // A supplied checked effect passes through with revision+cause.
        let checked = channel_view(
            &passport,
            Some(CapabilitySurface::Mcp),
            true,
            Some(CheckedEffect {
                surface: CapabilitySurface::Mcp,
                revision: Some("rev-1".to_string()),
                outcome: CheckedOutcome::Pass,
                cause: "tools/call read-back matched the stored revision".to_string(),
            }),
        );
        assert_eq!(checked.last_effect_outcome(), CheckedOutcome::Pass);
        assert_eq!(
            checked.last_effect.as_ref().unwrap().revision.as_deref(),
            Some("rev-1")
        );
    }

    #[test]
    fn channel_view_marks_ui_only_as_visual_only() {
        let entry = synthetic_entry(
            "editor.selectEntity",
            "frontend-editor-commands",
            EvidenceStatus::UiOnly,
            SURFACES_GUI_ONLY,
        );
        let passport = passport_for(&entry);
        let view = channel_view(&passport, Some(CapabilitySurface::Gui), true, None);
        assert_eq!(view.session_availability, SessionAvailability::VisualOnly);
        assert!(view.is_visual_only());
        assert!(
            view.session_cause.contains("visual-only"),
            "visual-only cause: {}",
            view.session_cause
        );
        assert_eq!(view.last_effect_outcome(), CheckedOutcome::NotRun);
    }

    #[test]
    fn channel_coverage_names_missing_handlers_and_empty_effects() {
        let strings = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let published = strings(&["entity.create", "rig.get"]);
        let discovered = published.clone();
        // Positive control: everything published is discovered,
        // handled and exercised with a non-empty effect.
        let exercised_ok = vec![
            ("entity.create".to_string(), true),
            ("rig.get".to_string(), true),
        ];
        assert!(
            channel_coverage_errors(&published, &discovered, &published, &exercised_ok).is_empty(),
            "fully covered channel must produce no errors"
        );
        // AC3 deliberate defect 1: rig.get published+discovered but
        // with no wired handler — coverage must fail naming it.
        let handled = strings(&["entity.create"]);
        let errors = channel_coverage_errors(&published, &discovered, &handled, &[]);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("rig.get") && e.contains("without a wired handler")),
            "missing-handler error must name rig.get: {errors:?}"
        );
        // AC3 deliberate defect 2: handler wired but exercised with
        // an empty response — coverage must fail naming it, and
        // must never record that empty success as coverage.
        let exercised_empty = vec![
            ("entity.create".to_string(), true),
            ("rig.get".to_string(), false),
        ];
        let errors = channel_coverage_errors(&published, &discovered, &published, &exercised_empty);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("rig.get") && e.contains("empty response")),
            "empty-response error must name rig.get: {errors:?}"
        );
        // Published but absent from discovery, and an uncontracted
        // discovery extra, each fail naming the tool.
        let errors = channel_coverage_errors(
            &published,
            &strings(&["entity.create", "scene.teleport"]),
            &published,
            &[],
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("rig.get") && e.contains("absent")),
            "undiscovered published tool must be named: {errors:?}"
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("scene.teleport") && e.contains("uncontracted")),
            "unpublished discovered tool must be named: {errors:?}"
        );
    }
}
