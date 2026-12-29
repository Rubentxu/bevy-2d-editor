//! Shared semantic selection service (TASK-247).
//!
//! One orchestration resolves intentions/selections and
//! creates annotations — for native SDK/CLI surfaces directly
//! and, through the
//! [`editor_model::ports::SelectionServicePort`] cell, for the
//! GUI/WASM bridge alike. Resolution itself is the pure
//! `editor_model::semantic_selection` function over the parsed
//! document (plus the project catalog for asset targets), so
//! a selection resolved from the GUI and from the SDK points
//! at the same object by construction; this service only adds
//! the store-aware reads (scene at `path`, catalog from
//! `project.json`) and the annotation book.
//!
//! The annotation book is *ephemeral service state*:
//! annotations are contextual prose over a selection snapshot
//! and are never written into the scene document or the
//! project store. [`SelectionService::annotate`] verifies the
//! snapshot resolves (a stale snapshot is the typed
//! [`SelectionError::RevisionConflict`] and stores nothing),
//! then keeps the annotation in memory only. There is no
//! persist path to disable or forget: creating an annotation
//! cannot modify the project.
//!
//! Errors keep their two vocabularies distinct, mirroring
//! `RigStoreError`: store/scene failures are the shared
//! [`SemanticError`]; selection failures keep the exact
//! [`SelectionError`] (code, message, typed fields) the GUI
//! bridge exposes, so CLI/SDK/GUI errors are equivalent by
//! construction.

use std::sync::Mutex;

use editor_model::SceneDocument;
use editor_model::ports::SelectionServicePort;
#[cfg(not(target_arch = "wasm32"))]
use editor_model::project_metadata::ProjectMetadata;
use editor_model::scene_asset_catalog::SceneAssetCatalog;
use editor_model::semantic_selection::{
    Annotation, NewAnnotation, ResolutionContext, ResolvedRef, Selection, SelectionError,
    SemanticIntent, resolve_intent as resolve_intent_model,
    resolve_selection as resolve_selection_model, validate_new_annotation,
};

#[cfg(not(target_arch = "wasm32"))]
use crate::authoring::PROJECT_FILE;
#[cfg(not(target_arch = "wasm32"))]
use crate::ports::project_store::ProjectStore;
#[cfg(not(target_arch = "wasm32"))]
use crate::scene_service::{SceneService, SemanticError};

/// Failure of one native selection operation: portable
/// store/scene failures keep the shared [`SemanticError`]
/// vocabulary; selection rejections keep their exact
/// [`SelectionError`]. Native-only (the store-facing half of
/// this module), like `RigStoreError`.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub enum SelectionStoreError {
    /// Scene/store failure (`not_found`, `invalid_input`, …).
    Semantic(SemanticError),
    /// Selection resolution rejection, verbatim from the model.
    Selection(SelectionError),
}

#[cfg(not(target_arch = "wasm32"))]
impl From<SemanticError> for SelectionStoreError {
    fn from(error: SemanticError) -> Self {
        SelectionStoreError::Semantic(error)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<SelectionError> for SelectionStoreError {
    fn from(error: SelectionError) -> Self {
        SelectionStoreError::Selection(error)
    }
}

/// Native semantic selection service. Stateless apart from
/// the ephemeral annotation book; inherent methods and the
/// port trait both delegate to the same core, so the WASM
/// bridge provably runs the same code as the SDK.
#[derive(Debug, Default)]
pub struct SelectionService {
    annotations: Mutex<Vec<Annotation>>,
}

/// The one resolution core behind every surface.
fn resolve_selection_core(
    doc: &SceneDocument,
    catalog: Option<&SceneAssetCatalog>,
    selection: &Selection,
) -> Result<Vec<ResolvedRef>, SelectionError> {
    resolve_selection_model(doc, &ResolutionContext { catalog }, selection)
}

/// The one intention core behind every surface.
fn resolve_intent_core(
    doc: &SceneDocument,
    catalog: Option<&SceneAssetCatalog>,
    intent: &SemanticIntent,
) -> Result<Vec<ResolvedRef>, SelectionError> {
    resolve_intent_model(doc, &ResolutionContext { catalog }, intent)
}

impl SelectionService {
    /// A service with an empty annotation book.
    pub fn new() -> Self {
        Self::default()
    }

    /// Resolve a selection against `doc` (all-or-nothing).
    pub fn resolve_selection(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        selection: &Selection,
    ) -> Result<Vec<ResolvedRef>, SelectionError> {
        resolve_selection_core(doc, catalog, selection)
    }

    /// Resolve an intention's selection against `doc`.
    pub fn resolve_intent(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        intent: &SemanticIntent,
    ) -> Result<Vec<ResolvedRef>, SelectionError> {
        resolve_intent_core(doc, catalog, intent)
    }

    /// Create an annotation over `new_annotation.selection`:
    /// shape first, then the snapshot must resolve against
    /// `doc` — a stale snapshot fails typed and stores
    /// nothing. On success the annotation joins this
    /// service's ephemeral book and is returned. The document
    /// and any project store are never written.
    pub fn annotate(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        new_annotation: &NewAnnotation,
    ) -> Result<Annotation, SelectionError> {
        validate_new_annotation(new_annotation)?;
        resolve_selection_core(doc, catalog, &new_annotation.selection)?;
        let annotation: Annotation = new_annotation.clone().into();
        self.annotations
            .lock()
            .expect("annotation book mutex poisoned")
            .push(annotation.clone());
        Ok(annotation)
    }

    /// Annotations created through this service instance, in
    /// creation order (ephemeral: gone with the service).
    pub fn annotations(&self) -> Vec<Annotation> {
        self.annotations
            .lock()
            .expect("annotation book mutex poisoned")
            .clone()
    }
}

impl SelectionServicePort for SelectionService {
    fn resolve_selection(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        selection: &Selection,
    ) -> Result<Vec<ResolvedRef>, SelectionError> {
        resolve_selection_core(doc, catalog, selection)
    }

    fn resolve_intent(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        intent: &SemanticIntent,
    ) -> Result<Vec<ResolvedRef>, SelectionError> {
        resolve_intent_core(doc, catalog, intent)
    }

    fn annotate(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        new_annotation: &NewAnnotation,
    ) -> Result<Annotation, SelectionError> {
        SelectionService::annotate(self, doc, catalog, new_annotation)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl SceneService {
    /// Load the project asset catalog from `project.json`
    /// (`None` when the project has no metadata file yet —
    /// asset refs then fail as `catalog_required`). A present
    /// but malformed catalog file is `invalid_input`, matching
    /// the authoring ops' treatment.
    pub(crate) fn load_catalog(&self) -> Result<Option<SceneAssetCatalog>, SemanticError> {
        use crate::ports::project_store::StoreError;
        match self.store().read(PROJECT_FILE) {
            Ok(bytes) => {
                let meta: ProjectMetadata = serde_json::from_slice(&bytes).map_err(|e| {
                    SemanticError::InvalidInput(format!(
                        "project.json is not valid editor JSON: {e}"
                    ))
                })?;
                let catalog = SceneAssetCatalog::from_entries(meta.scene_assets).map_err(|e| {
                    SemanticError::InvalidInput(format!("project.json catalog invalid: {e}"))
                })?;
                Ok(Some(catalog))
            }
            Err(StoreError::NotFound(_)) => Ok(None),
            Err(e) => Err(SemanticError::from_store(e)),
        }
    }

    /// Resolve `selection` against the scene stored at `path`
    /// (TASK-247 SDK surface): reads the scene and the project
    /// catalog, runs the one model resolution. Read-only —
    /// nothing is written, whoever wins or loses.
    pub fn resolve_selection_at(
        &self,
        path: &str,
        selection: &Selection,
    ) -> Result<Vec<ResolvedRef>, SelectionStoreError> {
        let (_, doc) = self.read_scene(path)?;
        let catalog = self.load_catalog()?;
        let service = SelectionService::new();
        Ok(service.resolve_selection(&doc, catalog.as_ref(), selection)?)
    }

    /// Resolve an intention against the scene stored at
    /// `path`. Read-only, like [`Self::resolve_selection_at`].
    pub fn resolve_intent_at(
        &self,
        path: &str,
        intent: &SemanticIntent,
    ) -> Result<Vec<ResolvedRef>, SelectionStoreError> {
        let (_, doc) = self.read_scene(path)?;
        let catalog = self.load_catalog()?;
        let service = SelectionService::new();
        Ok(service.resolve_intent(&doc, catalog.as_ref(), intent)?)
    }

    /// Create an annotation over a selection in the scene at
    /// `path` and return it. The annotation is *not* persisted
    /// anywhere (one-shot surfaces like the CLI print it; a
    /// long-lived [`SelectionService`] keeps its book in
    /// memory): this method writes neither the scene nor
    /// `project.json` — creating an annotation cannot modify
    /// the project, by construction.
    pub fn annotate_at(
        &self,
        path: &str,
        new_annotation: &NewAnnotation,
    ) -> Result<Annotation, SelectionStoreError> {
        let (_, doc) = self.read_scene(path)?;
        let catalog = self.load_catalog()?;
        let service = SelectionService::new();
        Ok(service.annotate(&doc, catalog.as_ref(), new_annotation)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_model::document::Entity;
    use editor_model::ids::{LocalId, StableId};
    use editor_model::semantic_selection::SemanticRef;
    use std::collections::BTreeMap;

    fn doc_with_entity() -> SceneDocument {
        let mut doc = SceneDocument::default();
        doc.entities.push(Entity {
            id: StableId::new("hero"),
            local_id: LocalId::new("hero"),
            name: "Hero".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });
        doc
    }

    fn note(selection: Selection) -> NewAnnotation {
        NewAnnotation {
            id: StableId::new("note1"),
            intent: None,
            selection,
            author: "agent:test".to_string(),
            body: "cape physics pending".to_string(),
            created_at_ms: 1,
        }
    }

    #[test]
    fn annotate_stores_in_book_and_stale_snapshot_stores_nothing() {
        let mut doc = doc_with_entity();
        let service = SelectionService::new();
        let stale = Selection::single(SemanticRef::for_entity(&doc, StableId::new("hero")));
        doc.entities[0].name = "Moved".to_string();

        let err = service
            .annotate(&doc, None, &note(stale))
            .expect_err("stale snapshot must not annotate");
        assert_eq!(err.code().as_str(), "revision_conflict");
        assert!(
            service.annotations().is_empty(),
            "nothing stored on conflict"
        );

        let fresh = Selection::single(SemanticRef::for_entity(&doc, StableId::new("hero")));
        let ann = service
            .annotate(&doc, None, &note(fresh))
            .expect("annotates");
        assert_eq!(ann.body, "cape physics pending");
        assert_eq!(service.annotations().len(), 1);
    }
}
