//! Typed recipes and incremental derivatives (TASK-208, composable-studio C02).
//!
//! A *recipe* is a pure, typed function from versioned inputs (asset bytes
//! plus parameters) to a generated artifact. A *derivative* binds one
//! recipe to concrete input assets; this module owns the dependency graph
//! (derivative -> input assets), the content fingerprint that decides
//! staleness, candidate generation with atomic publication, and the human
//! override policy that protects hand edits from regeneration.
//!
//! The module deliberately reuses existing mechanisms instead of adding a
//! parallel tracker: fingerprints reuse the SHA-256 rule of
//! [`compute_fingerprint`](crate::texture_profile::compute_fingerprint)
//! (TASK-63/188 family), identities are the existing string-wrapped ids
//! ([`AssetId`]), override authorship is the typed
//! [`Principal`](crate::principal::Principal), timestamps are
//! [`Timestamp`](crate::time::Timestamp), and the optimistic-revision gate
//! mirrors `CompositionRegistry` (TASK-207, C01): a stale
//! `expected_revision` is rejected before anything mutates.
//!
//! ## Properties (acceptance)
//!
//! - Changing one source asset regenerates **only** the derivatives that
//!   declare it as input ([`RecipeRegistry::regenerate_affected`]); every
//!   other derivative keeps its published artifact and its recipe is not
//!   executed again.
//! - Raising a recipe's `algorithm_version` changes every bound
//!   derivative's fingerprint even when the inputs are byte-identical, so
//!   the cache invalidates on algorithm upgrades alone.
//! - Publication is atomic per derivative: the candidate is generated in
//!   full first and only then replaces the published revision. A failed
//!   generation records `last_error` and leaves the previously published
//!   content, fingerprint and revision byte-for-byte intact.
//! - A human override on a derivative wins over generation: regeneration
//!   refreshes the generated artifact underneath, but the effective
//!   content stays the override and its provenance (author, timestamp,
//!   reason) stays visible until explicitly cleared.
//! - Overrides record the fingerprint they were authored against
//!   (TASK-240): [`RecipeRegistry::override_compatibility`] judges them
//!   `Compatible` while their inputs are unchanged in the derivative's
//!   fingerprint scope and `Conflict` once those inputs move — visible
//!   via [`RecipeRegistry::conflicting_override_ids`], resolvable by
//!   clearing or by rebasing onto the new base, never by silently
//!   dropping the hand edit.
//!
//! ## Surface parity (honest scope)
//!
//! This slice is a pure core in `editor-model` with **no adapter wiring**:
//! GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode surfaces are NOT_RUN (not silently
//! passed). The existing native semantic service (TASK-191) is scene-only
//! over `FilesystemProjectStore` and exposes no asset/derivative seam, so
//! there is no honest low-cost surface to extend yet. All types are
//! serde-serializable, so adapters can carry them verbatim once a Studio
//! consumer (C09/C14/C16/C22/C24) wires recipes through the existing
//! command/store channels. The exercised consumer in this slice is the
//! texture-thumbnail recipe in `tests/recipes_derivatives.rs`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::ids::AssetId;
use crate::principal::Principal;
use crate::time::Timestamp;

// ─────────────────────────────────────────────────────────────────────────
// Identities
// ─────────────────────────────────────────────────────────────────────────

/// Opaque stable identifier of a recipe definition.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RecipeId(pub String);

impl RecipeId {
    /// Construct a new RecipeId from a string.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Borrow the inner string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for RecipeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Opaque stable identifier of a derivative binding.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DerivativeId(pub String);

impl DerivativeId {
    /// Construct a new DerivativeId from a string.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Borrow the inner string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for DerivativeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Recipe definitions and derivative bindings
// ─────────────────────────────────────────────────────────────────────────

/// A typed recipe: a pure function kind plus the algorithm version that
/// invalidates cached outputs when raised.
///
/// `params` are the recipe's *default* parameters (JSON). A derivative
/// binding may override them; a `null` binding `params` means "use the
/// recipe defaults", any other value (including `{}`) is the effective
/// parameter set and therefore part of the fingerprint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecipeDefinition {
    /// Stable identity of this recipe.
    pub id: RecipeId,
    /// Function kind dispatched by executors (e.g. `"texture.thumbnail"`).
    pub kind: String,
    /// Algorithm version. Raising it changes every bound derivative's
    /// fingerprint even with identical inputs, invalidating the cache.
    pub algorithm_version: u32,
    /// Default parameters (JSON); `null` when the recipe takes none.
    #[serde(default)]
    pub params: Value,
}

impl RecipeDefinition {
    /// A recipe definition with no default parameters.
    pub fn new(id: RecipeId, kind: impl Into<String>, algorithm_version: u32) -> Self {
        Self {
            id,
            kind: kind.into(),
            algorithm_version,
            params: Value::Null,
        }
    }

    /// Attach default parameters (JSON).
    pub fn with_params(mut self, params: Value) -> Self {
        self.params = params;
        self
    }
}

/// One bound derivative: a recipe applied to concrete input assets.
///
/// This binding is the edge set of the dependency graph: the derivative
/// depends on every asset in `input_asset_ids`, so changing one of those
/// assets (and only those) marks this derivative affected.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DerivativeBinding {
    /// Stable identity of this derivative.
    pub id: DerivativeId,
    /// Recipe this derivative is generated by.
    pub recipe_id: RecipeId,
    /// Input assets, in declared order (order is part of the fingerprint).
    pub input_asset_ids: Vec<AssetId>,
    /// Parameter override; `null` inherits the recipe defaults.
    #[serde(default)]
    pub params: Value,
}

/// The artifact published by a successful generation, with the provenance
/// needed to decide staleness later: the fingerprint of the inputs (plus
/// recipe version and parameters) that produced it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublishedDerivative {
    /// Generated artifact bytes.
    pub content: Vec<u8>,
    /// Fingerprint of recipe id + algorithm version + effective params +
    /// input asset ids/bytes at generation time (lowercase SHA-256 hex).
    pub fingerprint: String,
    /// Algorithm version that produced this artifact.
    pub algorithm_version: u32,
    /// Registry revision at publication.
    pub revision: u64,
    /// When this artifact was published.
    pub published_at: Timestamp,
}

/// A human edit applied over a generated derivative. It wins over the
/// generated artifact and survives regeneration until explicitly cleared;
/// its provenance is part of the record, never discarded silently.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HumanOverride {
    /// Hand-authored artifact bytes.
    pub content: Vec<u8>,
    /// Who made the edit (typed authorship, TASK-22 vocabulary).
    pub author: Principal,
    /// When the edit was made.
    pub at: Timestamp,
    /// Why the edit exists (reviewable provenance, may be empty).
    #[serde(default)]
    pub reason: String,
    /// Fingerprint of the derivative's inputs + recipe version +
    /// parameters at the moment this override was applied (TASK-240
    /// conflict detection): the base the hand edit was authored
    /// against. Empty in records written before base tracking
    /// existed (compatibility then reports
    /// [`OverrideCompatibility::UnknownBase`], never a guessed
    /// verdict). Updated by
    /// [`RecipeRegistry::rebase_human_override`] when the author
    /// re-accepts the override over newer inputs.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base_fingerprint: String,
}

/// Full record of one derivative: binding, last published artifact,
/// optional human override and the last generation failure (if any).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DerivativeRecord {
    /// The binding (recipe + input assets + params).
    pub binding: DerivativeBinding,
    /// Last successfully published artifact; `None` until first success.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published: Option<PublishedDerivative>,
    /// Active human override, if any. Wins over `published`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_override: Option<HumanOverride>,
    /// Message of the most recent failed generation. Cleared on the next
    /// successful publication. Never touches `published`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

/// Where the effective content of a derivative comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Provenance {
    /// Generated by a recipe run; carries its generation fingerprint.
    Generated {
        /// Fingerprint recorded at publication.
        fingerprint: String,
        /// Algorithm version that produced the artifact.
        algorithm_version: u32,
        /// Registry revision at publication.
        revision: u64,
    },
    /// Hand-authored override; carries full edit provenance.
    Human {
        /// Who made the edit.
        author: Principal,
        /// When the edit was made.
        at: Timestamp,
        /// Why the edit exists.
        reason: String,
    },
}

/// Whether an active human override is still compatible with the
/// derivative's current inputs (TASK-240). Compatibility is judged
/// against the derivative's own fingerprint scope: a derivative bound
/// to a geometry-only projection (see `crate::atlas` facets) reports
/// `Conflict` exactly when that projection moved, while an
/// appearance-only change leaves it `Compatible`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverrideCompatibility {
    /// No human override is active.
    NoOverride,
    /// Override present; its base fingerprint still equals the
    /// current fingerprint. The hand edit is preserved as effective
    /// content without any conflict.
    Compatible {
        /// Fingerprint the override was authored against.
        base_fingerprint: String,
    },
    /// Override present, but the inputs/version/parameters moved
    /// since it was authored. The override is never dropped
    /// silently: it stays effective (and visible) until the author
    /// clears it ([`RecipeRegistry::clear_human_override`]) or
    /// re-accepts it over the new base
    /// ([`RecipeRegistry::rebase_human_override`]).
    Conflict {
        /// Fingerprint the override was authored against.
        base_fingerprint: String,
        /// Fingerprint of the generation the inputs would produce now.
        current_fingerprint: String,
    },
    /// Override present but its base fingerprint is unknown (record
    /// predates base tracking, or inputs were unresolvable when the
    /// override was applied). No verdict is guessed.
    UnknownBase,
}

/// The content a consumer should actually use for a derivative: the human
/// override when present, otherwise the published generated artifact.
#[derive(Debug, Clone)]
pub struct EffectiveDerivative<'a> {
    /// Effective artifact bytes.
    pub content: &'a [u8],
    /// Provenance of those bytes.
    pub provenance: Provenance,
}

// ─────────────────────────────────────────────────────────────────────────
// Errors, executor trait and fingerprint
// ─────────────────────────────────────────────────────────────────────────

/// Errors returned by recipe/derivative registry operations.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum RecipeError {
    /// No recipe with this id is registered.
    #[error("recipe not found: {0}")]
    RecipeNotFound(RecipeId),
    /// A recipe with this id is already registered.
    #[error("duplicate recipe: {0}")]
    DuplicateRecipe(RecipeId),
    /// No derivative with this id is registered.
    #[error("derivative not found: {0}")]
    DerivativeNotFound(DerivativeId),
    /// A derivative with this id is already registered.
    #[error("duplicate derivative: {0}")]
    DuplicateDerivative(DerivativeId),
    /// A declared input asset has no bytes in the registry.
    #[error("missing input asset {asset:?} for derivative {derivative}")]
    MissingInput {
        /// Derivative that cannot be generated.
        derivative: DerivativeId,
        /// Input asset with no registered bytes.
        asset: AssetId,
    },
    /// The recipe executor failed. The previously published artifact (if
    /// any) is untouched; only `last_error` was recorded.
    #[error("generation failed for derivative {derivative}: {message}")]
    GenerationFailed {
        /// Derivative whose generation failed.
        derivative: DerivativeId,
        /// Executor-provided failure message.
        message: String,
    },
    /// Optimistic-concurrency rejection: nothing was mutated and the
    /// executor was never called.
    #[error("revision conflict: expected {expected}, actual {actual}")]
    RevisionConflict {
        /// Revision the caller expected.
        expected: u64,
        /// Revision the registry is actually at.
        actual: u64,
    },
    /// Malformed argument (empty input list, non-increasing version, ...).
    #[error("invalid recipe argument: {0}")]
    InvalidArgument(String),
}

/// Everything an executor needs to run one recipe generation: the bound
/// derivative, its recipe (kind + current algorithm version), the
/// effective parameters and the resolved input bytes in declared order.
#[derive(Debug, Clone)]
pub struct RecipeContext {
    /// Derivative being generated.
    pub derivative_id: DerivativeId,
    /// Recipe bound to the derivative.
    pub recipe_id: RecipeId,
    /// Recipe function kind (executor dispatch key).
    pub kind: String,
    /// Current algorithm version of the recipe.
    pub algorithm_version: u32,
    /// Effective parameters (binding override or recipe defaults).
    pub params: Value,
    /// Resolved inputs: `(asset_id, bytes)` in declared order.
    pub inputs: Vec<(AssetId, Vec<u8>)>,
}

/// Runs one typed recipe: a pure function from resolved inputs to artifact
/// bytes. Implementations live outside `editor-model` (Bevy/importer
/// adapters, tests); the registry owns staleness and publication policy.
pub trait RecipeExecutor {
    /// Generate the full candidate artifact, or explain the failure.
    /// Implementations must not mutate the registry; publication happens
    /// only after this returns `Ok`.
    fn generate(&self, ctx: &RecipeContext) -> Result<Vec<u8>, String>;
}

/// Fingerprint of one generation: SHA-256 (lowercase hex, same encoding as
/// [`compute_fingerprint`](crate::texture_profile::compute_fingerprint))
/// over a framed encoding of recipe id, algorithm version, effective
/// params (`params` serialized by `serde_json`; object keys are sorted, so
/// the encoding is canonical) and each input's asset id + length + bytes
/// in declared order.
///
/// Raising `algorithm_version` or changing any input byte therefore
/// changes the fingerprint even when everything else is identical — that
/// is the cache-invalidation rule. Exposed so consumers and tests can pin
/// fingerprints without going through a registry.
pub fn compute_recipe_fingerprint(
    recipe_id: &RecipeId,
    algorithm_version: u32,
    params: &Value,
    inputs: &[(AssetId, Vec<u8>)],
) -> String {
    fn frame(hasher: &mut Sha256, bytes: &[u8]) {
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    }
    let mut hasher = Sha256::new();
    frame(&mut hasher, recipe_id.as_str().as_bytes());
    frame(&mut hasher, &algorithm_version.to_le_bytes());
    let params_json = serde_json::to_string(params).unwrap_or_else(|_| "null".to_string());
    frame(&mut hasher, params_json.as_bytes());
    hasher.update((inputs.len() as u64).to_le_bytes());
    for (asset_id, bytes) in inputs {
        frame(&mut hasher, asset_id.as_str().as_bytes());
        frame(&mut hasher, bytes);
    }
    hex::encode(hasher.finalize())
}

// ─────────────────────────────────────────────────────────────────────────
// Registry: sources, recipes, derivatives, graph and publication
// ─────────────────────────────────────────────────────────────────────────

/// Outcome of one successful (or cache-hit) regeneration.
#[derive(Debug, Clone, PartialEq)]
pub struct PublishOutcome {
    /// Derivative that was regenerated.
    pub derivative: DerivativeId,
    /// Fingerprint of the published (or already-current) artifact.
    pub fingerprint: String,
    /// Algorithm version of the published artifact.
    pub algorithm_version: u32,
    /// Registry revision of the publication (unchanged on a cache hit).
    pub revision: u64,
    /// True when the published artifact was already fresh and the executor
    /// was not called at all.
    pub already_fresh: bool,
}

/// Per-derivative result of a batch regeneration: successes publish
/// atomically while failures keep their previous published artifact, so
/// one bad derivative never blocks or corrupts the others.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RegenerateReport {
    /// Derivatives whose candidate was published by this run.
    pub published: Vec<DerivativeId>,
    /// Derivatives that were already fresh (executor not called).
    pub fresh: Vec<DerivativeId>,
    /// `(derivative, executor message)` for failed generations; their
    /// previously published artifacts are intact.
    pub failures: Vec<(DerivativeId, String)>,
}

/// Registry of source asset bytes, recipe definitions and bound
/// derivatives, plus the asset -> derivative dependency graph derived
/// from the bindings.
///
/// `revision` counts published-state changes only (successful
/// publications, human override set/clear); recipe/source registration
/// does not move it. It is the token [`RecipeRegistry::regenerate`]
/// checks via `expected_revision`, mirroring `CompositionRegistry` (C01).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RecipeRegistry {
    sources: BTreeMap<AssetId, Vec<u8>>,
    recipes: BTreeMap<RecipeId, RecipeDefinition>,
    derivatives: BTreeMap<DerivativeId, DerivativeRecord>,
    revision: u64,
}

impl RecipeRegistry {
    /// Create an empty registry at revision 0.
    pub fn new() -> Self {
        Self::default()
    }

    /// Current published-state revision.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Register (or replace) the bytes of a source asset. Replacing bytes
    /// is how an upstream edit arrives: every derivative declaring this
    /// asset as input becomes stale (its fingerprint no longer matches).
    pub fn set_source(&mut self, asset: AssetId, bytes: Vec<u8>) {
        self.sources.insert(asset, bytes);
    }

    /// Bytes currently registered for `asset`, if any.
    pub fn source(&self, asset: &AssetId) -> Option<&[u8]> {
        self.sources.get(asset).map(Vec::as_slice)
    }

    /// Register a recipe definition. Fails on duplicate id.
    pub fn register_recipe(&mut self, def: RecipeDefinition) -> Result<(), RecipeError> {
        if self.recipes.contains_key(&def.id) {
            return Err(RecipeError::DuplicateRecipe(def.id.clone()));
        }
        self.recipes.insert(def.id.clone(), def);
        Ok(())
    }

    /// Recipe definition by id, if registered.
    pub fn recipe(&self, id: &RecipeId) -> Option<&RecipeDefinition> {
        self.recipes.get(id)
    }

    /// Raise a recipe's algorithm version. This is the cache-invalidation
    /// event: all bound derivatives become stale even though no input
    /// changed, because the version is part of their fingerprint.
    /// `new_version` must be strictly greater than the current one.
    pub fn bump_recipe_algorithm_version(
        &mut self,
        id: &RecipeId,
        new_version: u32,
    ) -> Result<(), RecipeError> {
        let def = self
            .recipes
            .get_mut(id)
            .ok_or_else(|| RecipeError::RecipeNotFound(id.clone()))?;
        if new_version <= def.algorithm_version {
            return Err(RecipeError::InvalidArgument(format!(
                "algorithm version {new_version} must exceed current {} for recipe {id}",
                def.algorithm_version
            )));
        }
        def.algorithm_version = new_version;
        Ok(())
    }

    /// Bind a derivative. The recipe must already be registered and the
    /// binding must declare at least one input asset. Input assets need
    /// not have bytes yet; generation reports them as missing inputs.
    pub fn register_derivative(&mut self, binding: DerivativeBinding) -> Result<(), RecipeError> {
        if !self.recipes.contains_key(&binding.recipe_id) {
            return Err(RecipeError::RecipeNotFound(binding.recipe_id.clone()));
        }
        if self.derivatives.contains_key(&binding.id) {
            return Err(RecipeError::DuplicateDerivative(binding.id.clone()));
        }
        if binding.input_asset_ids.is_empty() {
            return Err(RecipeError::InvalidArgument(format!(
                "derivative {} must declare at least one input asset",
                binding.id
            )));
        }
        let id = binding.id.clone();
        self.derivatives.insert(
            id,
            DerivativeRecord {
                binding,
                published: None,
                human_override: None,
                last_error: None,
            },
        );
        Ok(())
    }

    /// Full record of a derivative, if registered.
    pub fn derivative(&self, id: &DerivativeId) -> Option<&DerivativeRecord> {
        self.derivatives.get(id)
    }

    /// All registered derivative ids, in key order.
    pub fn derivative_ids(&self) -> Vec<DerivativeId> {
        self.derivatives.keys().cloned().collect()
    }

    fn effective_params(&self, record: &DerivativeRecord) -> Value {
        if record.binding.params.is_null() {
            self.recipes
                .get(&record.binding.recipe_id)
                .map(|def| def.params.clone())
                .unwrap_or(Value::Null)
        } else {
            record.binding.params.clone()
        }
    }

    fn resolve_inputs(
        &self,
        record: &DerivativeRecord,
    ) -> Result<Vec<(AssetId, Vec<u8>)>, RecipeError> {
        let mut inputs = Vec::with_capacity(record.binding.input_asset_ids.len());
        for asset in &record.binding.input_asset_ids {
            let bytes = self
                .sources
                .get(asset)
                .ok_or_else(|| RecipeError::MissingInput {
                    derivative: record.binding.id.clone(),
                    asset: asset.clone(),
                })?;
            inputs.push((asset.clone(), bytes.clone()));
        }
        Ok(inputs)
    }

    /// Fingerprint a generation of `id` would produce *now* (current
    /// recipe version, effective params and registered source bytes).
    pub fn current_fingerprint(&self, id: &DerivativeId) -> Result<String, RecipeError> {
        let record = self
            .derivatives
            .get(id)
            .ok_or_else(|| RecipeError::DerivativeNotFound(id.clone()))?;
        let def = self
            .recipes
            .get(&record.binding.recipe_id)
            .ok_or_else(|| RecipeError::RecipeNotFound(record.binding.recipe_id.clone()))?;
        let inputs = self.resolve_inputs(record)?;
        Ok(compute_recipe_fingerprint(
            &record.binding.recipe_id,
            def.algorithm_version,
            &self.effective_params(record),
            &inputs,
        ))
    }

    /// True when `id` has no published artifact, or its published
    /// fingerprint/version no longer matches the current one, or an input
    /// asset is missing. Unknown ids are not stale (they do not exist);
    /// callers can check [`RecipeRegistry::derivative`] for existence.
    pub fn is_stale(&self, id: &DerivativeId) -> bool {
        let Some(record) = self.derivatives.get(id) else {
            return false;
        };
        let Some(published) = &record.published else {
            return true;
        };
        let def = match self.recipes.get(&record.binding.recipe_id) {
            Some(def) => def,
            None => return true,
        };
        if published.algorithm_version != def.algorithm_version {
            return true;
        }
        match self.current_fingerprint(id) {
            Ok(current) => current != published.fingerprint,
            Err(_) => true,
        }
    }

    /// Derivatives that are currently stale, in key order.
    pub fn stale_derivative_ids(&self) -> Vec<DerivativeId> {
        self.derivatives
            .keys()
            .filter(|id| self.is_stale(id))
            .cloned()
            .collect()
    }

    /// The dependency graph lookup: derivatives (in key order) that
    /// declare any of `changed` assets as input. This is the exact set a
    /// source change can affect; nothing outside it is regenerated.
    pub fn affected_by(&self, changed: &[AssetId]) -> Vec<DerivativeId> {
        self.derivatives
            .values()
            .filter(|record| {
                record
                    .binding
                    .input_asset_ids
                    .iter()
                    .any(|asset| changed.contains(asset))
            })
            .map(|record| record.binding.id.clone())
            .collect()
    }

    /// Generate the candidate for `id` in full and publish it atomically.
    ///
    /// Order of guarantees:
    /// 1. `expected_revision`, when given, is checked first; a conflict
    ///    mutates nothing and never calls the executor.
    /// 2. Inputs are resolved and fingerprinted; an already-fresh
    ///    derivative returns `already_fresh: true` without calling the
    ///    executor (cache hit).
    /// 3. The executor builds the complete candidate outside any mutation.
    ///    On failure only `last_error` is recorded — the previously
    ///    published artifact, its fingerprint and the registry revision
    ///    stay exactly as they were.
    /// 4. On success the candidate replaces the published artifact in one
    ///    step, the revision moves once, and a human override (if any) is
    ///    left untouched: it keeps winning as effective content.
    pub fn regenerate(
        &mut self,
        id: &DerivativeId,
        executor: &dyn RecipeExecutor,
        expected_revision: Option<u64>,
        published_at: Timestamp,
    ) -> Result<PublishOutcome, RecipeError> {
        if let Some(expected) = expected_revision {
            if expected != self.revision {
                return Err(RecipeError::RevisionConflict {
                    expected,
                    actual: self.revision,
                });
            }
        }
        let record = self
            .derivatives
            .get(id)
            .ok_or_else(|| RecipeError::DerivativeNotFound(id.clone()))?;
        let def = self
            .recipes
            .get(&record.binding.recipe_id)
            .ok_or_else(|| RecipeError::RecipeNotFound(record.binding.recipe_id.clone()))?
            .clone();
        let inputs = self.resolve_inputs(record)?;
        let params = self.effective_params(record);
        let fingerprint = compute_recipe_fingerprint(
            &record.binding.recipe_id,
            def.algorithm_version,
            &params,
            &inputs,
        );

        if let Some(published) = &record.published {
            if published.fingerprint == fingerprint
                && published.algorithm_version == def.algorithm_version
            {
                return Ok(PublishOutcome {
                    derivative: id.clone(),
                    fingerprint,
                    algorithm_version: def.algorithm_version,
                    revision: published.revision,
                    already_fresh: true,
                });
            }
        }

        let ctx = RecipeContext {
            derivative_id: id.clone(),
            recipe_id: record.binding.recipe_id.clone(),
            kind: def.kind.clone(),
            algorithm_version: def.algorithm_version,
            params,
            inputs,
        };
        // Candidate is built completely before any mutation: a failure
        // here records `last_error` only and preserves the published
        // artifact, its fingerprint and the registry revision.
        let candidate = match executor.generate(&ctx) {
            Ok(bytes) => bytes,
            Err(message) => {
                if let Some(record) = self.derivatives.get_mut(id) {
                    record.last_error = Some(message.clone());
                }
                return Err(RecipeError::GenerationFailed {
                    derivative: id.clone(),
                    message,
                });
            }
        };

        self.revision += 1;
        let revision = self.revision;
        if let Some(record) = self.derivatives.get_mut(id) {
            record.published = Some(PublishedDerivative {
                content: candidate,
                fingerprint: fingerprint.clone(),
                algorithm_version: def.algorithm_version,
                revision,
                published_at,
            });
            record.last_error = None;
        }
        Ok(PublishOutcome {
            derivative: id.clone(),
            fingerprint,
            algorithm_version: def.algorithm_version,
            revision,
            already_fresh: false,
        })
    }

    /// Regenerate exactly the derivatives affected by `changed` assets
    /// (the dependency-graph lookup). Derivatives outside that set are
    /// never handed to the executor. Per-derivative atomicity: a failure
    /// is reported in [`RegenerateReport::failures`] with its previous
    /// published artifact intact, and does not stop the other derivatives.
    pub fn regenerate_affected(
        &mut self,
        changed: &[AssetId],
        executor: &dyn RecipeExecutor,
        published_at: Timestamp,
    ) -> RegenerateReport {
        let targets = self.affected_by(changed);
        self.regenerate_batch(&targets, executor, published_at)
    }

    /// Regenerate every currently stale derivative (never published,
    /// input-changed, or invalidated by an algorithm-version bump).
    pub fn regenerate_stale(
        &mut self,
        executor: &dyn RecipeExecutor,
        published_at: Timestamp,
    ) -> RegenerateReport {
        let targets = self.stale_derivative_ids();
        self.regenerate_batch(&targets, executor, published_at)
    }

    fn regenerate_batch(
        &mut self,
        targets: &[DerivativeId],
        executor: &dyn RecipeExecutor,
        published_at: Timestamp,
    ) -> RegenerateReport {
        let mut report = RegenerateReport::default();
        for id in targets {
            match self.regenerate(id, executor, None, published_at) {
                Ok(outcome) if outcome.already_fresh => report.fresh.push(id.clone()),
                Ok(_) => report.published.push(id.clone()),
                Err(RecipeError::GenerationFailed { message, .. }) => {
                    report.failures.push((id.clone(), message))
                }
                Err(RecipeError::MissingInput { asset, .. }) => report.failures.push((
                    id.clone(),
                    format!("missing input asset {}", asset.as_str()),
                )),
                Err(other) => report.failures.push((id.clone(), other.to_string())),
            }
        }
        report
    }

    /// Apply (or replace) a human override over a derivative. The
    /// override wins as effective content immediately and survives later
    /// regenerations; its provenance is stored verbatim. The current
    /// fingerprint is recorded as the override's base (TASK-240), so a
    /// later input/version/parameters change can be judged compatible
    /// or conflicting instead of silently absorbed. When the inputs
    /// are not resolvable right now the base stays empty and
    /// compatibility reports `UnknownBase`.
    pub fn apply_human_override(
        &mut self,
        id: &DerivativeId,
        content: Vec<u8>,
        author: Principal,
        at: Timestamp,
        reason: impl Into<String>,
    ) -> Result<(), RecipeError> {
        if !self.derivatives.contains_key(id) {
            return Err(RecipeError::DerivativeNotFound(id.clone()));
        }
        let base_fingerprint = self.current_fingerprint(id).unwrap_or_default();
        let record = self
            .derivatives
            .get_mut(id)
            .ok_or_else(|| RecipeError::DerivativeNotFound(id.clone()))?;
        record.human_override = Some(HumanOverride {
            content,
            author,
            at,
            reason: reason.into(),
            base_fingerprint,
        });
        self.revision += 1;
        Ok(())
    }

    /// Compatibility of `id`'s human override with its current inputs
    /// (TASK-240). Fails only for an unknown derivative. A derivative
    /// whose inputs cannot currently be fingerprinted (missing asset)
    /// reports the override's base as-is when it has one — missing
    /// inputs are a generation problem surfaced by staleness, not an
    /// override conflict — and `UnknownBase` when it does not.
    pub fn override_compatibility(
        &self,
        id: &DerivativeId,
    ) -> Result<OverrideCompatibility, RecipeError> {
        let record = self
            .derivatives
            .get(id)
            .ok_or_else(|| RecipeError::DerivativeNotFound(id.clone()))?;
        let Some(over) = &record.human_override else {
            return Ok(OverrideCompatibility::NoOverride);
        };
        if over.base_fingerprint.is_empty() {
            return Ok(OverrideCompatibility::UnknownBase);
        }
        match self.current_fingerprint(id) {
            Ok(current) if current == over.base_fingerprint => {
                Ok(OverrideCompatibility::Compatible {
                    base_fingerprint: over.base_fingerprint.clone(),
                })
            }
            Ok(current) => Ok(OverrideCompatibility::Conflict {
                base_fingerprint: over.base_fingerprint.clone(),
                current_fingerprint: current,
            }),
            Err(_) => Ok(OverrideCompatibility::Compatible {
                base_fingerprint: over.base_fingerprint.clone(),
            }),
        }
    }

    /// Derivatives whose human override conflicts with their current
    /// inputs, in key order (TASK-240 conflict sweep for UIs/CI).
    pub fn conflicting_override_ids(&self) -> Vec<DerivativeId> {
        self.derivatives
            .keys()
            .filter(|id| {
                matches!(
                    self.override_compatibility(id),
                    Ok(OverrideCompatibility::Conflict { .. })
                )
            })
            .cloned()
            .collect()
    }

    /// Re-accept an active human override over the derivative's
    /// current inputs (TASK-240 conflict resolution): the override
    /// content, author and reason are kept verbatim, the base becomes
    /// the current fingerprint and `at` moves to the rebase time.
    /// Returns the new base fingerprint. Fails when there is no
    /// override or the current inputs cannot be fingerprinted.
    pub fn rebase_human_override(
        &mut self,
        id: &DerivativeId,
        at: Timestamp,
    ) -> Result<String, RecipeError> {
        if !self.derivatives.contains_key(id) {
            return Err(RecipeError::DerivativeNotFound(id.clone()));
        }
        let record = self.derivatives.get(id).expect("checked above");
        if record.human_override.is_none() {
            return Err(RecipeError::InvalidArgument(format!(
                "derivative {id} has no human override to rebase"
            )));
        }
        let current = self.current_fingerprint(id).map_err(|e| {
            RecipeError::InvalidArgument(format!(
                "cannot rebase override on {id}: current inputs do not fingerprint ({e})"
            ))
        })?;
        let record = self.derivatives.get_mut(id).expect("checked above");
        let over = record.human_override.as_mut().expect("checked above");
        over.base_fingerprint = current.clone();
        over.at = at;
        self.revision += 1;
        Ok(current)
    }

    /// Remove the human override, returning it (with provenance) so the
    /// caller can archive why it existed. The generated artifact becomes
    /// effective again. Fails when there is no override to clear.
    pub fn clear_human_override(
        &mut self,
        id: &DerivativeId,
    ) -> Result<HumanOverride, RecipeError> {
        let record = self
            .derivatives
            .get_mut(id)
            .ok_or_else(|| RecipeError::DerivativeNotFound(id.clone()))?;
        let removed = record.human_override.take().ok_or_else(|| {
            RecipeError::InvalidArgument(format!("derivative {id} has no human override to clear"))
        })?;
        self.revision += 1;
        Ok(removed)
    }

    /// Effective content and provenance: human override first, published
    /// generated artifact second, `None` when neither exists yet.
    pub fn effective(&self, id: &DerivativeId) -> Option<EffectiveDerivative<'_>> {
        let record = self.derivatives.get(id)?;
        if let Some(over) = &record.human_override {
            return Some(EffectiveDerivative {
                content: &over.content,
                provenance: Provenance::Human {
                    author: over.author.clone(),
                    at: over.at,
                    reason: over.reason.clone(),
                },
            });
        }
        record
            .published
            .as_ref()
            .map(|published| EffectiveDerivative {
                content: &published.content,
                provenance: Provenance::Generated {
                    fingerprint: published.fingerprint.clone(),
                    algorithm_version: published.algorithm_version,
                    revision: published.revision,
                },
            })
    }

    /// Provenance of the effective content, if the derivative has any.
    pub fn provenance(&self, id: &DerivativeId) -> Option<Provenance> {
        self.effective(id).map(|eff| eff.provenance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs() -> Vec<(AssetId, Vec<u8>)> {
        vec![(AssetId::new("hero.png"), b"pixels-v1".to_vec())]
    }

    #[test]
    fn fingerprint_is_deterministic_and_version_sensitive() {
        let recipe = RecipeId::new("texture.thumbnail");
        let a = compute_recipe_fingerprint(&recipe, 1, &Value::Null, &inputs());
        let b = compute_recipe_fingerprint(&recipe, 1, &Value::Null, &inputs());
        assert_eq!(a, b, "same inputs must fingerprint identically");
        let bumped = compute_recipe_fingerprint(&recipe, 2, &Value::Null, &inputs());
        assert_ne!(a, bumped, "algorithm version is part of the fingerprint");
    }

    #[test]
    fn fingerprint_is_input_and_param_sensitive() {
        let recipe = RecipeId::new("texture.thumbnail");
        let base = compute_recipe_fingerprint(&recipe, 1, &Value::Null, &inputs());
        let changed_input = compute_recipe_fingerprint(
            &recipe,
            1,
            &Value::Null,
            &[(AssetId::new("hero.png"), b"pixels-v2".to_vec())],
        );
        assert_ne!(base, changed_input);
        let changed_params =
            compute_recipe_fingerprint(&recipe, 1, &serde_json::json!({"max_px": 64}), &inputs());
        assert_ne!(base, changed_params);
        // Object key order must not matter (canonical serde_json encoding).
        let reordered = compute_recipe_fingerprint(
            &recipe,
            1,
            &serde_json::json!({"max_px": 64, "filter": "nearest"}),
            &inputs(),
        );
        let straight = compute_recipe_fingerprint(
            &recipe,
            1,
            &serde_json::json!({"filter": "nearest", "max_px": 64}),
            &inputs(),
        );
        assert_eq!(reordered, straight);
    }

    #[test]
    fn registry_serde_round_trip_preserves_published_and_override() {
        let mut reg = RecipeRegistry::new();
        let recipe_id = RecipeId::new("texture.thumbnail");
        reg.register_recipe(RecipeDefinition::new(
            recipe_id.clone(),
            "texture.thumbnail",
            1,
        ))
        .unwrap();
        reg.set_source(AssetId::new("hero.png"), b"pixels".to_vec());
        let deriv = DerivativeId::new("hero-thumb");
        reg.register_derivative(DerivativeBinding {
            id: deriv.clone(),
            recipe_id,
            input_asset_ids: vec![AssetId::new("hero.png")],
            params: Value::Null,
        })
        .unwrap();
        struct Echo;
        impl RecipeExecutor for Echo {
            fn generate(&self, _ctx: &RecipeContext) -> Result<Vec<u8>, String> {
                Ok(b"generated".to_vec())
            }
        }
        reg.regenerate(&deriv, &Echo, None, Timestamp(10)).unwrap();
        reg.apply_human_override(
            &deriv,
            b"hand".to_vec(),
            Principal::User,
            Timestamp(20),
            "fix seam",
        )
        .unwrap();
        let json = serde_json::to_string(&reg).unwrap();
        let parsed: RecipeRegistry = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, reg);
        assert_eq!(
            parsed
                .derivative(&deriv)
                .unwrap()
                .published
                .as_ref()
                .unwrap()
                .content,
            b"generated".to_vec()
        );
        assert_eq!(
            parsed.provenance(&deriv),
            Some(Provenance::Human {
                author: Principal::User,
                at: Timestamp(20),
                reason: "fix seam".to_string(),
            })
        );
        // The override recorded the fingerprint it was authored
        // against (TASK-240), and it round-trips.
        let over = parsed.derivative(&deriv).unwrap().human_override.clone().unwrap();
        assert!(!over.base_fingerprint.is_empty());
        assert_eq!(
            parsed.override_compatibility(&deriv).unwrap(),
            OverrideCompatibility::Compatible {
                base_fingerprint: over.base_fingerprint,
            }
        );
    }

    #[test]
    fn override_without_resolvable_inputs_reports_unknown_base() {
        // Binding registered before its source bytes exist: applying
        // an override now cannot fingerprint a base, so compatibility
        // must say UnknownBase instead of guessing (TASK-240).
        let mut reg = RecipeRegistry::new();
        let recipe_id = RecipeId::new("texture.thumbnail");
        reg.register_recipe(RecipeDefinition::new(
            recipe_id.clone(),
            "texture.thumbnail",
            1,
        ))
        .unwrap();
        let deriv = DerivativeId::new("orphan-thumb");
        reg.register_derivative(DerivativeBinding {
            id: deriv.clone(),
            recipe_id,
            input_asset_ids: vec![AssetId::new("missing.png")],
            params: Value::Null,
        })
        .unwrap();
        reg.apply_human_override(
            &deriv,
            b"hand".to_vec(),
            Principal::User,
            Timestamp(30),
            "authored before source arrived",
        )
        .unwrap();
        assert_eq!(
            reg.override_compatibility(&deriv).unwrap(),
            OverrideCompatibility::UnknownBase
        );
        assert!(reg.conflicting_override_ids().is_empty());
        // Rebasing is impossible until the inputs resolve.
        assert!(reg.rebase_human_override(&deriv, Timestamp(40)).is_err());
    }
}
