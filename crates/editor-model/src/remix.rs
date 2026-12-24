//! Remix and linked variants of resources (TASK-251, PG05).
//!
//! A *remix* derives a new resource from an existing one in one
//! of two explicit modes ([`RemixKind`]):
//!
//! - [`RemixKind::LinkedVariant`] keeps pointing at the original:
//!   a character remix is a new [`RigInstance`] over the *same*
//!   [`RigDefinition`](crate::rig_studio::RigDefinition) (TASK-235
//!   definition/instance authority, TASK-258 canonical registries —
//!   the skeleton is registered once, never copied); a scene remix
//!   is a [`SceneInstance`] whose `asset_ref` still resolves to the
//!   original asset in the [`SceneAssetCatalog`], carrying only the
//!   differing [`ComponentOverride`]s (ADR-0005/ADR-0009).
//! - [`RemixKind::IndependentCopy`] severs the link deliberately:
//!   a character remix deep-copies the definition under a new id
//!   (bone/slot ids preserved, so FK starts identical and then
//!   diverges independently); a scene remix clones the
//!   [`SceneAssetDocument`] under a new catalog entry. Later edits
//!   to the original never reach an independent copy, and vice
//!   versa — that isolation is the point of the mode.
//!
//! Both modes preserve, verbatim, (a) the target's internal
//! references — scene-asset layer `asset_ref`s, relationships and
//! entity/component payloads are cloned untouched; rig bone, slot
//! and clip ids are never re-minted while copying — and (b) the
//! provenance record ([`RemixProvenance`]): source identity,
//! source version, a SHA-256 fingerprint of the source at remix
//! time, author, timestamp, reason and the source's declared
//! license when it declares one ([`declared_license_of`]). A
//! license is copied, never invented: an undeclared source yields
//! `license: None` on both modes.
//!
//! No parallel registry is introduced. Scene remixes register in
//! the existing [`SceneAssetCatalog`]; character remixes register
//! in the existing rig definition/instance registries inside
//! [`RigStudioState`](crate::rig_studio::RigStudioState); override
//! conflicts are judged and resolved by the existing
//! [`RecipeRegistry`](crate::recipes::RecipeRegistry) machinery
//! (TASK-240 facets + [`rebase`](crate::recipes::RecipeRegistry::rebase_human_override)).
//! Provenance persists on the artifacts themselves, through their
//! existing serde carriers: `extension_data[REMIX_PROVENANCE_KEY]`
//! on scene documents (the ADR-0046 flatten bag every studio state
//! already uses) and the additive `remix_provenance` field on
//! [`RigInstance`](crate::rig_studio::RigInstance) (absent in
//! pre-remix JSON, which still loads).
//!
//! ## Appearance changes vs rig rebuilds
//!
//! Switching the active skin (or substituting a slot attachment,
//! see [`substitute_slot_attachment`](crate::character_blueprint::substitute_slot_attachment))
//! is the compatible-appearance path: it changes which skin /
//! attachment an instance shows, never the definition, so
//! skeleton FK is byte-identical afterwards (the tests prove this
//! with [`evaluate_fk`](crate::rig::evaluate_fk)). A skin entry
//! lives on the definition, so a slot substitution on a linked
//! variant edits that shared skin for every instance showing it —
//! the documented TASK-235/258 semantics; switching `active_skin`
//! is the strictly per-instance appearance change. Geometric
//! changes are the facet boundary proven by TASK-240: appearance
//! only edits leave geometry-scoped derivatives fresh, geometric
//! edits invalidate them — [`assess_remix_impact`] surfaces that
//! affected set plus any conflicting overrides, and
//! [`resolve_remix_override_conflict`] makes a conflict explicit
//! and resolves it only through the existing rebase, never by
//! silently dropping the hand edit.
//!
//! ## Export/import roundtrip
//!
//! Every outcome is plain serde data over the existing persisted
//! aggregates, so `serde_json` export → import reproduces the
//! remixed document/instance/state (provenance and license
//! included) bit-for-bit at the value level; the integration
//! tests assert exactly that for both modes and both resource
//! kinds.
//!
//! ## Surfaces and NOT_RUN
//!
//! This slice is a pure core in `editor-model`, like the TASK-240
//! recipes core: GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode remix
//! controls are **NOT_RUN** (not silently passed). Publishing a
//! character remix into a document rides the existing
//! `Command::SetRigStudioState` path and scene catalog
//! persistence exactly as a blueprint state does today; no new
//! surface is wired here. No untrusted code is executed by this
//! module, so the OpenSandbox lane is not engaged.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::character_blueprint::{substitute_slot_attachment, CharacterBlueprintError};
use crate::ids::{AssetId, StableId};
use crate::principal::Principal;
use crate::recipes::{DerivativeId, OverrideCompatibility, RecipeError, RecipeRegistry};
use crate::rig_studio::{RigStudioError, RigStudioState};
use crate::scene_asset::SceneAssetDocument;
use crate::scene_asset_catalog::{normalize_logical_path, CatalogError, SceneAssetCatalog};
use crate::scene_instance::{ComponentOverride, SceneInstance};
use crate::time::Timestamp;

/// `SceneAssetDocument::extension_data` key carrying the
/// [`RemixProvenance`] of an independent-copy remix (the same
/// flatten bag ADR-0046 preserves unknown fields in).
pub const REMIX_PROVENANCE_KEY: &str = "remix_provenance";

/// `SceneAssetDocument::extension_data` key under which an asset
/// declares its license (string). Remix copies this declaration
/// verbatim into the provenance record and, on an independent
/// copy, onto the copy itself; absence means "undeclared", never
/// a guessed license.
pub const LICENSE_EXTENSION_KEY: &str = "license";

/// How a remix relates to its source. The distinction is
/// explicit at the call site and recorded in the provenance;
/// there is no mode-less derivation in this module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemixKind {
    /// Deep copy: the result is disconnected from the source.
    /// Later edits to either side never affect the other.
    IndependentCopy,
    /// Linked variant: the result keeps referencing the source
    /// (same rig definition / same catalog asset) and diverges
    /// only through per-instance state and overrides.
    LinkedVariant,
}

/// Provenance of one remix, preserved on the produced artifact.
/// `license` is the source's declared license copied verbatim, or
/// `None` when the source declares none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemixProvenance {
    /// Source identity: the scene asset id for scene remixes; the
    /// source rig instance id for character remixes.
    pub source_asset_id: String,
    /// Source logical path when the source is a catalog asset;
    /// `None` for rig-internal sources.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_logical_path: Option<String>,
    /// Source version at remix time (scene asset `version`; rig
    /// studio format version for character remixes).
    pub source_version: u32,
    /// SHA-256 (lowercase hex) of the canonical JSON of the
    /// source artifact at remix time — the base this remix was
    /// derived from, comparable after later edits.
    pub source_fingerprint: String,
    /// Declared license of the source, verbatim; `None` when the
    /// source declares none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Who performed the remix (typed authorship).
    pub author: Principal,
    /// When the remix was made.
    pub at: Timestamp,
    /// Why the remix exists (reviewable, may be empty).
    #[serde(default)]
    pub reason: String,
    /// Copy vs linked variant, as chosen at remix time.
    pub kind: RemixKind,
}

/// Remix failures. Every variant is loud and leaves the inputs
/// untouched (character remixes snapshot/restore; scene remixes
/// validate before registering anything).
#[derive(Debug, Error, Clone, PartialEq)]
pub enum RemixError {
    /// The source is not in the catalog / state it was named in.
    #[error("remix source not found: {0}")]
    SourceNotFound(String),
    /// The target id/path is already taken.
    #[error("remix target already exists: {0}")]
    DuplicateTarget(String),
    /// Malformed spec (empty ids, missing new definition id for
    /// an independent character copy, override against a missing
    /// entity, ...).
    #[error("invalid remix: {0}")]
    Invalid(String),
    /// Rig state failure forwarded verbatim.
    #[error("rig: {0}")]
    Rig(#[from] RigStudioError),
    /// Blueprint appearance substitution failure, verbatim.
    #[error("blueprint: {0}")]
    Blueprint(#[from] CharacterBlueprintError),
    /// Catalog registration failure, verbatim.
    #[error("catalog: {0}")]
    Catalog(#[from] CatalogError),
    /// Recipe registry failure (impact/conflict helpers), verbatim.
    #[error("recipe registry: {0}")]
    Recipe(#[from] RecipeError),
}

/// SHA-256 (lowercase hex) of the canonical JSON encoding of
/// `value` — the remix-time source fingerprint encoding, the same
/// hex/digest rule the recipe fingerprints use. The digest step
/// delegates to the single byte rule in [`crate::revision`]; the
/// encoding kept here is the plain compact serialization these
/// persisted fingerprints were minted with.
pub fn fingerprint_json<T: Serialize>(value: &T) -> String {
    match serde_json::to_vec(value) {
        Ok(bytes) => crate::revision::revision_of_bytes(&bytes),
        Err(_) => String::new(),
    }
}

/// The license a scene asset declares for itself, from
/// `extension_data[LICENSE_EXTENSION_KEY]` when it holds a string.
pub fn declared_license_of(doc: &SceneAssetDocument) -> Option<String> {
    doc.extension_data
        .get(LICENSE_EXTENSION_KEY)
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

/// Declare (or clear, with `None`) an asset's license in its
/// extension bag — the declaration remixes preserve.
pub fn set_declared_license(doc: &mut SceneAssetDocument, license: Option<&str>) {
    match license {
        Some(license) => {
            doc.extension_data.insert(
                LICENSE_EXTENSION_KEY.to_string(),
                serde_json::Value::String(license.to_string()),
            );
        }
        None => {
            doc.extension_data.remove(LICENSE_EXTENSION_KEY);
        }
    }
}

/// The remix provenance recorded on a scene document, when it is
/// an independent-copy remix (linked variants carry their
/// provenance on the outcome record / placed instance side).
pub fn remix_provenance_of(doc: &SceneAssetDocument) -> Option<RemixProvenance> {
    doc.extension_data
        .get(REMIX_PROVENANCE_KEY)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
}

// ─────────────────────────────────────────────────────────────────────────
// Scene asset remixes
// ─────────────────────────────────────────────────────────────────────────

/// Specification of one scene-asset remix.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneRemixSpec {
    /// Target identity: the new `asset_id` for an independent
    /// copy, the new `instance_id` for a linked variant.
    pub target_id: String,
    /// New logical path; required for an independent copy (the
    /// copy is a catalog asset of its own), ignored for a linked
    /// variant (which keeps resolving to the source path).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_logical_path: Option<String>,
    /// Copy vs linked variant.
    pub kind: RemixKind,
    /// Who performs the remix.
    pub author: Principal,
    /// When the remix is made (also the catalog timestamps).
    pub at: Timestamp,
    /// Why the remix exists (reviewable, may be empty).
    #[serde(default)]
    pub reason: String,
    /// Per-field differences; only meaningful for a linked
    /// variant (an independent copy starts byte-identical to the
    /// source and diverges by later edits). Each override must
    /// target an existing source entity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overrides: Vec<ComponentOverride>,
}

/// Outcome of a scene remix: exactly one of `document`
/// (independent copy, already registered in the catalog) or
/// `instance` (linked variant, referencing the source) is set,
/// plus the provenance both modes preserve. The whole outcome is
/// serde data, so it is the exportable remix result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneRemixOutcome {
    /// Mode that was applied.
    pub kind: RemixKind,
    /// Preserved provenance (license included when declared).
    pub provenance: RemixProvenance,
    /// The remixed document (independent copy only), carrying its
    /// provenance in `extension_data`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<SceneAssetDocument>,
    /// The placed linked variant (linked variant only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<SceneInstance>,
    /// Asset references the source already pointed at (layer
    /// instance `asset_ref`s), preserved verbatim on both modes:
    /// a copy keeps pointing where the original pointed, a linked
    /// variant resolves through the original itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preserved_references: Vec<String>,
}

fn scene_provenance(
    source: &SceneAssetDocument,
    spec: &SceneRemixSpec,
    kind: RemixKind,
) -> RemixProvenance {
    RemixProvenance {
        source_asset_id: source.asset_id.clone(),
        source_logical_path: Some(source.logical_path.clone()),
        source_version: source.version,
        source_fingerprint: fingerprint_json(source),
        license: declared_license_of(source),
        author: spec.author.clone(),
        at: spec.at,
        reason: spec.reason.clone(),
        kind,
    }
}

fn preserved_asset_references(source: &SceneAssetDocument) -> Vec<String> {
    let mut refs: Vec<String> = Vec::new();
    for layer in &source.layers {
        if let crate::scene_asset::LevelLayer::SceneInstance(layer) = layer {
            for instance in &layer.instances {
                let asset_ref = instance.asset_ref.as_str().to_string();
                if !refs.contains(&asset_ref) {
                    refs.push(asset_ref);
                }
            }
        }
    }
    refs.sort();
    refs
}

/// Remix a registered scene asset. The source must be registered
/// in `catalog` under its own `asset_id` (the existing registry
/// is the authority — an unregistered source is a typed error,
/// never a silent side-channel copy). On success:
///
/// - independent copy: a cloned document (entities, relationships,
///   layers, exposed properties and references untouched) under
///   `spec.target_id` / `spec.new_logical_path`, version reset to
///   1, provenance + declared license stamped in its extension
///   bag, and a catalog entry registered alongside it.
/// - linked variant: a [`SceneInstance`] referencing the source
///   path at the source version, with a deterministic id map over
///   every source entity and `spec.overrides` attached. No catalog
///   entry is created — the variant *is* the reference.
pub fn remix_scene_asset(
    catalog: &mut SceneAssetCatalog,
    source: &SceneAssetDocument,
    spec: &SceneRemixSpec,
) -> Result<SceneRemixOutcome, RemixError> {
    if spec.target_id.is_empty() {
        return Err(RemixError::Invalid(
            "target id must be non-empty".to_string(),
        ));
    }
    if catalog.get(&source.asset_id).is_none() {
        return Err(RemixError::SourceNotFound(format!(
            "scene asset '{}' is not registered in the catalog",
            source.asset_id
        )));
    }
    let provenance = scene_provenance(source, spec, spec.kind);
    let preserved_references = preserved_asset_references(source);
    match spec.kind {
        RemixKind::IndependentCopy => {
            let raw_path = spec.new_logical_path.as_deref().ok_or_else(|| {
                RemixError::Invalid("independent scene copy requires new_logical_path".to_string())
            })?;
            let logical_path = normalize_logical_path(raw_path);
            if catalog.get(&spec.target_id).is_some() {
                return Err(RemixError::DuplicateTarget(spec.target_id.clone()));
            }
            if catalog.resolve_path(&logical_path).is_some() {
                return Err(RemixError::DuplicateTarget(logical_path));
            }
            let mut document = source.clone();
            document.asset_id = spec.target_id.clone();
            document.logical_path = logical_path.clone();
            document.version = 1;
            if let Some(license) = &provenance.license {
                document.extension_data.insert(
                    LICENSE_EXTENSION_KEY.to_string(),
                    serde_json::Value::String(license.clone()),
                );
            }
            document.extension_data.insert(
                REMIX_PROVENANCE_KEY.to_string(),
                serde_json::to_value(&provenance)
                    .map_err(|e| RemixError::Invalid(format!("provenance serialization: {e}")))?,
            );
            let tags: Vec<String> = document
                .metadata
                .tags
                .as_deref()
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|tag| !tag.is_empty())
                .map(str::to_string)
                .collect();
            catalog.register(crate::scene_asset_catalog::SceneAssetCatalogEntry {
                asset_id: spec.target_id.clone(),
                logical_path,
                role: document.role,
                current_version: 1,
                tags,
                created_at: spec.at.into_u64(),
                updated_at: spec.at.into_u64(),
                preview_resource: None,
            })?;
            Ok(SceneRemixOutcome {
                kind: spec.kind,
                provenance,
                document: Some(document),
                instance: None,
                preserved_references,
            })
        }
        RemixKind::LinkedVariant => {
            for over in &spec.overrides {
                if !source
                    .entities
                    .iter()
                    .any(|entity| entity.local_id == over.target_local_id)
                {
                    return Err(RemixError::Invalid(format!(
                        "override targets unknown source entity '{}'",
                        over.target_local_id.0
                    )));
                }
            }
            let id_map = source
                .entities
                .iter()
                .map(|entity| {
                    (
                        entity.local_id.clone(),
                        StableId::new(format!("{}::{}", spec.target_id, entity.local_id.0)),
                    )
                })
                .collect();
            let instance = SceneInstance {
                instance_id: StableId::new(spec.target_id.clone()),
                asset_ref: crate::scene_asset::AssetReference::new(source.logical_path.clone()),
                asset_version_seen: source.version,
                id_map,
                instance_components: Vec::new(),
                component_overrides: spec.overrides.clone(),
                orphaned_component_overrides: Vec::new(),
            };
            Ok(SceneRemixOutcome {
                kind: spec.kind,
                provenance,
                document: None,
                instance: Some(instance),
                preserved_references,
            })
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Character (rig) remixes
// ─────────────────────────────────────────────────────────────────────────

/// A compatible appearance substitution applied to the remix's
/// active skin (see [`substitute_slot_attachment`]): `attachment:
/// None` hides the slot. Skin entries live on the definition, so
/// on a linked variant this edits the shared skin; use
/// [`CharacterRemixSpec::skin`] for a strictly per-instance
/// appearance change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppearanceSubstitution {
    /// Slot whose active-skin entry is rewritten.
    pub slot: StableId,
    /// Attachment to show, or `None` to hide the slot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment: Option<StableId>,
}

/// Specification of one character remix inside a
/// [`RigStudioState`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharacterRemixSpec {
    /// Source instance to remix from.
    pub source_instance: StableId,
    /// New instance id (selected afterwards, like
    /// `RigStudioState::add_instance`).
    pub new_instance_id: StableId,
    /// New definition id; required for an independent copy,
    /// must be `None` (or ignored) for a linked variant, which
    /// reuses the source definition as-is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_definition_id: Option<StableId>,
    /// Copy vs linked variant.
    pub kind: RemixKind,
    /// Skin the remix shows; defaults to the source instance's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<StableId>,
    /// Optional compatible appearance substitution on the
    /// remix's active skin (never rebuilds the rig).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance: Option<AppearanceSubstitution>,
    /// License the source character asset declares, passed by
    /// the caller (the asset's own declaration, e.g. from its
    /// scene document). Copied verbatim into the provenance;
    /// when `None`, a license already recorded on the source
    /// instance's provenance is inherited, otherwise the remix
    /// records `license: None` — a license is never invented.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Who performs the remix.
    pub author: Principal,
    /// When the remix is made.
    pub at: Timestamp,
    /// Why the remix exists (reviewable, may be empty).
    #[serde(default)]
    pub reason: String,
}

/// Outcome of a character remix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharacterRemixOutcome {
    /// Mode that was applied.
    pub kind: RemixKind,
    /// Preserved provenance (license included when declared).
    pub provenance: RemixProvenance,
    /// Source instance the remix derived from.
    pub source_instance: StableId,
    /// New instance id.
    pub new_instance: StableId,
    /// Definition the new instance resolves against.
    pub definition_id: StableId,
    /// True when the new instance shares the source definition
    /// (linked variant); false for an independent copy, whose
    /// definition was cloned under a new id.
    pub definition_shared: bool,
}

/// Remix a rig instance inside `state` (snapshot/restore: any
/// failure leaves `state` byte-identical to before the call).
///
/// The new instance starts as a faithful copy of the source
/// instance's per-instance state (pose, IK goals, clips, active
/// clip) showing `spec.skin` (or the source skin), then the
/// optional appearance substitution is applied — through the
/// existing substitution path, so definition, skeleton FK and
/// every bone/slot id are untouched by it. Linked variants
/// resolve against the source definition unchanged; independent
/// copies resolve against a clone of that definition registered
/// under `spec.new_definition_id` in the same canonical registry.
pub fn remix_character(
    state: &mut RigStudioState,
    spec: &CharacterRemixSpec,
) -> Result<CharacterRemixOutcome, RemixError> {
    let snapshot = state.clone();
    match remix_character_inner(state, spec) {
        Ok(outcome) => Ok(outcome),
        Err(error) => {
            *state = snapshot;
            Err(error)
        }
    }
}

fn remix_character_inner(
    state: &mut RigStudioState,
    spec: &CharacterRemixSpec,
) -> Result<CharacterRemixOutcome, RemixError> {
    state.sync_or_migrate();
    let source = state.instance(&spec.source_instance)?.clone();
    let source_definition_id = source.definition_id.clone();
    let license = spec.license.clone().or_else(|| {
        source
            .remix_provenance
            .as_ref()
            .and_then(|p| p.license.clone())
    });
    let provenance = RemixProvenance {
        source_asset_id: spec.source_instance.to_string(),
        source_logical_path: None,
        source_version: crate::rig_studio::RIG_STUDIO_FORMAT_VERSION,
        source_fingerprint: fingerprint_json(&source),
        license,
        author: spec.author.clone(),
        at: spec.at,
        reason: spec.reason.clone(),
        kind: spec.kind,
    };

    let (definition_id, definition_shared) = match spec.kind {
        RemixKind::LinkedVariant => (source_definition_id.clone(), true),
        RemixKind::IndependentCopy => {
            let new_id = spec.new_definition_id.clone().ok_or_else(|| {
                RemixError::Invalid(
                    "independent character copy requires new_definition_id".to_string(),
                )
            })?;
            if state.definitions.iter().any(|d| d.id == new_id) {
                return Err(RemixError::DuplicateTarget(new_id.to_string()));
            }
            let mut copied = state.definition(&source_definition_id)?.clone();
            copied.id = new_id.clone();
            state.definitions.push(copied);
            (new_id, false)
        }
    };

    state.add_instance(&definition_id, spec.new_instance_id.clone())?;
    let active_skin = spec
        .skin
        .clone()
        .unwrap_or_else(|| source.active_skin.clone());
    {
        let definition = state.definition(&definition_id)?;
        if !definition
            .slot_rig
            .skins
            .iter()
            .any(|skin| skin.id == active_skin)
        {
            return Err(RemixError::Invalid(format!(
                "unknown skin '{active_skin}' in definition '{definition_id}'"
            )));
        }
        let inst = state.instance_mut(&spec.new_instance_id)?;
        inst.pose = source.pose.clone();
        inst.ik_goals = source.ik_goals.clone();
        inst.clips = source.clips.clone();
        inst.active_clip = source.active_clip.clone();
        inst.active_skin = active_skin;
        inst.remix_provenance = Some(provenance.clone());
    }
    if let Some(appearance) = &spec.appearance {
        // add_instance selected the new instance, which is the
        // selection substitute_slot_attachment acts on.
        substitute_slot_attachment(state, &appearance.slot, appearance.attachment.clone())?;
    }
    state.refresh_compat_view();
    state.validate()?;
    Ok(CharacterRemixOutcome {
        kind: spec.kind,
        provenance,
        source_instance: spec.source_instance.clone(),
        new_instance: spec.new_instance_id.clone(),
        definition_id,
        definition_shared,
    })
}

// ─────────────────────────────────────────────────────────────────────────
// Impact analysis and override conflicts (existing C02 machinery)
// ─────────────────────────────────────────────────────────────────────────

/// Impact of a source change on registered derivatives, through
/// the existing dependency graph: exactly the derivatives bound to
/// the changed assets, plus the conflicting human overrides among
/// them (TASK-240). Appearance-only changes therefore report only
/// the full-facet derivatives; geometric changes report the
/// geometry-scoped rig/clip derivatives too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemixImpact {
    /// Derivatives affected by the changed assets, in registry
    /// key order ([`RecipeRegistry::affected_by`]).
    pub affected_derivatives: Vec<DerivativeId>,
    /// Affected derivatives whose human override currently
    /// conflicts with its inputs — surfaced, never dropped.
    pub conflicting_overrides: Vec<DerivativeId>,
}

/// Assess the impact of `changed_assets` on the recipe registry:
/// the exact affected set from the dependency graph, narrowed to
/// derivatives carrying a conflicting override.
pub fn assess_remix_impact(registry: &RecipeRegistry, changed_assets: &[AssetId]) -> RemixImpact {
    let affected_derivatives = registry.affected_by(changed_assets);
    let conflicting = registry.conflicting_override_ids();
    let conflicting_overrides = affected_derivatives
        .iter()
        .filter(|id| conflicting.contains(id))
        .cloned()
        .collect();
    RemixImpact {
        affected_derivatives,
        conflicting_overrides,
    }
}

/// Resolution outcome of [`resolve_remix_override_conflict`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverrideResolution {
    /// No override is active; nothing was mutated.
    NoOverride,
    /// Override still matches its base; nothing was mutated.
    Compatible {
        /// Fingerprint the override was authored against.
        base_fingerprint: String,
    },
    /// A conflict was made explicit and resolved by rebasing the
    /// override onto the current inputs through the existing
    /// [`RecipeRegistry::rebase_human_override`]: content, author
    /// and reason preserved verbatim, base moved.
    Rebased {
        /// New base fingerprint after the rebase.
        new_base_fingerprint: String,
    },
    /// Override present but its authored base is unknown (record
    /// predates base tracking); no verdict is guessed and nothing
    /// was mutated — clear or re-apply the override explicitly.
    UnknownBase,
}

/// Judge `derivative`'s human override against its current inputs
/// and, only on an explicit [`OverrideCompatibility::Conflict`],
/// resolve it by the existing rebase. A compatible, absent or
/// unknown-base override mutates nothing. The hand edit is never
/// silently dropped or silently kept-over-new-inputs: the
/// returned resolution says exactly what happened.
pub fn resolve_remix_override_conflict(
    registry: &mut RecipeRegistry,
    derivative: &DerivativeId,
    at: Timestamp,
) -> Result<OverrideResolution, RemixError> {
    Ok(match registry.override_compatibility(derivative)? {
        OverrideCompatibility::NoOverride => OverrideResolution::NoOverride,
        OverrideCompatibility::Compatible { base_fingerprint } => {
            OverrideResolution::Compatible { base_fingerprint }
        }
        OverrideCompatibility::UnknownBase => OverrideResolution::UnknownBase,
        OverrideCompatibility::Conflict { .. } => OverrideResolution::Rebased {
            new_base_fingerprint: registry.rebase_human_override(derivative, at)?,
        },
    })
}
