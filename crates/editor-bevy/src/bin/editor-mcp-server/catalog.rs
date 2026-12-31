//! MCP tool catalog assembly (TASK-660, extracted from the
//! TASK-195 derivation that used to live in the binary): pure,
//! stdio-free construction of the `tools/list` surface from the
//! capability passports — the single source of availability —
//! plus the native definitions and the generic argument table.
//! The session/stdio transport in the parent binary consumes
//! [`assemble_catalog`]; the tests below exercise it directly
//! with synthetic catalogs (duplicates, disabled operations).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use editor_protocol::{
    CapabilityEffect, CapabilityPassport, CapabilitySurface, passport_mcp_not_applicable,
};
use rmcp::model::{Tool, ToolAnnotations};
use serde_json::{Map, Value, json};

/// Hard page-size cap for `discover`, `inspect` and `scene.list`
/// (advertised in the native schemas below and enforced by the
/// transport's pagination helpers — one definition only).
pub(crate) const MAX_PAGE_LIMIT: u64 = 100;

/// Game-operation tools routed to `execute_game` in the parent
/// binary's dispatch (TASK-793: single source — dispatch branches
/// on this list, and the handler-coverage test below binds it to
/// the native definitions, so a derived game tool can neither be
/// announced without its dispatch branch nor branch without a
/// definition).
pub(crate) const GAME_TOOLS: &[&str] = &[
    "game.plan",
    "game.play",
    "game.stop",
    "game.build",
    "game.status",
    "game.cancel",
    "game.export",
    "game.verify",
];

/// Runtime-session tools routed to `execute_runtime` in the parent
/// binary's dispatch (same single-source binding as
/// [`GAME_TOOLS`]).
pub(crate) const RUNTIME_TOOLS: &[&str] = &[
    "runtime.launch",
    "runtime.inspect",
    "runtime.step",
    "runtime.tape",
    "runtime.batch",
    "runtime.cancel",
    "runtime.close",
];

/// Why a catalog cannot be assembled. Production wiring turns
/// either variant into a loud startup/list failure (fail closed)
/// instead of announcing a corrupt surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CatalogError {
    /// Two definitions compete for one tool name (in the derived
    /// list or in the native definitions).
    DuplicateTool(String),
    /// A derived tool names a passport absent from the catalog.
    UnknownPassport(String),
}

/// Assemble the `tools/list` surface (TASK-195 semantics,
/// TASK-660 home): one tool per derived entry, in derivation
/// order. Native tools reuse their bespoke definitions; generic
/// tools get a schema generated from [`GENERIC_OPS`]. Every
/// description carries the passport's effect and required
/// permission, and annotations expose the
/// read-only/destructive/open-world hints.
///
/// Availability has exactly one source — the passports:
/// entries whose passport is not implemented, has no MCP
/// surface, or declares itself MCP-not-applicable are never
/// announced, even if a caller hands them in `derived` (the
/// production [`editor_protocol::derived_mcp_tools`] already
/// filters them). Duplicate names (derived or native) and
/// unknown passports are rejected with [`CatalogError`].
pub(crate) fn assemble_catalog(
    derived: &[(String, &'static str)],
    passports: &[CapabilityPassport],
    native: Vec<Tool>,
    generic_ops: &[GenericOp],
) -> Result<Vec<Tool>, CatalogError> {
    let mut native_by_name: HashMap<String, Tool> = HashMap::new();
    for tool in native {
        let name = tool.name.to_string();
        if native_by_name.insert(name.clone(), tool).is_some() {
            return Err(CatalogError::DuplicateTool(name));
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Tool> = Vec::new();
    for (name, passport_id) in derived {
        if !seen.insert(name.clone()) {
            return Err(CatalogError::DuplicateTool(name.clone()));
        }
        let passport = passports
            .iter()
            .find(|p| p.id == *passport_id)
            .ok_or_else(|| CatalogError::UnknownPassport((*passport_id).to_string()))?;
        if !passport.implemented
            || !passport.surfaces.contains(&CapabilitySurface::Mcp)
            || passport_mcp_not_applicable(passport)
        {
            continue;
        }
        let mut tool = if let Some(native_tool) = native_by_name.get(name) {
            native_tool.clone()
        } else if let Some(op) = generic_ops.iter().find(|op| op.operation == name.as_str()) {
            Tool::new(
                name.clone(),
                format!(
                    "Editor operation `{name}` via the shared scene service \
                     (`editor-scene-cli {}`).",
                    op.cli
                ),
                schema(generic_schema(op)),
            )
        } else {
            // Unreachable while the parity test holds (every
            // derived tool is native or generic); degrade to a
            // permissive schema instead of panicking the server.
            Tool::new(
                name.clone(),
                format!("Editor operation `{name}` from the capability catalog."),
                schema(json!({ "type": "object", "properties": {} })),
            )
        };
        let base = tool
            .description
            .as_deref()
            .unwrap_or("Editor operation.")
            .to_string();
        tool.description = Some(
            format!(
                "{base} [catalog: {}; effect: {}; permission: {}]",
                passport.id,
                effect_label(passport.effect),
                passport.required_permission
            )
            .into(),
        );
        let destructive = ["delete", "remove", "erase", "unbind", "disconnect"]
            .iter()
            .any(|needle| name.contains(needle));
        tool.annotations = Some(ToolAnnotations::from_raw(
            None,
            Some(passport.effect == CapabilityEffect::Read),
            Some(destructive),
            None,
            Some(false),
        ));
        out.push(tool);
    }
    Ok(out)
}

/// Argument kind for one generic catalog operation: how the JSON
/// tool argument renders as a `editor-scene-cli` flag value, and
/// which JSON schema the tool definition advertises.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArgKind {
    /// JSON string, passed through.
    Str,
    /// Any JSON value, serialized compactly (CLI parses it).
    Json,
    /// JSON object, serialized compactly.
    JsonObject,
    /// JSON array, serialized compactly.
    JsonArray,
    /// Integer (`i32` CLI flag).
    Int,
    /// Unsigned integer (`u32`/`u64` CLI flag).
    UInt,
    /// Array of strings, joined with commas (CLI `value_delimiter`).
    StrList,
    /// Floating-point number (`f32` CLI flag), rendered decimal.
    Float,
    /// Boolean CLI flag: `true` emits the bare `--flag`, `false`
    /// (or absence) emits nothing (TASK-260 snapshot opt-in).
    Bool,
    /// Boolean CLI value: renders `--flag true|false` (TASK-419
    /// `anim.assign` auto-play, where `false` is meaningful).
    BoolValue,
}

/// One argument of a generic catalog operation.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ArgSpec {
    /// MCP argument key (snake_case, like the native tools).
    pub(crate) key: &'static str,
    /// CLI flag name without `--`.
    pub(crate) flag: &'static str,
    pub(crate) kind: ArgKind,
    pub(crate) required: bool,
}

pub(crate) const fn arg(
    key: &'static str,
    flag: &'static str,
    kind: ArgKind,
    required: bool,
) -> ArgSpec {
    ArgSpec {
        key,
        flag,
        kind,
        required,
    }
}

/// One catalog operation executed through the shared CLI dispatch:
/// tool/operation id, CLI subcommand, and its argument spec. This
/// table is NOT the tool list (that is derived from the passports);
/// it is the argument decoding for operations the derivation
/// yields. The parity test fails when a derived tool has neither a
/// native handler nor a spec here, or a spec exists with no derived
/// tool behind it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GenericOp {
    /// Tool name (== `editor-cli` operation id).
    pub(crate) operation: &'static str,
    /// `editor-scene-cli` subcommand.
    pub(crate) cli: &'static str,
    /// Whether the subcommand takes `--project-dir`.
    pub(crate) needs_project_dir: bool,
    pub(crate) args: &'static [ArgSpec],
}

pub(crate) const fn op(
    operation: &'static str,
    cli: &'static str,
    needs_project_dir: bool,
    args: &'static [ArgSpec],
) -> GenericOp {
    GenericOp {
        operation,
        cli,
        needs_project_dir,
        args,
    }
}

// Shared argument fragments (const slices cannot be concatenated,
// so the common tails are spelled out per operation below).
pub(crate) const EXP_REV: ArgSpec = arg(
    "expected_revision",
    "expected-revision",
    ArgKind::Str,
    false,
);
/// TASK-260 snapshot opt-in: bare `--include-snapshot` flag;
/// the reply is delta + confirmation unless this is `true`.
pub(crate) const INC_SNAP: ArgSpec =
    arg("include_snapshot", "include-snapshot", ArgKind::Bool, false);
pub(crate) const PATH: ArgSpec = arg("path", "path", ArgKind::Str, true);
pub(crate) const LOGICAL: ArgSpec = arg("logical_path", "logical-path", ArgKind::Str, true);

pub(crate) const GENERIC_OPS: &[GenericOp] = &[
    op("capabilities.list", "capabilities", false, &[]),
    op(
        "scene.rename",
        "scene-rename",
        true,
        &[PATH, arg("name", "name", ArgKind::Str, true), EXP_REV],
    ),
    op(
        "entity.create",
        "entity-create",
        true,
        &[
            PATH,
            arg("id", "id", ArgKind::Str, true),
            arg("name", "name", ArgKind::Str, true),
            arg("components", "components", ArgKind::JsonArray, false),
            arg("template", "template", ArgKind::Str, false),
            EXP_REV,
        ],
    ),
    op(
        "entity.rename",
        "entity-rename",
        true,
        &[
            PATH,
            arg("id", "id", ArgKind::Str, true),
            arg("new_name", "new-name", ArgKind::Str, true),
            EXP_REV,
        ],
    ),
    op(
        "entity.delete",
        "entity-delete",
        true,
        &[PATH, arg("id", "id", ArgKind::Str, true), EXP_REV],
    ),
    op(
        "entity.get",
        "entity-get",
        true,
        &[PATH, arg("id", "id", ArgKind::Str, true)],
    ),
    op("entity.list", "entity-list", true, &[PATH]),
    op("entity.templates", "entity-templates", true, &[]),
    op(
        "entity.reparent",
        "entity-reparent",
        true,
        &[
            PATH,
            arg("id", "id", ArgKind::Str, true),
            arg("new_parent", "new-parent", ArgKind::Str, false),
            EXP_REV,
        ],
    ),
    op(
        "component.add",
        "component-add",
        true,
        &[
            PATH,
            arg("entity_id", "entity-id", ArgKind::Str, true),
            arg("type_id", "type-id", ArgKind::Str, true),
            arg("values", "values", ArgKind::JsonObject, false),
            EXP_REV,
        ],
    ),
    op(
        "component.remove",
        "component-remove",
        true,
        &[
            PATH,
            arg("entity_id", "entity-id", ArgKind::Str, true),
            arg("type_id", "type-id", ArgKind::Str, true),
            EXP_REV,
        ],
    ),
    op(
        "component.set_field",
        "component-set-field",
        true,
        &[
            PATH,
            arg("entity_id", "entity-id", ArgKind::Str, true),
            arg("type_id", "type-id", ArgKind::Str, true),
            arg("field_path", "field-path", ArgKind::Str, true),
            arg("value", "value", ArgKind::Json, true),
            EXP_REV,
        ],
    ),
    op(
        "component.set_field_multiple",
        "component-set-field-multiple",
        true,
        &[
            PATH,
            arg("entity_ids", "entity-ids", ArgKind::StrList, true),
            arg("type_id", "type-id", ArgKind::Str, true),
            arg("field_path", "field-path", ArgKind::Str, true),
            arg("value", "value", ArgKind::Json, true),
            EXP_REV,
        ],
    ),
    op("component.schemas", "schemas-list", true, &[]),
    op(
        "instance.place",
        "instance-place",
        true,
        &[
            PATH,
            arg("asset_ref", "asset-ref", ArgKind::Str, true),
            arg("translation", "translation", ArgKind::JsonObject, false),
            EXP_REV,
        ],
    ),
    op(
        "instance.remove",
        "instance-remove",
        true,
        &[
            PATH,
            arg("instance_id", "instance-id", ArgKind::Str, true),
            EXP_REV,
        ],
    ),
    op(
        "asset.import",
        "asset-import",
        true,
        &[
            arg("from_path", "from", ArgKind::Str, true),
            arg("name", "name", ArgKind::Str, true),
            arg("mime_type", "mime-type", ArgKind::Str, true),
        ],
    ),
    op(
        "asset.create",
        "asset-create",
        true,
        &[LOGICAL, arg("role", "role", ArgKind::Str, true)],
    ),
    op("asset.list", "asset-list", true, &[]),
    op("asset.open", "asset-open", true, &[LOGICAL]),
    op(
        "asset.add_entity",
        "asset-add-entity",
        true,
        &[
            LOGICAL,
            arg("local_id", "local-id", ArgKind::Str, true),
            arg("name", "name", ArgKind::Str, true),
            arg("local_path", "local-path", ArgKind::Str, false),
            arg("components", "components", ArgKind::JsonArray, false),
            EXP_REV,
        ],
    ),
    op(
        "asset.create_tile_layer",
        "asset-create-tile-layer",
        true,
        &[
            LOGICAL,
            arg("layer_id", "layer-id", ArgKind::Str, true),
            arg("name", "name", ArgKind::Str, true),
            arg("tileset_id", "tileset-id", ArgKind::Str, true),
            arg("grid_width", "grid-width", ArgKind::UInt, false),
            arg("grid_height", "grid-height", ArgKind::UInt, false),
            EXP_REV,
        ],
    ),
    op(
        "asset.paint_tile",
        "asset-paint-tile",
        true,
        &[
            LOGICAL,
            arg("layer_id", "layer-id", ArgKind::Str, true),
            arg("x", "x", ArgKind::Int, true),
            arg("y", "y", ArgKind::Int, true),
            arg("tileset_id", "tileset-id", ArgKind::Str, true),
            arg("local_index", "local-index", ArgKind::UInt, true),
            EXP_REV,
        ],
    ),
    op(
        "asset.erase_tile",
        "asset-erase-tile",
        true,
        &[
            LOGICAL,
            arg("layer_id", "layer-id", ArgKind::Str, true),
            arg("x", "x", ArgKind::Int, true),
            arg("y", "y", ArgKind::Int, true),
            EXP_REV,
        ],
    ),
    op("logic.create", "logic-create", true, &[LOGICAL]),
    op("logic.open", "logic-open", true, &[LOGICAL]),
    op("logic.list", "logic-list", true, &[]),
    op("logic.node_types", "logic-node-types", true, &[]),
    op("logic.validate", "logic-validate", true, &[LOGICAL]),
    op(
        "logic.add_node",
        "logic-add-node",
        true,
        &[
            LOGICAL,
            arg("node_id", "node-id", ArgKind::Str, true),
            arg("node_type_id", "node-type-id", ArgKind::Str, true),
            arg("field_values", "field-values", ArgKind::JsonObject, false),
            arg("controller_id", "controller-id", ArgKind::Str, false),
            EXP_REV,
        ],
    ),
    op(
        "logic.remove_node",
        "logic-remove-node",
        true,
        &[
            LOGICAL,
            arg("node_id", "node-id", ArgKind::Str, true),
            EXP_REV,
        ],
    ),
    op(
        "logic.set_node_field",
        "logic-set-node-field",
        true,
        &[
            LOGICAL,
            arg("node_id", "node-id", ArgKind::Str, true),
            arg("field_path", "field-path", ArgKind::Str, true),
            arg("value", "value", ArgKind::Json, true),
            EXP_REV,
        ],
    ),
    op(
        "logic.connect",
        "logic-connect",
        true,
        &[
            LOGICAL,
            arg("from_node", "from-node", ArgKind::Str, true),
            arg("from_port", "from-port", ArgKind::Str, true),
            arg("to_node", "to-node", ArgKind::Str, true),
            arg("to_port", "to-port", ArgKind::Str, true),
            EXP_REV,
        ],
    ),
    op(
        "logic.disconnect",
        "logic-disconnect",
        true,
        &[
            LOGICAL,
            arg("from_node", "from-node", ArgKind::Str, true),
            arg("from_port", "from-port", ArgKind::Str, true),
            arg("to_node", "to-node", ArgKind::Str, true),
            arg("to_port", "to-port", ArgKind::Str, true),
            EXP_REV,
        ],
    ),
    op(
        "logic.apply_command",
        "logic-apply",
        true,
        &[
            LOGICAL,
            arg("command_json", "command-json", ArgKind::Json, true),
            EXP_REV,
        ],
    ),
    op(
        "logic.bind",
        "logic-bind",
        true,
        &[
            PATH,
            arg("entity_id", "entity-id", ArgKind::Str, true),
            LOGICAL,
            EXP_REV,
        ],
    ),
    op(
        "logic.unbind",
        "logic-unbind",
        true,
        &[
            PATH,
            arg("entity_id", "entity-id", ArgKind::Str, true),
            EXP_REV,
        ],
    ),
    op(
        "anim.clip_upsert",
        "anim-clip-upsert",
        true,
        &[
            PATH,
            arg("clip", "clip", ArgKind::JsonObject, true),
            EXP_REV,
        ],
    ),
    op(
        "anim.clip_remove",
        "anim-clip-remove",
        true,
        &[PATH, arg("name", "name", ArgKind::Str, true), EXP_REV],
    ),
    op(
        "anim.clip_rename",
        "anim-clip-rename",
        true,
        &[
            PATH,
            arg("old_name", "old-name", ArgKind::Str, true),
            arg("new_name", "new-name", ArgKind::Str, true),
            EXP_REV,
        ],
    ),
    op("anim.clip_list", "anim-clip-list", true, &[PATH]),
    op(
        "anim.marker_add",
        "anim-marker-add",
        true,
        &[
            PATH,
            arg("clip_name", "clip-name", ArgKind::Str, true),
            arg("name", "name", ArgKind::Str, true),
            arg("elapsed_ms", "elapsed-ms", ArgKind::UInt, true),
            EXP_REV,
        ],
    ),
    op(
        "anim.marker_remove",
        "anim-marker-remove",
        true,
        &[
            PATH,
            arg("clip_name", "clip-name", ArgKind::Str, true),
            arg("marker_name", "marker-name", ArgKind::Str, true),
            EXP_REV,
        ],
    ),
    op(
        "anim.assign",
        "anim-assign",
        true,
        &[
            PATH,
            arg("entity_id", "entity-id", ArgKind::Str, true),
            arg("clip_name", "clip-name", ArgKind::Str, false),
            arg("auto_play", "auto-play", ArgKind::BoolValue, false),
            EXP_REV,
        ],
    ),
    // TASK-238 rigging ops through the shared rig service
    // (`rig-*` scene-CLI dispatch; rig-revision guard travels in
    // `expected_revision`, whose meaning is the rig revision for
    // these ops — see `rig.get`). Floats ride `ArgKind::Float` so
    // schemas advertise numbers; `seed`/`snap_*` default CLI-side.
    op("rig.get", "rig-get", true, &[PATH]),
    op(
        "rig.create",
        "rig-create",
        true,
        &[
            PATH,
            arg("slug", "slug", ArgKind::Str, true),
            arg("size", "size", ArgKind::Float, true),
            arg("seed", "seed", ArgKind::UInt, false),
            EXP_REV,
            INC_SNAP,
        ],
    ),
    op(
        "rig.set_bone_rotation",
        "rig-set-bone-rotation",
        true,
        &[
            PATH,
            arg("bone", "bone", ArgKind::Str, true),
            arg("rotation_rad", "rotation-rad", ArgKind::Float, true),
            arg("snap_rad", "snap-rad", ArgKind::Float, false),
            EXP_REV,
            INC_SNAP,
        ],
    ),
    op(
        "rig.set_bone_translation",
        "rig-set-bone-translation",
        true,
        &[
            PATH,
            arg("bone", "bone", ArgKind::Str, true),
            arg("x", "x", ArgKind::Float, true),
            arg("y", "y", ArgKind::Float, true),
            arg("snap_units", "snap-units", ArgKind::Float, false),
            EXP_REV,
            INC_SNAP,
        ],
    ),
    op(
        "rig.set_ik_target",
        "rig-set-ik-target",
        true,
        &[
            PATH,
            arg("x", "x", ArgKind::Float, true),
            arg("y", "y", ArgKind::Float, true),
            EXP_REV,
            INC_SNAP,
        ],
    ),
    op(
        "rig.set_vertex_weight",
        "rig-set-vertex-weight",
        true,
        &[
            PATH,
            arg("vertex", "vertex", ArgKind::UInt, true),
            arg("bone", "bone", ArgKind::Str, true),
            arg("weight", "weight", ArgKind::Float, true),
            EXP_REV,
            INC_SNAP,
        ],
    ),
    op(
        "rig.set_active_skin",
        "rig-set-active-skin",
        true,
        &[
            PATH,
            arg("skin", "skin", ArgKind::Str, true),
            EXP_REV,
            INC_SNAP,
        ],
    ),
    op(
        "rig.generate_walk_clip",
        "rig-generate-walk-clip",
        true,
        &[
            PATH,
            arg("clip_name", "clip-name", ArgKind::Str, true),
            EXP_REV,
            INC_SNAP,
        ],
    ),
    op(
        "rig.set_active_clip",
        "rig-set-active-clip",
        true,
        &[
            PATH,
            arg("clip_name", "clip-name", ArgKind::Str, false),
            EXP_REV,
            INC_SNAP,
        ],
    ),
    op(
        "rig.edit_clip_rotation_key",
        "rig-edit-clip-rotation-key",
        true,
        &[
            PATH,
            arg("clip_name", "clip-name", ArgKind::Str, true),
            arg("bone", "bone", ArgKind::Str, true),
            arg("key_index", "key-index", ArgKind::UInt, true),
            arg("rotation_rad", "rotation-rad", ArgKind::Float, true),
            EXP_REV,
            INC_SNAP,
        ],
    ),
    op(
        "rig.add_instance",
        "rig-add-instance",
        true,
        &[
            PATH,
            arg("definition_id", "definition-id", ArgKind::Str, true),
            arg("instance_id", "instance-id", ArgKind::Str, true),
            EXP_REV,
            INC_SNAP,
        ],
    ),
    op(
        "rig.select_instance",
        "rig-select-instance",
        true,
        &[
            PATH,
            arg("instance_id", "instance-id", ArgKind::Str, true),
            EXP_REV,
            INC_SNAP,
        ],
    ),
    op(
        "rig.set_instance_bone_rotation",
        "rig-set-instance-bone-rotation",
        true,
        &[
            PATH,
            arg("instance_id", "instance-id", ArgKind::Str, true),
            arg("bone", "bone", ArgKind::Str, true),
            arg("rotation_rad", "rotation-rad", ArgKind::Float, true),
            arg("snap_rad", "snap-rad", ArgKind::Float, false),
            EXP_REV,
            INC_SNAP,
        ],
    ),
    // TASK-798 composed sprite case: ONE batch transform over a
    // frame selector plus the flattened export frame, through the
    // shared scene-CLI dispatch (`sprite-compose-export`); paths
    // resolve inside the authorized project dir server-side.
    op(
        "sprite.compose_export",
        "sprite-compose-export",
        true,
        &[
            arg("sprite", "sprite", ArgKind::Str, true),
            arg("op", "op", ArgKind::Str, true),
            arg("frames", "frames", ArgKind::Str, false),
            arg("tag", "tag", ArgKind::Str, false),
            arg("all", "all", ArgKind::Bool, false),
            arg("export_frame", "export-frame", ArgKind::UInt, true),
            EXP_REV,
            arg("png_out", "png-out", ArgKind::Str, true),
        ],
    ),
    // TASK-800 collision-contour case: ONE atomic simplify +
    // rebake over the stored physics studio state, through the
    // shared scene-CLI dispatch (`physics-simplify-rebake`);
    // paths resolve inside the authorized project dir server-side.
    op(
        "physics.simplify_rebake",
        "physics-simplify-rebake",
        true,
        &[
            PATH,
            arg("collider", "collider", ArgKind::Str, true),
            arg("tolerance", "tolerance", ArgKind::Float, true),
            EXP_REV,
        ],
    ),
    // TASK-215 generator discovery (read-only): list installed
    // generators and describe one's parameter schema, through
    // the shared scene-CLI dispatch like every generic op above.
    op("generator.list", "generator-list", true, &[]),
    op(
        "generator.describe",
        "generator-describe",
        true,
        &[arg("id", "id", ArgKind::Str, true)],
    ),
    // TASK-249 contextual discovery + composition plans:
    // the whole query/plan travels as one JSON document
    // through the shared scene-CLI dispatch, so MCP and
    // CLI/SDK envelopes are identical by construction.
    op(
        "discovery.query",
        "discovery-query",
        true,
        &[PATH, arg("query", "query", ArgKind::Json, true)],
    ),
    op(
        "discovery.plan",
        "discovery-plan",
        true,
        &[PATH, arg("plan", "plan", ArgKind::Json, true)],
    ),
    // TASK-255 local composition gallery: the shared scene-CLI
    // dispatch carries them unchanged, so MCP and CLI/SDK
    // envelopes are identical by construction. The gallery root
    // defaults to the server project dir (the CLI enforces the
    // within-project source rule).
    op(
        "gallery.list",
        "gallery-list",
        true,
        &[
            arg("gallery_root", "gallery-root", ArgKind::Str, false),
            arg("query", "query", ArgKind::Json, false),
        ],
    ),
    op(
        "gallery.describe",
        "gallery-describe",
        true,
        &[
            arg("id", "id", ArgKind::Str, true),
            arg("gallery_root", "gallery-root", ArgKind::Str, false),
        ],
    ),
    op(
        "gallery.preview",
        "gallery-preview",
        true,
        &[
            arg("id", "id", ArgKind::Str, true),
            arg("gallery_root", "gallery-root", ArgKind::Str, false),
            arg("params", "params", ArgKind::Json, false),
            arg("seed", "seed", ArgKind::UInt, false),
            arg("target_path", "target-path", ArgKind::Str, false),
        ],
    ),
    op(
        "gallery.instantiate",
        "gallery-instantiate",
        true,
        &[
            arg("id", "id", ArgKind::Str, true),
            arg("gallery_root", "gallery-root", ArgKind::Str, false),
            arg("params", "params", ArgKind::Json, false),
            arg("seed", "seed", ArgKind::UInt, false),
            arg("target_path", "target-path", ArgKind::Str, false),
        ],
    ),
    op(
        "gallery.remix",
        "gallery-remix",
        true,
        &[
            arg("id", "id", ArgKind::Str, true),
            arg("gallery_root", "gallery-root", ArgKind::Str, false),
            arg("target_path", "target-path", ArgKind::Str, true),
            arg("new_scene_id", "new-scene-id", ArgKind::Str, true),
            arg("author", "author", ArgKind::Str, false),
            arg("at_ms", "at-ms", ArgKind::UInt, false),
            arg("reason", "reason", ArgKind::Str, false),
        ],
    ),
    // TASK-256 playground workspace: one composed flow (or a
    // snapshot) as a single JSON document through the shared
    // scene-CLI dispatch — MCP and CLI/SDK envelopes identical.
    op(
        "playground.run",
        "playground-run",
        true,
        &[PATH, arg("flow", "flow", ArgKind::Json, true)],
    ),
    op("playground.snapshot", "playground-snapshot", true, &[PATH]),
    // TASK-799: batch atlas packing through the shared dispatch
    // (no `--project-dir`: the `atlas-pack` subcommand resolves
    // its input/output directories as given by the host caller).
    // File-requiring and `ExternalWrite`, so `--read-only` servers
    // deny it with `permission_denied` before dispatch.
    op(
        "atlas.pack",
        "atlas-pack",
        false,
        &[
            arg("input_dir", "input-dir", ArgKind::Str, true),
            arg("output_dir", "output-dir", ArgKind::Str, true),
            arg("algorithm", "algorithm", ArgKind::Str, false),
            arg("rotation", "rotation", ArgKind::Str, false),
            arg("max_width", "max-width", ArgKind::UInt, false),
            arg("max_height", "max-height", ArgKind::UInt, false),
            arg("padding", "padding", ArgKind::UInt, false),
            arg("extrude", "extrude", ArgKind::UInt, false),
            arg("power_of_two", "power-of-two", ArgKind::Bool, false),
            arg("no_trim", "no-trim", ArgKind::Bool, false),
        ],
    ),
    // TASK-801: batch illumination maps through the shared
    // dispatch (no `--project-dir`: the `illuminator-pack-set`
    // subcommand resolves its colour/output directories as given
    // by the host caller). File-requiring and `ExternalWrite`, so
    // `--read-only` servers deny it with `permission_denied`
    // before dispatch.
    op(
        "illuminator.pack_set",
        "illuminator-pack-set",
        false,
        &[
            arg("color_dir", "color-dir", ArgKind::Str, true),
            arg("emissive_dir", "emissive-dir", ArgKind::Str, false),
            arg("output_dir", "output-dir", ArgKind::Str, true),
            arg("name", "name", ArgKind::Str, false),
            arg("algorithm", "algorithm", ArgKind::Str, false),
            arg("rotation", "rotation", ArgKind::Str, false),
            arg("max_width", "max-width", ArgKind::UInt, false),
            arg("max_height", "max-height", ArgKind::UInt, false),
            arg("padding", "padding", ArgKind::UInt, false),
            arg("extrude", "extrude", ArgKind::UInt, false),
            arg("power_of_two", "power-of-two", ArgKind::Bool, false),
            arg("no_trim", "no-trim", ArgKind::Bool, false),
            arg("normal_strength", "normal-strength", ArgKind::Float, false),
            arg("gradient", "gradient", ArgKind::Str, false),
            arg("convention", "convention", ArgKind::Str, false),
            arg("height_source", "height-source", ArgKind::Str, false),
            arg("tile", "tile", ArgKind::Bool, false),
        ],
    ),
    // TASK-803: procedural sound-effect render through the shared
    // dispatch (no `--project-dir`: the `audio-render` subcommand
    // resolves its `--out` path as given by the host caller).
    // File/exporting and `ExternalWrite`, so `--read-only` servers
    // deny it with `permission_denied` before dispatch.
    op(
        "audio.render",
        "audio-render",
        false,
        &[
            arg("preset", "preset", ArgKind::Str, true),
            arg("seed", "seed", ArgKind::UInt, true),
            arg("attack_ms", "attack-ms", ArgKind::UInt, false),
            arg("decay_ms", "decay-ms", ArgKind::UInt, false),
            arg("sustain_level", "sustain-level", ArgKind::Float, false),
            arg("release_ms", "release-ms", ArgKind::UInt, false),
            arg("out", "out", ArgKind::Str, false),
        ],
    ),
    // TASK-802: validate and apply one bilingual localization
    // batch through the shared dispatch (no `--project-dir`: the
    // `localization-apply-batch` verb resolves its catalog/batch
    // paths as given by the host caller). File-requiring and
    // `ExternalWrite`, so `--read-only` servers deny it with
    // `permission_denied` before dispatch.
    op(
        "localization.apply_batch",
        "localization-apply-batch",
        false,
        &[
            arg("catalog_path", "catalog", ArgKind::Str, true),
            arg("batch_path", "batch", ArgKind::Str, true),
            arg("format", "format", ArgKind::Str, false),
            arg(
                "expected_revision",
                "expected-revision",
                ArgKind::UInt,
                true,
            ),
            arg("out_path", "out", ArgKind::Str, false),
        ],
    ),
    // TASK-804: procedural world generation through the shared
    // dispatch (no `--project-dir`: the `world-generate` subcommand
    // resolves its `--out` path as given by the host caller).
    // File-writing and `ExternalWrite`, so `--read-only` servers
    // deny it with `permission_denied` before dispatch.
    op(
        "world.generate",
        "world-generate",
        false,
        &[
            arg("seed", "seed", ArgKind::UInt, true),
            arg("width", "width", ArgKind::UInt, true),
            arg("height", "height", ArgKind::UInt, true),
            arg("sea_level_frac", "sea-level-frac", ArgKind::Float, false),
            arg("cave_fill_prob", "cave-fill-prob", ArgKind::Float, false),
            arg("cave_steps", "cave-steps", ArgKind::UInt, false),
            arg("max_props", "max-props", ArgKind::UInt, false),
            arg("prop_min_dist", "prop-min-dist", ArgKind::Float, false),
            arg("tileset_id", "tileset-id", ArgKind::Str, false),
            arg("tile_width_px", "tile-width-px", ArgKind::UInt, false),
            arg("tile_height_px", "tile-height-px", ArgKind::UInt, false),
            arg("region_x", "region-x", ArgKind::Int, false),
            arg("region_y", "region-y", ArgKind::Int, false),
            arg("region_width", "region-width", ArgKind::UInt, false),
            arg("region_height", "region-height", ArgKind::UInt, false),
            arg("out", "out", ArgKind::Str, false),
        ],
    ),
    // TASK-805: validate and change one screen-flow transition
    // through the shared dispatch (no `--project-dir`: the
    // `screen-flow-set-transition` verb resolves its config path
    // as given by the host caller). File-requiring and
    // `ExternalWrite`, so `--read-only` servers deny it with
    // `permission_denied` before dispatch.
    op(
        "screen_flow.set_transition",
        "screen-flow-set-transition",
        false,
        &[
            arg("config_path", "config", ArgKind::Str, true),
            arg("from", "from", ArgKind::Str, true),
            arg("event", "event", ArgKind::Str, true),
            arg("to", "to", ArgKind::Str, true),
            arg("kind", "kind", ArgKind::Str, true),
            arg(
                "expected_revision",
                "expected-revision",
                ArgKind::Str,
                false,
            ),
        ],
    ),
];

/// Passport-derived effect label for descriptions/discovery.
pub(crate) fn effect_label(effect: CapabilityEffect) -> &'static str {
    match effect {
        CapabilityEffect::Read => "read",
        CapabilityEffect::Write => "write",
        CapabilityEffect::ExternalWrite => "external-write",
    }
}

fn schema(value: Value) -> Arc<Map<String, Value>> {
    match value {
        Value::Object(map) => Arc::new(map),
        _ => Arc::new(Map::new()),
    }
}

/// Native tool definitions served by `tools/list` (TASK-176/181
/// tools with bespoke handlers/schemas in this binary). TASK-195
/// derives the served list from the catalog passports; this map
/// only supplies description/schema for the native subset.
pub(crate) fn native_tool_definitions() -> Vec<Tool> {
    vec![
        Tool::new(
            "discover",
            "Discover editor capabilities from the TASK-171 inventory, \
         with optional query/api/status filters and offset pagination.",
            schema(json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "api": { "type": "string" },
                    "intent": { "type": "string", "enum": ["build-game", "play-game", "cancel-game", "export-game"] },
                    "status": { "type": "string", "enum": ["available", "ui-only", "not-implemented"] },
                    "limit": { "type": "integer", "minimum": 1, "maximum": MAX_PAGE_LIMIT },
                    "cursor": { "type": "string" }
                }
            })),
        ),
        Tool::new(
            "describe",
            "Describe one inventoried capability by its inventory id.",
            schema(json!({
                "type": "object",
                "properties": { "id": { "type": "string" } },
                "required": ["id"]
            })),
        ),
        Tool::new(
            "inspect",
            "Inspect a scene in the authorized project: metadata plus a \
         bounded page of entities (limit/offset).",
            schema(json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": MAX_PAGE_LIMIT },
                    "offset": { "type": "integer", "minimum": 0 }
                },
                "required": ["path"]
            })),
        ),
        Tool::new(
            "lens.list",
            "List the context lenses (TASK-181): gameplay, animation, \
         level, visual, debug, testing and delivery projections \
         over a scene document.",
            schema(json!({
                "type": "object",
                "properties": {}
            })),
        ),
        Tool::new(
            "lens.query",
            "Query one context lens over a stored scene: filtered, \
         bounded projection with navigable references (never the \
         full document). Optional filters: name_contains \
         (case-insensitive substring), component_type (exact \
         type id); pagination via offset/limit (max 100).",
            schema(json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "lens": { "type": "string", "enum": ["gameplay", "animation", "level", "visual", "debug", "testing", "delivery"] },
                    "name_contains": { "type": "string" },
                    "component_type": { "type": "string" },
                    "offset": { "type": "integer", "minimum": 0 },
                    "limit": { "type": "integer", "minimum": 1, "maximum": MAX_PAGE_LIMIT }
                },
                "required": ["path", "lens"]
            })),
        ),
        Tool::new(
            "playtest.verify",
            "Play a gameplay replay (JSON text, max 8 MiB) back over the \
         canonical reference Lab world on the shared Bevy runtime \
         (TASK-254), or over the world built from an optional \
         `document` scene object for user projects (TASK-267; the \
         world fingerprint is derived from that document and a \
         foreign fingerprint is a tool error, never a PASS). A \
         divergence is a successful result carrying the first \
         divergent tick, expected-vs-actual report, render-window \
         plan and the declared determinism limits; \
         malformed/unsupported replays are tool errors. Optional \
         radius (inspection window, default 2, max 10000).",
            schema(json!({
                "type": "object",
                "properties": {
                    "replay": { "type": "string" },
                    "document": { "type": "object" },
                    "radius": { "type": "integer", "minimum": 0, "maximum": 10000 }
                },
                "required": ["replay"]
            })),
        ),
        Tool::new(
            "playtest.inspect",
            "Inspect one recorded replay tick (TASK-254): header, \
         recorded input/digest/snapshot at `tick` (default: last) \
         and the render-window plan around it; with an optional \
         `document` scene object (TASK-267) playback over that \
         document's world also runs and its outcome is reported. \
         Pixel capture is declared NOT_RUN with its cause in the \
         result.",
            schema(json!({
                "type": "object",
                "properties": {
                    "replay": { "type": "string" },
                    "document": { "type": "object" },
                    "tick": { "type": "integer", "minimum": 0 },
                    "radius": { "type": "integer", "minimum": 0, "maximum": 10000 }
                },
                "required": ["replay"]
            })),
        ),
        Tool::new(
            "playtest.propose_correction",
            "Verify a replay and, on a document translation divergence, \
         stage (never apply) a PendingChangeSet aligning the given \
         scene document with the recording (TASK-254/TASK-248). The \
         result carries the full proposal; applying it stays the \
         explicit authorized change-set-apply lane. Input-side \
         divergences propose nothing and say why.",
            schema(json!({
                "type": "object",
                "properties": {
                    "replay": { "type": "string" },
                    "document": { "type": "object" },
                    "radius": { "type": "integer", "minimum": 0, "maximum": 10000 },
                    "submitted_at_ms": { "type": "integer", "minimum": 0 }
                },
                "required": ["replay", "document"]
            })),
        ),
        Tool::new(
            "scene.create",
            "Create a new empty scene in the authorized project (CLI parity).",
            schema(json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "scene_id": { "type": "string" },
                    "name": { "type": "string" }
                },
                "required": ["path", "scene_id"]
            })),
        ),
        Tool::new(
            "scene.get",
            "Get scene metadata (revision, id, name, entity count) without the document body.",
            schema(json!({
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            })),
        ),
        Tool::new(
            "scene.save",
            "Save a scene document (JSON object, max 1 MiB), optionally \
         guarded by expected_revision (CLI parity).",
            schema(json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "document": { "type": "object" },
                    "expected_revision": { "type": "string" }
                },
                "required": ["path", "document"]
            })),
        ),
        Tool::new(
            "scene.list",
            "List stored entries under a logical prefix, paginated.",
            schema(json!({
                "type": "object",
                "properties": {
                    "prefix": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": MAX_PAGE_LIMIT },
                    "cursor": { "type": "string" }
                }
            })),
        ),
        // TASK-628 runtime-session tools: thin adapters over
        // the shared RuntimeService contract (TASK-627) — the
        // service owns validation, receipts/revisions,
        // idempotency, tape bounds, pause gate and call cost,
        // identically on SDK, this MCP server, the HTTP
        // sidecar and Code Mode.
        Tool::new(
            "runtime.launch",
            "Launch a real headless runtime session over a scene \
         in the authorized project (path): returns session_id, \
         revision 0 and the initial snapshot. Read the session \
         back with runtime.inspect; never invent a second API.",
            schema(json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "jump_enabled": { "type": "boolean" }
                },
                "required": ["path"]
            })),
        ),
        Tool::new(
            "runtime.inspect",
            "Inspect a live runtime session: session_kind, level, \
         tick_count, revision, call_cost (calls + ticks executed), \
         paused, held_input, focus_entity and valid_actions.",
            schema(json!({
                "type": "object",
                "properties": { "session_id": { "type": "string" } },
                "required": ["session_id"]
            })),
        ),
        Tool::new(
            "runtime.step",
            "Advance a live session by `ticks` (default 1, max \
         100000) with an optional held `input`; guard with \
         expected_revision / idempotency_key. Returns snapshot \
         plus receipt{action, revision, tick_count}.",
            schema(json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "string" },
                    "ticks": { "type": "integer", "minimum": 0, "maximum": 100000 },
                    "input": { "type": "object" },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "idempotency_key": { "type": "string" }
                },
                "required": ["session_id"]
            })),
        ),
        Tool::new(
            "runtime.tape",
            "Send one bounded tape (array of per-tick inputs, max \
         100000) in a single call and optionally wait for the first \
         event of `wait_for_kind` within `max_ticks`; reports the \
         observed event only, never a victory verdict.",
            schema(json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "string" },
                    "tape": { "type": "array" },
                    "max_ticks": { "type": "integer", "minimum": 1 },
                    "wait_for_kind": { "type": "string" },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "idempotency_key": { "type": "string" }
                },
                "required": ["session_id", "tape"]
            })),
        ),
        Tool::new(
            "runtime.batch",
            "Execute one validated batch of ordinary session operations \
         (inspect/step/input/pause/step_once/tape/events/cancel, max \
         100 ops, max 10000 cumulative ticks) in Rust in a single \
         call — data only, no caller code. Stops at the first op \
         error, on cancel, or over budget; returns per-op records, \
         cost{calls, ticks_executed} and the batch receipt.",
            schema(json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "string" },
                    "ops": { "type": "array" },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "idempotency_key": { "type": "string" }
                },
                "required": ["session_id", "ops"]
            })),
        ),
        Tool::new(
            "runtime.cancel",
            "Request cancellation of the session's in-flight advance \
         (cancel_requested: true); the session stays inspectable \
         with its revision and focus intact.",
            schema(json!({
                "type": "object",
                "properties": { "session_id": { "type": "string" } },
                "required": ["session_id"]
            })),
        ),
        Tool::new(
            "runtime.close",
            "Close a runtime session; pending requests against it \
         fail not_found afterwards.",
            schema(json!({
                "type": "object",
                "properties": { "session_id": { "type": "string" } },
                "required": ["session_id"]
            })),
        ),
        // TASK-588 typed game operations: same core and
        // envelope as CLI/SDK; relative paths only (`template`/
        // `ops_dir` inside the project, outputs beside it).
        Tool::new(
            "game.plan",
            "Dry-run distribution plan for the authorized project \
         (read): fingerprint is identity.revision for every surface.",
            schema(json!({
                "type": "object",
                "properties": {
                    "profile": { "type": "string" },
                    "target": { "type": "string" },
                    "template": { "type": "string" },
                    "start_scene": { "type": "string" },
                    "expected_revision": { "type": "string" },
                    "project_dir": { "type": "string" }
                }
            })),
        ),
        Tool::new(
            "game.build",
            "Build the playable folder beside the project (separate \
         permission project.game.build / --allow-game-build): \
         identity.build_id is the BUILD-INFO sha256.",
            schema(json!({
                "type": "object",
                "properties": {
                    "out_dir": { "type": "string" },
                    "template": { "type": "string" },
                    "profile": { "type": "string" },
                    "target": { "type": "string" },
                    "start_scene": { "type": "string" },
                    "expected_template_digest": { "type": "string" },
                    "expected_revision": { "type": "string" },
                    "progress_file": { "type": "string" },
                    "ops_dir": { "type": "string" },
                    "project_dir": { "type": "string" }
                },
                "required": ["out_dir"]
            })),
        ),
        Tool::new(
            "game.play",
            "Launch a built folder as a tracked session (separate \
         permission project.game.play / --allow-game-play); \
         replaying the same build is idempotent.",
            schema(json!({
                "type": "object",
                "properties": {
                    "build_dir": { "type": "string" },
                    "expected_revision": { "type": "string" },
                    "ops_dir": { "type": "string" },
                    "project_dir": { "type": "string" }
                },
                "required": ["build_dir"]
            })),
        ),
        Tool::new(
            "game.stop",
            "Stop the latest play session of this project (separate \
         permission project.game.stop / --allow-game-stop).",
            schema(json!({
                "type": "object",
                "properties": {
                    "operation_id": { "type": "string" },
                    "ops_dir": { "type": "string" },
                    "project_dir": { "type": "string" }
                }
            })),
        ),
        Tool::new(
            "game.cancel",
            "Cancel one managed operation by id (separate permission \
         project.game.cancel / --allow-game-cancel).",
            schema(json!({
                "type": "object",
                "properties": {
                    "operation_id": { "type": "string" },
                    "ops_dir": { "type": "string" },
                    "project_dir": { "type": "string" }
                }
            })),
        ),
        Tool::new(
            "game.status",
            "Status of the latest (or named) managed game operation \
         for this project (read).",
            schema(json!({
                "type": "object",
                "properties": {
                    "operation_id": { "type": "string" },
                    "ops_dir": { "type": "string" },
                    "project_dir": { "type": "string" }
                }
            })),
        ),
        Tool::new(
            "game.export",
            "Pack an existing built folder beside the project into \
         tar.gz (separate permission project.game.export / \
         --allow-game-export); never rebuilds.",
            schema(json!({
                "type": "object",
                "properties": {
                    "build_dir": { "type": "string" },
                    "out": { "type": "string" },
                    "id": { "type": "string" },
                    "force": { "type": "boolean" },
                    "project_dir": { "type": "string" }
                },
                "required": ["build_dir", "out"]
            })),
        ),
        Tool::new(
            "game.verify",
            "Verify an exported tar.gz beside the project against \
         its manifests on this host (read); same build_id as build.",
            schema(json!({
                "type": "object",
                "properties": {
                    "tar": { "type": "string" },
                    "project_dir": { "type": "string" }
                },
                "required": ["tar"]
            })),
        ),
    ]
}

/// JSON schema for one generic operation, generated from its
/// [`ArgSpec`] table.
pub(crate) fn generic_schema(op: &GenericOp) -> Value {
    let mut properties = Map::new();
    let mut required: Vec<Value> = Vec::new();
    for spec in op.args {
        let property = match spec.kind {
            ArgKind::Str => json!({ "type": "string" }),
            ArgKind::Json => json!({}),
            ArgKind::JsonObject => json!({ "type": "object" }),
            ArgKind::JsonArray => json!({ "type": "array" }),
            ArgKind::Int => json!({ "type": "integer" }),
            ArgKind::UInt => json!({ "type": "integer", "minimum": 0 }),
            ArgKind::Float => json!({ "type": "number" }),
            ArgKind::StrList => json!({ "type": "array", "items": { "type": "string" } }),
            ArgKind::Bool | ArgKind::BoolValue => json!({ "type": "boolean" }),
        };
        properties.insert(spec.key.to_string(), property);
        if spec.required {
            required.push(json!(spec.key));
        }
    }
    json!({ "type": "object", "properties": properties, "required": required })
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_protocol::{CapabilitySurface, EvidenceStatus, derived_mcp_tools, passports};

    const DELETE_OP: GenericOp = op(
        "entity.delete",
        "entity-delete",
        true,
        &[PATH, arg("id", "id", ArgKind::Str, true), EXP_REV],
    );
    const MCP_ONLY: &[CapabilitySurface] = &[CapabilitySurface::Mcp];
    const CLI_ONLY: &[CapabilitySurface] = &[CapabilitySurface::Cli];

    fn passport(
        id: &'static str,
        effect: CapabilityEffect,
        implemented: bool,
        surfaces: &'static [CapabilitySurface],
        exception: Option<&'static str>,
    ) -> CapabilityPassport {
        CapabilityPassport {
            id,
            contract: "",
            effect,
            required_permission: match effect {
                CapabilityEffect::Read => "project.read",
                CapabilityEffect::Write => "project.write",
                CapabilityEffect::ExternalWrite => "project.external-write",
            },
            surfaces,
            exception,
            evidence: if implemented {
                EvidenceStatus::Available
            } else {
                EvidenceStatus::NotImplemented
            },
            declared: true,
            implemented,
            authorized: implemented,
            verified: false,
        }
    }

    fn enabled(id: &'static str, effect: CapabilityEffect) -> CapabilityPassport {
        passport(id, effect, true, MCP_ONLY, None)
    }

    #[test]
    fn duplicate_derived_name_is_rejected() {
        let derived = vec![
            ("scene.get".to_string(), "scene.get"),
            ("scene.get".to_string(), "scene.get"),
        ];
        let catalog = [enabled("scene.get", CapabilityEffect::ExternalWrite)];
        assert_eq!(
            assemble_catalog(&derived, &catalog, vec![], &[]),
            Err(CatalogError::DuplicateTool("scene.get".to_string()))
        );
    }

    #[test]
    fn duplicate_native_name_is_rejected() {
        let derived = vec![("scene.get".to_string(), "scene.get")];
        let catalog = [enabled("scene.get", CapabilityEffect::ExternalWrite)];
        let native = vec![
            Tool::new("scene.get", "first", schema(json!({ "type": "object" }))),
            Tool::new("scene.get", "second", schema(json!({ "type": "object" }))),
        ];
        assert_eq!(
            assemble_catalog(&derived, &catalog, native, &[]),
            Err(CatalogError::DuplicateTool("scene.get".to_string()))
        );
    }

    #[test]
    fn disabled_operations_are_never_announced() {
        let catalog = [
            enabled("ok.read", CapabilityEffect::Read),
            passport(
                "off.notimplemented",
                CapabilityEffect::Read,
                false,
                MCP_ONLY,
                None,
            ),
            passport(
                "off.nosurface",
                CapabilityEffect::Read,
                true,
                CLI_ONLY,
                None,
            ),
            passport(
                "off.notapplicable",
                CapabilityEffect::Write,
                true,
                MCP_ONLY,
                Some("MCP/CodeMode not applicable: synthetic"),
            ),
        ];
        let derived: Vec<(String, &'static str)> =
            catalog.iter().map(|p| (p.id.to_string(), p.id)).collect();
        let tools = assemble_catalog(&derived, &catalog, vec![], &[]).expect("catalog assembles");
        assert_eq!(tools.len(), 1);
        let announced = serde_json::to_value(&tools[0]).unwrap();
        assert_eq!(announced["name"], json!("ok.read"));
        assert_eq!(announced["annotations"]["readOnlyHint"], json!(true));
    }

    #[test]
    fn unknown_passport_is_rejected() {
        let derived = vec![("ghost.tool".to_string(), "ghost.tool")];
        assert_eq!(
            assemble_catalog(&derived, &[], vec![], &[]),
            Err(CatalogError::UnknownPassport("ghost.tool".to_string()))
        );
    }

    #[test]
    fn native_and_generic_tools_keep_schema_effect_and_annotations() {
        let catalog = [
            enabled("scene.get", CapabilityEffect::ExternalWrite),
            enabled("entity.delete", CapabilityEffect::Write),
        ];
        let derived = vec![
            ("scene.get".to_string(), "scene.get"),
            ("entity.delete".to_string(), "entity.delete"),
        ];
        let native = vec![Tool::new(
            "scene.get",
            "Get scene metadata.",
            schema(json!({
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            })),
        )];
        let generic = [DELETE_OP];
        let tools = assemble_catalog(&derived, &catalog, native, &generic).expect("assembles");
        assert_eq!(tools.len(), 2);
        let scene_get = serde_json::to_value(&tools[0]).unwrap();
        assert_eq!(scene_get["inputSchema"]["required"], json!(["path"]));
        assert_eq!(
            scene_get["description"],
            json!(
                "Get scene metadata. [catalog: scene.get; effect: external-write; permission: project.external-write]"
            )
        );
        assert_eq!(scene_get["annotations"]["readOnlyHint"], json!(false));
        assert_eq!(scene_get["annotations"]["destructiveHint"], json!(false));
        let entity_delete = serde_json::to_value(&tools[1]).unwrap();
        assert_eq!(
            entity_delete["inputSchema"]["required"],
            json!(["path", "id"])
        );
        assert_eq!(
            entity_delete["inputSchema"]["properties"]["id"],
            json!({ "type": "string" })
        );
        assert_eq!(entity_delete["annotations"]["destructiveHint"], json!(true));
        assert!(
            entity_delete["description"]
                .as_str()
                .unwrap()
                .ends_with("[catalog: entity.delete; effect: write; permission: project.write]"),
            "generic description carries passport annotation: {entity_delete}"
        );
    }

    /// Characterization of the production catalog (TASK-660 AC1):
    /// assembly over the real derivation is exactly the derived
    /// names, in order, with the declared MCP exception absent.
    #[test]
    fn real_catalog_matches_the_derivation() {
        let derived = derived_mcp_tools();
        let tools = assemble_catalog(
            &derived,
            &passports(),
            native_tool_definitions(),
            GENERIC_OPS,
        )
        .expect("production catalog assembles");
        let names: Vec<String> = tools.iter().map(|t| t.name.to_string()).collect();
        let derived_names: Vec<String> = derived.iter().map(|(name, _)| name.clone()).collect();
        assert_eq!(names, derived_names);
        let mut unique = names.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), names.len(), "tool names are unique");
        assert!(!names.iter().any(|n| n == "scene.open"));
        for tool in &tools {
            let wire = serde_json::to_value(tool).unwrap();
            assert_eq!(wire["inputSchema"]["type"], json!("object"), "{wire}");
            assert!(
                wire["description"].as_str().unwrap().contains("[catalog: "),
                "every tool carries its passport annotation: {wire}"
            );
            assert!(wire["annotations"].is_object(), "{wire}");
        }
        let by_name = |name: &str| {
            serde_json::to_value(tools.iter().find(|t| t.name == name).expect(name)).unwrap()
        };
        assert_eq!(
            by_name("scene.create")["inputSchema"]["required"],
            json!(["path", "scene_id"])
        );
        assert_eq!(
            by_name("entity.get")["inputSchema"]["required"],
            json!(["path", "id"])
        );
        assert_eq!(
            by_name("scene.get")["annotations"]["readOnlyHint"],
            json!(true)
        );
        assert_eq!(
            by_name("entity.get")["annotations"]["readOnlyHint"],
            json!(true)
        );
    }

    /// TASK-793 AC2/AC3 (the `GenericOp` doc's promised parity
    /// gate): every derived MCP tool must have a wired handler —
    /// a native definition dispatched in the parent binary, a
    /// `GENERIC_OPS` spec forwarding to the shared dispatch, or
    /// the game/runtime branches bound to `GAME_TOOLS` /
    /// `RUNTIME_TOOLS`. A published tool without a handler is
    /// announced by `tools/list` today (permissive-schema degrade
    /// branch) yet fails dispatch as an unknown tool; this test
    /// makes that defect fail coverage naming the tool, instead
    /// of crediting discovery as execution. The reverse binding
    /// (a generic spec or const branch with no derived tool
    /// behind it) fails here too.
    #[test]
    fn every_derived_tool_has_a_wired_handler() {
        let derived = derived_mcp_tools();
        let published: Vec<String> = derived.iter().map(|(name, _)| name.clone()).collect();
        let assembled = assemble_catalog(
            &derived,
            &passports(),
            native_tool_definitions(),
            GENERIC_OPS,
        )
        .expect("production catalog assembles");
        let discovered: Vec<String> =
            assembled.iter().map(|tool| tool.name.to_string()).collect();

        let native_names: Vec<String> = native_tool_definitions()
            .iter()
            .map(|tool| tool.name.to_string())
            .collect();
        // The dispatch consts must bind exactly the native
        // definitions carrying their prefixes: a definition
        // without its branch (or a branch without a definition)
        // is a published-without-handler defect in waiting.
        for (consts, prefix) in [(GAME_TOOLS, "game."), (RUNTIME_TOOLS, "runtime.")] {
            let defined: std::collections::BTreeSet<&str> = native_names
                .iter()
                .map(String::as_str)
                .filter(|name| name.starts_with(prefix))
                .collect();
            let branched: std::collections::BTreeSet<&str> = consts.iter().copied().collect();
            assert_eq!(
                defined, branched,
                "{prefix} native definitions and dispatch branches must coincide"
            );
        }

        let mut handled = native_names;
        for op in GENERIC_OPS {
            if !handled.iter().any(|name| name == op.operation) {
                handled.push(op.operation.to_string());
            }
        }
        // Reverse binding: no handler spec or dispatch branch may
        // exist without a derived tool behind it.
        for op in GENERIC_OPS {
            assert!(
                published.iter().any(|name| name == op.operation),
                "GENERIC_OPS {} has no derived tool behind it",
                op.operation
            );
        }
        for name in GAME_TOOLS.iter().chain(RUNTIME_TOOLS) {
            assert!(
                published.iter().any(|published_name| published_name == name),
                "dispatch branch {name} has no derived tool behind it"
            );
        }
        let errors =
            editor_protocol::channel_coverage_errors(&published, &discovered, &handled, &[]);
        assert!(
            errors.is_empty(),
            "TASK-793: every derived MCP tool must be discovered and handled: {errors:?}"
        );
    }
}
