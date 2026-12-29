//! Importer registry — concrete implementation of [`editor_model::ports::ImporterRegistryPort`].
//!
//! Lives in `editor_application` (not `editor_model`) because it holds runtime state
//! and is composed into `EditorSession`. Mirrors the `ExtensionRegistry` pattern.

use std::collections::HashMap;
use std::sync::Arc;

use editor_model::external_source::ExternalSourceKind;
use editor_model::importer::{Importer, ImporterDescriptor, ImporterError, ImporterHandle};
use editor_model::importer::{ImporterInput, ParseOutput};
use editor_model::ports::ImporterRegistryPort;

/// In-memory importer registry.
///
/// Stores descriptors by ID and holds `Arc<dyn Importer>` trait objects.
/// Thread-safe: all operations go through `self.0` (the `Arc<Mutex<...>>` wrapping this struct).
///
/// Note: no `Debug` impl because `dyn Importer` is not `Debug`.
pub struct ImporterRegistry {
    /// Maps importer ID → descriptor.
    descriptors: HashMap<String, ImporterDescriptor>,
    /// Maps importer ID → trait object.
    importers: HashMap<String, Arc<dyn Importer>>,
    /// Maps importer ID → handle.
    handles: HashMap<String, ImporterHandle>,
    /// Maps kind → list of importer IDs that handle this kind.
    by_kind: HashMap<String, Vec<String>>,
    /// Next handle value to assign.
    next_handle: u64,
}

impl ImporterRegistry {
    /// Construct an empty registry.
    pub fn empty() -> Self {
        Self {
            descriptors: HashMap::new(),
            importers: HashMap::new(),
            handles: HashMap::new(),
            by_kind: HashMap::new(),
            next_handle: 1,
        }
    }

    /// Construct a registry pre-populated with the three built-in importers.
    ///
    /// Registers **descriptors only** — concrete implementations are
    /// composed by `editor_wasm` (the WASM composition root) which
    /// instantiates `editor_bevy::importer::*` and threads them in via
    /// `ImporterRegistry::register`. This keeps `editor-application`
    /// free of any `editor-bevy` dependency (H1.3 + H1.4).
    pub fn with_builtins() -> Self {
        let mut registry = Self::empty();

        // Built-in Aseprite importer descriptor.
        let aseprite_desc = ImporterDescriptor::new(
            "builtin.aseprite",
            ExternalSourceKind::Aseprite,
            editor_model::importer::ImporterVersionRange::new(
                editor_model::importer::ImporterVersion::new(1, 0, 0),
                editor_model::importer::ImporterVersion::new(2, 0, 0),
            ),
            "Aseprite",
        );
        Self::register_single(&mut registry, aseprite_desc)
            .expect("builtin.aseprite must not duplicate");

        // Built-in LDtk importer descriptor.
        let ldtk_desc = ImporterDescriptor::new(
            "builtin.ldtk",
            ExternalSourceKind::Ldtk,
            editor_model::importer::ImporterVersionRange::new(
                editor_model::importer::ImporterVersion::new(1, 0, 0),
                editor_model::importer::ImporterVersion::new(1, 5, 0),
            ),
            "LDtk",
        );
        Self::register_single(&mut registry, ldtk_desc).expect("builtin.ldtk must not duplicate");

        // Built-in Tiled importer descriptor.
        let tiled_desc = ImporterDescriptor::new(
            "builtin.tiled",
            ExternalSourceKind::Tiled,
            editor_model::importer::ImporterVersionRange::new(
                editor_model::importer::ImporterVersion::new(1, 0, 0),
                editor_model::importer::ImporterVersion::new(1, 10, 0),
            ),
            "Tiled",
        );
        Self::register_single(&mut registry, tiled_desc).expect("builtin.tiled must not duplicate");

        registry
    }

    /// Register a single descriptor into a registry (used by with_builtins).
    ///
    /// Does NOT store an importer — call `register_with_importer` to do both.
    fn register_single(
        registry: &mut ImporterRegistry,
        descriptor: ImporterDescriptor,
    ) -> Result<ImporterHandle, ImporterError> {
        let id_str = descriptor.id.clone();
        if registry.descriptors.contains_key(&id_str) {
            return Err(ImporterError::DuplicateId(id_str));
        }
        let handle = ImporterHandle::new(registry.next_handle);
        registry.next_handle += 1;
        registry.handles.insert(id_str.clone(), handle);

        // Index by kind
        let kind_key = kind_key(&descriptor.kind);
        registry
            .by_kind
            .entry(kind_key)
            .or_default()
            .push(id_str.clone());

        registry.descriptors.insert(id_str, descriptor);
        Ok(handle)
    }

    /// Register a descriptor together with its importer implementation.
    pub fn register(
        &mut self,
        descriptor: ImporterDescriptor,
        importer: Arc<dyn Importer>,
    ) -> Result<ImporterHandle, ImporterError> {
        let id_str = descriptor.id.clone();
        if self.descriptors.contains_key(&id_str) {
            return Err(ImporterError::DuplicateId(id_str));
        }
        let handle = ImporterHandle::new(self.next_handle);
        self.next_handle += 1;
        self.handles.insert(id_str.clone(), handle);
        self.importers.insert(id_str.clone(), importer);

        // Index by kind
        let kind_key = kind_key(&descriptor.kind);
        self.by_kind
            .entry(kind_key)
            .or_default()
            .push(id_str.clone());

        self.descriptors.insert(id_str, descriptor);
        Ok(handle)
    }

    /// Attach an importer implementation to an already-registered descriptor.
    ///
    /// Used by the WASM composition root (`editor_wasm::compose_builtin_importers`)
    /// to thread Bevy-backed `Importer` impls into a registry that has
    /// already been seeded with descriptors only (by
    /// `ImporterRegistry::with_builtins` via `EditorSession::with_builtins`).
    /// Idempotent: overwrites any previous implementation under the same id.
    ///
    /// Returns `NotFound` if no descriptor is registered for `id`.
    pub fn attach_importer_for_id(
        &mut self,
        id: &str,
        importer: Arc<dyn Importer>,
    ) -> Result<(), ImporterError> {
        if !self.descriptors.contains_key(id) {
            return Err(ImporterError::NotFound(id.to_string()));
        }
        self.importers.insert(id.to_string(), importer);
        Ok(())
    }

    /// Returns the number of registered importers.
    pub fn len(&self) -> usize {
        self.descriptors.len()
    }

    /// Returns true if the registry is empty.
    pub fn is_empty(&self) -> bool {
        self.descriptors.is_empty()
    }

    /// Returns an iterator over all registered importer IDs.
    pub fn list_all_ids(&self) -> impl Iterator<Item = &String> {
        self.descriptors.keys()
    }

    /// Returns the descriptor for a registered importer, if present.
    pub fn get_descriptor(&self, id: &str) -> Option<&ImporterDescriptor> {
        self.descriptors.get(id)
    }
}

/// Return a stable string key for a kind (used for BTreeMap indexing).
fn kind_key(kind: &ExternalSourceKind) -> String {
    match kind {
        ExternalSourceKind::Aseprite => "aseprite".to_string(),
        ExternalSourceKind::Ldtk => "ldtk".to_string(),
        ExternalSourceKind::Tiled => "tiled".to_string(),
        ExternalSourceKind::Custom(s) => format!("custom:{}", s),
        _ => format!("custom:unknown"),
    }
}

impl ImporterRegistryPort for ImporterRegistry {
    fn register(
        &mut self,
        descriptor: ImporterDescriptor,
        importer: Arc<dyn Importer>,
    ) -> Result<ImporterHandle, ImporterError> {
        ImporterRegistry::register(self, descriptor, importer)
    }

    fn unregister(&mut self, id: &str) -> Result<(), ImporterError> {
        if self.descriptors.remove(id).is_none() {
            return Err(ImporterError::NotFound(id.to_string()));
        }
        self.importers.remove(id);
        self.handles.remove(id);
        // Remove from by_kind index
        for ids in self.by_kind.values_mut() {
            ids.retain(|i| i != id);
        }
        Ok(())
    }

    fn list_by_kind(&self, kind: &ExternalSourceKind) -> Vec<ImporterDescriptor> {
        let key = kind_key(kind);
        self.by_kind
            .get(&key)
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| self.descriptors.get(id).cloned())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn dispatch(
        &self,
        kind: &ExternalSourceKind,
        source: ImporterInput<'_>,
    ) -> Result<ParseOutput, ImporterError> {
        let candidates = self.list_by_kind(kind);
        if candidates.is_empty() {
            return Err(ImporterError::NoImporterForKind(format!("{:?}", kind)));
        }
        // Use the first registered importer for this kind
        let importer_id = candidates[0].id.clone();
        let importer = self
            .importers
            .get(&importer_id)
            .ok_or_else(|| ImporterError::NotFound(importer_id))?;
        importer.parse(source)
    }

    fn get(&self, id: &str) -> Option<Arc<dyn Importer>> {
        self.importers.get(id).cloned()
    }

    /// Check whether a given importer ID is registered (descriptor only).
    ///
    /// This is used by the transaction kernel's permission check, which only
    /// needs to verify the importer is known — not that it has an active
    /// implementation handle.
    fn is_registered(&self, id: &str) -> bool {
        self.descriptors.contains_key(id)
    }

    fn attach_importer_for_id(
        &mut self,
        id: &str,
        importer: Arc<dyn Importer>,
    ) -> Result<(), ImporterError> {
        ImporterRegistry::attach_importer_for_id(self, id, importer)
    }
}

impl Default for ImporterRegistry {
    fn default() -> Self {
        Self::empty()
    }
}

/// A successfully built import: the queued `PendingChangeSet` plus the
/// parse output it was built from (provenance sidecar data travels with it).
#[derive(Debug)]
pub struct BuiltImport {
    /// Pending ChangeSet carrying the importer's real operations.
    pub change_set: editor_model::PendingChangeSet,
    /// The importer's parse output (drafts, mappings, ownership rules).
    pub parse_output: ParseOutput,
    /// The real importer id that produced this import.
    pub importer_id: String,
}

/// Build the queued ChangeSet for one real import execution.
///
/// Runs the importer's `parse` + `build_change_set` and wraps the produced
/// asset commands as `PendingChangeSet.ops`. Fail-closed: an importer that
/// yields no resource drafts, or a builder that yields no operations, is an
/// error — never an empty "successful" ChangeSet. The actor is the typed
/// `Principal::Importer` wire string for the importer's own descriptor id,
/// so provenance names the real importer, not a caller-supplied kind string.
pub fn build_import_change_set(
    importer: &dyn Importer,
    source_uri: &str,
    bytes: &[u8],
    submitted_at_ms: u64,
) -> Result<BuiltImport, ImporterError> {
    let descriptor = importer.descriptor();
    let importer_id = descriptor.id.clone();

    let parse_output = importer.parse(ImporterInput {
        bytes,
        source_uri,
        fingerprint_hint: None,
    })?;
    if parse_output.is_empty() {
        return Err(ImporterError::UnsupportedKind(format!(
            "importer '{}' (kind {:?}) produced no resources for '{}'",
            importer_id, descriptor.kind, source_uri
        )));
    }

    let principal = editor_model::Principal::importer(&importer_id).map_err(|e| {
        ImporterError::ParseError(format!(
            "invalid importer id '{}' for '{}': {}",
            importer_id, source_uri, e
        ))
    })?;

    let ops = build_ops_from_parse_output(importer, parse_output.clone(), source_uri)?;

    Ok(BuiltImport {
        change_set: editor_model::PendingChangeSet {
            id: format!("import-{}", uuid::Uuid::new_v4()),
            origin: editor_model::transaction::ChangeOrigin::Importer,
            actor: principal.clone(),
            rationale: format!("Import from {} via {}", source_uri, importer_id),
            ops,
            submitted_at_ms,
            base_revision: None,
            selection: None,
        },
        parse_output,
        importer_id,
    })
}

/// Build the real asset-command ops for an already-parsed source.
///
/// Shared by the import route ([`build_import_change_set`]) and the reimport
/// pipeline (`crate::reimport`): both run the importer's `build_change_set`
/// against an empty snapshot (the built-in importers ignore it and re-derive
/// the document from the parse output / cached source bytes) and parse the
/// emitted JSON. Fail-closed: malformed JSON or an empty op list is an error,
/// never an empty "successful" ChangeSet.
pub fn build_ops_from_parse_output(
    importer: &dyn Importer,
    parse_output: ParseOutput,
    source_uri: &str,
) -> Result<Vec<serde_json::Value>, ImporterError> {
    let importer_id = importer.descriptor().id;
    let built =
        importer.build_change_set(parse_output, editor_model::session::EditorSnapshot::new())?;
    let ops: Vec<serde_json::Value> =
        serde_json::from_str(&built.change_set_json).map_err(|e| {
            ImporterError::ParseError(format!(
                "importer '{}' produced a malformed change set for '{}': {}",
                importer_id, source_uri, e
            ))
        })?;
    if ops.is_empty() {
        return Err(ImporterError::ParseError(format!(
            "importer '{}' produced an empty change set for '{}'",
            importer_id, source_uri
        )));
    }
    Ok(ops)
}

impl std::fmt::Debug for ImporterRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImporterRegistry")
            .field("descriptors", &self.descriptors.keys().collect::<Vec<_>>())
            .field("next_handle", &self.next_handle)
            .finish()
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use editor_model::importer::{ImporterVersion, ImporterVersionRange, ParseOutput};
    use editor_model::ports::ImporterRegistryPort;

    /// A trivial importer used only in tests and WASM stub registration.
    pub(crate) struct DummyImporter {
        descriptor: ImporterDescriptor,
    }

    impl Importer for DummyImporter {
        fn descriptor(&self) -> ImporterDescriptor {
            self.descriptor.clone()
        }

        fn parse(&self, _source: ImporterInput<'_>) -> Result<ParseOutput, ImporterError> {
            Ok(ParseOutput::default())
        }

        fn build_change_set(
            &self,
            draft: ParseOutput,
            _snapshot: editor_model::session::EditorSnapshot,
        ) -> Result<editor_model::importer::BuildChangeSetOutput, ImporterError> {
            Ok(editor_model::importer::BuildChangeSetOutput {
                provenance_diff: None,
                change_set_json: serde_json::to_string(&draft).unwrap(),
            })
        }
    }

    fn make_descriptor(id: &str, kind: ExternalSourceKind) -> ImporterDescriptor {
        ImporterDescriptor::new(
            id,
            kind,
            ImporterVersionRange::new(ImporterVersion::new(1, 0, 0), ImporterVersion::new(2, 0, 0)),
            id,
        )
    }

    #[test]
    fn register_list_unregister_round_trip() {
        let mut registry = ImporterRegistry::empty();
        let desc = make_descriptor("test.importer", ExternalSourceKind::Aseprite);
        let importer: Arc<dyn Importer> = Arc::new(DummyImporter {
            descriptor: desc.clone(),
        });

        let handle = registry.register(desc.clone(), importer).unwrap();
        assert_eq!(
            registry.list_by_kind(&ExternalSourceKind::Aseprite).len(),
            1
        );
        assert!(registry.get("test.importer").is_some());

        registry.unregister("test.importer").unwrap();
        assert!(
            registry
                .list_by_kind(&ExternalSourceKind::Aseprite)
                .is_empty()
        );
    }

    #[test]
    fn duplicate_id_rejected() {
        let mut registry = ImporterRegistry::empty();
        let desc = make_descriptor("dup", ExternalSourceKind::Aseprite);
        let importer: Arc<dyn Importer> = Arc::new(DummyImporter {
            descriptor: desc.clone(),
        });
        registry.register(desc.clone(), importer).unwrap();
        let err = registry
            .register(
                desc.clone(),
                Arc::new(DummyImporter {
                    descriptor: make_descriptor("dup", ExternalSourceKind::Ldtk),
                }),
            )
            .unwrap_err();
        assert!(matches!(err, ImporterError::DuplicateId(_)));
    }

    #[test]
    fn list_by_kind_filter() {
        let mut registry = ImporterRegistry::empty();
        let aseprite: Arc<dyn Importer> = Arc::new(DummyImporter {
            descriptor: make_descriptor("a", ExternalSourceKind::Aseprite),
        });
        let ldtk: Arc<dyn Importer> = Arc::new(DummyImporter {
            descriptor: make_descriptor("b", ExternalSourceKind::Ldtk),
        });
        registry
            .register(make_descriptor("a", ExternalSourceKind::Aseprite), aseprite)
            .unwrap();
        registry
            .register(make_descriptor("b", ExternalSourceKind::Ldtk), ldtk)
            .unwrap();

        assert!(registry.list_by_kind(&ExternalSourceKind::Tiled).is_empty());
        assert_eq!(
            registry.list_by_kind(&ExternalSourceKind::Aseprite).len(),
            1
        );
    }

    #[test]
    fn with_builtins_has_three_entries() {
        let registry = ImporterRegistry::with_builtins();
        let ids: Vec<_> = ["builtin.aseprite", "builtin.ldtk", "builtin.tiled"]
            .iter()
            .filter(|id| registry.descriptors.contains_key(*id as &str))
            .collect();
        assert_eq!(ids.len(), 3);
    }

    #[test]
    fn dispatch_unknown_kind_returns_error() {
        let registry = ImporterRegistry::with_builtins();
        let err = registry
            .dispatch(
                &ExternalSourceKind::Custom("unknown".to_string()),
                ImporterInput {
                    bytes: &[],
                    source_uri: "test://unknown",
                    fingerprint_hint: None,
                },
            )
            .unwrap_err();
        assert!(matches!(err, ImporterError::NoImporterForKind(_)));
    }

    /// Test-only stub importer whose builder returns the given ops JSON.
    struct StubImporter {
        descriptor: ImporterDescriptor,
        resource_drafts: usize,
        ops_json: &'static str,
    }

    impl Importer for StubImporter {
        fn descriptor(&self) -> ImporterDescriptor {
            self.descriptor.clone()
        }

        fn parse(&self, _source: ImporterInput<'_>) -> Result<ParseOutput, ImporterError> {
            let mut output = ParseOutput::default();
            for i in 0..self.resource_drafts {
                output
                    .resource_drafts
                    .push(editor_model::importer::ResourceDraft::SceneAsset {
                        logical_path: format!("scenes/stub-{}.json", i),
                        display_name: None,
                    });
            }
            Ok(output)
        }

        fn build_change_set(
            &self,
            _draft: ParseOutput,
            _snapshot: editor_model::session::EditorSnapshot,
        ) -> Result<editor_model::importer::BuildChangeSetOutput, ImporterError> {
            Ok(editor_model::importer::BuildChangeSetOutput {
                provenance_diff: None,
                change_set_json: self.ops_json.to_string(),
            })
        }
    }

    fn stub(resource_drafts: usize, ops_json: &'static str) -> StubImporter {
        StubImporter {
            descriptor: make_descriptor("test.stub", ExternalSourceKind::Ldtk),
            resource_drafts,
            ops_json,
        }
    }

    #[test]
    fn empty_parse_output_is_unsupported_never_fake_success() {
        // Falsation: the old dummy shape (Ok(empty ParseOutput)) must be
        // rejected by the productive builder, not queued as a success.
        let importer = stub(0, "[{\"op\":1}]");
        let err = build_import_change_set(&importer, "test.ldtk", b"bytes", 0).unwrap_err();
        assert!(
            matches!(err, ImporterError::UnsupportedKind(ref m) if m.contains("test.stub") && m.contains("Ldtk")),
            "expected UnsupportedKind naming importer and kind, got: {err:?}"
        );
    }

    #[test]
    fn real_ops_become_pending_change_set_with_typed_importer_actor() {
        let importer = stub(1, "[{\"op\":\"add-component\"}]");
        let built = build_import_change_set(&importer, "test.ldtk", b"bytes", 42)
            .expect("one draft + one op must build");
        assert_eq!(built.importer_id, "test.stub");
        assert_eq!(
            built.change_set.origin,
            editor_model::transaction::ChangeOrigin::Importer
        );
        assert_eq!(
            built.change_set.actor,
            editor_model::Principal::Importer("test.stub".to_string())
        );
        assert_eq!(built.change_set.ops.len(), 1);
        assert_eq!(built.change_set.submitted_at_ms, 42);
        // The typed principal round-trips through the strict parser.
        let parsed = built.change_set.actor.clone();
        assert!(matches!(parsed, editor_model::Principal::Importer(id) if id == "test.stub"));
    }

    #[test]
    fn empty_builder_ops_are_rejected() {
        let importer = stub(1, "[]");
        let err = build_import_change_set(&importer, "test.ldtk", b"bytes", 0).unwrap_err();
        assert!(
            matches!(err, ImporterError::ParseError(ref m) if m.contains("empty change set")),
            "expected empty-change-set ParseError, got: {err:?}"
        );
    }
}
