//! Semantic intent / selection / annotation contract (TASK-247).
//!
//! Three deliberately separate ideas that agent-first surfaces
//! (GUI, SDK, CLI, MCP) previously conflated into loose ids:
//!
//! - *Intention* — what someone wants to achieve: a
//!   [`SemanticIntent`] is an id, a human/agent-readable `goal`
//!   and the [`Selection`] it applies to. Naming a goal changes
//!   nothing by itself.
//! - *Selection* — which resources/entities a goal (or a direct
//!   op) affects, pinned to the revision the consumer actually
//!   observed: each [`SemanticRef`] pairs a typed
//!   [`SemanticTarget`] (entity, asset, bone or region) with the
//!   [`ObservedRevision`] stamped when the consumer looked at
//!   the document (TASK-260's consumer-observed CAS, generalised
//!   from the rig aggregate to the whole selection). Resolving
//!   a selection whose observed revision no longer matches
//!   fails with the typed [`SelectionError::RevisionConflict`]
//!   — the ref is never silently re-pointed at whatever now
//!   lives under that id.
//! - *Annotation* — contextual information attached to an
//!   intention/selection ([`Annotation`]). It carries prose and
//!   its selection snapshot, but contains no operation and has
//!   no apply path into a [`SceneDocument`]: creating one can
//!   resolve (and conflict), never mutate the project.
//!
//! No parallel registry is introduced: identities are the
//! existing [`StableId`] (entity/bone/instance), [`AssetId`]
//! (catalog assets), [`Bounds`] + [`SpaceKind`] (regions, the
//! `composition` coordinate spaces), and bones resolve through
//! the canonical rig registries of
//! [`RigStudioState`](crate::rig_studio::RigStudioState)
//! (TASK-258) with the rig content revision of
//! [`rig_revision`](crate::rig_contract::rig_revision)
//! (TASK-260). Resolution is a pure function of the document
//! (plus an optional asset catalog), so the GUI bridge — which
//! reaches it through the
//! [`SelectionServicePort`](crate::ports::SelectionServicePort)
//! — and the native SDK/CLI service resolve the *same* ref to
//! the *same* object.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

use crate::composition::SpaceKind;
use crate::document::SceneDocument;
use crate::error_code::ErrorCode;
use crate::geometry::Bounds;
use crate::ids::{AssetId, StableId};
use crate::rig_contract::current_rig_revision;
use crate::scene_asset_catalog::SceneAssetCatalog;

/// Revision token a consumer stamps on a [`SemanticRef`]: the
/// revision it observed (via a read or a previous response)
/// when it built the ref. Transparent string so every surface
/// (GUI bridge, SDK, CLI JSON) carries it verbatim. The empty
/// string means "expect absent" (TASK-260 convention: a bone
/// ref stamped before any rig existed).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ObservedRevision(pub String);

impl ObservedRevision {
    /// Stamp a revision observed from a read/response.
    pub fn new(revision: impl Into<String>) -> Self {
        Self(revision.into())
    }

    /// The "expect absent" token (`""`).
    pub fn expect_absent() -> Self {
        Self(String::new())
    }

    /// Whether this token expects the guarded aggregate to be
    /// absent (`""`).
    pub fn is_expect_absent(&self) -> bool {
        self.0.is_empty()
    }

    /// Borrow the inner string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The `Option` form resolution compares against:
    /// `None` exactly when [`Self::is_expect_absent`].
    pub fn as_option(&self) -> Option<String> {
        if self.0.is_empty() {
            None
        } else {
            Some(self.0.clone())
        }
    }
}

impl std::fmt::Display for ObservedRevision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<String> for ObservedRevision {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl From<&str> for ObservedRevision {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

/// Whole-document content revision: SHA-256 hex of the
/// canonical (compact serde) JSON of `doc`. Equal documents
/// yield equal revisions on every surface, because every
/// surface parses the same [`SceneDocument`] and serializes it
/// the same way. This is the model-level token entity/asset/
/// region refs guard on; the filesystem store's byte revision
/// (`SceneService`) additionally guards the write itself,
/// exactly like the rig service's two-stage guard (TASK-260).
pub fn document_revision(doc: &SceneDocument) -> String {
    crate::revision::revision_of_json(doc)
}

/// Asset-catalog content revision: SHA-256 hex of the
/// catalog's canonical JSON (its entries). Asset refs guard
/// on this, so a catalog that gained/lost/renamed the asset
/// after the consumer observed it surfaces as a typed
/// conflict instead of resolving against stale membership.
pub fn catalog_revision(catalog: &SceneAssetCatalog) -> String {
    crate::revision::revision_of_json(catalog)
}

/// What a [`SemanticRef`] points at. Identities reuse the
/// model-wide existing ones — no second id space is minted:
/// entities and bones are [`StableId`]s (the document's and
/// the skeleton's own), assets are [`AssetId`]s (the scene
/// asset catalog's keys), regions are a [`SpaceKind`] +
/// [`Bounds`] pair in that space (no identity: a region
/// resolves to itself once its revision checks out).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SemanticTarget {
    /// A scene entity (`SceneDocument::entities` id).
    Entity {
        /// Entity stable identity.
        entity: StableId,
    },
    /// A catalogued scene asset.
    Asset {
        /// Asset catalog identity.
        asset: AssetId,
    },
    /// A bone of a rig instance: the bone id alone is only
    /// unique inside its instance's definition skeleton, so
    /// the instance rides along (TASK-258 registries).
    Bone {
        /// Rig instance owning the pose that targets the bone.
        instance: StableId,
        /// Bone stable identity inside the instance's
        /// definition skeleton.
        bone: StableId,
    },
    /// An axis-aligned region in a typed coordinate space.
    Region {
        /// Coordinate space the bounds live in.
        space: SpaceKind,
        /// Region bounds in `space`.
        bounds: Bounds,
    },
}

impl SemanticTarget {
    /// Stable wire name of the target kind.
    pub fn kind(&self) -> &'static str {
        match self {
            SemanticTarget::Entity { .. } => "entity",
            SemanticTarget::Asset { .. } => "asset",
            SemanticTarget::Bone { .. } => "bone",
            SemanticTarget::Region { .. } => "region",
        }
    }

    /// Structural validity that does not need the document:
    /// non-empty identities, finite ordered region bounds.
    /// Resolution reports violations as
    /// [`SelectionError::Invalid`] before any revision check.
    pub fn validate(&self) -> Result<(), SelectionError> {
        match self {
            SemanticTarget::Entity { entity } => {
                if entity.as_str().is_empty() {
                    return Err(SelectionError::Invalid(
                        "entity target has an empty id".to_string(),
                    ));
                }
            }
            SemanticTarget::Asset { asset } => {
                if asset.as_str().is_empty() {
                    return Err(SelectionError::Invalid(
                        "asset target has an empty id".to_string(),
                    ));
                }
            }
            SemanticTarget::Bone { instance, bone } => {
                if instance.as_str().is_empty() || bone.as_str().is_empty() {
                    return Err(SelectionError::Invalid(
                        "bone target has an empty instance or bone id".to_string(),
                    ));
                }
            }
            SemanticTarget::Region { bounds, .. } => {
                let bad = [bounds.min.x, bounds.min.y, bounds.max.x, bounds.max.y]
                    .iter()
                    .any(|v| !v.is_finite())
                    || bounds.min.x > bounds.max.x
                    || bounds.min.y > bounds.max.y;
                if bad {
                    return Err(SelectionError::Invalid(format!(
                        "region bounds are not finite/ordered: {:?}..{:?}",
                        bounds.min, bounds.max
                    )));
                }
            }
        }
        Ok(())
    }
}

/// One selection entry: a typed target plus the revision the
/// consumer observed when it built the ref. Resolution fails
/// typed when that revision no longer matches (see
/// [`resolve_ref`]); the ref is data — building or carrying
/// one never mutates anything.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SemanticRef {
    /// What the ref points at.
    pub target: SemanticTarget,
    /// Revision observed at build time (per-kind aggregate:
    /// document for entity/region, catalog for asset, rig
    /// studio for bone).
    pub observed_revision: ObservedRevision,
}

impl SemanticRef {
    /// An entity ref stamped with `doc`'s current revision.
    pub fn for_entity(doc: &SceneDocument, entity: StableId) -> Self {
        Self {
            target: SemanticTarget::Entity { entity },
            observed_revision: ObservedRevision::new(document_revision(doc)),
        }
    }

    /// An asset ref stamped with `catalog`'s current revision.
    pub fn for_asset(catalog: &SceneAssetCatalog, asset: AssetId) -> Self {
        Self {
            target: SemanticTarget::Asset { asset },
            observed_revision: ObservedRevision::new(catalog_revision(catalog)),
        }
    }

    /// A bone ref stamped with the document's current rig
    /// revision (expect-absent when the document carries no
    /// rig state yet).
    pub fn for_bone(doc: &SceneDocument, instance: StableId, bone: StableId) -> Self {
        Self {
            target: SemanticTarget::Bone { instance, bone },
            observed_revision: ObservedRevision::new(
                current_rig_revision(doc).unwrap_or_default(),
            ),
        }
    }

    /// A region ref stamped with `doc`'s current revision.
    pub fn for_region(doc: &SceneDocument, space: SpaceKind, bounds: Bounds) -> Self {
        Self {
            target: SemanticTarget::Region { space, bounds },
            observed_revision: ObservedRevision::new(document_revision(doc)),
        }
    }

    /// The target kind name.
    pub fn kind(&self) -> &'static str {
        self.target.kind()
    }
}

/// An ordered set of refs: what an intention (or a direct op)
/// applies to. Order is preserved for deterministic errors and
/// responses; duplicates are the caller's responsibility
/// (resolution reports them, it does not silently merge).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Selection {
    /// The selected refs, in order.
    pub refs: Vec<SemanticRef>,
}

impl Selection {
    /// Build a selection from refs as given.
    pub fn new(refs: Vec<SemanticRef>) -> Self {
        Self { refs }
    }

    /// A single-ref selection.
    pub fn single(r: SemanticRef) -> Self {
        Self { refs: vec![r] }
    }

    /// Whether the selection selects nothing. Resolving an
    /// empty selection succeeds with an empty result (an
    /// intention over nothing is a no-op target, not an error).
    pub fn is_empty(&self) -> bool {
        self.refs.is_empty()
    }

    /// Number of refs.
    pub fn len(&self) -> usize {
        self.refs.len()
    }
}

/// An intention: *what* someone wants to achieve (`goal`),
/// over *which* selection. Pure data — an intention mutates
/// nothing until a service resolves its selection and applies
/// a defined operation to the resolved targets. The goal is
/// prose for humans/agents and logs; it is never parsed into
/// an operation by this contract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SemanticIntent {
    /// Stable identity of this intention (annotation anchor).
    pub id: StableId,
    /// What the author wants to achieve. Must be non-empty;
    /// resolution rejects an empty goal as `invalid_input`.
    pub goal: String,
    /// Resources/entities the intention affects, each pinned
    /// to its observed revision.
    pub selection: Selection,
}

impl SemanticIntent {
    /// Build an intention from id, goal and selection.
    pub fn new(id: StableId, goal: impl Into<String>, selection: Selection) -> Self {
        Self {
            id,
            goal: goal.into(),
            selection,
        }
    }
}

/// Contextual information attached to an intention and/or a
/// selection snapshot. An annotation is prose plus the refs
/// it was written against — it contains no operation and this
/// contract deliberately provides no path that applies one to
/// a document or project store. Services keep annotations in
/// their own ephemeral book (see
/// `editor_application::SelectionService`), never inside the
/// project they describe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    /// Stable identity of this annotation.
    pub id: StableId,
    /// Intention this annotation belongs to, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<StableId>,
    /// Selection snapshot the annotation was written against
    /// (the refs as observed by its author).
    pub selection: Selection,
    /// Who wrote it (`"user"`, `"agent:<id>"`, …).
    pub author: String,
    /// The contextual information itself.
    pub body: String,
    /// When it was written (Unix ms, caller's clock).
    pub created_at_ms: u64,
}

/// Input shape for creating an [`Annotation`]: everything but
/// the resolved snapshot semantics, which the service fills
/// by verifying `selection` resolves at creation time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewAnnotation {
    /// Stable identity for the new annotation.
    pub id: StableId,
    /// Intention it belongs to, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<StableId>,
    /// Selection snapshot it annotates.
    pub selection: Selection,
    /// Author identity.
    pub author: String,
    /// Annotation body (must be non-empty).
    pub body: String,
    /// Creation time (Unix ms, caller's clock).
    pub created_at_ms: u64,
}

impl From<NewAnnotation> for Annotation {
    fn from(n: NewAnnotation) -> Self {
        Self {
            id: n.id,
            intent: n.intent,
            selection: n.selection,
            author: n.author,
            body: n.body,
            created_at_ms: n.created_at_ms,
        }
    }
}

/// A target after successful resolution against a document:
/// the same identities as the input [`SemanticTarget`] plus
/// the minimal facts a consumer needs to act on them (entity
/// name, asset logical path, bone's owning definition).
/// [`ResolvedRef::semantic_target`] round-trips to the input
/// target, so GUI and SDK resolutions of one ref are equal
/// exactly when they point at the same object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResolvedTarget {
    /// A scene entity that exists in the document.
    Entity {
        /// Entity stable identity.
        entity: StableId,
        /// Entity human-readable name in the document.
        name: String,
    },
    /// A catalogued scene asset.
    Asset {
        /// Asset catalog identity.
        asset: AssetId,
        /// Catalog logical path of the asset.
        logical_path: String,
    },
    /// A bone of a rig instance, resolved through the
    /// instance's definition skeleton (TASK-258).
    Bone {
        /// Owning rig instance.
        instance: StableId,
        /// Definition the instance instantiates (the skeleton
        /// the bone was found in).
        definition: StableId,
        /// Bone stable identity.
        bone: StableId,
    },
    /// A validated region (resolves to itself).
    Region {
        /// Coordinate space of the bounds.
        space: SpaceKind,
        /// Region bounds in `space`.
        bounds: Bounds,
    },
}

impl ResolvedTarget {
    /// Stable wire name of the resolved kind.
    pub fn kind(&self) -> &'static str {
        match self {
            ResolvedTarget::Entity { .. } => "entity",
            ResolvedTarget::Asset { .. } => "asset",
            ResolvedTarget::Bone { .. } => "bone",
            ResolvedTarget::Region { .. } => "region",
        }
    }

    /// The [`SemanticTarget`] this resolution came from.
    pub fn semantic_target(&self) -> SemanticTarget {
        match self {
            ResolvedTarget::Entity { entity, .. } => {
                SemanticTarget::Entity { entity: entity.clone() }
            }
            ResolvedTarget::Asset { asset, .. } => {
                SemanticTarget::Asset { asset: asset.clone() }
            }
            ResolvedTarget::Bone {
                instance, bone, ..
            } => SemanticTarget::Bone {
                instance: instance.clone(),
                bone: bone.clone(),
            },
            ResolvedTarget::Region { space, bounds } => SemanticTarget::Region {
                space: *space,
                bounds: *bounds,
            },
        }
    }
}

/// One resolved ref: the resolved target plus the revision
/// pair (observed by the consumer, actual at resolution) —
/// equal by construction on success. Serialized verbatim by
/// every surface, so a GUI-resolved and an SDK-resolved
/// selection can be compared byte-for-byte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedRef {
    /// The resolved target.
    pub target: ResolvedTarget,
    /// Revision the consumer observed (`""` = expect absent).
    pub observed_revision: ObservedRevision,
    /// Revision actually current at resolution. Always
    /// `Some` on success (a resolved bone implies a rig
    /// exists; documents and catalogs always have a
    /// revision); optional only for wire symmetry with the
    /// conflict error's `actual_revision`.
    pub actual_revision: Option<String>,
}

impl ResolvedRef {
    /// The target kind name.
    pub fn kind(&self) -> &'static str {
        self.target.kind()
    }

    /// The [`SemanticTarget`] this ref pointed at.
    pub fn semantic_target(&self) -> SemanticTarget {
        self.target.semantic_target()
    }
}

/// Everything resolution may need besides the document.
/// Asset targets resolve against the project catalog; without
/// one they fail typed ([`SelectionError::CatalogRequired`])
/// instead of guessing.
#[derive(Debug, Clone, Copy, Default)]
pub struct ResolutionContext<'a> {
    /// Scene asset catalog, when the surface has one (native
    /// SDK/CLI load it from `project.json`; a bare scene
    /// document has no catalog).
    pub catalog: Option<&'a SceneAssetCatalog>,
}

/// Structured selection errors. The headline variant is
/// [`Self::RevisionConflict`]: a ref whose observed revision
/// no longer matches the guarded aggregate fails typed and
/// resolves to *nothing* — callers must re-observe and rebuild
/// the ref rather than get a silently re-pointed target.
/// [`Self::code`] / [`Self::error_object`] are the stable
/// machine-readable contract every surface exposes (same
/// shape as `RigContractError`).
#[derive(Debug, Error, Clone, PartialEq)]
pub enum SelectionError {
    /// Observed revision ≠ current revision for the target's
    /// guarded aggregate. Nothing was resolved or mutated.
    #[error("selection revision conflict: expected {expected}, actual {actual:?}; refusing to resolve stale reference")]
    RevisionConflict {
        /// Target that conflicted (kind + identity).
        target: SemanticTarget,
        /// Revision the consumer observed (`""` = expect absent).
        expected: String,
        /// Revision currently stored (`None` when absent).
        actual: Option<String>,
    },
    /// The named entity is not in the document.
    #[error("unknown entity '{0}'")]
    UnknownEntity(StableId),
    /// The named asset is not in the catalog.
    #[error("unknown asset '{0}'")]
    UnknownAsset(AssetId),
    /// An asset target was resolved without a catalog.
    #[error("asset target '{0}' requires a scene asset catalog to resolve")]
    CatalogRequired(AssetId),
    /// The document carries no rig studio state, so a bone
    /// target (revision-consistent expect-absent) cannot
    /// resolve.
    #[error("no rig studio state in the active scene")]
    NoRigState,
    /// The named rig instance is not registered.
    #[error("unknown rig instance '{0}'")]
    UnknownInstance(StableId),
    /// The instance exists but its definition is not
    /// registered (orphaned instance, TASK-258 registries).
    #[error("rig instance '{instance}' references unknown definition '{definition}'")]
    OrphanInstance {
        /// Instance whose definition is missing.
        instance: StableId,
        /// Definition id that does not resolve.
        definition: StableId,
    },
    /// The named bone is not in the instance's definition
    /// skeleton.
    #[error("unknown bone '{bone}' in rig instance '{instance}'")]
    UnknownBone {
        /// Instance that was looked up.
        instance: StableId,
        /// Bone that was not found in its skeleton.
        bone: StableId,
    },
    /// Structurally malformed input (empty id/goal/body,
    /// non-finite or inverted region bounds).
    #[error("invalid selection input: {0}")]
    Invalid(String),
}

impl SelectionError {
    /// Stable machine-readable code shared by every surface.
    pub fn code(&self) -> ErrorCode {
        match self {
            SelectionError::RevisionConflict { .. } => ErrorCode::RevisionConflict,
            SelectionError::UnknownEntity(_) => ErrorCode::UnknownEntity,
            SelectionError::UnknownAsset(_) => ErrorCode::UnknownAsset,
            SelectionError::CatalogRequired(_) => ErrorCode::CatalogRequired,
            SelectionError::NoRigState => ErrorCode::NoRigState,
            SelectionError::UnknownInstance(_) => ErrorCode::UnknownInstance,
            SelectionError::OrphanInstance { .. } => ErrorCode::OrphanInstance,
            SelectionError::UnknownBone { .. } => ErrorCode::UnknownBone,
            SelectionError::Invalid(_) => ErrorCode::InvalidInput,
        }
    }

    /// Human-readable message, identical on every surface.
    pub fn message(&self) -> String {
        match self {
            SelectionError::RevisionConflict {
                target,
                expected,
                actual,
            } => {
                let actual = actual.as_deref().unwrap_or("<absent>");
                format!(
                    "selection revision conflict for {} target: expected {}, actual {}; refusing to resolve stale reference",
                    target.kind(),
                    if expected.is_empty() {
                        "<absent>"
                    } else {
                        expected.as_str()
                    },
                    actual
                )
            }
            other => other.to_string(),
        }
    }

    /// The shared `error` object: `{code, message}` plus typed
    /// detail fields (`target_kind`, the kind's identity
    /// fields, `expected_revision` / `actual_revision` on
    /// conflicts). Surfaces wrap it unchanged.
    pub fn error_object(&self) -> Value {
        let mut error = json!({ "code": self.code().as_str(), "message": self.message() });
        match self {
            SelectionError::RevisionConflict {
                target,
                expected,
                actual,
            } => {
                error["target_kind"] = json!(target.kind());
                error["expected_revision"] = json!(expected);
                error["actual_revision"] = json!(actual);
                match target {
                    SemanticTarget::Entity { entity } => {
                        error["entity"] = json!(entity.as_str());
                    }
                    SemanticTarget::Asset { asset } => {
                        error["asset"] = json!(asset.as_str());
                    }
                    SemanticTarget::Bone { instance, bone } => {
                        error["instance"] = json!(instance.as_str());
                        error["bone"] = json!(bone.as_str());
                    }
                    SemanticTarget::Region { .. } => {}
                }
            }
            SelectionError::UnknownEntity(entity) => {
                error["entity"] = json!(entity.as_str());
            }
            SelectionError::UnknownAsset(asset) | SelectionError::CatalogRequired(asset) => {
                error["asset"] = json!(asset.as_str());
            }
            SelectionError::UnknownInstance(instance) => {
                error["instance"] = json!(instance.as_str());
            }
            SelectionError::OrphanInstance {
                instance,
                definition,
            } => {
                error["instance"] = json!(instance.as_str());
                error["definition"] = json!(definition.as_str());
            }
            SelectionError::UnknownBone { instance, bone } => {
                error["instance"] = json!(instance.as_str());
                error["bone"] = json!(bone.as_str());
            }
            _ => {}
        }
        error
    }
}

fn conflict(
    target: &SemanticTarget,
    expected: &ObservedRevision,
    actual: Option<String>,
) -> SelectionError {
    SelectionError::RevisionConflict {
        target: target.clone(),
        expected: expected.as_str().to_string(),
        actual,
    }
}

/// The revision resolution currently guards on, per target
/// kind: document for entity/region, catalog for asset, rig
/// studio for bone. `None` (absent aggregate) only for bones
/// in a rig-less document and assets without a catalog
/// (the latter errors earlier as `CatalogRequired`).
fn actual_revision(
    doc: &SceneDocument,
    ctx: &ResolutionContext,
    target: &SemanticTarget,
) -> Option<String> {
    match target {
        SemanticTarget::Entity { .. } | SemanticTarget::Region { .. } => {
            Some(document_revision(doc))
        }
        SemanticTarget::Asset { .. } => ctx.catalog.map(catalog_revision),
        SemanticTarget::Bone { .. } => current_rig_revision(doc),
    }
}

/// Resolve one ref against `doc` (and `ctx`): structural
/// validation, then the revision CAS — observed ≠ actual is
/// [`SelectionError::RevisionConflict`] and resolves nothing
/// — then existence in the document/catalog/registries.
/// Pure: `doc` is borrowed and never mutated.
pub fn resolve_ref(
    doc: &SceneDocument,
    ctx: &ResolutionContext,
    r: &SemanticRef,
) -> Result<ResolvedRef, SelectionError> {
    r.target.validate()?;
    if let SemanticTarget::Asset { asset } = &r.target {
        if ctx.catalog.is_none() {
            return Err(SelectionError::CatalogRequired(asset.clone()));
        }
    }
    let actual = actual_revision(doc, ctx, &r.target);
    if r.observed_revision.as_option() != actual {
        return Err(conflict(&r.target, &r.observed_revision, actual));
    }
    let target = match &r.target {
        SemanticTarget::Entity { entity } => {
            let found = doc.entities.iter().find(|e| &e.id == entity);
            match found {
                Some(e) => ResolvedTarget::Entity {
                    entity: entity.clone(),
                    name: e.name.clone(),
                },
                None => return Err(SelectionError::UnknownEntity(entity.clone())),
            }
        }
        SemanticTarget::Asset { asset } => {
            let catalog = ctx.catalog.expect("checked above");
            match catalog.get(asset.as_str()) {
                Some(entry) => ResolvedTarget::Asset {
                    asset: asset.clone(),
                    logical_path: entry.logical_path.clone(),
                },
                None => return Err(SelectionError::UnknownAsset(asset.clone())),
            }
        }
        SemanticTarget::Bone { instance, bone } => {
            let state = doc.rig_studio().ok_or(SelectionError::NoRigState)?;
            let inst = state
                .instances
                .iter()
                .find(|i| &i.id == instance)
                .ok_or_else(|| SelectionError::UnknownInstance(instance.clone()))?;
            let def = state
                .definitions
                .iter()
                .find(|d| d.id == inst.definition_id)
                .ok_or_else(|| SelectionError::OrphanInstance {
                    instance: inst.id.clone(),
                    definition: inst.definition_id.clone(),
                })?;
            if !def.skeleton.bones.iter().any(|b| &b.id == bone) {
                return Err(SelectionError::UnknownBone {
                    instance: instance.clone(),
                    bone: bone.clone(),
                });
            }
            ResolvedTarget::Bone {
                instance: instance.clone(),
                definition: def.id.clone(),
                bone: bone.clone(),
            }
        }
        SemanticTarget::Region { space, bounds } => ResolvedTarget::Region {
            space: *space,
            bounds: *bounds,
        },
    };
    Ok(ResolvedRef {
        target,
        observed_revision: r.observed_revision.clone(),
        actual_revision: actual,
    })
}

/// Resolve a whole selection, all-or-nothing: the first
/// failing ref (in selection order) fails the resolution and
/// no partial result is returned, so a consumer can never act
/// on a half-valid selection. Pure like [`resolve_ref`].
pub fn resolve_selection(
    doc: &SceneDocument,
    ctx: &ResolutionContext,
    selection: &Selection,
) -> Result<Vec<ResolvedRef>, SelectionError> {
    selection.refs.iter().map(|r| resolve_ref(doc, ctx, r)).collect()
}

/// Resolve an intention: its goal must be non-empty (an
/// intention with no goal is malformed input, not an empty
/// success), then its selection resolves all-or-nothing.
pub fn resolve_intent(
    doc: &SceneDocument,
    ctx: &ResolutionContext,
    intent: &SemanticIntent,
) -> Result<Vec<ResolvedRef>, SelectionError> {
    if intent.id.as_str().is_empty() {
        return Err(SelectionError::Invalid(
            "intent has an empty id".to_string(),
        ));
    }
    if intent.goal.trim().is_empty() {
        return Err(SelectionError::Invalid(
            "intent goal must be non-empty".to_string(),
        ));
    }
    resolve_selection(doc, ctx, &intent.selection)
}

/// Validate an annotation request shape (non-empty id/author/
/// body) without resolving: services call this, then
/// [`resolve_selection`] on the snapshot, and only then store
/// the annotation — a conflicting snapshot stores nothing.
pub fn validate_new_annotation(n: &NewAnnotation) -> Result<(), SelectionError> {
    if n.id.as_str().is_empty() {
        return Err(SelectionError::Invalid(
            "annotation has an empty id".to_string(),
        ));
    }
    if n.author.trim().is_empty() {
        return Err(SelectionError::Invalid(
            "annotation author must be non-empty".to_string(),
        ));
    }
    if n.body.trim().is_empty() {
        return Err(SelectionError::Invalid(
            "annotation body must be non-empty".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Entity, Vec2};
    use crate::ids::LocalId;
    use crate::rig_studio::RigStudioState;
    use crate::rig_templates::{RigTemplateKind, RigTemplateParams};
    use crate::scene_asset::SceneAssetRole;
    use crate::scene_asset_catalog::SceneAssetCatalogEntry;
    use std::collections::BTreeMap;

    fn entity(id: &str, name: &str) -> Entity {
        Entity {
            id: StableId::new(id),
            local_id: LocalId::new(id),
            name: name.to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        }
    }

    fn doc_with_rig() -> (SceneDocument, StableId, StableId) {
        let state = RigStudioState::from_template(
            RigTemplateKind::Biped,
            &RigTemplateParams {
                size: 180.0,
                segments: 2,
                limb_pairs: 0,
                limb_segments: 0,
            },
            42,
        )
        .expect("template rig");
        let instance = state.selected_instance.clone().expect("selected");
        let bone = state.definitions[0].skeleton.bones[0].id.clone();
        let mut doc = SceneDocument::default();
        doc.entities.push(entity("hero", "Hero"));
        doc.set_rig_studio(Some(state));
        (doc, instance, bone)
    }

    fn catalog() -> SceneAssetCatalog {
        SceneAssetCatalog::from_entries(vec![SceneAssetCatalogEntry {
            asset_id: "id_heroasset".to_string(),
            logical_path: "assets/hero".to_string(),
            role: SceneAssetRole::Actor,
            current_version: 1,
            tags: vec![],
            created_at: 0,
            updated_at: 0,
            preview_resource: None,
        }])
        .expect("catalog")
    }

    #[test]
    fn entity_ref_resolves_and_roundtrips_target() {
        let (doc, ..) = doc_with_rig();
        let r = SemanticRef::for_entity(&doc, StableId::new("hero"));
        let resolved = resolve_ref(&doc, &ResolutionContext::default(), &r).expect("resolves");
        assert_eq!(resolved.semantic_target(), r.target);
        match &resolved.target {
            ResolvedTarget::Entity { name, .. } => assert_eq!(name, "Hero"),
            other => panic!("expected entity, got {other:?}"),
        }
        assert_eq!(resolved.actual_revision.as_deref(), Some(document_revision(&doc).as_str()));
    }

    #[test]
    fn stale_entity_ref_is_typed_conflict_not_silent() {
        let (mut doc, ..) = doc_with_rig();
        let r = SemanticRef::for_entity(&doc, StableId::new("hero"));
        doc.entities[0].name = "HeroMoved".to_string();
        let err = resolve_ref(&doc, &ResolutionContext::default(), &r).expect_err("stale");
        assert_eq!(err.code().as_str(), "revision_conflict");
        let obj = err.error_object();
        assert_eq!(obj["target_kind"], "entity");
        assert_eq!(obj["entity"], "hero");
        assert_eq!(obj["expected_revision"], r.observed_revision.as_str());
        assert_eq!(obj["actual_revision"], document_revision(&doc));
    }

    #[test]
    fn bone_ref_resolves_through_canonical_registries() {
        let (doc, instance, bone) = doc_with_rig();
        let r = SemanticRef::for_bone(&doc, instance.clone(), bone.clone());
        let resolved = resolve_ref(&doc, &ResolutionContext::default(), &r).expect("resolves");
        match &resolved.target {
            ResolvedTarget::Bone {
                instance: i,
                definition,
                bone: b,
            } => {
                assert_eq!(i, &instance);
                assert_eq!(b, &bone);
                assert!(!definition.as_str().is_empty());
            }
            other => panic!("expected bone, got {other:?}"),
        }
    }

    #[test]
    fn stale_bone_ref_conflicts_after_rig_moves() {
        let (mut doc, instance, bone) = doc_with_rig();
        let r = SemanticRef::for_bone(&doc, instance, bone.clone());
        let mut state = doc.rig_studio().expect("rig");
        state.set_bone_rotation(&bone, 0.5, 0.0).expect("rotate");
        doc.set_rig_studio(Some(state));
        let err = resolve_ref(&doc, &ResolutionContext::default(), &r).expect_err("stale");
        assert_eq!(err.code().as_str(), "revision_conflict");
        assert_eq!(err.error_object()["target_kind"], "bone");
        assert_eq!(err.error_object()["actual_revision"], current_rig_revision(&doc).unwrap());
    }

    #[test]
    fn bone_expect_absent_on_rigless_doc_is_no_rig_state() {
        let mut doc = SceneDocument::default();
        doc.entities.push(entity("hero", "Hero"));
        let r = SemanticRef::for_bone(&doc, StableId::new("i1"), StableId::new("b1"));
        assert!(r.observed_revision.is_expect_absent());
        let err = resolve_ref(&doc, &ResolutionContext::default(), &r).expect_err("no rig");
        assert_eq!(err.code().as_str(), "no_rig_state");
    }

    #[test]
    fn bone_unknown_instance_and_bone_are_typed() {
        let (doc, instance, bone) = doc_with_rig();
        let bogus_instance =
            SemanticRef::for_bone(&doc, StableId::new("nope"), bone.clone());
        let err = resolve_ref(&doc, &ResolutionContext::default(), &bogus_instance)
            .expect_err("instance");
        assert_eq!(err.code().as_str(), "unknown_instance");
        let bogus_bone = SemanticRef::for_bone(&doc, instance, StableId::new("nope"));
        let err = resolve_ref(&doc, &ResolutionContext::default(), &bogus_bone)
            .expect_err("bone");
        assert_eq!(err.code().as_str(), "unknown_bone");
        assert_eq!(err.error_object()["bone"], "nope");
    }

    #[test]
    fn asset_ref_needs_catalog_and_conflicts_when_catalog_moves() {
        let (doc, ..) = doc_with_rig();
        let cat = catalog();
        let r = SemanticRef::for_asset(&cat, AssetId::new("id_heroasset"));
        let no_cat = resolve_ref(&doc, &ResolutionContext::default(), &r).expect_err("catalog");
        assert_eq!(no_cat.code().as_str(), "catalog_required");
        let ctx = ResolutionContext { catalog: Some(&cat) };
        let resolved = resolve_ref(&doc, &ctx, &r).expect("resolves");
        match &resolved.target {
            ResolvedTarget::Asset { logical_path, .. } => {
                assert_eq!(logical_path, "assets/hero");
            }
            other => panic!("expected asset, got {other:?}"),
        }
        let mut entries_cat = catalog();
        entries_cat
            .register(SceneAssetCatalogEntry {
                asset_id: "id_other".to_string(),
                logical_path: "assets/other".to_string(),
                role: SceneAssetRole::Fragment,
                current_version: 1,
                tags: vec![],
                created_at: 0,
                updated_at: 0,
                preview_resource: None,
            })
            .expect("register");
        let ctx2 = ResolutionContext { catalog: Some(&entries_cat) };
        let err = resolve_ref(&doc, &ctx2, &r).expect_err("stale catalog");
        assert_eq!(err.code().as_str(), "revision_conflict");
    }

    #[test]
    fn region_ref_resolves_to_itself_and_validates_bounds() {
        let (doc, ..) = doc_with_rig();
        let bounds = Bounds { min: Vec2::new(-5.0, -5.0), max: Vec2::new(5.0, 5.0) };
        let r = SemanticRef::for_region(&doc, SpaceKind::World, bounds);
        let resolved = resolve_ref(&doc, &ResolutionContext::default(), &r).expect("resolves");
        assert_eq!(resolved.semantic_target(), r.target);
        let inverted = SemanticRef::for_region(
            &doc,
            SpaceKind::World,
            Bounds { min: Vec2::new(5.0, 0.0), max: Vec2::new(-5.0, 1.0) },
        );
        let err = resolve_ref(&doc, &ResolutionContext::default(), &inverted)
            .expect_err("inverted");
        assert_eq!(err.code().as_str(), "invalid_input");
    }

    #[test]
    fn intent_requires_goal_and_selection_resolves_all_or_nothing() {
        let (mut doc, ..) = doc_with_rig();
        let good = SemanticRef::for_entity(&doc, StableId::new("hero"));
        let intent = SemanticIntent::new(
            StableId::new("intent1"),
            "hero walks right",
            Selection::single(good.clone()),
        );
        assert_eq!(
            resolve_intent(&doc, &ResolutionContext::default(), &intent).map(|v| v.len()),
            Ok(1)
        );
        let empty_goal = SemanticIntent::new(
            StableId::new("intent2"),
            "  ",
            Selection::single(good.clone()),
        );
        assert_eq!(
            resolve_intent(&doc, &ResolutionContext::default(), &empty_goal)
                .expect_err("goal")
                .code().as_str(),
            "invalid_input"
        );
        doc.entities[0].name = "Moved".to_string();
        let mixed = Selection::new(vec![
            SemanticRef::for_entity(&doc, StableId::new("hero")),
            good,
        ]);
        let err = resolve_selection(&doc, &ResolutionContext::default(), &mixed)
            .expect_err("all-or-nothing");
        assert_eq!(err.code().as_str(), "revision_conflict");
    }

    #[test]
    fn annotation_shape_validation_and_serde_roundtrip() {
        let (doc, ..) = doc_with_rig();
        let n = NewAnnotation {
            id: StableId::new("note1"),
            intent: Some(StableId::new("intent1")),
            selection: Selection::single(SemanticRef::for_entity(&doc, StableId::new("hero"))),
            author: "agent:test".to_string(),
            body: "watch the cape".to_string(),
            created_at_ms: 7,
        };
        validate_new_annotation(&n).expect("valid");
        let mut bad = n.clone();
        bad.body = " ".to_string();
        assert_eq!(validate_new_annotation(&bad).expect_err("body").code().as_str(), "invalid_input");
        let ann: Annotation = n.into();
        let json = serde_json::to_string(&ann).expect("serialize");
        assert!(json.contains("\"kind\":\"entity\""));
        let back: Annotation = serde_json::from_str(&json).expect("roundtrip");
        assert_eq!(back, ann);
    }
}
