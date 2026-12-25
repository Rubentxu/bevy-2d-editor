//! Shared native semantic service for project scenes (TASK-191).
//!
//! One service executes the scene operations (`create`, `get`,
//! `open`/`read`, `save`, `list`) for every native surface —
//! `editor-scene-cli` (TASK-172) and `editor-mcp-server` (TASK-176) —
//! instead of each binary re-implementing canonical bytes, revision
//! resolution and the structured error codes. The binaries keep only
//! their surface concerns (argument decoding, envelope keys, exit
//! codes / MCP result wrapping); all domain logic, the SHA-256
//! content-revision rule and the cross-process conditional-write
//! guarantees live here and in [`FilesystemProjectStore`].
//!
//! Concurrency contract: `create` and revision-guarded `save` are
//! atomic across processes (see
//! [`FilesystemProjectStore::replace_if_revision`]). Two writers —
//! CLI+CLI, MCP+MCP or CLI+MCP — starting from the same expected
//! revision produce exactly one winner; the loser receives
//! [`SemanticError::RevisionConflict`] naming the winner's revision
//! and the stored document is the winner's bytes, untouched by the
//! loser. There is deliberately no undo here: undo/redo history
//! lives in the GUI session (`editor-bevy` scene session) over the
//! in-memory document; persisting an undo goes through `save`, so a
//! stale undo save conflicts instead of silently diverging from the
//! persisted document. Stored bytes remain the canonical editor JSON
//! format shared with `editor-storage-web` (no format change).

use std::path::Path;
use std::sync::Arc;

use editor_model::SceneDocument;
use editor_model::error_code::ErrorCode;
use serde_json::{Value, json};

use crate::adapters::filesystem::{
    CreateOutcome, FilesystemProjectStore, ReplaceOutcome, content_revision,
};
use crate::ports::project_store::{ProjectStore, StoreEntry, StoreError};

/// Structured semantic error shared by the CLI and MCP surfaces.
/// Codes are the stable contract both surfaces already expose:
/// `not_found`, `already_exists`, `revision_conflict`,
/// `invalid_input`, `store_error`.
#[derive(Debug)]
pub enum SemanticError {
    /// The scene (or capability) does not exist.
    NotFound(String),
    /// Create attempted over an existing scene.
    AlreadyExists(String),
    /// Guarded save whose expected revision no longer matches.
    RevisionConflict {
        /// Logical path of the contested scene.
        path: String,
        /// Revision the caller expected.
        expected: String,
        /// Revision currently stored (`None` when absent).
        actual: Option<String>,
    },
    /// Malformed caller input (bad JSON, bad arguments).
    InvalidInput(String),
    /// The underlying project store failed.
    Store(StoreError),
}

impl SemanticError {
    /// Map a store failure onto the shared vocabulary: `NotFound`
    /// keeps its path, everything else becomes `store_error`.
    pub fn from_store(error: StoreError) -> Self {
        match error {
            StoreError::NotFound(path) => SemanticError::NotFound(path),
            other => SemanticError::Store(other),
        }
    }

    /// Stable machine-readable code.
    pub fn code(&self) -> ErrorCode {
        match self {
            SemanticError::NotFound(_) => ErrorCode::NotFound,
            SemanticError::AlreadyExists(_) => ErrorCode::AlreadyExists,
            SemanticError::RevisionConflict { .. } => ErrorCode::RevisionConflict,
            SemanticError::InvalidInput(_) => ErrorCode::InvalidInput,
            SemanticError::Store(_) => ErrorCode::StoreError,
        }
    }

    /// Human-readable message, identical on both surfaces.
    pub fn message(&self) -> String {
        match self {
            SemanticError::NotFound(path) => format!("scene not found: {path}"),
            SemanticError::AlreadyExists(path) => format!("scene already exists: {path}"),
            SemanticError::RevisionConflict { path, .. } => {
                format!("stored scene {path} has moved on; refusing to overwrite")
            }
            SemanticError::InvalidInput(message) => message.clone(),
            SemanticError::Store(error) => error.to_string(),
        }
    }

    /// The shared `error` object: `{code, message}` plus
    /// `expected_revision`/`actual_revision` on revision conflicts.
    /// Surfaces wrap it in their own envelope (`command` for the
    /// CLI, `tool` for MCP).
    pub fn error_object(&self) -> Value {
        let mut error = json!({ "code": self.code().as_str(), "message": self.message() });
        if let SemanticError::RevisionConflict {
            expected, actual, ..
        } = self
        {
            error["expected_revision"] = json!(expected);
            error["actual_revision"] = json!(actual);
        }
        error
    }
}

impl std::fmt::Display for SemanticError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code(), self.message())
    }
}

impl std::error::Error for SemanticError {}

impl From<StoreError> for SemanticError {
    fn from(error: StoreError) -> Self {
        SemanticError::from_store(error)
    }
}

/// Scene metadata summary shared by every success envelope: logical
/// path, content revision and the document's headline fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneInfo {
    /// Logical store path of the scene.
    pub path: String,
    /// SHA-256 hex digest of the stored bytes.
    pub revision: String,
    /// Stable scene identifier stored in the document.
    pub scene_id: String,
    /// Human-readable scene name.
    pub name: String,
    /// Document format version.
    pub version: String,
    /// Number of entities in the document.
    pub entity_count: usize,
    /// Stored byte length.
    pub size_bytes: usize,
}

impl SceneInfo {
    /// The shared summary fields as a JSON object (surfaces add
    /// their own `ok`/`command`/`tool` keys around it).
    pub fn to_json(&self) -> Value {
        json!({
            "path": self.path,
            "revision": self.revision,
            "scene_id": self.scene_id,
            "name": self.name,
            "version": self.version,
            "entity_count": self.entity_count,
            "size_bytes": self.size_bytes,
        })
    }
}

/// Canonical stored form of a scene: pretty JSON plus a final
/// newline, byte-identical for equal documents and identical to the
/// web store format (`editor-storage-web` holds the same bytes).
/// The derivation itself lives in the model
/// (`SceneDocument::canonical_bytes`, TASK-375) so the wasm-gated
/// processor and reject cleanup share this exact form; this helper
/// remains the native application spelling.
pub fn canonical_scene_bytes(doc: &SceneDocument) -> Vec<u8> {
    doc.canonical_bytes()
}

/// Parse bytes as an editor scene document. Callers format the
/// returned error with their own label (CLI `--from` path, MCP
/// `document` argument, stored scene path).
pub fn parse_scene_document(bytes: &[u8]) -> Result<SceneDocument, serde_json::Error> {
    serde_json::from_slice(bytes)
}

/// Native semantic service over one authorized project directory,
/// backed by the filesystem store. Consumed by `editor-scene-cli`
/// and `editor-mcp-server` alike.
#[derive(Debug)]
pub struct SceneService {
    store: Arc<FilesystemProjectStore>,
    /// Built-in `editor.*` component schemas (TASK-192 authoring ops).
    /// Seeded once from the canonical
    /// [`UserSchemaRegistry::with_builtins`] composition; project
    /// user schemas under `schemas/` are resolved per operation.
    pub(crate) builtin_schemas: Vec<editor_model::schema::ComponentSchema>,
    /// The one ChangeSet service owned by this service instance
    /// (TASK-288): its pending book and its `OperationLog` are the
    /// single history for store-backed preview/apply on this instance
    /// — the same entries the session service and the GUI port record,
    /// appended only after each guarded save succeeds (TASK-263).
    /// Replaces the former parallel `change_set_log` field plus a fresh
    /// throwaway service per call. Undo/redo stay session-side over
    /// in-memory documents (see module docs).
    pub(crate) change_set_service: Arc<crate::changeset_service::ChangeSetService>,
}

impl SceneService {
    /// Wrap an existing filesystem store.
    pub fn new(store: Arc<FilesystemProjectStore>) -> Self {
        use editor_model::ports::UserSchemaRegistryPort;
        let builtin_schemas = crate::registry::UserSchemaRegistry::with_builtins()
            .map(|registry| registry.combined_view())
            .unwrap_or_default();
        Self {
            store,
            builtin_schemas,
            change_set_service: Arc::new(crate::changeset_service::ChangeSetService::new()),
        }
    }

    /// Open a service rooted at `project_dir`, creating the tree if
    /// needed (same construction the binaries used inline before).
    pub fn open_project(project_dir: &Path) -> Result<Self, SemanticError> {
        let store = FilesystemProjectStore::new(project_dir).map_err(SemanticError::from_store)?;
        Ok(Self::new(Arc::new(store)))
    }

    /// The underlying store, for surfaces that only read through it
    /// via the service operations below (kept for composition roots).
    pub fn store(&self) -> &Arc<FilesystemProjectStore> {
        &self.store
    }

    /// The one ChangeSet service owned by this instance (TASK-288):
    /// surfaces sharing this `SceneService` (e.g. the MCP server
    /// process) stage proposals into the same book and history the
    /// store-backed preview/apply record into.
    pub fn change_sets(&self) -> &crate::changeset_service::ChangeSetService {
        &self.change_set_service
    }

    pub(crate) fn summary(path: &str, bytes: &[u8], doc: &SceneDocument) -> SceneInfo {
        SceneInfo {
            path: path.to_string(),
            revision: content_revision(bytes),
            scene_id: doc.scene_id.clone(),
            name: doc.name.clone(),
            version: doc.version.clone(),
            entity_count: doc.entities.len(),
            size_bytes: bytes.len(),
        }
    }

    /// Read and parse the scene at `path`: stored bytes plus the
    /// parsed document. Invalid stored JSON is `invalid_input`.
    pub(crate) fn read_scene(&self, path: &str) -> Result<(Vec<u8>, SceneDocument), SemanticError> {
        let bytes = self.store.read(path).map_err(SemanticError::from_store)?;
        let doc = parse_scene_document(&bytes).map_err(|e| {
            SemanticError::InvalidInput(format!("scene {path} is not valid editor JSON: {e}"))
        })?;
        Ok((bytes, doc))
    }

    /// Create a new empty scene. Fails with `already_exists` —
    /// atomically across processes — when `path` already holds a
    /// scene; nothing is overwritten.
    pub fn create(
        &self,
        path: &str,
        scene_id: &str,
        name: Option<String>,
    ) -> Result<SceneInfo, SemanticError> {
        let mut doc = SceneDocument::default();
        doc.scene_id = scene_id.to_string();
        doc.name = name.unwrap_or_else(|| scene_id.to_string());
        let bytes = canonical_scene_bytes(&doc);
        match self
            .store
            .create_new(path, &bytes)
            .map_err(SemanticError::from_store)?
        {
            CreateOutcome::Created => Ok(Self::summary(path, &bytes, &doc)),
            CreateOutcome::AlreadyExists => Err(SemanticError::AlreadyExists(path.to_string())),
        }
    }

    /// Query scene metadata without returning the document body.
    /// The stored document is still parsed, so corrupt stored JSON
    /// surfaces as `invalid_input` exactly as before.
    pub fn get(&self, path: &str) -> Result<SceneInfo, SemanticError> {
        let (bytes, doc) = self.read_scene(path)?;
        Ok(Self::summary(path, &bytes, &doc))
    }

    /// Reopen a scene: metadata summary plus the full document.
    pub fn open(&self, path: &str) -> Result<(SceneInfo, SceneDocument), SemanticError> {
        let (bytes, doc) = self.read_scene(path)?;
        let info = Self::summary(path, &bytes, &doc);
        Ok((info, doc))
    }

    /// Save `doc` at `path`. With `expected_revision`, the write is
    /// guarded atomically across processes: a stale writer receives
    /// [`SemanticError::RevisionConflict`] naming the current
    /// revision and the stored scene is left byte-for-byte intact.
    pub fn save(
        &self,
        path: &str,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
    ) -> Result<SceneInfo, SemanticError> {
        let bytes = canonical_scene_bytes(doc);
        match self
            .store
            .replace_if_revision(path, expected_revision, &bytes)
            .map_err(SemanticError::from_store)?
        {
            ReplaceOutcome::Written => Ok(Self::summary(path, &bytes, doc)),
            ReplaceOutcome::RevisionConflict { actual } => Err(SemanticError::RevisionConflict {
                path: path.to_string(),
                expected: expected_revision.unwrap_or_default().to_string(),
                actual,
            }),
        }
    }

    /// List stored entries under a logical prefix (files only,
    /// sorted; shadow and lock files never appear).
    pub fn list(&self, prefix: &str) -> Result<Vec<StoreEntry>, SemanticError> {
        self.store.list(prefix).map_err(SemanticError::from_store)
    }
}
