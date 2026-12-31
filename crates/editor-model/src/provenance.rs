//! Reusable-piece provenance read-model (TASK-808).
//!
//! One pure query shape over the three provenance records that
//! already exist — no second registry is created and no new
//! store is written:
//!
//! - a placed [`SceneInstance`](crate::scene_instance::SceneInstance)
//!   (`asset_ref` + `asset_version_seen` + component overrides,
//!   TASK-782 definition resolution),
//! - a rig instance carrying a stamped
//!   [`CharacterOrigin`](crate::character_blueprint::CharacterOrigin)
//!   (TASK-785: kit, version, gallery entry, template, seed,
//!   effective inputs, output fingerprint),
//! - a recipe derivative ([`DerivativeRecord`]) with its published
//!   candidate, optional human override (TASK-208/240) and the
//!   caller's agent-receipt summary (the sandbox
//!   `ArtifactReceipt` contrast fields, TASK-239; native publishes
//!   legitimately have no transport receipt).
//!
//! Every builder borrows its inputs and returns a fresh
//! [`ReusableProvenance`]: building the view never mutates the
//! instance, the rig state, the registry or any file, and never
//! regenerates anything. Opening the source uses the returned
//! [`OpenSourceTarget`] through the existing surfaces (gallery
//! describe/preview, TASK-782 definition view, generator
//! registries); it replaces no override and rewrites nothing.
//!
//! Conflicts are resolved by identity and version only: fields
//! that are absent on one side (recipe-only pieces without a
//! gallery entry, asset-only pieces without a generator, native
//! derivatives without a transport receipt) produce no conflict
//! and no missing-dependency claim — not every LEGO level is
//! required. A dependency the caller actually checked and found
//! absent is named by identity in
//! [`ReusableProvenance::missing_dependencies`]; unchecked
//! lookups stay unchecked (a note says so) instead of guessing.
//!
//! Attribution is explicit: effective content produced by a
//! generator run is [`EffectiveAttribution::Generated`]; content
//! a human overrode is [`EffectiveAttribution::HumanEdited`]
//! with its author named, and the generator is credited only
//! with the generation event underneath — never with the manual
//! edit on top.

use serde::{Deserialize, Serialize};

use crate::character_blueprint::CharacterOrigin;
use crate::ids::StableId;
use crate::principal::Principal;
use crate::recipes::{
    DerivativeId, DerivativeRecord, OverrideCompatibility, Provenance, RecipeRegistry,
};
use crate::revision::revision_of_bytes;
use crate::rig_studio::RigStudioState;
use crate::scene_asset::{SceneAssetDefinitionStatus, SceneAssetDocument};
use crate::scene_asset_catalog::SceneAssetCatalogEntry;
use crate::scene_instance::SceneInstance;

/// Which existing record a provenance view was built from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProvenanceSubjectKind {
    /// A placed scene instance of a prefab/scene asset.
    SceneInstance,
    /// A rig instance (possibly origin-stamped by a recipe).
    RigInstance,
    /// A recipe derivative binding.
    Derivative,
}

/// Who the effective content is attributed to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectiveAttribution {
    /// Effective content is generator output (or, for a rig
    /// instance, the content was produced by the generation
    /// event the origin records; later pose/clip edits remain
    /// instance state owned by their editor).
    Generated,
    /// Effective content is a human edit over generated (or
    /// authored) content; the author is named separately.
    HumanEdited,
    /// Hand-authored source with no generator claim.
    Authored,
    /// Nothing effective exists yet, or the record carries no
    /// attribution signal.
    Unknown,
}

/// One checked-and-absent dependency, named by identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingDependency {
    /// Dependency kind (`scene_asset`, `asset_body`,
    /// `generator_kit`, `rig_definition`, `input_asset`,
    /// `published_artifact`).
    pub kind: String,
    /// Stable identity of the missing dependency.
    pub identity: String,
    /// Factual reason the lookup failed.
    pub reason: String,
}

/// One identity/version disagreement between two records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvenanceConflict {
    /// Field that disagrees (`asset_version`, `kit_version`,
    /// `generator_version`, `generator_id`, `algorithm_version`,
    /// `seed`, `output_fingerprint`, `artifact_sha256`,
    /// `artifact_size`, `human_override_base`).
    pub field: String,
    /// Value the authoritative record carries.
    pub expected: String,
    /// Value the compared record carries.
    pub observed: String,
}

/// Agent-receipt contrast fields (TASK-239 `ArtifactReceipt`
/// subset): the caller maps its receipt onto this summary; the
/// domain compares it against the binding and the materialized
/// published artifact by identity and version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvenanceReceiptSummary {
    /// Generator identity the receipt attributes the artifact to.
    pub generator_id: String,
    /// Generator version on the receipt.
    pub version: String,
    /// Algorithm version bound into the receipt.
    pub algorithm_version: u32,
    /// Seed the artifact was generated from.
    pub seed: u64,
    /// Lowercase SHA-256 hex of the artifact bytes.
    pub sha256_hex: String,
    /// Artifact size in bytes.
    pub size_bytes: u64,
}

/// What "open the source" means for a subject, resolved by
/// identity so surfaces only label and wire it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OpenSourceTarget {
    /// Open the gallery entry (describe/preview; writes nothing).
    GalleryEntry {
        /// Gallery entry identity.
        identity: String,
    },
    /// Open the scene-asset definition (TASK-782 read model).
    SceneAsset {
        /// Asset reference the instance points at.
        identity: String,
    },
    /// Open the installed generator/kit source by identity.
    GeneratorKit {
        /// Generator/kit identity (`gen.character.biped`, …).
        identity: String,
    },
    /// No recorded source to open.
    None,
}

/// The provenance chain of one reusable piece, read-only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReusableProvenance {
    /// Record kind this view was built from.
    pub subject_kind: ProvenanceSubjectKind,
    /// Subject identity (instance id or derivative id).
    pub subject_id: String,
    /// Prefab/scene-asset reference, when the piece has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_ref: Option<String>,
    /// Asset version the instance was placed against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_version_seen: Option<u32>,
    /// Current catalog version of the referenced asset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_version: Option<u32>,
    /// Rig definition the instance instantiates (rig leg).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition_id: Option<String>,
    /// Gallery entry the recipe came from, when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gallery_entry_id: Option<String>,
    /// Recipe/derivative identity, when the piece has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipe_identity: Option<String>,
    /// Generator identity (character kit ids are generator ids).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generator_id: Option<String>,
    /// Installed kit identity, when distinct from the generator.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kit_id: Option<String>,
    /// Kit version recorded at generation time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kit_version: Option<String>,
    /// Template slug (`biped` / `quadruped`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// Generation seed, when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// Rig-leg output fingerprint from the stamped origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_fingerprint: Option<String>,
    /// Derivative-leg published fingerprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_fingerprint: Option<String>,
    /// Derivative-leg published algorithm version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_algorithm_version: Option<u32>,
    /// SHA-256 of the materialized published bytes, recomputed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub materialized_sha256: Option<String>,
    /// Size of the materialized published bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub materialized_size_bytes: Option<u64>,
    /// Receipt summary contrasted during this query, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt: Option<ProvenanceReceiptSummary>,
    /// Attribution of the effective content.
    pub effective_attribution: EffectiveAttribution,
    /// Human-override author wire string, when effective content
    /// is a manual edit (derivative leg).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_author: Option<String>,
    /// Live component overrides on a scene instance.
    pub override_count: u32,
    /// Orphaned component overrides on a scene instance.
    pub orphaned_override_count: u32,
    /// Checked-and-absent dependencies, by identity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing_dependencies: Vec<MissingDependency>,
    /// Identity/version disagreements between records.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<ProvenanceConflict>,
    /// Source to open without replacing overrides or writing.
    pub open_source: OpenSourceTarget,
    /// Factual notes (unchecked lookups, attribution limits).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl ReusableProvenance {
    fn blank(
        subject_kind: ProvenanceSubjectKind,
        subject_id: String,
        open_source: OpenSourceTarget,
    ) -> Self {
        Self {
            subject_kind,
            subject_id,
            asset_ref: None,
            asset_version_seen: None,
            catalog_version: None,
            definition_id: None,
            gallery_entry_id: None,
            recipe_identity: None,
            generator_id: None,
            kit_id: None,
            kit_version: None,
            template: None,
            seed: None,
            output_fingerprint: None,
            published_fingerprint: None,
            published_algorithm_version: None,
            materialized_sha256: None,
            materialized_size_bytes: None,
            receipt: None,
            effective_attribution: EffectiveAttribution::Unknown,
            human_author: None,
            override_count: 0,
            orphaned_override_count: 0,
            missing_dependencies: Vec::new(),
            conflicts: Vec::new(),
            open_source,
            notes: Vec::new(),
        }
    }
}

/// Wire string of an authorship principal (creation path only;
/// `Unknown` keeps its legacy text verbatim for audit).
fn principal_wire(author: &Principal) -> String {
    match author {
        Principal::User => "user".to_string(),
        Principal::Agent(id) => format!("agent:{id}"),
        Principal::System => "system".to_string(),
        Principal::Extension(id) => format!("extension:{}", id.0),
        Principal::Importer(id) => format!("importer:{id}"),
        Principal::Unknown(legacy) => legacy.clone(),
    }
}

/// TASK-808 AC1/AC3 (scene leg): provenance of a placed scene
/// instance against its catalog entry and definition status.
/// Pure: the instance, entry and body are borrowed; overrides
/// are counted, never touched. A version the instance was
/// placed against that no longer matches the catalog is a
/// conflict by identity/version — reported, never auto-fixed.
pub fn provenance_from_scene_instance(
    instance: &SceneInstance,
    entry: Option<&SceneAssetCatalogEntry>,
    definition_status: Option<SceneAssetDefinitionStatus>,
    _definition_body: Option<&SceneAssetDocument>,
) -> ReusableProvenance {
    let asset_ref = instance.asset_ref.as_str().to_string();
    let mut view = ReusableProvenance::blank(
        ProvenanceSubjectKind::SceneInstance,
        instance.instance_id.as_str().to_string(),
        OpenSourceTarget::SceneAsset {
            identity: asset_ref.clone(),
        },
    );
    view.asset_ref = Some(asset_ref.clone());
    view.asset_version_seen = Some(instance.asset_version_seen);
    view.override_count = instance.component_overrides.len() as u32;
    view.orphaned_override_count = instance.orphaned_component_overrides.len() as u32;
    view.effective_attribution = if view.override_count > 0 || view.orphaned_override_count > 0 {
        EffectiveAttribution::HumanEdited
    } else {
        EffectiveAttribution::Authored
    };
    match entry {
        Some(entry) => {
            view.catalog_version = Some(entry.current_version);
            if entry.current_version != instance.asset_version_seen {
                view.conflicts.push(ProvenanceConflict {
                    field: "asset_version".to_string(),
                    expected: entry.current_version.to_string(),
                    observed: instance.asset_version_seen.to_string(),
                });
            }
        }
        None => {
            view.missing_dependencies.push(MissingDependency {
                kind: "scene_asset".to_string(),
                identity: asset_ref.clone(),
                reason: format!(
                    "asset '{asset_ref}' is not in the project catalog; \
                     the instance and its overrides are unchanged"
                ),
            });
        }
    }
    if let Some(status) = definition_status {
        match status {
            SceneAssetDefinitionStatus::MissingBody => {
                view.missing_dependencies.push(MissingDependency {
                    kind: "asset_body".to_string(),
                    identity: asset_ref.clone(),
                    reason: format!(
                        "asset '{asset_ref}' has a catalog entry but no readable \
                         definition body; reassign or remove the instance"
                    ),
                });
            }
            SceneAssetDefinitionStatus::MissingAsset => {
                if entry.is_some() {
                    // Catalog and status disagree; the status is the
                    // sharper signal, the catalog version above stays.
                    view.notes.push(format!(
                        "definition status reports '{asset_ref}' missing \
                         although a catalog entry was supplied"
                    ));
                }
            }
            SceneAssetDefinitionStatus::IncompatibleRole
            | SceneAssetDefinitionStatus::Available => {}
        }
    }
    if view.override_count > 0 {
        view.notes.push(
            "instance component overrides are manual edits owned by this \
             instance; opening the source definition never replaces them"
                .to_string(),
        );
    }
    view
}

/// Caller-supplied kit installation lookup for the rig leg.
/// `None` (outer) means "not checked": the view then claims
/// nothing about installation. `Some(None)` means checked and
/// absent; `Some(Some(version))` is the installed version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KitInstallation {
    /// Installed kit version, `None` when checked-and-absent.
    pub installed_version: Option<String>,
}

/// TASK-808 AC1/AC2/AC3 (rig leg): provenance of one rig
/// instance from its stamped [`CharacterOrigin`]. Returns
/// `None` when the instance itself is absent (callers name the
/// missing instance identity). Pure: `state` is borrowed and
/// building the view writes nothing and regenerates nothing.
/// An instance without an origin is hand-authored/template-made
/// content: no generator is credited with it. An origin credits
/// the generator only with the generation event; the instance's
/// current pose, clips and skin selection are instance state
/// whose later edits stay manual.
pub fn provenance_from_rig_instance(
    state: &RigStudioState,
    instance_id: &StableId,
    kit: Option<&KitInstallation>,
) -> Option<ReusableProvenance> {
    let instance = state.instances.iter().find(|i| &i.id == instance_id)?;
    let mut view = ReusableProvenance::blank(
        ProvenanceSubjectKind::RigInstance,
        instance.id.as_str().to_string(),
        OpenSourceTarget::None,
    );
    view.definition_id = Some(instance.definition_id.as_str().to_string());
    if !state
        .definitions
        .iter()
        .any(|d| d.id == instance.definition_id)
    {
        view.missing_dependencies.push(MissingDependency {
            kind: "rig_definition".to_string(),
            identity: instance.definition_id.as_str().to_string(),
            reason: format!(
                "rig definition '{}' referenced by instance '{}' is not \
                 registered in the rig state",
                instance.definition_id.as_str(),
                instance.id.as_str()
            ),
        });
    }
    match &instance.character_origin {
        Some(origin) => fill_rig_origin(&mut view, origin, kit),
        None => {
            view.effective_attribution = EffectiveAttribution::Authored;
            view.notes.push(
                "no generator origin is stamped on this instance; it is \
                 treated as hand-authored and is not attributed to any \
                 generator"
                    .to_string(),
            );
            if instance.remix_provenance.is_some() {
                view.notes.push(
                    "remix provenance is recorded on this instance \
                     (see the remix surface for its source identity)"
                        .to_string(),
                );
            }
        }
    }
    Some(view)
}

fn fill_rig_origin(
    view: &mut ReusableProvenance,
    origin: &CharacterOrigin,
    kit: Option<&KitInstallation>,
) {
    view.gallery_entry_id = origin.gallery_entry_id.clone();
    view.generator_id = Some(origin.kit_id.clone());
    view.kit_id = Some(origin.kit_id.clone());
    view.kit_version = Some(origin.kit_version.clone());
    view.template = Some(origin.template.clone());
    view.seed = Some(origin.seed);
    view.output_fingerprint = Some(origin.output_fingerprint.clone());
    view.recipe_identity = Some(format!(
        "{}|{}|seed={}",
        origin.kit_id, origin.template, origin.seed
    ));
    view.effective_attribution = EffectiveAttribution::Generated;
    view.open_source = match &origin.gallery_entry_id {
        Some(entry_id) => OpenSourceTarget::GalleryEntry {
            identity: entry_id.clone(),
        },
        None => OpenSourceTarget::GeneratorKit {
            identity: origin.kit_id.clone(),
        },
    };
    view.notes.push(
        "the origin records the generation event (kit, version, \
         template, seed, inputs, output fingerprint); current pose, \
         clips and skin selection are instance state — manual edits \
         to them are not generator output"
            .to_string(),
    );
    match kit {
        Some(KitInstallation {
            installed_version: Some(installed),
        }) => {
            if *installed != origin.kit_version {
                view.conflicts.push(ProvenanceConflict {
                    field: "kit_version".to_string(),
                    expected: installed.clone(),
                    observed: origin.kit_version.clone(),
                });
                view.notes.push(
                    "installed kit version differs from the version \
                     recorded at generation time; regenerate explicitly \
                     to re-stamp — viewing provenance changed nothing"
                        .to_string(),
                );
            }
        }
        Some(KitInstallation {
            installed_version: None,
        }) => {
            view.missing_dependencies.push(MissingDependency {
                kind: "generator_kit".to_string(),
                identity: origin.kit_id.clone(),
                reason: format!(
                    "generator kit '{}' recorded in the origin is not \
                     installed; the instance stays editable as-is",
                    origin.kit_id
                ),
            });
        }
        None => {
            view.notes.push(
                "kit installation was not checked for this query; only \
                 the stamped origin is reported"
                    .to_string(),
            );
        }
    }
}

/// TASK-808 AC1/AC2/AC3 (derivative leg): provenance of one
/// recipe derivative, contrasting the binding, the published
/// (materialized) candidate and the caller's agent-receipt
/// summary by identity and version. Returns `None` for an
/// unknown derivative. Pure: the registry is borrowed; the
/// query publishes, regenerates and writes nothing. A human
/// override is the effective content and is attributed to its
/// author — the generator keeps only the published candidate
/// underneath. Absent receipt is not an error (native
/// generation records no transport receipt); absent inputs and
/// an absent published candidate are named by identity.
pub fn provenance_from_derivative(
    registry: &RecipeRegistry,
    derivative_id: &DerivativeId,
    receipt: Option<&ProvenanceReceiptSummary>,
    kit: Option<&KitInstallation>,
) -> Option<ReusableProvenance> {
    let record: &DerivativeRecord = registry.derivative(derivative_id)?;
    let generator_id = record.binding.recipe_id.as_str().to_string();
    let mut view = ReusableProvenance::blank(
        ProvenanceSubjectKind::Derivative,
        derivative_id.as_str().to_string(),
        OpenSourceTarget::GeneratorKit {
            identity: generator_id.clone(),
        },
    );
    view.recipe_identity = Some(derivative_id.as_str().to_string());
    view.generator_id = Some(generator_id.clone());
    view.kit_id = Some(generator_id.clone());

    if let Some(published) = &record.published {
        view.published_fingerprint = Some(published.fingerprint.clone());
        view.published_algorithm_version = Some(published.algorithm_version);
        view.materialized_sha256 = Some(revision_of_bytes(&published.content));
        view.materialized_size_bytes = Some(published.content.len() as u64);
    } else {
        view.missing_dependencies.push(MissingDependency {
            kind: "published_artifact".to_string(),
            identity: derivative_id.as_str().to_string(),
            reason: format!(
                "derivative '{derivative_id}' has no published candidate \
                 materialized yet"
            ),
        });
    }

    match registry.provenance(derivative_id) {
        Some(Provenance::Generated { .. }) => {
            view.effective_attribution = EffectiveAttribution::Generated;
        }
        Some(Provenance::Human { author, .. }) => {
            view.effective_attribution = EffectiveAttribution::HumanEdited;
            view.human_author = Some(principal_wire(&author));
            view.notes.push(
                "effective content is the human override; the generator \
                 is credited only with the published candidate \
                 underneath, never with the manual edit on top"
                    .to_string(),
            );
        }
        None => {
            view.effective_attribution = EffectiveAttribution::Unknown;
        }
    }
    if let Ok(OverrideCompatibility::Conflict {
        base_fingerprint,
        current_fingerprint,
    }) = registry.override_compatibility(derivative_id)
    {
        view.conflicts.push(ProvenanceConflict {
            field: "human_override_base".to_string(),
            expected: current_fingerprint,
            observed: base_fingerprint,
        });
        view.notes.push(
            "the human override was authored against older inputs; it \
             stays effective until cleared or rebased"
                .to_string(),
        );
    }

    for asset in &record.binding.input_asset_ids {
        if registry.source(asset).is_none() {
            view.missing_dependencies.push(MissingDependency {
                kind: "input_asset".to_string(),
                identity: asset.as_str().to_string(),
                reason: format!(
                    "input asset '{}' bound by derivative '{derivative_id}' \
                     has no registered bytes",
                    asset.as_str()
                ),
            });
        }
    }

    match receipt {
        Some(receipt) => {
            view.receipt = Some(receipt.clone());
            contrast_receipt(&mut view, record, receipt, kit);
        }
        None => {
            view.notes.push(
                "no agent receipt was supplied for this query; native \
                 generation records no transport receipt, so none is \
                 required"
                    .to_string(),
            );
            if let Some(KitInstallation {
                installed_version: None,
            }) = kit
            {
                view.missing_dependencies.push(MissingDependency {
                    kind: "generator_kit".to_string(),
                    identity: generator_id.clone(),
                    reason: format!(
                        "generator '{generator_id}' bound by this \
                         derivative is not installed"
                    ),
                });
            }
        }
    }
    Some(view)
}

fn contrast_receipt(
    view: &mut ReusableProvenance,
    record: &DerivativeRecord,
    receipt: &ProvenanceReceiptSummary,
    kit: Option<&KitInstallation>,
) {
    let generator_id = record.binding.recipe_id.as_str();
    if receipt.generator_id != generator_id {
        view.conflicts.push(ProvenanceConflict {
            field: "generator_id".to_string(),
            expected: generator_id.to_string(),
            observed: receipt.generator_id.clone(),
        });
    }
    match (&record.published, &view.materialized_sha256) {
        (Some(published), Some(materialized)) => {
            if receipt.algorithm_version != published.algorithm_version {
                view.conflicts.push(ProvenanceConflict {
                    field: "algorithm_version".to_string(),
                    expected: published.algorithm_version.to_string(),
                    observed: receipt.algorithm_version.to_string(),
                });
            }
            if !receipt.sha256_hex.eq_ignore_ascii_case(materialized) {
                view.conflicts.push(ProvenanceConflict {
                    field: "artifact_sha256".to_string(),
                    expected: materialized.clone(),
                    observed: receipt.sha256_hex.clone(),
                });
            }
            if receipt.size_bytes != published.content.len() as u64 {
                view.conflicts.push(ProvenanceConflict {
                    field: "artifact_size".to_string(),
                    expected: published.content.len().to_string(),
                    observed: receipt.size_bytes.to_string(),
                });
            }
        }
        _ => {
            view.notes.push(
                "receipt present but no published candidate is \
                 materialized to contrast it against"
                    .to_string(),
            );
        }
    }
    match kit {
        Some(KitInstallation {
            installed_version: Some(installed),
        }) => {
            if receipt.version != *installed {
                view.conflicts.push(ProvenanceConflict {
                    field: "generator_version".to_string(),
                    expected: installed.clone(),
                    observed: receipt.version.clone(),
                });
            }
        }
        Some(KitInstallation {
            installed_version: None,
        }) => {
            view.missing_dependencies.push(MissingDependency {
                kind: "generator_kit".to_string(),
                identity: generator_id.to_string(),
                reason: format!(
                    "generator '{generator_id}' named by the receipt \
                     and binding is not installed"
                ),
            });
        }
        None => {
            view.notes.push(
                "installed generator version was not checked; the \
                 receipt version is reported as recorded"
                    .to_string(),
            );
        }
    }
    view.notes.push(
        "receipt seed and parameter hash are not contrasted here: the \
         derivative binding records no seed (seed attribution lives \
         in the generator receipt validation, TASK-239/240)"
            .to_string(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character_blueprint::{
        generate_character_blueprint, instantiate_character_from_recipe, CharacterBlueprintParams,
        CharacterRecipe,
    };
    use crate::ids::{AssetId, SceneAssetLocalId};
    use crate::recipes::{
        DerivativeBinding, RecipeContext, RecipeDefinition, RecipeExecutor, RecipeId,
    };
    use crate::rig_templates::{RigTemplateKind, RigTemplateParams};
    use crate::scene_asset::{AssetReference, SceneAssetRole};
    use crate::scene_instance::{ComponentOverride, ComponentOverrideStatus};
    use crate::schema::ComponentTypeId;
    use crate::time::Timestamp;
    use serde_json::Value;
    use std::collections::BTreeMap;

    fn scene_instance(version_seen: u32, overrides: usize) -> SceneInstance {
        SceneInstance {
            instance_id: StableId::new("inst_probe"),
            asset_ref: AssetReference::new("actors/hero"),
            asset_version_seen: version_seen,
            id_map: BTreeMap::new(),
            instance_components: vec![],
            component_overrides: (0..overrides)
                .map(|_| ComponentOverride {
                    target_local_id: SceneAssetLocalId::new("root"),
                    component_type_id: ComponentTypeId::new("editor.Transform2D"),
                    field_path: vec!["translation".to_string()],
                    value: Value::Null,
                    status: ComponentOverrideStatus::Active,
                })
                .collect(),
            orphaned_component_overrides: vec![],
        }
    }

    fn catalog_entry(version: u32) -> SceneAssetCatalogEntry {
        SceneAssetCatalogEntry {
            asset_id: "asset_hero".to_string(),
            logical_path: "actors/hero".to_string(),
            role: SceneAssetRole::Actor,
            current_version: version,
            tags: vec![],
            created_at: 0,
            updated_at: 0,
            preview_resource: None,
        }
    }

    #[test]
    fn scene_leg_names_missing_asset_and_stale_version_without_mutating() {
        let inst = scene_instance(1, 1);
        let before = serde_json::to_vec(&inst).unwrap();
        let missing = provenance_from_scene_instance(&inst, None, None, None);
        assert_eq!(missing.asset_ref.as_deref(), Some("actors/hero"));
        assert_eq!(missing.missing_dependencies.len(), 1);
        assert_eq!(missing.missing_dependencies[0].identity, "actors/hero");
        assert_eq!(
            missing.effective_attribution,
            EffectiveAttribution::HumanEdited
        );
        assert_eq!(missing.override_count, 1);
        assert_eq!(
            missing.open_source,
            OpenSourceTarget::SceneAsset {
                identity: "actors/hero".to_string()
            }
        );
        let stale = provenance_from_scene_instance(
            &inst,
            Some(&catalog_entry(2)),
            Some(SceneAssetDefinitionStatus::Available),
            None,
        );
        assert_eq!(stale.catalog_version, Some(2));
        assert_eq!(stale.conflicts.len(), 1);
        assert_eq!(stale.conflicts[0].field, "asset_version");
        assert_eq!(stale.conflicts[0].expected, "2");
        assert_eq!(stale.conflicts[0].observed, "1");
        assert_eq!(serde_json::to_vec(&inst).unwrap(), before);
    }

    #[test]
    fn rig_leg_generated_chain_and_unstamped_manual_instance() {
        let recipe = CharacterRecipe::biped(
            "1.0.0",
            42,
            RigTemplateParams {
                size: 200.0,
                segments: 2,
                ..RigTemplateKind::Biped.default_params()
            },
        );
        let mut recipe = recipe;
        recipe.gallery_entry_id = Some("gallery.character-biped".to_string());
        let made = instantiate_character_from_recipe(None, &recipe).unwrap();
        let before = serde_json::to_vec(&made.state).unwrap();
        let kit = KitInstallation {
            installed_version: Some("1.0.0".to_string()),
        };
        let view = provenance_from_rig_instance(&made.state, &made.instance_id, Some(&kit))
            .expect("instance present");
        assert_eq!(view.kit_id.as_deref(), Some("gen.character.biped"));
        assert_eq!(view.kit_version.as_deref(), Some("1.0.0"));
        assert_eq!(view.seed, Some(42));
        assert_eq!(
            view.output_fingerprint.as_deref(),
            Some(made.origin.output_fingerprint.as_str())
        );
        assert_eq!(view.effective_attribution, EffectiveAttribution::Generated);
        assert_eq!(
            view.open_source,
            OpenSourceTarget::GalleryEntry {
                identity: "gallery.character-biped".to_string()
            }
        );
        assert!(view.conflicts.is_empty() && view.missing_dependencies.is_empty());
        assert_eq!(serde_json::to_vec(&made.state).unwrap(), before);

        // Unstamped blueprint candidate instance: hand-authored
        // attribution, no generator credited.
        let raw = generate_character_blueprint(&CharacterBlueprintParams::biped(7)).unwrap();
        let raw_inst = raw.state.instances[0].id.clone();
        let manual = provenance_from_rig_instance(&raw.state, &raw_inst, None)
            .expect("raw instance present");
        assert_eq!(manual.effective_attribution, EffectiveAttribution::Authored);
        assert_eq!(manual.generator_id, None);
        assert_eq!(manual.open_source, OpenSourceTarget::None);
    }

    struct StubExecutor;
    impl RecipeExecutor for StubExecutor {
        fn generate(&self, _ctx: &RecipeContext) -> Result<Vec<u8>, String> {
            Ok(b"materialized-bytes".to_vec())
        }
    }

    fn derivative_registry() -> (RecipeRegistry, DerivativeId) {
        let mut registry = RecipeRegistry::new();
        registry
            .register_recipe(RecipeDefinition::new(
                RecipeId::new("gen.probe"),
                "probe.kind",
                3,
            ))
            .unwrap();
        registry.set_source(AssetId::new("input/probe"), b"input-bytes".to_vec());
        let id = DerivativeId::new("deriv-probe");
        registry
            .register_derivative(DerivativeBinding {
                id: id.clone(),
                recipe_id: RecipeId::new("gen.probe"),
                input_asset_ids: vec![AssetId::new("input/probe")],
                params: Value::Null,
            })
            .unwrap();
        registry
            .regenerate(&id, &StubExecutor, None, Timestamp(10))
            .unwrap();
        (registry, id)
    }

    #[test]
    fn derivative_leg_contrasts_receipt_and_keeps_human_edit_unattributed() {
        let (mut registry, id) = derivative_registry();
        let record = registry.derivative(&id).unwrap();
        let published = record.published.as_ref().unwrap();
        let good = ProvenanceReceiptSummary {
            generator_id: "gen.probe".to_string(),
            version: "2.0.0".to_string(),
            algorithm_version: published.algorithm_version,
            seed: 42,
            sha256_hex: revision_of_bytes(&published.content),
            size_bytes: published.content.len() as u64,
        };
        let kit = KitInstallation {
            installed_version: Some("2.0.0".to_string()),
        };
        let before = serde_json::to_vec(&registry).unwrap();
        let view = provenance_from_derivative(&registry, &id, Some(&good), Some(&kit))
            .expect("derivative present");
        assert_eq!(view.effective_attribution, EffectiveAttribution::Generated);
        assert!(view.conflicts.is_empty(), "{:?}", view.conflicts);
        assert!(view.missing_dependencies.is_empty());
        assert_eq!(serde_json::to_vec(&registry).unwrap(), before);

        let mut tampered = good.clone();
        tampered.sha256_hex = "0".repeat(64);
        tampered.generator_id = "gen.other".to_string();
        let bad = provenance_from_derivative(&registry, &id, Some(&tampered), Some(&kit))
            .expect("derivative present");
        let fields: Vec<&str> = bad.conflicts.iter().map(|c| c.field.as_str()).collect();
        assert!(fields.contains(&"artifact_sha256"), "{fields:?}");
        assert!(fields.contains(&"generator_id"), "{fields:?}");

        registry
            .apply_human_override(
                &id,
                b"hand-edit".to_vec(),
                Principal::Agent("probe-agent".to_string()),
                Timestamp(20),
                "manual polish",
            )
            .unwrap();
        let human =
            provenance_from_derivative(&registry, &id, None, None).expect("derivative present");
        assert_eq!(
            human.effective_attribution,
            EffectiveAttribution::HumanEdited
        );
        assert_eq!(human.human_author.as_deref(), Some("agent:probe-agent"));
        assert!(human.receipt.is_none());
        assert!(
            human.notes.iter().any(|n| n.contains("human override")),
            "{:?}",
            human.notes
        );
    }
}
