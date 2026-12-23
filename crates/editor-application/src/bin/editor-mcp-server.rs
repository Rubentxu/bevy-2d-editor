//! `editor-mcp-server` — local MCP server over stdio (TASK-176).
//!
//! rmcp verdict (evaluated 2026-12-23 against the local registry
//! cache): `rmcp 1.8.0` with a minimal feature set (`server`,
//! `transport-io`, `schemars`; no HTTP/client/auth) resolves and
//! compiles offline, so the server is built on the official Rust SDK
//! instead of a hand-rolled JSON-RPC subset. Supported MCP subset:
//! `initialize`, `ping`, `tools/list`, `tools/call` over the stdio
//! transport; no resources, prompts, sampling or HTTP.
//!
//! Progressive discovery over the TASK-171 capability inventory:
//! - `discover` — filtered, paginated capability query.
//! - `describe` — one capability by inventory id.
//! - `inspect` — scene summary plus a bounded page of entities.
//! - `lens.list` / `lens.query` — context lenses (TASK-181): pure
//!   projections over a scene document (gameplay, animation, level,
//!   visual, debug, testing, delivery) with name/component filters
//!   and bounded pagination; items carry navigable references
//!   instead of document copies.
//! Scene operations (`scene.create`, `scene.get`, `scene.save`,
//! `scene.list`) delegate to the same filesystem [`ProjectStore`]
//! adapter and semantics as `editor-scene-cli` (TASK-172): canonical
//! stored bytes, SHA-256 content revisions, and the same structured
//! error codes (`not_found`, `already_exists`, `revision_conflict`,
//! `invalid_input`, `store_error`).
//!
//! Authorization: the single `--project-dir` given at startup is the
//! authorized root; every tool path resolves inside it through the
//! store (which rejects absolute paths and `..` escapes), exactly
//! like the CLI.
//!
//! Bounded responses (never dump whole scenes):
//! - `discover`/`scene.list`: `limit` default 20/50, max 100, with an
//!   offset `cursor` (`next_cursor` when more items remain).
//! - `inspect`: `limit` default 20, max 100 entities per page.
//! - `scene.save`: documents larger than 1 MiB are refused as
//!   `invalid_input` before anything is written.
//! There is deliberately no tool that returns a full scene document.

use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use editor_application::adapters::filesystem::{FilesystemProjectStore, content_revision};
use editor_application::ports::project_store::{ProjectStore, StoreError};
use editor_model::SceneDocument;
use editor_protocol::lenses::{DEFAULT_LENS_LIMIT, LENS_DESCRIPTORS, LensKind, LensQuery, query_lens};
use editor_protocol::{CAPABILITIES, CapabilityStatus};
use rmcp::ErrorData as McpError;
use rmcp::ServerHandler;
use rmcp::model::{
    CallToolRequestParams, CallToolResult, Content, Implementation, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerInfo, Tool,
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
const MAX_DOCUMENT_BYTES: usize = 1024 * 1024;

/// Native MCP server over stdio for one authorized project directory.
#[derive(Debug, Parser)]
#[command(name = "editor-mcp-server", version, about, long_about = None)]
struct Cli {
    /// Authorized project directory; all tool paths resolve inside it.
    #[arg(long)]
    project_dir: PathBuf,
}

/// Structured tool error with the same codes as `editor-scene-cli`.
enum ToolError {
    NotFound(String),
    AlreadyExists(String),
    RevisionConflict {
        path: String,
        expected: String,
        actual: Option<String>,
    },
    InvalidInput(String),
    Store(StoreError),
}

impl ToolError {
    fn from_store(error: StoreError) -> Self {
        match error {
            StoreError::NotFound(path) => ToolError::NotFound(path),
            other => ToolError::Store(other),
        }
    }

    fn to_json(&self, tool: &str) -> Value {
        let (message, mut error) = match self {
            ToolError::NotFound(path) => (
                format!("scene not found: {path}"),
                json!({ "code": "not_found" }),
            ),
            ToolError::AlreadyExists(path) => (
                format!("scene already exists: {path}"),
                json!({ "code": "already_exists" }),
            ),
            ToolError::RevisionConflict {
                path,
                expected,
                actual,
            } => (
                format!("stored scene {path} has moved on; refusing to overwrite"),
                json!({
                    "code": "revision_conflict",
                    "expected_revision": expected,
                    "actual_revision": actual,
                }),
            ),
            ToolError::InvalidInput(message) => {
                (message.clone(), json!({ "code": "invalid_input" }))
            }
            ToolError::Store(error) => (error.to_string(), json!({ "code": "store_error" })),
        };
        error["message"] = json!(message);
        json!({ "ok": false, "tool": tool, "error": error })
    }
}

/// Fetch a required string argument; missing/non-string is invalid input.
fn arg_string(args: &Map<String, Value>, key: &str) -> Result<String, ToolError> {
    match args.get(key) {
        Some(Value::String(text)) if !text.is_empty() => Ok(text.clone()),
        _ => Err(ToolError::InvalidInput(format!(
            "argument `{key}` must be a non-empty string"
        ))),
    }
}

/// Fetch an optional string argument.
fn arg_opt_string(args: &Map<String, Value>, key: &str) -> Result<Option<String>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        _ => Err(ToolError::InvalidInput(format!(
            "argument `{key}` must be a string"
        ))),
    }
}

/// Resolve a bounded page `limit`: caller value clamped to
/// `1..=MAX_PAGE_LIMIT`; zero is invalid input, absent uses `default`.
fn arg_limit(args: &Map<String, Value>, default: u64) -> Result<u64, ToolError> {
    match args.get("limit") {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Number(n)) => match n.as_u64() {
            Some(0) => Err(ToolError::InvalidInput(
                "argument `limit` must be at least 1".to_string(),
            )),
            Some(v) => Ok(v.min(MAX_PAGE_LIMIT)),
            None => Err(ToolError::InvalidInput(
                "argument `limit` must be a positive integer".to_string(),
            )),
        },
        _ => Err(ToolError::InvalidInput(
            "argument `limit` must be a positive integer".to_string(),
        )),
    }
}

/// Parse an offset cursor (`""`/absent = 0; decimal offset string).
fn arg_offset(args: &Map<String, Value>, key: &str) -> Result<u64, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(0),
        Some(Value::String(text)) if text.is_empty() => Ok(0),
        Some(Value::String(text)) => text.parse::<u64>().map_err(|_| {
            ToolError::InvalidInput(format!("argument `{key}` must be an offset cursor"))
        }),
        Some(Value::Number(n)) => n.as_u64().ok_or_else(|| {
            ToolError::InvalidInput(format!("argument `{key}` must be an offset cursor"))
        }),
        _ => Err(ToolError::InvalidInput(format!(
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

/// Canonical stored form of a scene (same as the CLI: pretty JSON + newline).
fn canonical_scene_bytes(doc: &SceneDocument) -> Vec<u8> {
    let mut text = serde_json::to_string_pretty(doc).expect("a SceneDocument always serializes");
    text.push('\n');
    text.into_bytes()
}

/// Parse stored bytes as an editor scene document.
fn parse_scene(path: &str, bytes: &[u8]) -> Result<SceneDocument, ToolError> {
    serde_json::from_slice(bytes)
        .map_err(|e| ToolError::InvalidInput(format!("scene {path} is not valid editor JSON: {e}")))
}

/// Scene summary fields shared by the success envelopes (CLI parity).
fn scene_summary(path: &str, bytes: &[u8], doc: &SceneDocument) -> Value {
    json!({
        "path": path,
        "revision": content_revision(bytes),
        "scene_id": doc.scene_id,
        "name": doc.name,
        "version": doc.version,
        "entity_count": doc.entities.len(),
        "size_bytes": bytes.len(),
    })
}

/// Read and parse the scene at `path` through the store.
fn read_scene(
    store: &FilesystemProjectStore,
    path: &str,
) -> Result<(Vec<u8>, SceneDocument), ToolError> {
    let bytes = store.read(path).map_err(ToolError::from_store)?;
    let doc = parse_scene(path, &bytes)?;
    Ok((bytes, doc))
}

/// MCP server state: the one authorized project store.
struct EditorMcpServer {
    store: Arc<FilesystemProjectStore>,
}

impl EditorMcpServer {
    fn discover(&self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let query = arg_opt_string(args, "query")?.unwrap_or_default();
        let api = arg_opt_string(args, "api")?;
        let status_filter = match arg_opt_string(args, "status")?.as_deref() {
            None => None,
            Some("available") => Some(CapabilityStatus::Available),
            Some("ui-only") => Some(CapabilityStatus::UiOnly),
            Some("not-implemented") => Some(CapabilityStatus::NotImplemented),
            Some(other) => {
                return Err(ToolError::InvalidInput(format!(
                    "argument `status` must be available, ui-only or not-implemented, got {other}"
                )));
            }
        };
        let limit = arg_limit(args, DEFAULT_DISCOVER_LIMIT)?;
        let offset = arg_offset(args, "cursor")?;
        let needle = query.to_lowercase();
        let matched: Vec<_> = CAPABILITIES
            .iter()
            .filter(|e| api.as_deref().is_none_or(|a| e.api == a))
            .filter(|e| status_filter.is_none_or(|s| e.status == s))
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
                json!({
                    "id": e.id,
                    "api": e.api,
                    "operation": e.operation,
                    "status": e.status,
                    "adapter": e.adapter,
                })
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

    fn describe(&self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let id = arg_string(args, "id")?;
        let entry = CAPABILITIES
            .iter()
            .find(|e| e.id == id || format!("{}.{}", e.api, e.operation) == id)
            .ok_or_else(|| ToolError::NotFound(format!("capability not found: {id}")))?;
        Ok(json!({
            "ok": true,
            "tool": "describe",
            "id": entry.id,
            "api": entry.api,
            "operation": entry.operation,
            "status": entry.status,
            "adapter": entry.adapter,
            "mcp_tool": mcp_tool_for(entry.api, entry.operation),
        }))
    }

    fn inspect(&self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let path = arg_string(args, "path")?;
        let limit = arg_limit(args, DEFAULT_INSPECT_LIMIT)?;
        let offset = arg_offset(args, "offset")?;
        let (bytes, doc) = read_scene(&self.store, &path)?;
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
        let mut out = scene_summary(&path, &bytes, &doc);
        out["ok"] = json!(true);
        out["tool"] = json!("inspect");
        out["entities"] = json!(entities);
        out["next_offset"] = json!(next);
        Ok(out)
    }

    fn lens_list(&self, _args: &Map<String, Value>) -> Result<Value, ToolError> {
        Ok(json!({
            "ok": true,
            "tool": "lens.list",
            "total": LENS_DESCRIPTORS.len(),
            "items": serde_json::to_value(LENS_DESCRIPTORS)
                .expect("static lens descriptors always serialize"),
        }))
    }

    fn lens_query(&self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let path = arg_string(args, "path")?;
        let lens_raw = arg_string(args, "lens")?;
        let kind = LensKind::parse(&lens_raw).ok_or_else(|| {
            ToolError::InvalidInput(format!(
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
        let (bytes, doc) = read_scene(&self.store, &path)?;
        let result = query_lens(&doc, kind, &query);
        let mut out = scene_summary(&path, &bytes, &doc);
        out["ok"] = json!(true);
        out["tool"] = json!("lens.query");
        out["lens"] = json!(kind.as_str());
        out["total"] = json!(result.total);
        out["limit"] = json!(query.effective_limit());
        out["offset"] = json!(query.offset);
        out["next_offset"] = json!(result.next_offset);
        out["notes"] = serde_json::to_value(&result.notes)
            .expect("lens notes always serialize");
        out["items"] = serde_json::to_value(&result.items)
            .expect("lens items always serialize");
        Ok(out)
    }

    fn scene_create(&self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let path = arg_string(args, "path")?;
        let scene_id = arg_string(args, "scene_id")?;
        let name = arg_opt_string(args, "name")?;
        if self.store.exists(&path).map_err(ToolError::from_store)? {
            return Err(ToolError::AlreadyExists(path));
        }
        let mut doc = SceneDocument::default();
        doc.scene_id = scene_id.clone();
        doc.name = name.unwrap_or(scene_id);
        let bytes = canonical_scene_bytes(&doc);
        self.store
            .write(&path, &bytes, true)
            .map_err(ToolError::from_store)?;
        let mut out = scene_summary(&path, &bytes, &doc);
        out["ok"] = json!(true);
        out["tool"] = json!("scene.create");
        Ok(out)
    }

    fn scene_get(&self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let path = arg_string(args, "path")?;
        let (bytes, doc) = read_scene(&self.store, &path)?;
        let mut out = scene_summary(&path, &bytes, &doc);
        out["ok"] = json!(true);
        out["tool"] = json!("scene.get");
        Ok(out)
    }

    fn scene_save(&self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let path = arg_string(args, "path")?;
        let document = args
            .get("document")
            .filter(|v| !v.is_null())
            .ok_or_else(|| {
                ToolError::InvalidInput(
                    "argument `document` must be a scene JSON object".to_string(),
                )
            })?;
        let encoded = serde_json::to_vec(document).map_err(|e| {
            ToolError::InvalidInput(format!("argument `document` is not serializable: {e}"))
        })?;
        if encoded.len() > MAX_DOCUMENT_BYTES {
            return Err(ToolError::InvalidInput(format!(
                "scene document is {} bytes, over the {MAX_DOCUMENT_BYTES} byte limit",
                encoded.len()
            )));
        }
        let doc: SceneDocument = serde_json::from_slice(&encoded).map_err(|e| {
            ToolError::InvalidInput(format!("document is not valid editor JSON: {e}"))
        })?;
        let expected = arg_opt_string(args, "expected_revision")?;
        if let Some(expected) = &expected {
            let actual = match self.store.read(&path) {
                Ok(current) => Some(content_revision(&current)),
                Err(StoreError::NotFound(_)) => None,
                Err(other) => return Err(ToolError::Store(other)),
            };
            if actual.as_deref() != Some(expected.as_str()) {
                return Err(ToolError::RevisionConflict {
                    path,
                    expected: expected.clone(),
                    actual,
                });
            }
        }
        let bytes = canonical_scene_bytes(&doc);
        self.store
            .write(&path, &bytes, true)
            .map_err(ToolError::from_store)?;
        let mut out = scene_summary(&path, &bytes, &doc);
        out["ok"] = json!(true);
        out["tool"] = json!("scene.save");
        Ok(out)
    }

    fn scene_list(&self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let prefix = arg_opt_string(args, "prefix")?.unwrap_or_default();
        let limit = arg_limit(args, DEFAULT_LIST_LIMIT)?;
        let offset = arg_offset(args, "cursor")?;
        let entries = self.store.list(&prefix).map_err(ToolError::from_store)?;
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

    fn dispatch(&self, name: &str, args: &Map<String, Value>) -> Result<Value, ToolError> {
        match name {
            "discover" => self.discover(args),
            "describe" => self.describe(args),
            "inspect" => self.inspect(args),
            "lens.list" => self.lens_list(args),
            "lens.query" => self.lens_query(args),
            "scene.create" => self.scene_create(args),
            "scene.get" => self.scene_get(args),
            "scene.save" => self.scene_save(args),
            "scene.list" => self.scene_list(args),
            other => Err(ToolError::InvalidInput(format!("unknown tool: {other}"))),
        }
    }
}

/// MCP tool exposing an inventory entry, when one backs it directly.
fn mcp_tool_for(api: &str, operation: &str) -> Option<&'static str> {
    match (api, operation) {
        ("editor-mcp", "discover") => Some("discover"),
        ("editor-mcp", "describe") => Some("describe"),
        ("editor-mcp", "inspect") => Some("inspect"),
        ("editor-mcp", "scene.create") => Some("scene.create"),
        ("editor-mcp", "scene.get") => Some("scene.get"),
        ("editor-mcp", "scene.save") => Some("scene.save"),
        ("editor-mcp", "scene.list") => Some("scene.list"),
        ("editor-lens", "list") => Some("lens.list"),
        ("editor-lens", "query") => Some("lens.query"),
        _ => None,
    }
}

fn schema(value: Value) -> Arc<Map<String, Value>> {
    match value {
        Value::Object(map) => Arc::new(map),
        _ => Arc::new(Map::new()),
    }
}

/// Static tool definitions served by `tools/list`.
fn tool_definitions() -> Vec<Tool> {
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
    ]
}

/// Wrap a payload as a successful structured tool result.
fn success_result(payload: Value) -> CallToolResult {
    let text = payload.to_string();
    let content = Content::json(payload.clone())
        .map(|c| vec![c])
        .unwrap_or_else(|_| vec![Content::text(text)]);
    let mut result = CallToolResult::success(content);
    result.structured_content = Some(payload);
    result
}

/// Wrap a structured error as a failed tool result (MCP `isError`).
fn error_result(tool: &str, error: &ToolError) -> CallToolResult {
    let payload = error.to_json(tool);
    let text = payload.to_string();
    let content = Content::json(payload.clone())
        .map(|c| vec![c])
        .unwrap_or_else(|_| vec![Content::text(text)]);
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
        info.instructions = Some(
            "Editor MCP (TASK-176 + TASK-181 lenses): discover/describe capabilities, \
             inspect scenes, query context lenses (lens.list/lens.query), \
             and create/get/save/list scenes in the authorized project directory. \
             Errors carry the editor-scene-cli codes (not_found, already_exists, \
             revision_conflict, invalid_input, store_error)."
                .to_string(),
        );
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
        })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let name = request.name.to_string();
        let empty = Map::new();
        let args = request.arguments.as_ref().unwrap_or(&empty);
        Ok(match self.dispatch(&name, args) {
            Ok(payload) => success_result(payload),
            Err(error) => error_result(&name, &error),
        })
    }
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let cli = Cli::parse();
    let store = match FilesystemProjectStore::new(&cli.project_dir) {
        Ok(store) => Arc::new(store),
        Err(error) => {
            eprintln!("editor-mcp-server: cannot open project dir: {error}");
            std::process::exit(1);
        }
    };
    let server = EditorMcpServer { store };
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
