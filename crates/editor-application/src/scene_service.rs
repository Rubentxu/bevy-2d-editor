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
//! Persistence frontier (TASK-416): the semantic operations below
//! (`create`, `get`, `open`, `save`, `list`, plus the authoring /
//! rig / logic / changeset operations built on them) run over the
//! [`ProjectStore`] port as `Arc<dyn ProjectStore>` — including the
//! CAS primitives `create_new` / `replace_if_revision`, which the
//! port now carries with atomic overrides (filesystem `flock`
//! across processes, in-memory lock across threads). The native
//! facade is unchanged: [`SceneService::open_project`] and
//! [`SceneService::new`] over a [`FilesystemProjectStore`] keep the
//! exact CLI/MCP contract, while tests and embedders can drive the
//! same semantics over any port implementation (e.g. the in-memory
//! store, with no filesystem and no binary involved).
//!
//! Concurrency contract: `create` and revision-guarded `save` are
//! atomic across processes (see
//! [`ProjectStore::replace_if_revision`]). Two writers —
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

use crate::adapters::filesystem::{FilesystemProjectStore, content_revision};
use crate::ports::project_store::{
    CreateOutcome, ProjectStore, ReconcileBase, ReplaceOutcome, StoreEntry, StoreError,
    WriteReconciliation, reconcile_uncertain_write,
};

/// Structured semantic error shared by the CLI and MCP surfaces.
/// Codes are the stable contract both surfaces already expose:
/// `not_found`, `already_exists`, `revision_conflict`,
/// `invalid_input`, `store_error`, plus `service_unavailable` for
/// the one construction-time failure (TASK-415): built-in component
/// schema initialization, which must never degrade into a healthy
/// service missing its mandatory `editor.*` schemas.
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
    /// Built-in component schema initialization failed (TASK-415):
    /// the mandatory `editor.*` seeds could not be built or came
    /// back empty, so no service is constructed at all instead of a
    /// degraded one silently missing them. Carries the detail.
    InitializationFailed(String),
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
            SemanticError::InitializationFailed(_) => ErrorCode::ServiceUnavailable,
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
            SemanticError::InitializationFailed(message) => message.clone(),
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

impl From<editor_model::schema::SchemaError> for SemanticError {
    fn from(error: editor_model::schema::SchemaError) -> Self {
        SemanticError::InitializationFailed(format!(
            "built-in component schemas failed to initialize: {error}"
        ))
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

/// Native semantic service over one authorized project store.
/// The CLI/MCP facade ([`SceneService::open_project`]) backs it
/// with the filesystem store; embedders and tests may supply any
/// [`ProjectStore`] implementation (TASK-416). Consumed by
/// `editor-scene-cli` and `editor-mcp-server` alike.
pub struct SceneService {
    store: Arc<dyn ProjectStore>,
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

/// Manual `Debug` (TASK-416): the store is now a trait object —
/// `Arc<dyn ProjectStore>` is not `Debug` — so summarize the
/// service by its seed/history sizes instead of the store. Tests
/// rely on `Debug` for `expect_err` on construction results.
impl std::fmt::Debug for SceneService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneService")
            .field("builtin_schemas", &self.builtin_schemas.len())
            .field("change_set_service", &self.change_set_service)
            .finish_non_exhaustive()
    }
}

impl SceneService {
    /// Wrap an existing project store, seeding the mandatory
    /// built-in `editor.*` component schemas (TASK-415). The CLI/MCP
    /// facade passes the filesystem store; any other
    /// [`ProjectStore`] implementation (e.g. in-memory, TASK-416)
    /// drives the same semantics.
    ///
    /// The built-ins are not optional on this service: every surface
    /// built on it (CLI, MCP, SDK server, authoring ops) assumes
    /// them — `add_component` resolves them through `schema_for` and
    /// `list_component_schemas` publishes them. Initialization
    /// failure (registry error, or an empty seed set) therefore
    /// refuses construction with
    /// [`SemanticError::InitializationFailed`] (`service_unavailable`)
    /// instead of returning a healthy-looking service silently
    /// missing its schemas. This mirrors the canonical
    /// `EditorSession::with_builtins` composition, which treats the
    /// same seeds as mandatory.
    pub fn new(store: Arc<dyn ProjectStore>) -> Result<Self, SemanticError> {
        use editor_model::ports::UserSchemaRegistryPort;
        let builtin_schemas = crate::registry::UserSchemaRegistry::with_builtins()
            .map(|registry| registry.combined_view())
            .map_err(SemanticError::from)?;
        Self::with_builtin_schemas(store, builtin_schemas)
    }

    /// Wrap an existing filesystem store with explicitly provided
    /// built-in schemas (TASK-415): the explicit-initialization
    /// composition root for callers that seed their own registry.
    /// An empty set is an initialization failure, never a degraded
    /// service — see [`SceneService::new`].
    pub fn with_builtin_schemas(
        store: Arc<dyn ProjectStore>,
        builtin_schemas: Vec<editor_model::schema::ComponentSchema>,
    ) -> Result<Self, SemanticError> {
        if builtin_schemas.is_empty() {
            return Err(SemanticError::InitializationFailed(
                "built-in component schemas failed to initialize: \
                 registry returned no built-in schemas"
                    .to_string(),
            ));
        }
        Ok(Self {
            store,
            builtin_schemas,
            change_set_service: Arc::new(crate::changeset_service::ChangeSetService::new()),
        })
    }

    /// Open a service rooted at `project_dir`, creating the tree if
    /// needed (same construction the binaries used inline before).
    pub fn open_project(project_dir: &Path) -> Result<Self, SemanticError> {
        let store = FilesystemProjectStore::new(project_dir).map_err(SemanticError::from_store)?;
        Self::new(Arc::new(store))
    }

    /// The underlying store, for surfaces that only read through it
    /// via the service operations below (kept for composition roots).
    pub fn store(&self) -> &Arc<dyn ProjectStore> {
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

    /// TASK-426 reconciliation for guarded writes, precisada en
    /// TASK-440: on [`StoreError::UncertainCommit`] (commit may
    /// have landed, trailing step failed), re-read the stored
    /// state instead of propagating a blind error and classify
    /// the *observed* content against the guarded `base`:
    /// ObservedIntended ⇒ the write's outcome (`Written`) — the
    /// stored content equals the intended content and the
    /// caller's revision bookkeeping adopts it, exactly as on a
    /// clean `Ok` and with no blind retry that would collide
    /// with the observed revision (causality unattributable and
    /// durability unproven at the port level; see
    /// [`editor_model::ports::WriteReconciliation`]).
    /// ObservedBaseUnchanged ⇒ the commit did NOT land and no
    /// intervening write is visible: the annotated uncertain
    /// error, safe to retry under the same CAS guard (the guard
    /// is re-checked atomically). ObservedInterveningWrite ⇒ a
    /// posterior writer's bytes stand: typed
    /// [`SemanticError::RevisionConflict`] naming them — never a
    /// blind retry over foreign bytes and never a compensating
    /// overwrite/delete. ObservedOther (unguarded) ⇒ annotated
    /// uncertain error, do not retry blind. Re-read failure ⇒
    /// the uncertain error annotated with the re-read diagnostic;
    /// dirty state must stay set (nothing was confirmed).
    pub(crate) fn reconcile_replace(
        &self,
        path: &str,
        bytes: &[u8],
        base: ReconcileBase<'_>,
        result: Result<ReplaceOutcome, StoreError>,
    ) -> Result<ReplaceOutcome, SemanticError> {
        match result {
            Err(StoreError::UncertainCommit(detail)) => {
                let expected = match base {
                    ReconcileBase::Guarded(Some(revision)) => revision.to_string(),
                    ReconcileBase::Guarded(None) | ReconcileBase::Unguarded => String::new(),
                };
                match reconcile_uncertain_write(self.store.as_ref(), path, bytes, base) {
                    WriteReconciliation::ObservedIntended { .. } => Ok(ReplaceOutcome::Written),
                    WriteReconciliation::ObservedBaseUnchanged { actual } => {
                        Err(SemanticError::Store(StoreError::UncertainCommit(format!(
                            "{detail}; reconciliation re-read shows the commit did NOT land and the base still stands (actual {actual:?}) — safe to retry under the same CAS guard"
                        ))))
                    }
                    WriteReconciliation::ObservedInterveningWrite { actual } => {
                        Err(SemanticError::RevisionConflict {
                            path: path.to_string(),
                            expected,
                            actual,
                        })
                    }
                    WriteReconciliation::ObservedOther { actual } => {
                        Err(SemanticError::Store(StoreError::UncertainCommit(format!(
                            "{detail}; reconciliation re-read shows different content (actual {actual:?}) but the write was unguarded, base unknown — outcome still uncertain; do not retry blind, re-read and re-decide"
                        ))))
                    }
                    WriteReconciliation::RereadFailed { error } => {
                        Err(SemanticError::Store(StoreError::UncertainCommit(format!(
                            "{detail}; reconciliation re-read also failed: {error}"
                        ))))
                    }
                }
            }
            Err(other) => Err(SemanticError::from_store(other)),
            Ok(outcome) => Ok(outcome),
        }
    }

    /// `create_new` twin of [`Self::reconcile_replace`]:
    /// ObservedIntended means the stored bytes equal ours, i.e.
    /// the intended content stands despite the trailing-step
    /// failure. ObservedInterveningWrite means a foreign entry
    /// stands (`AlreadyExists`) — never overwritten or deleted.
    pub(crate) fn reconcile_create(
        &self,
        path: &str,
        bytes: &[u8],
        result: Result<CreateOutcome, StoreError>,
    ) -> Result<CreateOutcome, SemanticError> {
        match result {
            Err(StoreError::UncertainCommit(detail)) => {
                match reconcile_uncertain_write(
                    self.store.as_ref(),
                    path,
                    bytes,
                    ReconcileBase::Guarded(None),
                ) {
                    WriteReconciliation::ObservedIntended { .. } => Ok(CreateOutcome::Created),
                    WriteReconciliation::ObservedBaseUnchanged { .. } => {
                        Err(SemanticError::Store(StoreError::UncertainCommit(format!(
                            "{detail}; reconciliation re-read shows nothing was stored — safe to retry create under the same guard"
                        ))))
                    }
                    WriteReconciliation::ObservedInterveningWrite { actual } => match actual {
                        Some(_) => Ok(CreateOutcome::AlreadyExists),
                        None => Err(SemanticError::Store(StoreError::UncertainCommit(format!(
                            "{detail}; reconciliation re-read shows nothing was stored — safe to retry create under the same guard"
                        )))),
                    },
                    WriteReconciliation::ObservedOther { actual } => {
                        Err(SemanticError::Store(StoreError::UncertainCommit(format!(
                            "{detail}; reconciliation re-read shows different content (actual {actual:?}) with unknown base — do not retry blind, re-read and re-decide"
                        ))))
                    }
                    WriteReconciliation::RereadFailed { error } => {
                        Err(SemanticError::Store(StoreError::UncertainCommit(format!(
                            "{detail}; reconciliation re-read also failed: {error}"
                        ))))
                    }
                }
            }
            Err(other) => Err(SemanticError::from_store(other)),
            Ok(outcome) => Ok(outcome),
        }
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
        match self.reconcile_create(path, &bytes, self.store.create_new(path, &bytes))? {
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
        // TASK-426: an uncertain commit is reconciled by re-reading
        // stored state (inside `reconcile_replace`) — if our bytes
        // landed, this save reports success at the new revision
        // instead of forcing a blind retry that would conflict
        // with the revision it just landed.
        match self.reconcile_replace(
            path,
            &bytes,
            match expected_revision {
                Some(revision) => ReconcileBase::Guarded(Some(revision)),
                None => ReconcileBase::Unguarded,
            },
            self.store
                .replace_if_revision(path, expected_revision, &bytes),
        )? {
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

#[cfg(test)]
mod tests {
    use super::*;
    use editor_model::error_code::ErrorCode;
    use editor_model::schema::{ComponentTypeId, SchemaError};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_store(tag: &str) -> (PathBuf, Arc<FilesystemProjectStore>) {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "bevy2d-task415-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let store = FilesystemProjectStore::new(&dir).expect("temp store");
        (dir, Arc::new(store))
    }

    /// TASK-415 negative path: an empty built-in seed set must
    /// refuse construction — never a healthy service missing the
    /// mandatory `editor.*` schemas.
    #[test]
    fn empty_builtin_schemas_refuse_construction() {
        let (dir, store) = temp_store("empty");
        let error = SceneService::with_builtin_schemas(store, Vec::new())
            .expect_err("empty built-ins must not present as a healthy service");
        assert!(
            matches!(error, SemanticError::InitializationFailed(_)),
            "expected InitializationFailed, got {error:?}"
        );
        assert_eq!(error.code(), ErrorCode::ServiceUnavailable);
        assert_eq!(error.error_object()["code"], json!("service_unavailable"));
        assert!(
            error
                .message()
                .contains("built-in component schemas failed to initialize"),
            "message names the failure: {}",
            error.message()
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// TASK-415: a registry `SchemaError` during seeding maps onto
    /// the same canonical construction failure, preserving the
    /// registry detail in the message.
    #[test]
    fn registry_schema_error_maps_to_service_unavailable() {
        let error = SemanticError::from(SchemaError::MissingBoundSceneAsset(ComponentTypeId::new(
            "editor.Broken",
        )));
        assert_eq!(error.code(), ErrorCode::ServiceUnavailable);
        assert_eq!(error.error_object()["code"], json!("service_unavailable"));
        assert!(
            error.message().contains("editor.Broken"),
            "registry detail preserved: {}",
            error.message()
        );
    }

    /// TASK-415 normal startup: `new`/`open_project` seed the six
    /// mandatory built-ins and authoring resolution sees them.
    /// TASK-570: plus the two gameplay-kit schemas, discoverable in
    /// an empty project over this same list (SDK surface).
    #[test]
    fn normal_startup_seeds_six_builtins() {
        let (dir, store) = temp_store("normal");
        let service = SceneService::new(store).expect("normal construction");
        let schemas = service
            .list_component_schemas()
            .expect("schema list over fresh project");
        let ids: Vec<&str> = schemas.iter().map(|s| s.type_id.as_str()).collect();
        for id in [
            "editor.Name",
            "editor.Transform2D",
            "editor.Sprite2D",
            "editor.Visible",
            "editor.Locked",
            "editor.LogicBinding",
            "game.PlayerController",
            "game.EnemyPatrol",
        ] {
            assert!(ids.contains(&id), "missing built-in {id} in {ids:?}");
        }
        assert_eq!(schemas.len(), 8);

        let opened = SceneService::open_project(&dir).expect("open_project");
        assert_eq!(
            opened.list_component_schemas().expect("schema list").len(),
            8
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// TASK-426 test double: delegates to an in-memory store but
    /// reports `UncertainCommit` after a landed replace (the
    /// filesystem post-rename sync failure, simulated), or without
    /// landing when `land` is false.
    struct UncertainStore {
        inner: crate::adapters::in_memory::InMemoryProjectStore,
        land: bool,
    }
    impl ProjectStore for UncertainStore {
        fn list(&self, prefix: &str) -> Result<Vec<StoreEntry>, StoreError> {
            self.inner.list(prefix)
        }
        fn read(&self, path: &str) -> Result<Vec<u8>, StoreError> {
            self.inner.read(path)
        }
        fn write(&self, path: &str, bytes: &[u8], atomic: bool) -> Result<(), StoreError> {
            self.inner.write(path, bytes, atomic)
        }
        fn delete(&self, path: &str) -> Result<(), StoreError> {
            self.inner.delete(path)
        }
        fn exists(&self, path: &str) -> Result<bool, StoreError> {
            self.inner.exists(path)
        }
        fn replace_if_revision(
            &self,
            path: &str,
            expected: Option<&str>,
            bytes: &[u8],
        ) -> Result<ReplaceOutcome, StoreError> {
            if self.land {
                let _ = self.inner.replace_if_revision(path, expected, bytes)?;
            }
            Err(StoreError::UncertainCommit(format!(
                "atomic commit renamed over {path} but its parent directory could not be synced: injected"
            )))
        }
        fn flush(
            &self,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), StoreError>> + '_>>
        {
            self.inner.flush()
        }
    }

    /// TASK-426: a guarded save whose commit landed but reported
    /// UncertainCommit is reconciled by re-reading stored state —
    /// `save` succeeds at the landed revision with NO blind retry
    /// (a retry with the old expected revision would conflict).
    /// When nothing landed, `save` surfaces the annotated
    /// uncertain error and stored bytes are untouched.
    #[test]
    fn task426_save_reconciles_uncertain_commit_by_rereading() {
        use crate::adapters::filesystem::content_revision;
        let doc = SceneDocument::default();
        let v1 = canonical_scene_bytes(&doc);
        let rev1 = content_revision(&v1);
        let mut doc2 = doc.clone();
        doc2.name = "Renamed".to_string();
        let v2 = canonical_scene_bytes(&doc2);

        // Observed intended despite the error: save reconciles to Ok(v2 rev).
        let landed = UncertainStore {
            inner: crate::adapters::in_memory::InMemoryProjectStore::new(),
            land: true,
        };
        landed.inner.write("a.json", &v1, true).unwrap();
        let service = SceneService::new(Arc::new(landed)).expect("service");
        let info = service
            .save("a.json", &doc2, Some(&rev1))
            .expect("landed uncertain save must reconcile to success");
        assert_eq!(info.revision, content_revision(&v2));
        assert_eq!(service.store.read("a.json").unwrap(), v2);

        // Not landed: annotated uncertain error, bytes untouched.
        let not_landed = UncertainStore {
            inner: crate::adapters::in_memory::InMemoryProjectStore::new(),
            land: false,
        };
        not_landed.inner.write("a.json", &v1, true).unwrap();
        let service = SceneService::new(Arc::new(not_landed)).expect("service");
        let err = service
            .save("a.json", &doc2, Some(&rev1))
            .expect_err("unlanded uncertain save must surface");
        assert!(
            matches!(err, SemanticError::Store(StoreError::UncertainCommit(_))),
            "expected Store(UncertainCommit), got {err:?}"
        );
        assert!(
            err.message().contains("did NOT land"),
            "diagnostic must say the commit did not land: {}",
            err.message()
        );
        assert_eq!(service.store.read("a.json").unwrap(), v1);
    }

    /// TASK-440 test double: reports `UncertainCommit` without
    /// landing, then — in the window before the reconciliation
    /// re-read — either applies a posterior writer's bytes
    /// (`foreign_on_read`, one-shot) or fails the re-read itself
    /// (`fail_next_read`, one-shot).
    struct PosteriorWriterStore {
        inner: crate::adapters::in_memory::InMemoryProjectStore,
        foreign_on_read: std::sync::Mutex<Option<Vec<u8>>>,
        fail_next_read: std::sync::Mutex<bool>,
    }
    impl PosteriorWriterStore {
        fn new(v1: &[u8]) -> Self {
            let inner = crate::adapters::in_memory::InMemoryProjectStore::new();
            inner.write("a.json", v1, true).unwrap();
            Self {
                inner,
                foreign_on_read: std::sync::Mutex::new(None),
                fail_next_read: std::sync::Mutex::new(false),
            }
        }
    }
    impl ProjectStore for PosteriorWriterStore {
        fn list(&self, prefix: &str) -> Result<Vec<StoreEntry>, StoreError> {
            self.inner.list(prefix)
        }
        fn read(&self, path: &str) -> Result<Vec<u8>, StoreError> {
            {
                let mut fail = self.fail_next_read.lock().unwrap();
                if *fail {
                    *fail = false;
                    return Err(StoreError::Io("injected reread failure".to_string()));
                }
            }
            if let Some(bytes) = self.foreign_on_read.lock().unwrap().take() {
                // Posterior writer lands between the uncertain
                // failure and the reconciliation re-read.
                self.inner.write(path, &bytes, true)?;
            }
            self.inner.read(path)
        }
        fn write(&self, path: &str, bytes: &[u8], atomic: bool) -> Result<(), StoreError> {
            self.inner.write(path, bytes, atomic)
        }
        fn delete(&self, path: &str) -> Result<(), StoreError> {
            self.inner.delete(path)
        }
        fn exists(&self, path: &str) -> Result<bool, StoreError> {
            self.inner.exists(path)
        }
        fn replace_if_revision(
            &self,
            path: &str,
            _expected: Option<&str>,
            _bytes: &[u8],
        ) -> Result<ReplaceOutcome, StoreError> {
            Err(StoreError::UncertainCommit(format!(
                "atomic commit renamed over {path} but its parent directory could not be synced: injected"
            )))
        }
        fn flush(
            &self,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), StoreError>> + '_>>
        {
            self.inner.flush()
        }
    }

    /// TASK-440: a posterior writer between the uncertain failure
    /// and the re-read must NOT be attributed to our commit and
    /// must NOT be overwritten/compensated: `save` surfaces a
    /// typed revision conflict naming the foreign revision and
    /// the foreign bytes stand untouched.
    #[test]
    fn task440_posterior_writer_surfaces_conflict_and_stands() {
        use crate::adapters::filesystem::content_revision;
        let doc = SceneDocument::default();
        let v1 = canonical_scene_bytes(&doc);
        let rev1 = content_revision(&v1);
        let mut doc2 = doc.clone();
        doc2.name = "Ours".to_string();
        let mut doc3 = doc.clone();
        doc3.name = "Foreign".to_string();
        let v3 = canonical_scene_bytes(&doc3);
        let rev3 = content_revision(&v3);

        let store = PosteriorWriterStore::new(&v1);
        *store.foreign_on_read.lock().unwrap() = Some(v3.clone());
        let service = SceneService::new(Arc::new(store)).expect("service");
        let err = service
            .save("a.json", &doc2, Some(&rev1))
            .expect_err("intervening write must surface, never be attributed/overwritten");
        assert!(
            matches!(&err, SemanticError::RevisionConflict { actual: Some(actual), .. } if *actual == rev3),
            "expected RevisionConflict naming the foreign revision, got {err:?}"
        );
        assert_eq!(
            err.code(),
            ErrorCode::RevisionConflict,
            "intervening write must keep the typed conflict code: {err:?}"
        );
        assert_eq!(
            service.store.read("a.json").unwrap(),
            v3,
            "foreign bytes must stand untouched (no compensation)"
        );
    }

    /// TASK-440: when the reconciliation re-read itself fails,
    /// `save` surfaces the annotated uncertain diagnostic (no
    /// panic, no false success) and the stored bytes are
    /// untouched.
    #[test]
    fn task440_reread_failure_surfaces_diagnostic_and_preserves_bytes() {
        use crate::adapters::filesystem::content_revision;
        let doc = SceneDocument::default();
        let v1 = canonical_scene_bytes(&doc);
        let rev1 = content_revision(&v1);
        let mut doc2 = doc.clone();
        doc2.name = "Renamed".to_string();

        let store = PosteriorWriterStore::new(&v1);
        *store.fail_next_read.lock().unwrap() = true;
        let service = SceneService::new(Arc::new(store)).expect("service");
        let err = service
            .save("a.json", &doc2, Some(&rev1))
            .expect_err("failed re-read must surface as uncertain, never as success");
        assert!(
            matches!(err, SemanticError::Store(StoreError::UncertainCommit(_))),
            "expected Store(UncertainCommit), got {err:?}"
        );
        let message = err.message();
        assert!(
            message.contains("re-read also failed") && message.contains("injected reread failure"),
            "diagnostic must name the re-read failure: {message}"
        );
        assert_eq!(
            service.store.read("a.json").unwrap(),
            v1,
            "stored bytes must be untouched"
        );
    }
}
