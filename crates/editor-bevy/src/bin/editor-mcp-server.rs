//! `editor-mcp-server` — local MCP server over stdio (TASK-176).
//!
//! rmcp verdict (evaluated 2026-12-23 against the local registry
//! cache; bumped to 3.x in TASK-328 for RUSTSEC-2026-0462): `rmcp`
//! with a minimal feature set (`server`, `transport-io`, `schemars`;
//! no HTTP/client/auth) so the server is built on the official Rust
//! SDK instead of a hand-rolled JSON-RPC subset. Supported MCP subset:
//! `initialize`, `ping`, `tools/list`, `tools/call` over the stdio
//! transport; no resources, prompts, sampling or HTTP.
//!
//! TASK-195: the tool surface is DERIVED from the TASK-187 catalog
//! passports ([`editor_protocol::derived_mcp_tools`]) — every
//! implemented capability whose passport lists the MCP surface and
//! does not declare itself MCP-not-applicable yields exactly one
//! tool, with its effect/permission annotated in the description.
//! There is no hand-maintained tool list to diverge: adding a
//! catalog operation with the Mcp surface (and an argument spec in
//! `GENERIC_OPS` here) automatically extends this server, and the
//! `mcp_stdio` parity test fails if the derived set and the served
//! set ever disagree. Declared exceptions are the passports whose
//! exception starts with `MCP/CodeMode not applicable:` — today
//! `scene.open` (full-document read; compose `scene.get`/`inspect`
//! with `entity.get`) and the TASK-194 persistent-transport /
//! runtime-session entries (stateful SDK transport).
//!
//! Progressive discovery over the TASK-171 capability inventory:
//! - `discover` — filtered, paginated capability query (items carry
//!   each passport's effect and required permission).
//! - `describe` — one capability by inventory id, with its passport.
//! - `inspect` — scene summary plus a bounded page of entities.
//! - `lens.list` / `lens.query` — context lenses (TASK-181): pure
//!   projections over a scene document (gameplay, animation, level,
//!   visual, debug, testing, delivery) with name/component filters
//!   and bounded pagination; items carry navigable references
//!   instead of document copies.
//! - `playtest.verify` / `playtest.inspect` /
//!   `playtest.propose_correction` — playtest copilot
//!   (TASK-254/TASK-267): replay playback over the shared
//!   `gameplay-runtime` core (reference Lab world by default, or
//!   the world built from an optional `document` scene object
//!   for user projects), first-divergence inspection with the
//!   declared determinism limits, and correction proposals
//!   staged as PendingChangeSets (never applied here).
//! Scene operations (`scene.create`, `scene.get`, `scene.save`,
//! `scene.list`) delegate to the shared native semantic service
//! ([`SceneService`], TASK-191) — the same service `editor-scene-cli`
//! consumes: canonical stored bytes, SHA-256 content revisions,
//! cross-process conditional writes, and the same structured error
//! codes (`not_found`, `already_exists`, `revision_conflict`,
//! `invalid_input`, `store_error`). Every other catalog operation
//! (TASK-192 authoring, TASK-193 logic/animation, assets, reads)
//! delegates to the exact `editor-scene-cli` dispatch in-process
//! ([`editor_application::scene_cli::execute`]) — the same core the
//! CLI and both SDK transports run, so envelopes and error codes
//! are identical by construction. Only MCP argument decoding,
//! pagination and result wrapping live in this binary.
//!
//! Authorization: the single `--project-dir` given at startup is the
//! authorized root; every tool path resolves inside it through the
//! store (which rejects absolute paths and `..` escapes), exactly
//! like the CLI. `required_permission` (shown in `discover`/
//! `describe` items and tool descriptions) is advisory annotation
//! only: the stdio transport carries no caller identity or
//! credential, so there is no per-caller authorization to enforce
//! it against — whoever can speak stdio to this process inherits
//! the startup authorization (TASK-305 decision:
//! `docs/security-mcp-codemode-identity.md`). `--read-only`
//! additionally refuses every tool
//! whose passport effect is not `read` with `permission_denied`,
//! and fails closed (`permission_denied`) on a tool with no
//! catalog passport (TASK-302);
//! without it, write permission is the project-dir confinement
//! itself (declared in each tool description), and the Code Mode
//! bridge allowlist enforces a per-program subset host-side.
//!
//! TASK-588 game operations (`game.plan`/`play`/`stop`/`build`/
//! `status`/`cancel`/`export`/`verify`): the catalog-derived MCP
//! face of the TASK-587 typed operation — handlers delegate
//! in-process to [`editor_application::doctor::game_build_cli::execute`]
//! with the startup `--project-dir` injected (a caller-supplied
//! `project_dir` must match it, else `invalid_input`), so the
//! envelope and the `identity.revision`/`identity.build_id`
//! receipts are byte-identical to CLI/SDK for the same project.
//! Mutating verbs carry SEPARATE startup permissions
//! (`--allow-game-build` = `project.game.build`, `--allow-game-play`,
//! `--allow-game-stop`, `--allow-game-cancel`, `--allow-game-export`):
//! absent permission fails closed with `permission_denied` carrying
//! `required_permission` and a `next_action` naming the exact flag
//! to restart with. Reads (`plan`/`status`/`verify`) need no flag.
//! Game path arguments are relative (absolute/`..` refused):
//! `template`/`ops_dir` resolve inside the project, `out_dir`/
//! `build_dir`/`out`/`tar`/`progress_file` resolve beside it (the
//! builder requires the build out outside the project tree).
//!
//! Bounded responses (never dump whole scenes):
//! - `discover`/`scene.list`: `limit` default 20/50, max 100, with an
//!   offset `cursor` (`next_cursor` when more items remain).
//! - `inspect`: `limit` default 20, max 100 entities per page.
//! - `scene.save`: documents larger than 1 MiB are refused as
//!   `invalid_input` before anything is written.
//! There is deliberately no tool that returns a full scene document
//! (`scene.open` is the declared MCP exception above).

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use clap::Parser;
    use editor_application::playtest::{
        EntityIdHint, PlaytestError, ProposeCorrectionError, default_window_radius,
        inspect_replay_document_text, inspect_replay_text, propose_correction_with_service,
        verify_replay_document_text, verify_replay_text,
    };
    use editor_application::scene_cli;
    use editor_application::scene_service::{SceneService, SemanticError, parse_scene_document};
    use editor_bevy::adapter_impls::playtest_app::BevyDocumentPlayback;
    use editor_bevy::operation_log::ProcessorApply;
    use editor_bevy::runtime_service::RuntimeService;
    use editor_model::SceneDocument;
    use editor_model::ids::StableId;
    use editor_protocol::lenses::{
        DEFAULT_LENS_LIMIT, LENS_DESCRIPTORS, LensKind, LensQuery, query_lens,
    };
    use editor_protocol::{
        CAPABILITIES, CapabilityEffect, CapabilityPassport, CapabilityStatus, derived_mcp_tools,
        mcp_tool_name_for, passport_for, passport_mcp_not_applicable, passports,
    };
    use rmcp::ErrorData as McpError;
    use rmcp::ServerHandler;
    use rmcp::model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
        ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerInfo, Tool,
        ToolAnnotations,
    };
    use rmcp::service::{RequestContext, RoleServer};
    use serde_json::{Map, Value, json};

    /// Default page size for `discover`.
    const DEFAULT_DISCOVER_LIMIT: u64 = 20;
    /// Hard page-size cap for `discover`, `inspect` and `scene.list`.
    const MAX_PAGE_LIMIT: u64 = 100;
    /// Default page size for `inspect` entities.
    const DEFAULT_INSPECT_LIMIT: u64 = 20;
    /// Default page size for `scene.list`.
    const DEFAULT_LIST_LIMIT: u64 = 50;
    /// Maximum accepted scene document size for `scene.save` (1 MiB).
    const MAX_DOCUMENT_BYTES: usize = editor_model::MAX_DOCUMENT_BYTES;
    /// Maximum accepted replay JSON size for the playtest tools (8 MiB).
    const MAX_REPLAY_BYTES: usize = editor_model::MAX_REPLAY_BYTES;

    /// Native MCP server over stdio for one authorized project directory.
    #[derive(Debug, Parser)]
    #[command(name = "editor-mcp-server", version, about, long_about = None)]
    struct Cli {
        /// Authorized project directory; all tool paths resolve inside it.
        /// This startup confinement is the authorization boundary:
        /// stdio provides no per-caller identity, and declared
        /// `required_permission` values are advisory annotation
        /// only (TASK-305).
        #[arg(long)]
        project_dir: PathBuf,
        /// Refuse every non-read tool (passport effect != read) with
        /// `permission_denied`, fail-closed on a tool with no catalog
        /// passport. Declared permissions stay visible in each tool
        /// description either way.
        #[arg(long)]
        read_only: bool,
        /// TASK-588 separate permission `project.game.build`:
        /// allow `game.build` (anything else stays denied).
        #[arg(long)]
        allow_game_build: bool,
        /// TASK-588 separate permission `project.game.play`:
        /// allow `game.play` (launch a built folder).
        #[arg(long)]
        allow_game_play: bool,
        /// TASK-588 separate permission `project.game.stop`:
        /// allow `game.stop` (end the latest play session).
        #[arg(long)]
        allow_game_stop: bool,
        /// TASK-588 separate permission `project.game.cancel`:
        /// allow `game.cancel` (abort one operation by id).
        #[arg(long)]
        allow_game_cancel: bool,
        /// TASK-588 separate permission `project.game.export`:
        /// allow `game.export` (pack a built folder to tar.gz).
        #[arg(long)]
        allow_game_export: bool,
        /// TASK-639 loopback HTTP sidecar port for the served GUI
        /// (`build.execute`): when set, also serve
        /// `POST /v1/build/execute` on 127.0.0.1 for the ONE
        /// `--project-dir` project. Requires `--allow-game-build`
        /// and `--http-out-dir`; off by default (stdio only).
        /// TASK-628: the same sidecar serves
        /// `POST /v1/runtime/dispatch` (session ops over the
        /// shared RuntimeService) under the same gate and token.
        #[arg(long)]
        http_port: Option<u16>,
        /// TASK-639: operator-chosen parent directory for GUI build
        /// outputs; the browser's `destination` must be a single
        /// path segment beneath it.
        #[arg(long)]
        http_out_dir: Option<PathBuf>,
    }

    /// Fetch a required string argument; missing/non-string is invalid input.
    fn arg_string(args: &Map<String, Value>, key: &str) -> Result<String, SemanticError> {
        match args.get(key) {
            Some(Value::String(text)) if !text.is_empty() => Ok(text.clone()),
            _ => Err(SemanticError::InvalidInput(format!(
                "argument `{key}` must be a non-empty string"
            ))),
        }
    }

    /// Fetch an optional string argument.
    fn arg_opt_string(
        args: &Map<String, Value>,
        key: &str,
    ) -> Result<Option<String>, SemanticError> {
        match args.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            _ => Err(SemanticError::InvalidInput(format!(
                "argument `{key}` must be a string"
            ))),
        }
    }

    /// Resolve a bounded page `limit`: caller value clamped to
    /// `1..=MAX_PAGE_LIMIT`; zero is invalid input, absent uses `default`.
    fn arg_limit(args: &Map<String, Value>, default: u64) -> Result<u64, SemanticError> {
        match args.get("limit") {
            None | Some(Value::Null) => Ok(default),
            Some(Value::Number(n)) => match n.as_u64() {
                Some(0) => Err(SemanticError::InvalidInput(
                    "argument `limit` must be at least 1".to_string(),
                )),
                Some(v) => Ok(v.min(MAX_PAGE_LIMIT)),
                None => Err(SemanticError::InvalidInput(
                    "argument `limit` must be a positive integer".to_string(),
                )),
            },
            _ => Err(SemanticError::InvalidInput(
                "argument `limit` must be a positive integer".to_string(),
            )),
        }
    }

    /// Parse an offset cursor (`""`/absent = 0; decimal offset string).
    fn arg_offset(args: &Map<String, Value>, key: &str) -> Result<u64, SemanticError> {
        match args.get(key) {
            None | Some(Value::Null) => Ok(0),
            Some(Value::String(text)) if text.is_empty() => Ok(0),
            Some(Value::String(text)) => text.parse::<u64>().map_err(|_| {
                SemanticError::InvalidInput(format!("argument `{key}` must be an offset cursor"))
            }),
            Some(Value::Number(n)) => n.as_u64().ok_or_else(|| {
                SemanticError::InvalidInput(format!("argument `{key}` must be an offset cursor"))
            }),
            _ => Err(SemanticError::InvalidInput(format!(
                "argument `{key}` must be an offset cursor"
            ))),
        }
    }

    /// One page of `items` starting at `offset`; returns the page and the
    /// next offset cursor when more items remain.
    fn page<Item>(items: &[Item], offset: u64, limit: u64) -> (&[Item], Option<u64>) {
        let start = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(items.len());
        let end = start
            .saturating_add(usize::try_from(limit).unwrap_or(usize::MAX))
            .min(items.len());
        let next = if end < items.len() {
            Some(end as u64)
        } else {
            None
        };
        (&items[start..end], next)
    }

    /// Tool failure: either a shared-service semantic error or a
    /// structured error object forwarded verbatim from the shared
    /// `scene_cli::execute` dispatch (its envelope carries codes the
    /// service enum does not model, e.g. `permission_denied` from this
    /// server's own `--read-only` gate).
    enum ToolError {
        Semantic(SemanticError),
        /// Verbatim `{code, message, ...}` error object.
        Coded(Value),
    }

    impl From<SemanticError> for ToolError {
        fn from(error: SemanticError) -> Self {
            ToolError::Semantic(error)
        }
    }

    impl ToolError {
        fn error_object(&self) -> Value {
            match self {
                ToolError::Semantic(error) => error.error_object(),
                ToolError::Coded(object) => object.clone(),
            }
        }

        fn permission_denied(message: String) -> Self {
            ToolError::Coded(json!({
                "code": "permission_denied",
                "message": message,
                "next_action": "restart the MCP server with the required authorization (remove --read-only or add the named --allow-game-* flag)",
            }))
        }
    }

    /// Argument kind for one generic catalog operation: how the JSON
    /// tool argument renders as a `editor-scene-cli` flag value, and
    /// which JSON schema the tool definition advertises.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum ArgKind {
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
    struct ArgSpec {
        /// MCP argument key (snake_case, like the native tools).
        key: &'static str,
        /// CLI flag name without `--`.
        flag: &'static str,
        kind: ArgKind,
        required: bool,
    }

    const fn arg(key: &'static str, flag: &'static str, kind: ArgKind, required: bool) -> ArgSpec {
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
    struct GenericOp {
        /// Tool name (== `editor-cli` operation id).
        operation: &'static str,
        /// `editor-scene-cli` subcommand.
        cli: &'static str,
        /// Whether the subcommand takes `--project-dir`.
        needs_project_dir: bool,
        args: &'static [ArgSpec],
    }

    const fn op(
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
    const EXP_REV: ArgSpec = arg(
        "expected_revision",
        "expected-revision",
        ArgKind::Str,
        false,
    );
    /// TASK-260 snapshot opt-in: bare `--include-snapshot` flag;
    /// the reply is delta + confirmation unless this is `true`.
    const INC_SNAP: ArgSpec = arg("include_snapshot", "include-snapshot", ArgKind::Bool, false);
    const PATH: ArgSpec = arg("path", "path", ArgKind::Str, true);
    const LOGICAL: ArgSpec = arg("logical_path", "logical-path", ArgKind::Str, true);

    const GENERIC_OPS: &[GenericOp] = &[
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
    ];

    /// Passport-derived effect label for descriptions/discovery.
    fn effect_label(effect: CapabilityEffect) -> &'static str {
        match effect {
            CapabilityEffect::Read => "read",
            CapabilityEffect::Write => "write",
            CapabilityEffect::ExternalWrite => "external-write",
        }
    }

    /// Passport for a derived tool name (first derivation wins).
    fn passport_for_tool(tool: &str) -> Option<CapabilityPassport> {
        let (_, passport_id) = derived_mcp_tools()
            .into_iter()
            .find(|(name, _)| name == tool)?;
        passports().into_iter().find(|p| p.id == passport_id)
    }

    /// MCP server state: the shared semantic service over the one
    /// authorized project directory.
    struct EditorMcpServer {
        service: SceneService,
        /// Authorized root injected into every generic dispatch.
        project_dir: PathBuf,
        /// `--read-only`: refuse non-read tools with permission_denied.
        read_only: bool,
        /// TASK-588 granted game permissions (startup flags).
        allow_game_build: bool,
        allow_game_play: bool,
        allow_game_stop: bool,
        allow_game_cancel: bool,
        allow_game_export: bool,
        /// TASK-628 (AF-03): the shared runtime-session service
        /// (TASK-627) this server fronts with thin `runtime.*`
        /// tools — same dispatch, receipts and revisions as the
        /// SDK transport and the HTTP sidecar, never a second API.
        /// (`RuntimeService` owns a Bevy `App` and is not `Send`,
        /// so it lives on its own executor thread behind this
        /// handle, exactly like the sdk-server's executor.)
        runtime: RuntimeHandle,
    }

    /// One dispatch request to the runtime executor thread.
    struct RuntimeRequest {
        method: String,
        params: Map<String, Value>,
        reply: std::sync::mpsc::Sender<Result<Value, Value>>,
    }

    /// Handle to the thread owning the one `RuntimeService`.
    /// Dispatches are sequential on that thread (the service is
    /// executor-owned everywhere); `runtime.cancel` additionally
    /// raises the cached session flag BEFORE queueing, so it can
    /// stop an in-flight advance the executor is still running.
    /// The flag cache refreshes after every dispatch.
    struct RuntimeHandle {
        tx: std::sync::mpsc::Sender<RuntimeRequest>,
        flags: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    }

    impl RuntimeHandle {
        fn spawn(project_dir: PathBuf) -> Self {
            let flags: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>> =
                Arc::new(Mutex::new(HashMap::new()));
            let thread_flags = Arc::clone(&flags);
            let (tx, rx) = std::sync::mpsc::channel::<RuntimeRequest>();
            std::thread::spawn(move || {
                let mut service = RuntimeService::new(Some(project_dir));
                while let Ok(request) = rx.recv() {
                    let outcome = service.dispatch_method(&request.method, &request.params);
                    if let Ok(mut cache) = thread_flags.lock() {
                        cache.clear();
                        cache.extend(service.cancel_flags());
                    }
                    let _ = request.reply.send(outcome);
                }
            });
            Self { tx, flags }
        }

        fn raise_cancel(&self, session_id: &str) {
            if let Ok(flags) = self.flags.lock() {
                if let Some(flag) = flags.get(session_id) {
                    flag.store(true, Ordering::SeqCst);
                }
            }
        }

        fn dispatch(&self, method: &str, params: &Map<String, Value>) -> Result<Value, Value> {
            if method == "runtime.cancel" {
                if let Some(id) = params.get("session_id").and_then(Value::as_str) {
                    self.raise_cancel(id);
                }
            }
            let (reply_tx, reply_rx) = std::sync::mpsc::channel();
            self.tx
                .send(RuntimeRequest {
                    method: method.to_string(),
                    params: params.clone(),
                    reply: reply_tx,
                })
                .map_err(|_| {
                    json!({
                        "code": "store_error",
                        "message": "runtime session executor stopped; nothing was executed",
                    })
                })?;
            reply_rx.recv().map_err(|_| {
                json!({
                    "code": "store_error",
                    "message": "runtime session executor stopped mid-dispatch",
                })
            })?
        }
    }

    impl EditorMcpServer {
        fn discover(&self, args: &Map<String, Value>) -> Result<Value, SemanticError> {
            let query = arg_opt_string(args, "query")?.unwrap_or_default();
            let api = arg_opt_string(args, "api")?;
            let status_filter = match arg_opt_string(args, "status")?.as_deref() {
                None => None,
                Some("available") => Some(CapabilityStatus::Available),
                Some("ui-only") => Some(CapabilityStatus::UiOnly),
                Some("not-implemented") => Some(CapabilityStatus::NotImplemented),
                Some(other) => {
                    return Err(SemanticError::InvalidInput(format!(
                        "argument `status` must be available, ui-only or not-implemented, got {other}"
                    )));
                }
            };
            let limit = arg_limit(args, DEFAULT_DISCOVER_LIMIT)?;
            let offset = arg_offset(args, "cursor")?;
            // TASK-588 compact discovery by intention: an intent
            // narrows to the operation ids that compose it, so a
            // caller asking to build a game is not handed the whole
            // catalog. Intersects with query/api/status filters.
            let intent_ops: Option<&[&str]> = match arg_opt_string(args, "intent")?.as_deref() {
                None => None,
                Some("build-game") => Some(&[
                    "game.plan",
                    "game.build",
                    "game.export",
                    "game.verify",
                    "game.status",
                ]),
                Some("play-game") => Some(&["game.play", "game.status", "game.stop"]),
                Some("cancel-game") => Some(&["game.cancel", "game.status"]),
                Some("export-game") => Some(&["game.export", "game.verify"]),
                Some(other) => {
                    return Err(SemanticError::InvalidInput(format!(
                        "argument `intent` must be one of build-game, play-game, cancel-game, export-game, got {other}"
                    )));
                }
            };
            let needle = query.to_lowercase();
            let matched: Vec<_> = CAPABILITIES
                .iter()
                .filter(|e| api.as_deref().is_none_or(|a| e.api == a))
                .filter(|e| status_filter.is_none_or(|s| e.status == s))
                .filter(|e| intent_ops.is_none_or(|ops| ops.contains(&e.id)))
                .filter(|e| {
                    needle.is_empty()
                        || e.id.to_lowercase().contains(&needle)
                        || e.operation.to_lowercase().contains(&needle)
                        || e.adapter.to_lowercase().contains(&needle)
                })
                .collect();
            let (page_items, next) = page(&matched, offset, limit);
            let items: Vec<Value> = page_items
                .iter()
                .map(|e| {
                    let passport = passport_for(e);
                    // TASK-588 effective capacity under THIS server's
                    // startup authorization (read-only + separate
                    // game flags), not just the declared passport.
                    let tool = mcp_tool_name_for(e);
                    let effective = self.effective_capability(passport.effect, tool.as_deref());
                    let mut item = json!({
                        "id": e.id,
                        "api": e.api,
                        "operation": e.operation,
                        "status": e.status,
                        "adapter": e.adapter,
                        "effect": effect_label(passport.effect),
                        "required_permission": passport.required_permission,
                        "effective": effective,
                    });
                    if !effective {
                        if let Some(next) =
                            self.ineffective_next_action(passport.effect, tool.as_deref())
                        {
                            item["next_action"] = json!(next);
                        }
                    }
                    item
                })
                .collect();
            Ok(json!({
                "ok": true,
                "tool": "discover",
                "total": matched.len(),
                "limit": limit,
                "items": items,
                "next_cursor": next.map(|o| o.to_string()),
            }))
        }

        fn describe(&self, args: &Map<String, Value>) -> Result<Value, SemanticError> {
            let id = arg_string(args, "id")?;
            let entry = CAPABILITIES
                .iter()
                .find(|e| e.id == id || format!("{}.{}", e.api, e.operation) == id)
                .ok_or_else(|| SemanticError::NotFound(format!("capability not found: {id}")))?;
            let passport = passport_for(entry);
            let tool_name = mcp_tool_for(entry.api, entry.operation);
            let effective = self.effective_capability(passport.effect, tool_name.as_deref());
            let mut described = json!({
                "ok": true,
                "tool": "describe",
                "id": entry.id,
                "api": entry.api,
                "operation": entry.operation,
                "status": entry.status,
                "adapter": entry.adapter,
                "mcp_tool": mcp_tool_for(entry.api, entry.operation),
                "contract": passport.contract,
                "effect": effect_label(passport.effect),
                "required_permission": passport.required_permission,
                "surfaces": passport.surfaces,
                "exception": passport.exception,
                "implemented": passport.implemented,
                "authorized": passport.authorized,
                "verified": passport.verified,
                "effective": effective,
            });
            if !effective {
                if let Some(next) =
                    self.ineffective_next_action(passport.effect, tool_name.as_deref())
                {
                    described["next_action"] = json!(next);
                }
            }
            Ok(described)
        }

        fn inspect(&self, args: &Map<String, Value>) -> Result<Value, SemanticError> {
            let path = arg_string(args, "path")?;
            let limit = arg_limit(args, DEFAULT_INSPECT_LIMIT)?;
            let offset = arg_offset(args, "offset")?;
            let (info, doc) = self.service.open(&path)?;
            let (page_entities, next) = page(&doc.entities, offset, limit);
            let entities: Vec<Value> = page_entities
                .iter()
                .map(|e| {
                    json!({
                        "id": e.id,
                        "name": e.name,
                        "component_count": e.components.len(),
                    })
                })
                .collect();
            let mut out = info.to_json();
            out["ok"] = json!(true);
            out["tool"] = json!("inspect");
            out["entities"] = json!(entities);
            out["next_offset"] = json!(next);
            Ok(out)
        }

        fn lens_list(&self, _args: &Map<String, Value>) -> Result<Value, SemanticError> {
            Ok(json!({
                "ok": true,
                "tool": "lens.list",
                "total": LENS_DESCRIPTORS.len(),
                "items": serde_json::to_value(LENS_DESCRIPTORS)
                    .expect("static lens descriptors always serialize"),
            }))
        }

        fn lens_query(&self, args: &Map<String, Value>) -> Result<Value, SemanticError> {
            let path = arg_string(args, "path")?;
            let lens_raw = arg_string(args, "lens")?;
            let kind = LensKind::parse(&lens_raw).ok_or_else(|| {
                SemanticError::InvalidInput(format!(
                    "argument `lens` must be one of gameplay, animation, level, \
                 visual, debug, testing, delivery, got {lens_raw}"
                ))
            })?;
            let limit = arg_limit(args, DEFAULT_LENS_LIMIT as u64)?;
            let offset = arg_offset(args, "offset")?;
            let query = LensQuery {
                name_contains: arg_opt_string(args, "name_contains")?,
                component_type: arg_opt_string(args, "component_type")?,
                offset: usize::try_from(offset).unwrap_or(usize::MAX),
                limit: usize::try_from(limit).unwrap_or(usize::MAX),
            };
            let (info, doc) = self.service.open(&path)?;
            let result = query_lens(&doc, kind, &query);
            let mut out = info.to_json();
            out["ok"] = json!(true);
            out["tool"] = json!("lens.query");
            out["lens"] = json!(kind.as_str());
            out["total"] = json!(result.total);
            out["limit"] = json!(query.effective_limit());
            out["offset"] = json!(query.offset);
            out["next_offset"] = json!(result.next_offset);
            out["notes"] =
                serde_json::to_value(&result.notes).expect("lens notes always serialize");
            out["items"] =
                serde_json::to_value(&result.items).expect("lens items always serialize");
            Ok(out)
        }

        /// TASK-254 playtest tools: same `editor_application::playtest`
        /// core as the CLI/SDK. Playback errors keep the service code in
        /// the message (`"<code>: <message>"`); a divergence is a
        /// successful result, not a tool error.
        fn playtest_replay_arg(args: &Map<String, Value>) -> Result<String, SemanticError> {
            let replay = arg_string(args, "replay")?;
            if replay.len() > MAX_REPLAY_BYTES {
                return Err(SemanticError::InvalidInput(format!(
                    "replay is {} bytes, over the {MAX_REPLAY_BYTES} byte limit",
                    replay.len()
                )));
            }
            Ok(replay)
        }

        fn playtest_radius_arg(args: &Map<String, Value>) -> Result<u64, SemanticError> {
            let radius = match args.get("radius") {
                None | Some(Value::Null) => default_window_radius(),
                Some(Value::Number(n)) => n.as_u64().ok_or_else(|| {
                    SemanticError::InvalidInput(
                        "argument `radius` must be a non-negative integer".to_string(),
                    )
                })?,
                Some(_) => {
                    return Err(SemanticError::InvalidInput(
                        "argument `radius` must be a non-negative integer".to_string(),
                    ));
                }
            };
            if radius > 10_000 {
                return Err(SemanticError::InvalidInput(format!(
                    "radius {radius} exceeds the 10000 sanity cap"
                )));
            }
            Ok(radius)
        }

        fn playtest_tick_arg(args: &Map<String, Value>) -> Result<Option<u64>, SemanticError> {
            match args.get("tick") {
                None | Some(Value::Null) => Ok(None),
                Some(Value::Number(n)) => n.as_u64().map(Some).ok_or_else(|| {
                    SemanticError::InvalidInput(
                        "argument `tick` must be a non-negative integer".to_string(),
                    )
                }),
                Some(_) => Err(SemanticError::InvalidInput(
                    "argument `tick` must be a non-negative integer".to_string(),
                )),
            }
        }

        fn playtest_err(error: PlaytestError) -> SemanticError {
            SemanticError::InvalidInput(format!("{}: {}", error.code, error.message))
        }

        /// Optional `document` scene object (TASK-267): absent/null
        /// keeps the reference Lab default world. Same size cap and
        /// parser as `playtest.propose_correction`'s document.
        fn playtest_document_arg(
            args: &Map<String, Value>,
        ) -> Result<Option<SceneDocument>, SemanticError> {
            let Some(document) = args.get("document").filter(|v| !v.is_null()) else {
                return Ok(None);
            };
            let encoded = serde_json::to_vec(document).map_err(|e| {
                SemanticError::InvalidInput(format!("argument `document` is not serializable: {e}"))
            })?;
            if encoded.len() > MAX_DOCUMENT_BYTES {
                return Err(SemanticError::InvalidInput(format!(
                    "scene document is {} bytes, over the {MAX_DOCUMENT_BYTES} byte limit",
                    encoded.len()
                )));
            }
            parse_scene_document(&encoded).map(Some).map_err(|e| {
                SemanticError::InvalidInput(format!("document is not valid editor JSON: {e}"))
            })
        }

        fn playtest_verify(&self, args: &Map<String, Value>) -> Result<Value, SemanticError> {
            let replay = Self::playtest_replay_arg(args)?;
            let radius = Self::playtest_radius_arg(args)?;
            let document = Self::playtest_document_arg(args)?;
            let result = match &document {
                Some(doc) => {
                    verify_replay_document_text(&replay, doc, radius, &BevyDocumentPlayback)
                }
                None => verify_replay_text(&replay, radius),
            };
            let mut out = result.map_err(Self::playtest_err)?;
            out["tool"] = json!("playtest.verify");
            Ok(out)
        }

        fn playtest_inspect(&self, args: &Map<String, Value>) -> Result<Value, SemanticError> {
            let replay = Self::playtest_replay_arg(args)?;
            let tick = Self::playtest_tick_arg(args)?;
            let radius = Self::playtest_radius_arg(args)?;
            let document = Self::playtest_document_arg(args)?;
            let result = match &document {
                Some(doc) => {
                    inspect_replay_document_text(&replay, doc, tick, radius, &BevyDocumentPlayback)
                }
                None => inspect_replay_text(&replay, tick, radius),
            };
            let mut out = result.map_err(Self::playtest_err)?;
            out["tool"] = json!("playtest.inspect");
            Ok(out)
        }

        /// TASK-280: thin wrapper over the shared
        /// `playtest::propose_correction` core. This server only
        /// decodes its arguments (replay byte cap, required document
        /// with its cap/parser, radius, timestamps) and encodes the
        /// typed outcome and its errors (`"<code>: <message>"`).
        /// TASK-288: staging goes into this process's one session
        /// ChangeSet service (owned by the long-lived `SceneService`
        /// above), never a per-call throwaway.
        fn playtest_propose_correction(
            &self,
            args: &Map<String, Value>,
        ) -> Result<Value, SemanticError> {
            let replay_text = Self::playtest_replay_arg(args)?;
            let radius = Self::playtest_radius_arg(args)?;
            let doc = Self::playtest_document_arg(args)?.ok_or_else(|| {
                SemanticError::InvalidInput(
                    "argument `document` must be a scene JSON object".to_string(),
                )
            })?;
            let now_ms = match args.get("submitted_at_ms") {
                None | Some(Value::Null) => std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0),
                Some(Value::Number(n)) => n.as_u64().ok_or_else(|| {
                    SemanticError::InvalidInput(
                        "argument `submitted_at_ms` must be a non-negative integer".to_string(),
                    )
                })?,
                Some(_) => {
                    return Err(SemanticError::InvalidInput(
                        "argument `submitted_at_ms` must be a non-negative integer".to_string(),
                    ));
                }
            };
            let entity_id = match args.get("entity_id") {
                None | Some(Value::Null) => EntityIdHint::Absent,
                Some(Value::String(raw)) => EntityIdHint::StableId(StableId::new(raw.clone())),
                Some(_) => EntityIdHint::InvalidType,
            };
            let outcome = propose_correction_with_service(
                &replay_text,
                &doc,
                radius,
                entity_id,
                now_ms,
                self.service.change_sets(),
            )
            .map_err(|error| match error {
                ProposeCorrectionError::InvalidEntityIdArgument => SemanticError::InvalidInput(
                    ProposeCorrectionError::INVALID_ENTITY_ID_MESSAGE.to_string(),
                ),
                ProposeCorrectionError::Playtest(error) => Self::playtest_err(error),
            })?;
            Ok(outcome.to_value("tool"))
        }

        fn scene_create(&self, args: &Map<String, Value>) -> Result<Value, SemanticError> {
            let path = arg_string(args, "path")?;
            let scene_id = arg_string(args, "scene_id")?;
            let name = arg_opt_string(args, "name")?;
            let info = self.service.create(&path, &scene_id, name)?;
            let mut out = info.to_json();
            out["ok"] = json!(true);
            out["tool"] = json!("scene.create");
            Ok(out)
        }

        fn scene_get(&self, args: &Map<String, Value>) -> Result<Value, SemanticError> {
            let path = arg_string(args, "path")?;
            let info = self.service.get(&path)?;
            let mut out = info.to_json();
            out["ok"] = json!(true);
            out["tool"] = json!("scene.get");
            Ok(out)
        }

        fn scene_save(&self, args: &Map<String, Value>) -> Result<Value, SemanticError> {
            let path = arg_string(args, "path")?;
            let document = args
                .get("document")
                .filter(|v| !v.is_null())
                .ok_or_else(|| {
                    SemanticError::InvalidInput(
                        "argument `document` must be a scene JSON object".to_string(),
                    )
                })?;
            let encoded = serde_json::to_vec(document).map_err(|e| {
                SemanticError::InvalidInput(format!("argument `document` is not serializable: {e}"))
            })?;
            if encoded.len() > MAX_DOCUMENT_BYTES {
                return Err(SemanticError::InvalidInput(format!(
                    "scene document is {} bytes, over the {MAX_DOCUMENT_BYTES} byte limit",
                    encoded.len()
                )));
            }
            let doc: SceneDocument = parse_scene_document(&encoded).map_err(|e| {
                SemanticError::InvalidInput(format!("document is not valid editor JSON: {e}"))
            })?;
            let expected = arg_opt_string(args, "expected_revision")?;
            let info = self.service.save(&path, &doc, expected.as_deref())?;
            let mut out = info.to_json();
            out["ok"] = json!(true);
            out["tool"] = json!("scene.save");
            Ok(out)
        }

        fn scene_list(&self, args: &Map<String, Value>) -> Result<Value, SemanticError> {
            let prefix = arg_opt_string(args, "prefix")?.unwrap_or_default();
            let limit = arg_limit(args, DEFAULT_LIST_LIMIT)?;
            let offset = arg_offset(args, "cursor")?;
            let entries = self.service.list(&prefix)?;
            let (page_entries, next) = page(&entries, offset, limit);
            let listed: Vec<Value> = page_entries
                .iter()
                .map(|e| {
                    json!({
                        "path": e.path,
                        "size_bytes": e.size,
                        "modified_ms": e.modified_ms,
                    })
                })
                .collect();
            Ok(json!({
                "ok": true,
                "tool": "scene.list",
                "prefix": prefix,
                "total": entries.len(),
                "limit": limit,
                "entries": listed,
                "next_cursor": next.map(|o| o.to_string()),
            }))
        }

        /// Render one JSON argument as a CLI flag value.
        fn render_arg(spec: &ArgSpec, value: &Value) -> Result<String, SemanticError> {
            let bad = |expected: &str| {
                SemanticError::InvalidInput(format!("argument `{}` must be {expected}", spec.key))
            };
            Ok(match spec.kind {
                ArgKind::Bool => {
                    // Bare flags never render a value; the caller in
                    // `execute_generic` emits `--flag` only for `true`.
                    return Err(bad("a boolean (rendered as a bare flag)"));
                }
                ArgKind::Str => value.as_str().ok_or_else(|| bad("a string"))?.to_string(),
                ArgKind::Json | ArgKind::JsonObject | ArgKind::JsonArray => {
                    serde_json::to_string(value)
                        .map_err(|e| bad(&format!("serializable JSON ({e})")))?
                }
                ArgKind::Int => value
                    .as_i64()
                    .or_else(|| value.as_u64().and_then(|u| i64::try_from(u).ok()))
                    .ok_or_else(|| bad("an integer"))?
                    .to_string(),
                ArgKind::UInt => value
                    .as_u64()
                    .ok_or_else(|| bad("a non-negative integer"))?
                    .to_string(),
                ArgKind::Float => value.as_f64().ok_or_else(|| bad("a number"))?.to_string(),
                ArgKind::BoolValue => value.as_bool().ok_or_else(|| bad("a boolean"))?.to_string(),
                ArgKind::StrList => match value {
                    Value::Array(items) => {
                        let parts: Result<Vec<&str>, _> = items
                            .iter()
                            .map(|item| item.as_str().ok_or_else(|| bad("an array of strings")))
                            .collect();
                        parts?.join(",")
                    }
                    Value::String(text) => text.clone(),
                    _ => return Err(bad("an array of strings")),
                },
            })
        }

        /// Execute one generic catalog operation through the shared
        /// `editor-scene-cli` dispatch (arguments decoded per
        /// [`GENERIC_OPS`], `--project-dir` injected from this
        /// server's authorized root). Success payloads and structured
        /// errors are forwarded from the dispatch envelope verbatim,
        /// so MCP and CLI codes/messages match by construction.
        fn execute_generic(
            &self,
            op: &GenericOp,
            args: &Map<String, Value>,
        ) -> Result<Value, ToolError> {
            // `project_dir` is fixed by server startup authorization;
            // a caller-supplied value must agree (SDK transports pass
            // their argv through and strip it, direct clients omit it).
            if let Some(Value::String(dir)) = args.get("project_dir") {
                if PathBuf::from(dir) != self.project_dir {
                    return Err(SemanticError::InvalidInput(
                        "argument `project_dir` is fixed by the server --project-dir".to_string(),
                    )
                    .into());
                }
            }
            for key in args.keys() {
                if key != "project_dir" && !op.args.iter().any(|spec| spec.key == key.as_str()) {
                    return Err(SemanticError::InvalidInput(format!(
                        "unknown argument `{key}` for {}",
                        op.operation
                    ))
                    .into());
                }
            }
            let mut argv: Vec<String> = vec![op.cli.to_string()];
            if op.needs_project_dir {
                argv.push("--project-dir".to_string());
                argv.push(self.project_dir.to_string_lossy().into_owned());
            }
            for spec in op.args {
                match args.get(spec.key) {
                    Some(value) if !value.is_null() => {
                        if spec.kind == ArgKind::Bool {
                            // Bare boolean flag (TASK-260): emit only
                            // for `true`; `false`/absent = delta reply.
                            match value.as_bool() {
                                Some(true) => argv.push(format!("--{}", spec.flag)),
                                Some(false) => {}
                                None => {
                                    return Err(SemanticError::InvalidInput(format!(
                                        "argument `{}` must be a boolean",
                                        spec.key
                                    ))
                                    .into());
                                }
                            }
                        } else {
                            argv.push(format!("--{}", spec.flag));
                            if op.operation == "asset.import" && spec.key == "from_path" {
                                argv.push(self.confined_import_source(value)?);
                            } else {
                                argv.push(Self::render_arg(spec, value)?);
                            }
                        }
                    }
                    _ if spec.required => {
                        return Err(SemanticError::InvalidInput(format!(
                            "argument `{}` is required for {}",
                            spec.key, op.operation
                        ))
                        .into());
                    }
                    _ => {}
                }
            }
            let result = scene_cli::execute(argv, ProcessorApply);
            if result.exit_code == 0 {
                let mut payload: Value =
                    serde_json::from_str(result.stdout.trim()).map_err(|e| {
                        ToolError::Coded(json!({
                            "code": "store_error",
                            "message": format!("shared dispatch returned non-JSON success: {e}")
                        }))
                    })?;
                if let Some(object) = payload.as_object_mut() {
                    object.insert("tool".to_string(), json!(op.operation));
                }
                Ok(payload)
            } else {
                let envelope: Value = serde_json::from_str(result.stderr.trim()).unwrap_or_else(|_| {
                json!({ "error": { "code": "invalid_input", "message": result.stderr.trim() } })
            });
                Err(ToolError::Coded(
                    envelope.get("error").cloned().unwrap_or_else(
                        || json!({ "code": "store_error", "message": "shared dispatch failed" }),
                    ),
                ))
            }
        }

        /// `asset.import` source confinement: the file is read by
        /// this server process, so a relative `from_path` must resolve
        /// inside the authorized project directory (absolute paths are
        /// refused — a Code Mode program must not copy arbitrary host
        /// files into the project store).
        fn confined_import_source(&self, value: &Value) -> Result<String, ToolError> {
            let text = value.as_str().ok_or_else(|| {
                ToolError::from(SemanticError::InvalidInput(
                    "argument `from_path` must be a string".to_string(),
                ))
            })?;
            let candidate = PathBuf::from(text);
            if candidate.is_absolute() {
                return Err(SemanticError::InvalidInput(format!(
                    "argument `from_path` must be relative to the project dir: {text}"
                ))
                .into());
            }
            let root = self
                .project_dir
                .canonicalize()
                .unwrap_or_else(|_| self.project_dir.clone());
            let joined = root.join(&candidate);
            let resolved = joined.canonicalize().map_err(|_| {
                ToolError::from(SemanticError::InvalidInput(format!(
                    "argument `from_path` not found inside the project dir: {text}"
                )))
            })?;
            if !resolved.starts_with(&root) {
                return Err(SemanticError::InvalidInput(format!(
                    "argument `from_path` escapes the project dir: {text}"
                ))
                .into());
            }
            Ok(resolved.to_string_lossy().into_owned())
        }

        /// TASK-588 separate game permission for a tool:
        /// `(required_permission, startup_flag, granted)`.
        fn game_grant(&self, tool: &str) -> Option<(&'static str, &'static str, bool)> {
            match tool {
                "game.build" => Some((
                    "project.game.build",
                    "--allow-game-build",
                    self.allow_game_build,
                )),
                "game.play" => Some((
                    "project.game.play",
                    "--allow-game-play",
                    self.allow_game_play,
                )),
                "game.stop" => Some((
                    "project.game.stop",
                    "--allow-game-stop",
                    self.allow_game_stop,
                )),
                "game.cancel" => Some((
                    "project.game.cancel",
                    "--allow-game-cancel",
                    self.allow_game_cancel,
                )),
                "game.export" => Some((
                    "project.game.export",
                    "--allow-game-export",
                    self.allow_game_export,
                )),
                _ => None,
            }
        }

        /// Effective capacity under this server's startup
        /// authorization: `--read-only` blocks non-read effects;
        /// mutating game verbs additionally need their own flag.
        fn effective_capability(&self, effect: CapabilityEffect, tool: Option<&str>) -> bool {
            if self.read_only && effect != CapabilityEffect::Read {
                return false;
            }
            if let Some(tool) = tool {
                if let Some((_, _, granted)) = self.game_grant(tool) {
                    return granted;
                }
            }
            true
        }

        fn ineffective_next_action(
            &self,
            effect: CapabilityEffect,
            tool: Option<&str>,
        ) -> Option<String> {
            if let Some(tool) = tool {
                if let Some((_, flag, false)) = self.game_grant(tool) {
                    return Some(format!(
                        "restart the MCP server with {flag} to grant this separate permission"
                    ));
                }
            }
            if self.read_only && effect != CapabilityEffect::Read {
                return Some("restart the MCP server without --read-only".to_string());
            }
            None
        }

        /// TASK-588 game path confinement: relative paths only
        /// (absolute or `..` refused). `beside=true` resolves
        /// against the project parent (build/tar outputs live
        /// outside the project tree by builder contract);
        /// `beside=false` resolves inside the project.
        fn game_resolve(&self, key: &str, text: &str, beside: bool) -> Result<PathBuf, ToolError> {
            let rel = PathBuf::from(text);
            let escapes = rel
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir));
            if text.is_empty() || rel.is_absolute() || escapes {
                return Err(SemanticError::InvalidInput(format!(
                    "argument `{key}` must be a relative path without `..` (got {text:?}); it resolves {} the authorized project dir",
                    if beside { "beside" } else { "inside" }
                ))
                .into());
            }
            let base = if beside {
                self.project_dir
                    .parent()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| self.project_dir.clone())
            } else {
                self.project_dir.clone()
            };
            Ok(base.join(rel))
        }

        fn game_opt_arg(
            args: &Map<String, Value>,
            argv: &mut Vec<String>,
            key: &str,
            flag: &str,
        ) -> Result<(), ToolError> {
            if let Some(text) = arg_opt_string(args, key).map_err(ToolError::from)? {
                argv.push(flag.to_string());
                argv.push(text);
            }
            Ok(())
        }

        /// TASK-588 typed game operation over the shared
        /// `game_build_cli::execute` dispatch (same core as CLI and
        /// TS SDK): envelope and identities pass through verbatim,
        /// translated once by `translate_operation_result`
        /// (TASK-605) so a blocked plan is a successful tool
        /// result here exactly as on CLI/Rust API.
        fn execute_game(&self, tool: &str, args: &Map<String, Value>) -> Result<Value, ToolError> {
            if let Some(Value::String(dir)) = args.get("project_dir") {
                if PathBuf::from(dir) != self.project_dir {
                    return Err(SemanticError::InvalidInput(
                        "argument `project_dir` is fixed by the server --project-dir; this server is authorized for a different project".to_string(),
                    )
                    .into());
                }
            }
            let sub = tool.strip_prefix("game.").unwrap_or(tool);
            let allowed: &[&str] = match tool {
                "game.plan" => &[
                    "project_dir",
                    "profile",
                    "target",
                    "template",
                    "start_scene",
                    "expected_revision",
                ],
                "game.build" => &[
                    "project_dir",
                    "ops_dir",
                    "out_dir",
                    "template",
                    "profile",
                    "target",
                    "start_scene",
                    "expected_template_digest",
                    "expected_revision",
                    "progress_file",
                ],
                "game.play" => &["project_dir", "ops_dir", "build_dir", "expected_revision"],
                "game.status" | "game.stop" | "game.cancel" => {
                    &["project_dir", "ops_dir", "operation_id"]
                }
                "game.export" => &["project_dir", "build_dir", "out", "id", "force"],
                "game.verify" => &["project_dir", "tar"],
                _ => &[],
            };
            for key in args.keys() {
                if !allowed.contains(&key.as_str()) {
                    return Err(SemanticError::InvalidInput(format!(
                        "unknown argument `{key}` for {tool}"
                    ))
                    .into());
                }
            }
            let required = |key: &str| -> Result<String, ToolError> {
                arg_string(args, key).map_err(ToolError::from)
            };
            // `--project-dir`/`--ops-dir` exist only on the
            // project-bound subcommands; export packs any built
            // folder and verify checks any tar, so they take
            // neither (their path args stay confined beside the
            // project). `plan` takes no ops dir (dry run).
            let mut argv: Vec<String> = vec![sub.to_string()];
            if !matches!(tool, "game.export" | "game.verify") {
                argv.push("--project-dir".to_string());
                argv.push(self.project_dir.to_string_lossy().into_owned());
            }
            if !matches!(tool, "game.plan" | "game.export" | "game.verify") {
                if let Some(ops_dir) = arg_opt_string(args, "ops_dir").map_err(ToolError::from)? {
                    let resolved = self.game_resolve("ops_dir", &ops_dir, false)?;
                    argv.push("--ops-dir".to_string());
                    argv.push(resolved.to_string_lossy().into_owned());
                }
            }
            match tool {
                "game.plan" => {
                    Self::game_opt_arg(args, &mut argv, "profile", "--profile")?;
                    Self::game_opt_arg(args, &mut argv, "target", "--target")?;
                    if let Some(t) = arg_opt_string(args, "template").map_err(ToolError::from)? {
                        argv.push("--template".to_string());
                        argv.push(self.confined_import_source(&Value::String(t))?);
                    }
                    Self::game_opt_arg(args, &mut argv, "start_scene", "--start-scene")?;
                    Self::game_opt_arg(
                        args,
                        &mut argv,
                        "expected_revision",
                        "--expected-revision",
                    )?;
                }
                "game.build" => {
                    let out_dir = required("out_dir")?;
                    let resolved = self.game_resolve("out_dir", &out_dir, true)?;
                    argv.push("--out".to_string());
                    argv.push(resolved.to_string_lossy().into_owned());
                    if let Some(t) = arg_opt_string(args, "template").map_err(ToolError::from)? {
                        argv.push("--template".to_string());
                        argv.push(self.confined_import_source(&Value::String(t))?);
                    }
                    Self::game_opt_arg(args, &mut argv, "profile", "--profile")?;
                    Self::game_opt_arg(args, &mut argv, "target", "--target")?;
                    Self::game_opt_arg(args, &mut argv, "start_scene", "--start-scene")?;
                    Self::game_opt_arg(
                        args,
                        &mut argv,
                        "expected_template_digest",
                        "--expected-template-digest",
                    )?;
                    Self::game_opt_arg(
                        args,
                        &mut argv,
                        "expected_revision",
                        "--expected-revision",
                    )?;
                    if let Some(pf) =
                        arg_opt_string(args, "progress_file").map_err(ToolError::from)?
                    {
                        let resolved = self.game_resolve("progress_file", &pf, true)?;
                        argv.push("--progress-file".to_string());
                        argv.push(resolved.to_string_lossy().into_owned());
                    }
                }
                "game.play" => {
                    let build_dir = required("build_dir")?;
                    let resolved = self.game_resolve("build_dir", &build_dir, true)?;
                    argv.push("--build-dir".to_string());
                    argv.push(resolved.to_string_lossy().into_owned());
                    Self::game_opt_arg(
                        args,
                        &mut argv,
                        "expected_revision",
                        "--expected-revision",
                    )?;
                }
                "game.status" | "game.stop" | "game.cancel" => {
                    Self::game_opt_arg(args, &mut argv, "operation_id", "--operation-id")?;
                }
                "game.export" => {
                    let build_dir = required("build_dir")?;
                    let resolved = self.game_resolve("build_dir", &build_dir, true)?;
                    argv.push("--build-dir".to_string());
                    argv.push(resolved.to_string_lossy().into_owned());
                    let out = required("out")?;
                    let resolved = self.game_resolve("out", &out, true)?;
                    argv.push("--out".to_string());
                    argv.push(resolved.to_string_lossy().into_owned());
                    Self::game_opt_arg(args, &mut argv, "id", "--id")?;
                    match args.get("force") {
                        None | Some(Value::Null) | Some(Value::Bool(false)) => {}
                        Some(Value::Bool(true)) => argv.push("--force".to_string()),
                        Some(_) => {
                            return Err(SemanticError::InvalidInput(
                                "argument `force` must be a boolean".to_string(),
                            )
                            .into());
                        }
                    }
                }
                "game.verify" => {
                    let tar = required("tar")?;
                    let resolved = self.game_resolve("tar", &tar, true)?;
                    argv.push("--tar".to_string());
                    argv.push(resolved.to_string_lossy().into_owned());
                }
                _ => unreachable!("execute_game called with non-game tool {tool}"),
            }
            let result = editor_application::doctor::game_build_cli::execute(argv);
            // TASK-605: the single per-operation translation of
            // the shared dispatch (`translate_operation_result`,
            // contract in `game_build_cli`). Never branch on the
            // exit code here: a blocked plan exits 1 with a
            // successful stdout envelope (`ok: true`,
            // `phase: "blocked"`) and must reach MCP callers with
            // its `plan.diagnostics` causes and `identity.revision`
            // fingerprint intact — identical to CLI and the typed
            // Rust API. An infrastructure failure stays a failure
            // envelope (`ok: false`) and is forwarded whole
            // (phase, identity, error, next_action, progress) as
            // the tool error, so MCP callers see the same receipt
            // shape as CLI/SDK without mistaking it for a plan.
            match editor_application::doctor::game_build_cli::translate_operation_result(
                sub, &result,
            ) {
                Ok(mut payload) => {
                    if let Some(object) = payload.as_object_mut() {
                        object.insert("tool".to_string(), json!(tool));
                    }
                    Ok(payload)
                }
                Err(envelope) => Err(ToolError::Coded(envelope)),
            }
        }

        /// TASK-628: thin runtime-session adapter — forwards the
        /// tool call to the shared `RuntimeService` dispatch with
        /// the arguments verbatim (the service owns validation,
        /// receipts, revisions, idempotency, tape bounds and the
        /// pause gate). `runtime.cancel` raises the cached flag
        /// before queueing (see `RuntimeHandle::dispatch`).
        fn execute_runtime(
            &self,
            name: &str,
            args: &Map<String, Value>,
        ) -> Result<Value, ToolError> {
            match self.runtime.dispatch(name, args) {
                Ok(mut payload) => {
                    if let Value::Object(object) = &mut payload {
                        object.insert("tool".to_string(), json!(name));
                    }
                    Ok(payload)
                }
                Err(error) => Err(ToolError::Coded(error)),
            }
        }

        fn dispatch(&self, name: &str, args: &Map<String, Value>) -> Result<Value, ToolError> {
            // Permission gate (declared in every tool description):
            // `--read-only` refuses non-read effects before anything
            // runs, and fails closed on a missing passport (TASK-302):
            // a catalog regression that dropped a tool's passport
            // must not reopen writes in read-only mode.
            let passport = passport_for_tool(name);
            if self.read_only {
                match &passport {
                    None => {
                        return Err(ToolError::permission_denied(format!(
                            "tool `{name}` has no catalog passport; refusing under --read-only (fail-closed)"
                        )));
                    }
                    Some(passport) if passport.effect != CapabilityEffect::Read => {
                        return Err(ToolError::permission_denied(format!(
                            "tool `{name}` requires {} (effect {}); server is --read-only",
                            passport.required_permission,
                            effect_label(passport.effect)
                        )));
                    }
                    Some(_) => {}
                }
            }
            // TASK-588 separate game permissions: each mutating
            // game verb needs its own startup flag; denial names
            // the required permission and the exact flag to
            // restart with (`next_action`), before anything runs.
            if let Some((permission, flag, false)) = self.game_grant(name) {
                return Err(ToolError::Coded(json!({
                    "code": "permission_denied",
                    "message": format!(
                        "tool `{name}` requires {permission}; server was not started with {flag} (separate per-operation permission)"
                    ),
                    "required_permission": permission,
                    "next_action": format!("restart the MCP server with {flag}"),
                })));
            }
            if matches!(
                name,
                "game.plan"
                    | "game.play"
                    | "game.stop"
                    | "game.build"
                    | "game.status"
                    | "game.cancel"
                    | "game.export"
                    | "game.verify"
            ) {
                return self.execute_game(name, args);
            }
            // TASK-628 runtime-session tools: permission gates
            // above already applied (catalog passport effects —
            // `--read-only` refuses every write verb fail-closed).
            if matches!(
                name,
                "runtime.launch"
                    | "runtime.inspect"
                    | "runtime.step"
                    | "runtime.tape"
                    | "runtime.batch"
                    | "runtime.cancel"
                    | "runtime.close"
            ) {
                return self.execute_runtime(name, args);
            }
            let native: Result<Value, SemanticError> = match name {
                "discover" => self.discover(args),
                "describe" => self.describe(args),
                "inspect" => self.inspect(args),
                "lens.list" => self.lens_list(args),
                "lens.query" => self.lens_query(args),
                "playtest.verify" => self.playtest_verify(args),
                "playtest.inspect" => self.playtest_inspect(args),
                "playtest.propose_correction" => self.playtest_propose_correction(args),
                "scene.create" => self.scene_create(args),
                "scene.get" => self.scene_get(args),
                "scene.save" => self.scene_save(args),
                "scene.list" => self.scene_list(args),
                _ => {
                    if let Some(op) = GENERIC_OPS.iter().find(|op| op.operation == name) {
                        return self.execute_generic(op, args);
                    }
                    return Err(SemanticError::InvalidInput(format!("unknown tool: {name}")).into());
                }
            };
            Ok(native?)
        }
    }

    /// MCP tool exposing an inventory entry, derived from its
    /// passport (TASK-195): `None` when the entry backs no tool
    /// directly or declares itself MCP-not-applicable.
    fn mcp_tool_for(api: &str, operation: &str) -> Option<String> {
        let entry = CAPABILITIES
            .iter()
            .find(|e| e.api == api && e.operation == operation)?;
        if passport_mcp_not_applicable(&passport_for(entry)) {
            return None;
        }
        mcp_tool_name_for(entry)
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
    fn native_tool_definitions() -> Vec<Tool> {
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
    fn generic_schema(op: &GenericOp) -> Value {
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

    /// Tool definitions served by `tools/list`, DERIVED from the
    /// catalog passports (TASK-195): one tool per
    /// [`derived_mcp_tools`] entry, in derivation order. Native tools
    /// reuse their bespoke definitions; generic tools get a schema
    /// generated from [`GENERIC_OPS`]. Every description carries the
    /// passport's effect and required permission, and annotations
    /// expose the read-only/destructive/open-world hints.
    fn tool_definitions() -> Vec<Tool> {
        let native: std::collections::HashMap<String, Tool> = native_tool_definitions()
            .into_iter()
            .map(|tool| (tool.name.to_string(), tool))
            .collect();
        let all_passports = passports();
        derived_mcp_tools()
            .iter()
            .map(|(name, passport_id)| {
                let passport = all_passports
                    .iter()
                    .find(|p| p.id == *passport_id)
                    .expect("derived tool passport exists in catalog");
                let mut tool = if let Some(native_tool) = native.get(name) {
                    native_tool.clone()
                } else if let Some(op) = GENERIC_OPS.iter().find(|op| op.operation == name.as_str())
                {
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
                tool
            })
            .collect()
    }

    /// Wrap a payload as a successful structured tool result.
    fn success_result(payload: Value) -> CallToolResult {
        let text = payload.to_string();
        let content = ContentBlock::json(payload.clone())
            .map(|c| vec![c])
            .unwrap_or_else(|_| vec![ContentBlock::text(text)]);
        let mut result = CallToolResult::success(content);
        result.structured_content = Some(payload);
        result
    }

    /// Wrap a structured error as a failed tool result (MCP `isError`).
    fn error_result(tool: &str, error: &ToolError) -> CallToolResult {
        let payload = json!({ "ok": false, "tool": tool, "error": error.error_object() });
        let text = payload.to_string();
        let content = ContentBlock::json(payload.clone())
            .map(|c| vec![c])
            .unwrap_or_else(|_| vec![ContentBlock::text(text)]);
        let mut result = CallToolResult::error(content);
        result.structured_content = Some(payload);
        result
    }

    impl ServerHandler for EditorMcpServer {
        fn get_info(&self) -> ServerInfo {
            let mut info = ServerInfo::new(ServerCapabilities::builder().enable_tools().build());
            info.server_info = Implementation::new(
                "editor-mcp-server".to_string(),
                env!("CARGO_PKG_VERSION").to_string(),
            );
            info.instructions = Some(format!(
                "Editor MCP (TASK-195, catalog-derived): tools/list is generated from the \
             capability passports — discover/describe/inspect, context lenses \
             (lens.list/lens.query), scene operations, and every authoring, \
             asset, logic-graph and animation operation the catalog marks \
             MCP-applicable, each annotated with its effect and required \
             permission. Declared MCP exception: scene.open (full-document \
             read; compose scene.get/inspect with entity.get). Runtime \
             sessions (runtime.launch/inspect/step/tape/batch/cancel/close) \
             run over the shared RuntimeService contract (TASK-628). \
             {} tools in the authorized project directory{}; errors carry \
             the editor-scene-cli codes (not_found, already_exists, \
             revision_conflict, invalid_input, store_error, permission_denied).",
                derived_mcp_tools().len(),
                {
                    let mut suffix = String::new();
                    if self.read_only {
                        suffix.push_str(" (read-only server)");
                    }
                    let mut granted: Vec<&str> = Vec::new();
                    if self.allow_game_build {
                        granted.push("--allow-game-build");
                    }
                    if self.allow_game_play {
                        granted.push("--allow-game-play");
                    }
                    if self.allow_game_stop {
                        granted.push("--allow-game-stop");
                    }
                    if self.allow_game_cancel {
                        granted.push("--allow-game-cancel");
                    }
                    if self.allow_game_export {
                        granted.push("--allow-game-export");
                    }
                    if !granted.is_empty() {
                        suffix.push_str(&format!(
                            " (game permissions granted: {})",
                            granted.join(" ")
                        ));
                    }
                    suffix
                }
            ));
            info
        }

        async fn list_tools(
            &self,
            _request: Option<PaginatedRequestParams>,
            _context: RequestContext<RoleServer>,
        ) -> Result<ListToolsResult, McpError> {
            Ok(ListToolsResult {
                tools: tool_definitions(),
                next_cursor: None,
                meta: None,
                ..Default::default()
            })
        }

        async fn call_tool(
            &self,
            request: CallToolRequestParams,
            _context: RequestContext<RoleServer>,
        ) -> Result<CallToolResponse, McpError> {
            let name = request.name.to_string();
            let empty = Map::new();
            let args = request.arguments.as_ref().unwrap_or(&empty);
            Ok(match self.dispatch(&name, args) {
                Ok(payload) => success_result(payload),
                Err(error) => error_result(&name, &error),
            }
            .into())
        }
    }

    /// TASK-639 loopback HTTP sidecar: the browser-reachable face
    /// of `build.execute`. The stdio transports above cannot be
    /// spoken to by the served GUI page (TASK-581), and
    /// `serve-bundle.mjs` is static GET/HEAD only, so the ONE
    /// already-serving host binary gains an optional, off by
    /// default, std-only HTTP listener on 127.0.0.1. It mirrors
    /// the ai-proxy local-identity pattern (loopback bind +
    /// `Host` allowlist + ephemeral session token) and runs the
    /// exact in-process core as stdio `game.build` —
    /// `game_build_cli::execute` + `translate_operation_result`
    /// (TASK-605) — for the startup `--project-dir` project only.
    /// The wire can name destination (single segment under the
    /// operator's `--http-out-dir`), profile, target, start
    /// scene and `expected_revision`; never project, template
    /// or ops dir. No new dependencies, no parallel server.
    ///
    /// TASK-628 adds `POST /v1/runtime/dispatch` on the same
    /// listener/token/gate: `{method, params}` forwarded to the
    /// shared `RuntimeService` (the ONE project fixed at startup;
    /// the wire can never name another project). Only session
    /// operations are admitted (no export, no playtest write
    /// lanes); `runtime.cancel` raises the session flag before
    /// locking so it interrupts an in-flight advance.
    mod http_build {
        use std::collections::{HashMap, HashSet};
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::{TcpListener, TcpStream};
        use std::path::PathBuf;
        use std::sync::{Arc, Mutex};

        use serde_json::{Map, Value, json};

        use super::RuntimeHandle;

        const MAX_HEADER_BYTES: usize = 16 * 1024;
        const MAX_BODY_BYTES: usize = 64 * 1024;
        /// Runtime dispatch bodies can carry a bounded tape or a
        /// validated batch: the canonical document+replay caps
        /// plus envelope slack (TASK-330 discipline).
        const MAX_RUNTIME_BODY_BYTES: usize =
            editor_model::MAX_DOCUMENT_BYTES + editor_model::MAX_REPLAY_BYTES + 64 * 1024;

        struct State {
            tokens: Mutex<HashSet<String>>,
            project_dir: PathBuf,
            out_dir: PathBuf,
            runtime: RuntimeHandle,
        }

        /// Bind the loopback listener and serve on a detached
        /// thread (the process lifetime stays governed by stdio).
        pub fn spawn(port: u16, project_dir: PathBuf, out_dir: PathBuf) -> Result<(), String> {
            std::fs::create_dir_all(&out_dir)
                .map_err(|e| format!("cannot create --http-out-dir {}: {e}", out_dir.display()))?;
            let listener = TcpListener::bind(("127.0.0.1", port))
                .map_err(|e| format!("cannot bind HTTP sidecar on 127.0.0.1:{port}: {e}"))?;
            let state = Arc::new(State {
                tokens: Mutex::new(HashSet::new()),
                project_dir: project_dir.clone(),
                out_dir,
                runtime: RuntimeHandle::spawn(project_dir),
            });
            std::thread::spawn(move || {
                eprintln!("editor-mcp-server: HTTP build sidecar on http://127.0.0.1:{port}/");
                for stream in listener.incoming() {
                    match stream {
                        Ok(stream) => {
                            let state = Arc::clone(&state);
                            std::thread::spawn(move || handle_connection(stream, state));
                        }
                        Err(_) => continue,
                    }
                }
            });
            Ok(())
        }

        fn handle_connection(mut stream: TcpStream, state: Arc<State>) {
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(30)));
            let mut reader = BufReader::new(match stream.try_clone() {
                Ok(clone) => clone,
                Err(_) => return,
            });
            let mut headers: HashMap<String, String> = HashMap::new();
            let mut total = 0usize;
            let mut line = String::new();
            // First line is the request line; then headers to the
            // blank line. Everything bounded by MAX_HEADER_BYTES.
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            total += line.len();
            let request_line = line.trim_end().to_string();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {}
                }
                total += line.len();
                if total > MAX_HEADER_BYTES {
                    respond(
                        &mut stream,
                        431,
                        &json!({"ok": false, "error": "headers_too_large"}),
                        None,
                    );
                    return;
                }
                if line == "\r\n" || line == "\n" {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
                }
            }
            let mut parts = request_line.splitn(3, ' ');
            let method = parts.next().unwrap_or("");
            let path = parts.next().unwrap_or("");
            let cors = headers.get("origin").and_then(|o| loopback_origin(o));
            let cors_ref = cors.as_deref();
            match headers.get("host") {
                Some(host) if is_loopback_host(host) => {}
                _ => {
                    respond(
                        &mut stream,
                        403,
                        &json!({"ok": false, "error": "forbidden_host", "message": "Host header is not loopback"}),
                        cors_ref,
                    );
                    return;
                }
            }
            if method == "OPTIONS" {
                respond(&mut stream, 204, &json!({}), cors_ref);
                return;
            }
            if method == "GET" && path == "/v1/session" {
                let token = new_token();
                state.tokens.lock().unwrap().insert(token.clone());
                respond(&mut stream, 200, &json!({"token": token}), cors_ref);
                return;
            }
            let token = headers.get("x-studio-session").cloned().unwrap_or_default();
            if !state.tokens.lock().unwrap().contains(&token) {
                respond(
                    &mut stream,
                    401,
                    &json!({"ok": false, "error": "invalid_session", "message": "missing or invalid session; obtain one from GET /v1/session"}),
                    cors_ref,
                );
                return;
            }
            if method == "POST" && path == "/v1/session/revoke" {
                state.tokens.lock().unwrap().remove(&token);
                respond(
                    &mut stream,
                    200,
                    &json!({"ok": true, "revoked": true}),
                    cors_ref,
                );
                return;
            }
            if method == "POST" && path == "/v1/runtime/dispatch" {
                let len: usize = headers
                    .get("content-length")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                if len > MAX_RUNTIME_BODY_BYTES {
                    respond(
                        &mut stream,
                        400,
                        &json!({"ok": false, "error": "body_too_large"}),
                        cors_ref,
                    );
                    return;
                }
                let mut buf = vec![0u8; len];
                if reader.read_exact(&mut buf).is_err() {
                    respond(
                        &mut stream,
                        400,
                        &json!({"ok": false, "error": "bad_body"}),
                        cors_ref,
                    );
                    return;
                }
                let value: Value = match serde_json::from_slice(&buf) {
                    Ok(value) => value,
                    Err(_) => {
                        respond(
                            &mut stream,
                            400,
                            &json!({"ok": false, "error": "invalid_json"}),
                            cors_ref,
                        );
                        return;
                    }
                };
                execute_runtime(&mut stream, &state, &value, cors_ref);
                return;
            }
            if method == "POST" && path == "/v1/build/execute" {
                let len: usize = headers
                    .get("content-length")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                if len > MAX_BODY_BYTES {
                    respond(
                        &mut stream,
                        400,
                        &json!({"ok": false, "error": "body_too_large"}),
                        cors_ref,
                    );
                    return;
                }
                let mut buf = vec![0u8; len];
                if reader.read_exact(&mut buf).is_err() {
                    respond(
                        &mut stream,
                        400,
                        &json!({"ok": false, "error": "bad_body"}),
                        cors_ref,
                    );
                    return;
                }
                let value: Value = match serde_json::from_slice(&buf) {
                    Ok(value) => value,
                    Err(_) => {
                        respond(
                            &mut stream,
                            400,
                            &json!({"ok": false, "error": "invalid_json"}),
                            cors_ref,
                        );
                        return;
                    }
                };
                execute_build(&mut stream, &state, &value, cors_ref);
                return;
            }
            respond(
                &mut stream,
                404,
                &json!({"ok": false, "error": "not_found"}),
                cors_ref,
            );
        }

        /// TASK-628: forward one `{method, params}` session call
        /// to the shared RuntimeService. The admitted method set
        /// is the session contract only; service errors ride the
        /// envelope (`ok: false` + `{code, message, ...}`) with
        /// HTTP 200, exactly like `game.build` failures, so the
        /// browser maps causes verbatim and never sees a simulated
        /// success.
        fn execute_runtime(
            stream: &mut TcpStream,
            state: &State,
            body: &Value,
            cors: Option<&str>,
        ) {
            const ADMITTED: [&str; 12] = [
                "runtime.launch",
                "runtime.inspect",
                "runtime.step",
                "runtime.run",
                "runtime.input",
                "runtime.pause",
                "runtime.step_once",
                "runtime.tape",
                "runtime.events",
                "runtime.batch",
                "runtime.cancel",
                "runtime.close",
            ];
            let method = match body.get("method").and_then(Value::as_str) {
                Some(method) if ADMITTED.contains(&method) => method.to_string(),
                _ => {
                    respond(
                        stream,
                        400,
                        &json!({"ok": false, "error": "invalid_input", "message": "argument `method` must name an admitted runtime session operation"}),
                        cors,
                    );
                    return;
                }
            };
            let params: Map<String, Value> = match body.get("params") {
                None | Some(Value::Null) => Map::new(),
                Some(Value::Object(map)) => map.clone(),
                Some(_) => {
                    respond(
                        stream,
                        400,
                        &json!({"ok": false, "error": "invalid_input", "message": "argument `params` must be an object"}),
                        cors,
                    );
                    return;
                }
            };
            // Cancel fast-path inside the handle (raises the flag
            // before queueing, same discipline as the stdio
            // adapter): an in-flight advance stops between ticks.
            let outcome = state.runtime.dispatch(&method, &params);
            match outcome {
                Ok(result) => respond(stream, 200, &json!({"ok": true, "result": result}), cors),
                Err(error) => respond(stream, 200, &json!({"ok": false, "error": error}), cors),
            }
        }

        fn execute_build(stream: &mut TcpStream, state: &State, body: &Value, cors: Option<&str>) {
            let get_str = |key: &str| -> Result<Option<String>, String> {
                match body.get(key) {
                    None | Some(Value::Null) => Ok(None),
                    Some(Value::String(text)) => Ok(Some(text.clone())),
                    Some(_) => Err(format!("argument `{key}` must be a string")),
                }
            };
            let destination = match get_str("destination") {
                Ok(Some(d)) => d,
                Ok(None) => {
                    respond(
                        stream,
                        400,
                        &json!({"ok": false, "error": "invalid_input", "message": "argument `destination` is required"}),
                        cors,
                    );
                    return;
                }
                Err(message) => {
                    respond(
                        stream,
                        400,
                        &json!({"ok": false, "error": "invalid_input", "message": message}),
                        cors,
                    );
                    return;
                }
            };
            let Some(segment) = sanitize_destination(&destination) else {
                respond(
                    stream,
                    400,
                    &json!({"ok": false, "error": "invalid_input", "message": "destination must be a single safe path segment"}),
                    cors,
                );
                return;
            };
            let out = state.out_dir.join(segment);
            let mut argv: Vec<String> = vec![
                "build".to_string(),
                "--project-dir".to_string(),
                state.project_dir.to_string_lossy().into_owned(),
                "--out".to_string(),
                out.to_string_lossy().into_owned(),
            ];
            for (key, flag) in [
                ("profile", "--profile"),
                ("target", "--target"),
                ("start_scene", "--start-scene"),
                ("expected_revision", "--expected-revision"),
            ] {
                match get_str(key) {
                    Ok(Some(value)) => {
                        argv.push(flag.to_string());
                        argv.push(value);
                    }
                    Ok(None) => {}
                    Err(message) => {
                        respond(
                            stream,
                            400,
                            &json!({"ok": false, "error": "invalid_input", "message": message}),
                            cors,
                        );
                        return;
                    }
                }
            }
            let result = editor_application::doctor::game_build_cli::execute(argv);
            match editor_application::doctor::game_build_cli::translate_operation_result(
                "build", &result,
            ) {
                Ok(payload) => respond(stream, 200, &payload, cors),
                Err(envelope) => respond(stream, 200, &envelope, cors),
            }
        }

        fn is_loopback_host(host: &str) -> bool {
            let host = host.trim();
            let name: &str = if let Some(rest) = host.strip_prefix('[') {
                match rest.split(']').next() {
                    Some(ip) => ip,
                    None => return false,
                }
            } else {
                host.split(':').next().unwrap_or("")
            };
            matches!(
                name.to_ascii_lowercase().as_str(),
                "localhost" | "127.0.0.1" | "::1"
            )
        }

        fn loopback_origin(origin: &str) -> Option<String> {
            let rest = origin
                .strip_prefix("http://")
                .or_else(|| origin.strip_prefix("https://"))?;
            let authority = rest.split('/').next()?;
            is_loopback_host(authority).then(|| origin.to_string())
        }

        fn sanitize_destination(destination: &str) -> Option<PathBuf> {
            if destination.is_empty()
                || destination.len() > 128
                || destination == "."
                || destination == ".."
                || destination.starts_with('.')
                || destination.contains('/')
                || destination.contains('\\')
                || destination.contains('\0')
                || destination.chars().any(|c| c.is_control())
            {
                return None;
            }
            Some(PathBuf::from(destination))
        }

        fn new_token() -> String {
            use std::hash::{Hash, Hasher};
            let mut bytes = [0u8; 32];
            let filled = std::fs::File::open("/dev/urandom")
                .and_then(|mut f| f.read_exact(&mut bytes))
                .is_ok();
            if !filled {
                let seed = format!(
                    "{}:{}:{:x}",
                    std::process::id(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos())
                        .unwrap_or(0),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0)
                );
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                seed.hash(&mut hasher);
                let mut state = hasher.finish();
                for chunk in bytes.chunks_mut(8) {
                    state = state
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    chunk.copy_from_slice(&state.to_le_bytes()[..chunk.len()]);
                }
            }
            bytes.iter().map(|b| format!("{b:02x}")).collect()
        }

        fn respond(stream: &mut TcpStream, status: u16, body: &Value, cors_origin: Option<&str>) {
            let text = if status == 204 {
                String::new()
            } else {
                body.to_string()
            };
            let reason = match status {
                200 => "OK",
                204 => "No Content",
                400 => "Bad Request",
                401 => "Unauthorized",
                403 => "Forbidden",
                404 => "Not Found",
                405 => "Method Not Allowed",
                431 => "Request Header Fields Too Large",
                _ => "Error",
            };
            let mut head = format!(
                "HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n",
                text.len()
            );
            if let Some(origin) = cors_origin {
                head.push_str(&format!(
                    "access-control-allow-origin: {origin}\r\naccess-control-allow-methods: GET, POST, OPTIONS\r\naccess-control-allow-headers: content-type, x-studio-session\r\nvary: Origin\r\n"
                ));
            }
            // Blank line terminating the header block.
            head.push_str("\r\n");
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(text.as_bytes());
            let _ = stream.flush();
            // Half-close so the peer sees a clean FIN after the
            // body (the cloned reader fd drops at handler end).
            let _ = stream.shutdown(std::net::Shutdown::Write);
        }

        #[cfg(test)]
        mod tests {
            use super::*;

            #[test]
            fn loopback_hosts_pass_and_foreign_hosts_fail() {
                assert!(is_loopback_host("localhost:53639"));
                assert!(is_loopback_host("127.0.0.1:53639"));
                assert!(is_loopback_host("[::1]:53639"));
                assert!(is_loopback_host("LOCALHOST"));
                assert!(!is_loopback_host("evil.example.com:53639"));
                assert!(!is_loopback_host("192.168.1.10:53639"));
                assert!(!is_loopback_host(""));
            }

            #[test]
            fn destination_must_be_one_safe_segment() {
                assert_eq!(
                    sanitize_destination("MyGame"),
                    Some(PathBuf::from("MyGame"))
                );
                assert_eq!(sanitize_destination("../escape"), None);
                assert_eq!(sanitize_destination("a/b"), None);
                assert_eq!(sanitize_destination("a\\b"), None);
                assert_eq!(sanitize_destination(".."), None);
                assert_eq!(sanitize_destination(".hidden"), None);
                assert_eq!(sanitize_destination(""), None);
            }

            #[test]
            fn tokens_are_long_and_fresh() {
                let a = new_token();
                let b = new_token();
                assert_eq!(a.len(), 64);
                assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
                assert_ne!(a, b);
            }

            #[test]
            fn only_loopback_origins_echo() {
                assert_eq!(
                    loopback_origin("http://127.0.0.1:8000"),
                    Some("http://127.0.0.1:8000".to_string())
                );
                assert_eq!(loopback_origin("https://evil.example.com"), None);
            }
        }
    }

    pub async fn main() {
        let cli = Cli::parse();
        let service = match SceneService::open_project(&cli.project_dir) {
            Ok(service) => service,
            Err(error) => {
                eprintln!("editor-mcp-server: cannot open project dir: {error}");
                std::process::exit(1);
            }
        };
        // TASK-639: optional loopback HTTP sidecar for the served
        // GUI. Off by default; when requested it is gated on the
        // same startup authorization as stdio `game.build`
        // (`--allow-game-build`, never under `--read-only`) plus
        // the operator's `--http-out-dir`.
        if let Some(port) = cli.http_port {
            if cli.read_only || !cli.allow_game_build {
                eprintln!(
                    "editor-mcp-server: --http-port requires --allow-game-build (and no --read-only)"
                );
                std::process::exit(1);
            }
            let Some(out_dir) = cli.http_out_dir.clone() else {
                eprintln!("editor-mcp-server: --http-port requires --http-out-dir");
                std::process::exit(1);
            };
            if let Err(error) = http_build::spawn(port, cli.project_dir.clone(), out_dir) {
                eprintln!("editor-mcp-server: {error}");
                std::process::exit(1);
            }
        }
        let server = EditorMcpServer {
            service,
            project_dir: cli.project_dir.clone(),
            read_only: cli.read_only,
            allow_game_build: cli.allow_game_build,
            allow_game_play: cli.allow_game_play,
            allow_game_stop: cli.allow_game_stop,
            allow_game_cancel: cli.allow_game_cancel,
            allow_game_export: cli.allow_game_export,
            runtime: RuntimeHandle::spawn(cli.project_dir.clone()),
        };
        let running = match rmcp::service::serve_server(server, rmcp::transport::stdio()).await {
            Ok(running) => running,
            Err(error) => {
                eprintln!("editor-mcp-server: handshake failed: {error}");
                std::process::exit(1);
            }
        };
        if let Err(error) = running.waiting().await {
            eprintln!("editor-mcp-server: transport error: {error}");
            std::process::exit(1);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[tokio::main(flavor = "multi_thread")]
async fn main() {
    imp::main().await;
}

#[cfg(target_arch = "wasm32")]
fn main() {}
