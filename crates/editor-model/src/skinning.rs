//! Mesh skinning 2D (TASK-213, composable-studio C07).
//!
//! Weighted deformation over the C03 triangle mesh
//! ([`MeshGeometry`](crate::geometry::MeshGeometry)) and the C04 rig
//! ([`Skeleton`](crate::rig::Skeleton) +
//! [`evaluate_fk`](crate::rig::evaluate_fk)): where C06 anchored every
//! attachment rigidly to ONE bone, a skinned vertex here blends the
//! world affines of several bones by per-vertex weights (linear blend
//! skinning, LBS). Triangulation is C03's and is not redone; FK is
//! C04's and is not redone; this module is the weights layer on top.
//!
//! ## Model
//!
//! - [`BoneWeight`]: one influence (bone [`StableId`] + weight).
//! - [`VertexWeights`]: the influence list of one vertex, at most
//!   [`MAX_INFLUENCES_PER_VERTEX`] entries, weights finite, `>= 0` and
//!   normalized (sum 1 within [`WEIGHT_SUM_TOLERANCE`]). Normalization
//!   is explicit at capture time ([`VertexWeights::normalized`]):
//!   the model only ever stores normalized weights, never silently
//!   renormalized ones.
//! - [`SkinnedMesh`]: bind-pose [`MeshGeometry`] (rig-space vertices,
//!   exactly the C03 output) plus one [`VertexWeights`] per vertex.
//!   Vertex order is mesh order; weights `i` describe vertex `i`.
//!
//! ## Deformation: one pure function, every profile
//!
//! [`deform_mesh`] computes per-bone skin matrices
//! `Skin(b) = World(pose, b) ∘ BindInverse(b)` from C04 FK (rest =
//! bind) and blends: `v' = Σᵢ wᵢ · Skin(bᵢ) · v`, full affines
//! composed with C03 [`Affine2D`] — the C06 absorbed-shear decision
//! applies verbatim (a vertex weighted to a bone under a
//! non-uniformly scaled ancestor shears exactly like the bone's own
//! geometry does; nothing is re-projected to TRS). With no pose the
//! deformation is the identity map and the bind vertices are returned
//! **verbatim** (bit-exact, not ≈): [`deform_mesh`] special-cases
//! `pose: None` to the mesh clone so "rest = original mesh" holds
//! exactly instead of up to compose/inverse rounding. A pose that
//! happens to equal rest goes through the matrix path and lands
//! within float composition error of the bind vertices (declared
//! tolerance in tests). Indices are never touched by deformation.
//!
//! ## Auto-weight (initial paint only)
//!
//! [`auto_weights`] seeds weights by inverse distance to bone
//! segments in bind pose (`1 / (d + `[`AUTO_WEIGHT_EPSILON`]`)`),
//! top-[`MAX_INFLUENCES_PER_VERTEX`] kept, then normalized. A bone's
//! segment runs from its pivot joint to its first child's joint
//! (authoring order), or [`AUTO_WEIGHT_FALLBACK_BONE_LENGTH`] rig
//! units along the bone's local +x for leaf bones. Declared limits:
//! this is a seeding heuristic, **not** harmonic diffusion and not a
//! heat cage — falloff is sharp near joints (a vertex exactly on a
//! shared joint blends its two bones ~50/50), and production quality
//! still needs manual painting through the weight commands.
//!
//! ## Editing weights: commands, revision, undo (C01 pattern)
//!
//! [`SkinningRegistry`] holds one [`SkinnedMesh`] plus a revision
//! counter (one step per applied top-level command, mirroring
//! `CompositionRegistry`). [`SkinningCommand`]s
//! ([`SkinningCommand::SetVertexWeights`],
//! [`SkinningCommand::AddInfluence`],
//! [`SkinningCommand::RemoveInfluence`],
//! [`SkinningCommand::NormalizeVertexWeights`], batches) mutate weights
//! only — the bind mesh and vertex count are immutable here (moving
//! vertices is out of this slice). `SetVertexWeights` carries already
//! normalized [`VertexWeights`] (capture via
//! [`VertexWeights::normalized`]); add/remove/normalize renormalize
//! the affected vertex at apply time. Every command may carry
//! `expected_revision`; a mismatch is rejected with
//! [`SkinningError::RevisionConflict`] and nothing changes. The
//! skeleton is passed to apply calls (the `validate_against` idiom)
//! because bone existence can only be checked against a skeleton —
//! the one deliberate adaptation of the C01 log signatures.
//! [`SkinningLog`] is the cursor undo/redo history over captured
//! mechanical inverses ([`apply_skinning_command`]): undo restores
//! the previous weights **exactly** (stored values are applied
//! verbatim, never re-normalized — re-normalizing an inverse would
//! drift by float rounding each cycle). Inverses restore exact prior
//! states reachable through commands; undoing the very first edit of
//! a hand-built, never-validated registry entry can fail loudly if
//! that entry was itself invalid (documented, cursor untouched).
//!
//! ## Format and surface parity
//!
//! [`SkinnedMesh`] / [`SkinningCommand`] are serde-serializable under
//! [`SKINNING_FORMAT_VERSION`] (roundtrip fixture-tested). No
//! GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode op is wired in this slice —
//! those surfaces are **NOT_RUN** (declared, not silently passed):
//! the human Studio is C12/TASK-218. The Bevy seam
//! (`editor-bevy::skinning`) is the CPU preview consumer; a GPU
//! skinned `Material2d` pipeline does not exist in this repo (no
//! stencil/skinning shader is registered — see `editor-bevy::slots`
//! for the same clipping constraint), so CPU/GPU comparison is
//! **NOT_RUN** with that exact reason until C12's pipeline lands.
//! Vertex-position editing (mesh edit) is likewise NOT_RUN: the
//! acceptance criteria ask for weight editing with undo, and moving
//! bind vertices through commands is a Studio (C12) authoring surface.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::document::Vec2;
use crate::geometry::{Affine2D, GeometryError, MeshGeometry};
use crate::ids::StableId;
use crate::rig::{Pose, RigError, Skeleton, evaluate_fk, evaluate_fk_with_root};

/// Current serialized format version for [`SkinnedMesh`]. Bump only
/// on a breaking shape change; [`SkinnedMesh::validate_against`]
/// rejects any other version explicitly.
pub const SKINNING_FORMAT_VERSION: u32 = 1;

fn default_format_version() -> u32 {
    SKINNING_FORMAT_VERSION
}

/// Maximum influences kept per vertex. Four matches the classic
/// GPU vertex-blend budget and bounds deformation cost; auto-weight
/// keeps the four strongest influences and editing beyond the cap
/// is rejected loudly instead of silently pruned.
pub const MAX_INFLUENCES_PER_VERTEX: usize = 4;

/// Tolerance for the stored-weight sum: normalized weights must sum
/// to 1 within this band (capture normalization lands ~1e-7; the
/// band absorbs hand-authored literals like `0.1 + 0.2 + 0.7`).
pub const WEIGHT_SUM_TOLERANCE: f32 = 1e-4;

/// Epsilon (rig units) inside the auto-weight inverse distance, so a
/// vertex exactly on a segment gets a large-but-finite pull instead
/// of a division by zero. Declared, not tuned per mesh.
pub const AUTO_WEIGHT_EPSILON: f32 = 1e-3;

/// Leaf-bone segment length (rig units along the bone's local +x,
/// from its pivot) used only by [`auto_weights`] when a bone has no
/// child joint to aim at. Internal bones use their first child's
/// joint exactly, so this only seeds paint near leaf tips.
pub const AUTO_WEIGHT_FALLBACK_BONE_LENGTH: f32 = 10.0;

/// Errors from skinning construction, validation, deformation,
/// auto-weighting and weight editing. Every variant is loud:
/// malformed weights, dangling bones and revision conflicts fail
/// instead of being clamped, pruned or guessed at.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum SkinningError {
    /// The skeleton/pose failed C04 validation (via FK).
    #[error("rig error: {0}")]
    Rig(#[from] RigError),
    /// A bind affine had no inverse (singular skin matrix).
    #[error("geometry error: {0}")]
    Geometry(#[from] GeometryError),
    /// The skinned mesh declares a format version this build rejects.
    #[error("unsupported skinning format version: {0} (expected {SKINNING_FORMAT_VERSION})")]
    UnsupportedVersion(u32),
    /// Malformed command shape, empty skeleton for auto-weight, or
    /// an undo/redo with nothing to undo/redo.
    #[error("invalid skinning argument: {0}")]
    InvalidArgument(String),
    /// Optimistic-concurrency rejection: the command expected a
    /// different registry revision. Nothing was mutated.
    #[error("revision conflict: expected {expected}, actual {actual}")]
    RevisionConflict {
        /// Revision the command was issued against.
        expected: u64,
        /// Revision the registry is actually at.
        actual: u64,
    },
    /// A command (or lookup) named a vertex the bind mesh does not have.
    #[error("vertex {vertex} out of range (vertex count {vertex_count})")]
    VertexOutOfRange {
        /// Offending vertex index.
        vertex: usize,
        /// Bind vertex count at rejection time.
        vertex_count: usize,
    },
    /// The weights vector length differs from the bind vertex count.
    #[error("weights count {actual} does not match vertex count {expected}")]
    WeightCountMismatch {
        /// Bind vertex count.
        expected: usize,
        /// Weights supplied.
        actual: usize,
    },
    /// A vertex carries no influences at all.
    #[error("vertex {vertex} has no bone influences")]
    EmptyInfluences {
        /// Vertex carrying the empty list.
        vertex: usize,
    },
    /// A vertex carries more than [`MAX_INFLUENCES_PER_VERTEX`].
    #[error("vertex {vertex} has {count} influences (max {MAX_INFLUENCES_PER_VERTEX})")]
    TooManyInfluences {
        /// Vertex over the cap.
        vertex: usize,
        /// Influence count supplied.
        count: usize,
    },
    /// The same bone appears twice in one vertex's influences.
    #[error("vertex {vertex} lists bone {bone} twice")]
    DuplicateInfluence {
        /// Vertex carrying the duplicate.
        vertex: usize,
        /// Duplicated bone.
        bone: StableId,
    },
    /// An influence names a bone the skeleton does not carry.
    #[error("vertex {vertex} is weighted to unknown bone {bone}")]
    UnknownBone {
        /// Vertex carrying the dangling influence.
        vertex: usize,
        /// The missing bone id.
        bone: StableId,
    },
    /// A weight is NaN/infinite/negative, or a raw list sums to zero
    /// (nothing to normalize).
    #[error("invalid weight at vertex {vertex} (bone {bone:?}): {detail}")]
    InvalidWeight {
        /// Vertex carrying the bad weight.
        vertex: usize,
        /// Bone carrying it, when known.
        bone: Option<StableId>,
        /// Human-readable detail.
        detail: String,
    },
    /// Stored weights do not sum to 1 (within tolerance): capture
    /// normalization was skipped. See [`VertexWeights::normalized`].
    #[error("vertex {vertex} weights sum to {sum}, not 1")]
    WeightSumNotNormalized {
        /// Vertex whose weights are unnormalized.
        vertex: usize,
        /// Actual sum.
        sum: f32,
    },
    /// `RemoveInfluence` named a bone the vertex is not weighted to.
    #[error("vertex {vertex} has no influence from bone {bone}")]
    BoneNotInfluencing {
        /// Vertex addressed.
        vertex: usize,
        /// Bone absent from its influences.
        bone: StableId,
    },
    /// Deformation overflowed to a non-finite vertex (extreme pose
    /// scales): reported loudly instead of emitting NaN geometry.
    #[error("deformed vertex {vertex} is not finite")]
    NonFiniteResult {
        /// Vertex that overflowed.
        vertex: usize,
    },
}

// ─────────────────────────────────────────────────────────────────────────
// Weights: one vertex's influences
// ─────────────────────────────────────────────────────────────────────────

/// One bone influence on a vertex: the bone and its (normalized)
/// share of the vertex. Stored weights are always the normalized
/// share — see [`VertexWeights::normalized`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoneWeight {
    /// Bone this influence pulls toward (must exist in the skeleton).
    pub bone: StableId,
    /// Normalized weight (finite, `>= 0`; per-vertex sum is 1).
    pub weight: f32,
}

impl BoneWeight {
    /// An influence of `bone` with the given (raw or normalized)
    /// weight. Raw lists are normalized by
    /// [`VertexWeights::normalized`]; literals stored directly in a
    /// [`VertexWeights`] must already be normalized shares.
    pub fn new(bone: StableId, weight: f32) -> Self {
        Self { bone, weight }
    }
}

/// The influence list of one bind vertex: 1..
/// [`MAX_INFLUENCES_PER_VERTEX`] entries, no bone repeated, weights
/// finite, non-negative and summing to 1 (within
/// [`WEIGHT_SUM_TOLERANCE`]). Build via
/// [`VertexWeights::normalized`] (raw capture) or
/// [`VertexWeights::rigid`] (single bone); literals are validated at
/// every gate (deform, auto-weight output, command apply).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VertexWeights {
    /// Influences, sorted by bone id when built through
    /// [`VertexWeights::normalized`] (canonical order, so stored
    /// lists compare equal regardless of capture order).
    pub influences: Vec<BoneWeight>,
}

impl VertexWeights {
    /// A single-bone (rigid) influence list: this bone at weight 1.
    pub fn rigid(bone: StableId) -> Self {
        Self {
            influences: vec![BoneWeight::new(bone, 1.0)],
        }
    }

    /// Capture raw influences as stored weights: validates the raw
    /// list (non-empty, within the cap, finite non-negative weights,
    /// no repeated bone, positive sum), divides every weight by the
    /// sum, and sorts by bone id. `vertex` identifies the owner in
    /// errors. Bone existence is not checked here (no skeleton in
    /// scope) — [`VertexWeights::validate`] / deform / command apply
    /// check it against the skeleton.
    pub fn normalized(vertex: usize, raw: Vec<BoneWeight>) -> Result<Self, SkinningError> {
        let sum = validate_influences(vertex, &raw, None, false)?;
        let influences = raw
            .into_iter()
            .map(|b| BoneWeight::new(b.bone, b.weight / sum))
            .collect::<Vec<_>>();
        let mut influences = influences;
        influences.sort_by(|a, b| a.bone.cmp(&b.bone));
        Ok(Self { influences })
    }

    /// Sum of the stored weights (≈ 1 for validated lists).
    pub fn sum(&self) -> f32 {
        self.influences.iter().map(|b| b.weight).sum()
    }

    /// Stored weight of `bone` on this vertex, if influenced.
    pub fn weight_of(&self, bone: &StableId) -> Option<f32> {
        self.influences
            .iter()
            .find(|b| &b.bone == bone)
            .map(|b| b.weight)
    }

    /// Validate stored weights against a skeleton's bone set:
    /// counts, finite non-negative weights, no repeated bone, every
    /// bone known, and sum ≈ 1. The gate deform and command apply run.
    pub fn validate(&self, vertex: usize, bones: &BTreeSet<StableId>) -> Result<(), SkinningError> {
        validate_influences(vertex, &self.influences, Some(bones), true)?;
        Ok(())
    }
}

/// Shared influence-list gate. `require_normalized` additionally
/// demands sum ≈ 1 (stored form); capture-time calls pass `false`
/// and normalize instead. Returns the raw sum.
fn validate_influences(
    vertex: usize,
    influences: &[BoneWeight],
    bones: Option<&BTreeSet<StableId>>,
    require_normalized: bool,
) -> Result<f32, SkinningError> {
    if influences.is_empty() {
        return Err(SkinningError::EmptyInfluences { vertex });
    }
    if influences.len() > MAX_INFLUENCES_PER_VERTEX {
        return Err(SkinningError::TooManyInfluences {
            vertex,
            count: influences.len(),
        });
    }
    let mut seen: BTreeSet<&StableId> = BTreeSet::new();
    let mut sum = 0.0f32;
    for influence in influences {
        let w = influence.weight;
        if !w.is_finite() || w < 0.0 {
            return Err(SkinningError::InvalidWeight {
                vertex,
                bone: Some(influence.bone.clone()),
                detail: format!("weight {w} must be finite and >= 0"),
            });
        }
        if !seen.insert(&influence.bone) {
            return Err(SkinningError::DuplicateInfluence {
                vertex,
                bone: influence.bone.clone(),
            });
        }
        if let Some(bones) = bones {
            if !bones.contains(&influence.bone) {
                return Err(SkinningError::UnknownBone {
                    vertex,
                    bone: influence.bone.clone(),
                });
            }
        }
        sum += w;
    }
    if !sum.is_finite() || sum <= 0.0 {
        return Err(SkinningError::InvalidWeight {
            vertex,
            bone: None,
            detail: format!("weights sum to {sum}; nothing to normalize"),
        });
    }
    if require_normalized && (sum - 1.0).abs() > WEIGHT_SUM_TOLERANCE {
        return Err(SkinningError::WeightSumNotNormalized { vertex, sum });
    }
    Ok(sum)
}

// ─────────────────────────────────────────────────────────────────────────
// The skinned mesh: bind geometry + per-vertex weights
// ─────────────────────────────────────────────────────────────────────────

/// A bind-pose mesh plus its per-vertex skin weights: the thing
/// [`deform_mesh`] deforms and [`SkinningRegistry`] edits weights on.
/// `mesh` vertices are rig-space bind positions (the C03
/// triangulation output, unmodified); `weights[i]` describes vertex
/// `i`. Linking a skinned mesh to a C06 slot/attachment is a C08
/// concern — this type stands alone so deformation never needs the
/// slot layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkinnedMesh {
    /// Serialized format version ([`SKINNING_FORMAT_VERSION`]).
    #[serde(default = "default_format_version")]
    pub format_version: u32,
    /// Human-readable mesh name (display only; never used as a key).
    pub name: String,
    /// Bind-pose geometry in rig space (vertices + `u32` indices).
    pub mesh: MeshGeometry,
    /// One [`VertexWeights`] per bind vertex, in vertex order.
    pub weights: Vec<VertexWeights>,
}

impl SkinnedMesh {
    /// A skinned mesh from bind geometry and captured weights, at
    /// the current format version. Run
    /// [`SkinnedMesh::validate_against`] before evaluating (deform
    /// and command apply re-check anyway).
    pub fn new(name: impl Into<String>, mesh: MeshGeometry, weights: Vec<VertexWeights>) -> Self {
        Self {
            format_version: SKINNING_FORMAT_VERSION,
            name: name.into(),
            mesh,
            weights,
        }
    }

    /// A skinned mesh whose weights are seeded by [`auto_weights`]
    /// against `skeleton`'s bind pose.
    pub fn auto(
        name: impl Into<String>,
        skeleton: &Skeleton,
        mesh: MeshGeometry,
    ) -> Result<Self, SkinningError> {
        let weights = auto_weights(skeleton, &mesh)?;
        Ok(Self::new(name, mesh, weights))
    }

    /// Bind vertex count.
    pub fn vertex_count(&self) -> usize {
        self.mesh.vertices.len()
    }

    /// Stored weights of vertex `vertex`, if in range.
    pub fn weights(&self, vertex: usize) -> Option<&VertexWeights> {
        self.weights.get(vertex)
    }

    /// Validate against a skeleton: format version, intrinsic mesh
    /// sanity (finite vertices, index count/range — the same checks
    /// C06 runs on region meshes), one weights entry per vertex, and
    /// every vertex's list valid against the skeleton's bone set.
    /// This is the gate [`deform_mesh`] runs before trusting a mesh
    /// (including literal/hand-deserialized ones).
    pub fn validate_against(&self, skeleton: &Skeleton) -> Result<(), SkinningError> {
        if self.format_version != SKINNING_FORMAT_VERSION {
            return Err(SkinningError::UnsupportedVersion(self.format_version));
        }
        skeleton.validate()?;
        if self.mesh.indices.len() % 3 != 0 {
            return Err(GeometryError::Degenerate(
                "skinned mesh index count must be a multiple of 3".to_string(),
            )
            .into());
        }
        if self
            .mesh
            .vertices
            .iter()
            .any(|v| !v.x.is_finite() || !v.y.is_finite())
        {
            return Err(GeometryError::NonFinite.into());
        }
        let n = self.mesh.vertices.len() as u32;
        if self.mesh.indices.iter().any(|&i| i >= n) {
            return Err(
                GeometryError::Degenerate("skinned mesh index out of range".to_string()).into(),
            );
        }
        if self.weights.len() != self.mesh.vertices.len() {
            return Err(SkinningError::WeightCountMismatch {
                expected: self.mesh.vertices.len(),
                actual: self.weights.len(),
            });
        }
        let bones = bone_id_set(skeleton);
        for (vertex, weights) in self.weights.iter().enumerate() {
            weights.validate(vertex, &bones)?;
        }
        Ok(())
    }
}

/// Bone id set of a skeleton (existence checks; authoring order is
/// irrelevant here, the set is only consulted for membership).
fn bone_id_set(skeleton: &Skeleton) -> BTreeSet<StableId> {
    skeleton.bones.iter().map(|b| b.id.clone()).collect()
}

// ─────────────────────────────────────────────────────────────────────────
// Deformation: linear blend skinning over C04 FK
// ─────────────────────────────────────────────────────────────────────────

/// Per-bone skin matrices `World(pose, b) ∘ BindInverse(b)` (rig
/// origin as world origin): the affine that carries a bind-space
/// point rigidly attached to `b` into its posed position. Full
/// affines throughout — shear from non-uniform ancestors is absorbed
/// exactly as in C04 FK / C06 slots, never re-projected.
pub fn skin_matrices(
    skeleton: &Skeleton,
    pose: Option<&Pose>,
) -> Result<BTreeMap<StableId, Affine2D>, SkinningError> {
    skin_matrices_with_root(skeleton, pose, &Affine2D::identity())
}

/// [`skin_matrices`] with an explicit rig-root affine prepended to
/// both bind and posed worlds (the bind vertices then read in rooted
/// space, mirroring
/// [`evaluate_fk_with_root`](crate::rig::evaluate_fk_with_root)).
pub fn skin_matrices_with_root(
    skeleton: &Skeleton,
    pose: Option<&Pose>,
    root: &Affine2D,
) -> Result<BTreeMap<StableId, Affine2D>, SkinningError> {
    let bind = evaluate_fk_with_root(skeleton, None, root)?;
    let posed = evaluate_fk_with_root(skeleton, pose, root)?;
    let mut skin = BTreeMap::new();
    for (bone, bind_affine) in &bind {
        let inverse = bind_affine.inverse()?;
        let posed_affine = posed.get(bone).copied().unwrap_or_else(Affine2D::identity);
        skin.insert(bone.clone(), posed_affine.compose(&inverse));
    }
    Ok(skin)
}

/// Deform `skinned` under `pose` (`None` = bind pose) by linear
/// blend skinning: `v' = Σᵢ wᵢ · Skin(bᵢ) · v` with skin matrices
/// from [`skin_matrices`]. Indices pass through verbatim.
///
/// Bind identity is exact: with `pose: None` the original vertices
/// are returned untouched (rooted only when a root is given via
/// [`deform_mesh_with_root`]). Validation runs first, so unknown
/// bones, unnormalized/negative/NaN weights, over-cap lists and
/// count mismatches fail loudly; a deformed vertex that overflows
/// to non-finite fails with [`SkinningError::NonFiniteResult`]
/// instead of emitting NaN geometry.
pub fn deform_mesh(
    skeleton: &Skeleton,
    pose: Option<&Pose>,
    skinned: &SkinnedMesh,
) -> Result<MeshGeometry, SkinningError> {
    deform_mesh_with_root(skeleton, pose, skinned, &Affine2D::identity())
}

/// [`deform_mesh`] with an explicit rig-root affine (see
/// [`skin_matrices_with_root`]).
pub fn deform_mesh_with_root(
    skeleton: &Skeleton,
    pose: Option<&Pose>,
    skinned: &SkinnedMesh,
    root: &Affine2D,
) -> Result<MeshGeometry, SkinningError> {
    skinned.validate_against(skeleton)?;
    if pose.is_none() {
        // Exact bind identity: no compose/inverse rounding at all.
        return Ok(root.apply_to_mesh(&skinned.mesh));
    }
    let skin = skin_matrices_with_root(skeleton, pose, root)?;
    let mut vertices = Vec::with_capacity(skinned.mesh.vertices.len());
    for (vertex, bind_point) in skinned.mesh.vertices.iter().enumerate() {
        let mut acc = Vec2::new(0.0, 0.0);
        for influence in &skinned.weights[vertex].influences {
            let matrix = skin
                .get(&influence.bone)
                .copied()
                .unwrap_or_else(Affine2D::identity);
            let p = matrix.apply(*bind_point);
            acc.x += influence.weight * p.x;
            acc.y += influence.weight * p.y;
        }
        if !acc.x.is_finite() || !acc.y.is_finite() {
            return Err(SkinningError::NonFiniteResult { vertex });
        }
        vertices.push(acc);
    }
    Ok(MeshGeometry {
        vertices,
        indices: skinned.mesh.indices.clone(),
    })
}

// ─────────────────────────────────────────────────────────────────────────
// Auto-weight: inverse-distance seeding in bind pose
// ─────────────────────────────────────────────────────────────────────────

/// Distance from `p` to segment `a–b` (rig units). Degenerate
/// segments (zero-length bone reach) degrade to point distance.
fn point_segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len2 = abx * abx + aby * aby;
    let t = if len2 > 0.0 {
        (((p.x - a.x) * abx + (p.y - a.y) * aby) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = a.x + abx * t - p.x;
    let dy = a.y + aby * t - p.y;
    (dx * dx + dy * dy).sqrt()
}

/// Seed normalized weights for every vertex of `mesh` (rig-space
/// bind positions) by inverse distance to bone segments in bind
/// pose: raw pull `1 / (d + `[`AUTO_WEIGHT_EPSILON`]`)` per bone,
/// strongest [`MAX_INFLUENCES_PER_VERTEX`] kept (ties broken by bone
/// id, so the result is deterministic), then normalized via
/// [`VertexWeights::normalized`].
///
/// A bone's segment runs from its pivot joint (bind world of its
/// rest pivot) to its first child's joint in authoring order; leaf
/// bones extend [`AUTO_WEIGHT_FALLBACK_BONE_LENGTH`] along their
/// local +x instead. A vertex sitting on a bone's segment is pulled
/// almost exclusively by that bone; a vertex on a shared joint blends
/// the adjoining bones. This is an initial-paint heuristic only —
/// not harmonic diffusion, not a heat cage (see module docs).
///
/// Errors: invalid skeleton (C04), empty skeleton (no bone to weight
/// to), non-finite mesh vertices.
pub fn auto_weights(
    skeleton: &Skeleton,
    mesh: &MeshGeometry,
) -> Result<Vec<VertexWeights>, SkinningError> {
    skeleton.validate()?;
    if skeleton.bones.is_empty() {
        return Err(SkinningError::InvalidArgument(
            "auto-weight needs at least one bone".to_string(),
        ));
    }
    if mesh
        .vertices
        .iter()
        .any(|v| !v.x.is_finite() || !v.y.is_finite())
    {
        return Err(GeometryError::NonFinite.into());
    }
    let bind = evaluate_fk(skeleton, None)?;
    // (bone id, segment start, segment end) in bind world space.
    let mut segments: Vec<(StableId, Vec2, Vec2)> = Vec::with_capacity(skeleton.bones.len());
    for bone in &skeleton.bones {
        let affine = bind[&bone.id];
        let start = affine.apply(Vec2::new(bone.rest.pivot.x, bone.rest.pivot.y));
        let end = match skeleton
            .bones
            .iter()
            .find(|b| b.parent.as_ref() == Some(&bone.id))
        {
            Some(child) => {
                let child_affine = bind[&child.id];
                child_affine.apply(Vec2::new(child.rest.pivot.x, child.rest.pivot.y))
            }
            None => affine.apply(Vec2::new(
                bone.rest.pivot.x + AUTO_WEIGHT_FALLBACK_BONE_LENGTH,
                bone.rest.pivot.y,
            )),
        };
        segments.push((bone.id.clone(), start, end));
    }
    let mut out = Vec::with_capacity(mesh.vertices.len());
    for (vertex, point) in mesh.vertices.iter().enumerate() {
        let mut pulls: Vec<BoneWeight> = segments
            .iter()
            .map(|(bone, a, b)| {
                let d = point_segment_distance(*point, *a, *b);
                BoneWeight::new(bone.clone(), 1.0 / (d + AUTO_WEIGHT_EPSILON))
            })
            .collect();
        // Strongest first; bone id breaks ties deterministically.
        pulls.sort_by(|x, y| {
            y.weight
                .partial_cmp(&x.weight)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| x.bone.cmp(&y.bone))
        });
        pulls.truncate(MAX_INFLUENCES_PER_VERTEX);
        out.push(VertexWeights::normalized(vertex, pulls)?);
    }
    Ok(out)
}

// ─────────────────────────────────────────────────────────────────────────
// Registry, commands and operation log (C01 pattern)
// ─────────────────────────────────────────────────────────────────────────

/// Editable holder for one [`SkinnedMesh`]: the bind mesh is fixed,
/// weights mutate through [`SkinningCommand`]s only. `revision`
/// moves exactly once per successfully applied top-level command
/// and is the token optimistic-concurrency checks
/// ([`SkinningCommand`] `expected_revision`) compare against,
/// mirroring `CompositionRegistry` — including that failed applies
/// and conflicts never move it.
#[derive(Debug, Clone, PartialEq)]
pub struct SkinningRegistry {
    skinned: SkinnedMesh,
    revision: u64,
}

impl SkinningRegistry {
    /// Wrap `skinned` at revision 0. Construction does not validate
    /// (no skeleton in scope); command apply, deform and
    /// [`SkinningRegistry::validate_against`] are the gates.
    pub fn new(skinned: SkinnedMesh) -> Self {
        Self {
            skinned,
            revision: 0,
        }
    }

    /// Current revision (0 fresh, +1 per applied top-level command).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The held skinned mesh (bind geometry + current weights).
    pub fn skinned(&self) -> &SkinnedMesh {
        &self.skinned
    }

    /// Stored weights of vertex `vertex`, if in range.
    pub fn weights(&self, vertex: usize) -> Option<&VertexWeights> {
        self.skinned.weights(vertex)
    }

    /// Bind vertex count (fixed for the registry's lifetime).
    pub fn vertex_count(&self) -> usize {
        self.skinned.vertex_count()
    }

    /// Validate the held mesh against a skeleton (delegates to
    /// [`SkinnedMesh::validate_against`]).
    pub fn validate_against(&self, skeleton: &Skeleton) -> Result<(), SkinningError> {
        self.skinned.validate_against(skeleton)
    }

    fn check_revision(&self, expected: Option<u64>) -> Result<(), SkinningError> {
        match expected {
            Some(e) if e != self.revision => Err(SkinningError::RevisionConflict {
                expected: e,
                actual: self.revision,
            }),
            _ => Ok(()),
        }
    }
}

/// Typed command surface for mutating a [`SkinningRegistry`]'s
/// weights. `#[serde(tag = "type")]` PascalCase names, mirroring
/// `CompositionCommand` so wire payloads read the same everywhere.
///
/// Inverse table (mechanical, captured at apply time):
/// `SetVertexWeights` <-> `SetVertexWeights` with the previous stored
/// list (applied verbatim — exact restore, no re-normalization);
/// `AddInfluence` / `RemoveInfluence` / `NormalizeVertexWeights` ->
/// `SetVertexWeights` with the previous list; `Batch` -> `Batch` of
/// reversed inverses. Inverses carry `expected_revision: None`.
/// Add/remove/normalize renormalize the affected vertex at apply
/// time; `SetVertexWeights` stores its (already normalized) value
/// verbatim after validation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "PascalCase")]
pub enum SkinningCommand {
    /// Replace one vertex's weights with the given normalized list
    /// (capture via [`VertexWeights::normalized`]). Validated against
    /// the skeleton before mutation.
    SetVertexWeights {
        /// Vertex to reweight.
        vertex: usize,
        /// New normalized weights.
        weights: VertexWeights,
        /// Optimistic gate: apply only if the registry is at this revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// Add `weight` to one bone's influence on a vertex (inserting
    /// the influence when absent, boosting it when present), then
    /// renormalize the vertex. `weight` is the raw added amount.
    AddInfluence {
        /// Vertex to edit.
        vertex: usize,
        /// Bone to influence through.
        bone: StableId,
        /// Raw amount added before renormalization (finite, `>= 0`).
        weight: f32,
        /// Optimistic gate, as on `SetVertexWeights`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// Remove one bone's influence from a vertex, then renormalize
    /// the remainder. Fails when the bone does not influence the
    /// vertex, or when removal would leave the vertex with no
    /// influences.
    RemoveInfluence {
        /// Vertex to edit.
        vertex: usize,
        /// Bone to remove.
        bone: StableId,
        /// Optimistic gate, as on `SetVertexWeights`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// Renormalize one vertex's stored weights in place (fixes a
    /// hand-built unnormalized entry; a no-op value-wise on already
    /// normalized weights, still one revision step).
    NormalizeVertexWeights {
        /// Vertex to renormalize.
        vertex: usize,
        /// Optimistic gate, as on `SetVertexWeights`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// Apply several commands as one revision step. Sub-commands
    /// must not carry `expected_revision` (the batch is the
    /// concurrency unit). On any sub-failure the applied prefix is
    /// rolled back via captured inverses and the revision restored.
    Batch {
        /// Gesture label, mirroring `CompositionCommand::Batch`.
        label: String,
        /// Sub-commands in apply order.
        commands: Vec<SkinningCommand>,
    },
}

fn without_expected_revision(cmd: &SkinningCommand) -> SkinningCommand {
    match cmd {
        SkinningCommand::SetVertexWeights {
            vertex, weights, ..
        } => SkinningCommand::SetVertexWeights {
            vertex: *vertex,
            weights: weights.clone(),
            expected_revision: None,
        },
        SkinningCommand::AddInfluence {
            vertex,
            bone,
            weight,
            ..
        } => SkinningCommand::AddInfluence {
            vertex: *vertex,
            bone: bone.clone(),
            weight: *weight,
            expected_revision: None,
        },
        SkinningCommand::RemoveInfluence { vertex, bone, .. } => SkinningCommand::RemoveInfluence {
            vertex: *vertex,
            bone: bone.clone(),
            expected_revision: None,
        },
        SkinningCommand::NormalizeVertexWeights { vertex, .. } => {
            SkinningCommand::NormalizeVertexWeights {
                vertex: *vertex,
                expected_revision: None,
            }
        }
        SkinningCommand::Batch { label, commands } => SkinningCommand::Batch {
            label: label.clone(),
            commands: commands.iter().map(without_expected_revision).collect(),
        },
    }
}

fn expected_revision_of(cmd: &SkinningCommand) -> Option<u64> {
    match cmd {
        SkinningCommand::SetVertexWeights {
            expected_revision, ..
        }
        | SkinningCommand::AddInfluence {
            expected_revision, ..
        }
        | SkinningCommand::RemoveInfluence {
            expected_revision, ..
        }
        | SkinningCommand::NormalizeVertexWeights {
            expected_revision, ..
        } => *expected_revision,
        SkinningCommand::Batch { .. } => None,
    }
}

fn stored_weights_mut<'a>(
    reg: &'a mut SkinningRegistry,
    vertex: usize,
) -> Result<&'a mut VertexWeights, SkinningError> {
    let count = reg.vertex_count();
    if vertex >= count {
        return Err(SkinningError::VertexOutOfRange {
            vertex,
            vertex_count: count,
        });
    }
    // One entry per vertex is the registry invariant established by
    // construction; a short weights vec (hand-built literal) reads
    // as out-of-range here instead of panicking.
    reg.skinned
        .weights
        .get_mut(vertex)
        .ok_or(SkinningError::VertexOutOfRange {
            vertex,
            vertex_count: count,
        })
}

/// Inverse restoring `vertex` to `previous` verbatim.
fn restore_inverse(vertex: usize, previous: VertexWeights) -> SkinningCommand {
    SkinningCommand::SetVertexWeights {
        vertex,
        weights: previous,
        expected_revision: None,
    }
}

/// Apply one sub-command without revision bookkeeping; returns its
/// inverse. Validation runs before any mutation, so a rejected
/// sub-command leaves the registry untouched.
fn apply_inner(
    reg: &mut SkinningRegistry,
    bones: &BTreeSet<StableId>,
    cmd: &SkinningCommand,
) -> Result<SkinningCommand, SkinningError> {
    match cmd {
        SkinningCommand::SetVertexWeights {
            vertex, weights, ..
        } => {
            weights.validate(*vertex, bones)?;
            let previous = stored_weights_mut(reg, *vertex)?.clone();
            *stored_weights_mut(reg, *vertex)? = weights.clone();
            Ok(restore_inverse(*vertex, previous))
        }
        SkinningCommand::AddInfluence {
            vertex,
            bone,
            weight,
            ..
        } => {
            if !weight.is_finite() || *weight < 0.0 {
                return Err(SkinningError::InvalidWeight {
                    vertex: *vertex,
                    bone: Some(bone.clone()),
                    detail: format!("added weight {weight} must be finite and >= 0"),
                });
            }
            if !bones.contains(bone) {
                return Err(SkinningError::UnknownBone {
                    vertex: *vertex,
                    bone: bone.clone(),
                });
            }
            let previous = stored_weights_mut(reg, *vertex)?.clone();
            let mut raw = previous.influences.clone();
            match raw.iter_mut().find(|b| &b.bone == bone) {
                Some(existing) => existing.weight += *weight,
                None => raw.push(BoneWeight::new(bone.clone(), *weight)),
            }
            // Cap/positivity re-checked by capture normalization; on
            // failure `previous` was only cloned, never mutated.
            let next = VertexWeights::normalized(*vertex, raw)?;
            *stored_weights_mut(reg, *vertex)? = next;
            Ok(restore_inverse(*vertex, previous))
        }
        SkinningCommand::RemoveInfluence { vertex, bone, .. } => {
            let previous = stored_weights_mut(reg, *vertex)?.clone();
            if !previous.influences.iter().any(|b| &b.bone == bone) {
                return Err(SkinningError::BoneNotInfluencing {
                    vertex: *vertex,
                    bone: bone.clone(),
                });
            }
            let raw: Vec<BoneWeight> = previous
                .influences
                .iter()
                .filter(|b| &b.bone != bone)
                .cloned()
                .collect();
            let next = VertexWeights::normalized(*vertex, raw)?;
            *stored_weights_mut(reg, *vertex)? = next;
            Ok(restore_inverse(*vertex, previous))
        }
        SkinningCommand::NormalizeVertexWeights { vertex, .. } => {
            let previous = stored_weights_mut(reg, *vertex)?.clone();
            let next = VertexWeights::normalized(*vertex, previous.influences.clone())?;
            *stored_weights_mut(reg, *vertex)? = next;
            Ok(restore_inverse(*vertex, previous))
        }
        SkinningCommand::Batch { commands, .. } => {
            let mut inverses = Vec::with_capacity(commands.len());
            for sub in commands {
                match apply_inner(reg, bones, sub) {
                    Ok(inv) => inverses.push(inv),
                    Err(e) => {
                        for inv in inverses.iter().rev() {
                            let _ = apply_inner(reg, bones, inv);
                        }
                        return Err(e);
                    }
                }
            }
            inverses.reverse();
            Ok(SkinningCommand::Batch {
                label: "inverse".to_string(),
                commands: inverses,
            })
        }
    }
}

/// Apply a top-level [`SkinningCommand`] to `reg`, returning the
/// mechanical inverse. The `expected_revision` gate and all weight
/// validation run before mutation; a rejected apply (conflict,
/// invalid weights, unknown bone, vertex out of range) leaves the
/// weights **and revision** untouched.
pub fn apply_skinning_command(
    reg: &mut SkinningRegistry,
    skeleton: &Skeleton,
    cmd: &SkinningCommand,
) -> Result<SkinningCommand, SkinningError> {
    skeleton.validate()?;
    if let SkinningCommand::Batch { commands, .. } = cmd {
        for sub in commands {
            if expected_revision_of(sub).is_some() {
                return Err(SkinningError::InvalidArgument(
                    "batch sub-commands must not carry expected_revision".to_string(),
                ));
            }
        }
    }
    reg.check_revision(expected_revision_of(cmd))?;
    let bones = bone_id_set(skeleton);
    let saved_revision = reg.revision;
    match apply_inner(reg, &bones, cmd) {
        Ok(inverse) => {
            reg.revision += 1;
            Ok(inverse)
        }
        Err(e) => {
            reg.revision = saved_revision;
            Err(e)
        }
    }
}

/// Callback trait mirroring `composition::CompositionApplyFn`: the
/// log applies commands through the seam so production wiring and
/// tests share one path. The skeleton rides along because bone
/// existence is validated at apply time.
pub trait SkinningApplyFn {
    /// Apply `cmd` to `reg` under `skeleton`, returning the inverse.
    fn apply(
        &self,
        reg: &mut SkinningRegistry,
        skeleton: &Skeleton,
        cmd: &SkinningCommand,
    ) -> Result<SkinningCommand, SkinningError>;
}

/// Production apply callback: delegates to [`apply_skinning_command`].
#[derive(Debug, Default)]
pub struct SkinningProcessorApply;

impl SkinningApplyFn for SkinningProcessorApply {
    fn apply(
        &self,
        reg: &mut SkinningRegistry,
        skeleton: &Skeleton,
        cmd: &SkinningCommand,
    ) -> Result<SkinningCommand, SkinningError> {
        apply_skinning_command(reg, skeleton, cmd)
    }
}

/// One history entry: forward command plus its captured inverse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkinningLogEntry {
    /// Command that was applied.
    pub forward: SkinningCommand,
    /// Inverse that undoes it, restoring the exact prior weights.
    pub inverse: SkinningCommand,
}

/// Cursor-based undo/redo history for [`SkinningRegistry`], mirroring
/// `CompositionLog` / `AssetOperationLog`: new commands after undo
/// truncate the redo branch, history is FIFO-capped. Undo applies
/// the captured inverse (stored weights verbatim, so the prior state
/// is restored bit-for-bit); redo re-applies the forward command
/// with its `expected_revision` stripped (it gated the original
/// issue, not the redo against the moved revision).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkinningLog {
    entries: Vec<SkinningLogEntry>,
    cursor: isize,
    max_size: usize,
}

impl SkinningLog {
    /// Default history cap (matches the other operation logs).
    pub const DEFAULT_MAX_LOG_SIZE: usize = 1000;

    /// Create an empty log with the default cap.
    pub fn new() -> Self {
        Self::with_max_size(Self::DEFAULT_MAX_LOG_SIZE)
    }

    /// Create an empty log with a custom cap.
    pub fn with_max_size(max_size: usize) -> Self {
        Self {
            entries: Vec::new(),
            cursor: -1,
            max_size,
        }
    }

    /// Record a command that was just applied (truncates redo branch).
    pub fn record(&mut self, forward: &SkinningCommand, inverse: SkinningCommand) {
        if self.cursor < self.entries.len() as isize - 1 {
            let keep = (self.cursor + 1) as usize;
            self.entries.truncate(keep);
        }
        self.entries.push(SkinningLogEntry {
            forward: forward.clone(),
            inverse,
        });
        while self.entries.len() > self.max_size {
            self.entries.remove(0);
            self.cursor -= 1;
        }
        self.cursor = self.entries.len() as isize - 1;
    }

    /// Apply the inverse at the cursor and step back. A failing
    /// inverse (e.g. restoring a never-validated initial entry)
    /// leaves registry and cursor untouched.
    pub fn undo(
        &mut self,
        reg: &mut SkinningRegistry,
        skeleton: &Skeleton,
        apply: &dyn SkinningApplyFn,
    ) -> Result<(), SkinningError> {
        if !self.can_undo() {
            return Err(SkinningError::InvalidArgument(
                "nothing to undo".to_string(),
            ));
        }
        let entry = self.entries[self.cursor as usize].clone();
        apply.apply(reg, skeleton, &entry.inverse)?;
        self.cursor -= 1;
        Ok(())
    }

    /// Re-apply the forward command after the cursor and step forward.
    pub fn redo(
        &mut self,
        reg: &mut SkinningRegistry,
        skeleton: &Skeleton,
        apply: &dyn SkinningApplyFn,
    ) -> Result<(), SkinningError> {
        if !self.can_redo() {
            return Err(SkinningError::InvalidArgument(
                "nothing to redo".to_string(),
            ));
        }
        self.cursor += 1;
        let entry = self.entries[self.cursor as usize].clone();
        match apply.apply(reg, skeleton, &without_expected_revision(&entry.forward)) {
            Ok(_) => Ok(()),
            Err(e) => {
                self.cursor -= 1;
                Err(e)
            }
        }
    }

    /// True when an entry can be undone.
    pub fn can_undo(&self) -> bool {
        self.cursor >= 0
    }

    /// True when an entry can be redone.
    pub fn can_redo(&self) -> bool {
        self.cursor < self.entries.len() as isize - 1
    }

    /// Number of recorded entries.
    pub fn get_log_size(&self) -> usize {
        self.entries.len()
    }

    /// Snapshot of all entries in apply order.
    pub fn snapshot_entries(&self) -> Vec<SkinningLogEntry> {
        self.entries.clone()
    }

    /// Reset the log to empty.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.cursor = -1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composition::RigPoint;
    use crate::rig::{Bone, BoneLocalTransform, BoneOverride};
    use std::f32::consts::{FRAC_PI_2, TAU};

    const TOL: f32 = 1e-4;

    fn sid(s: &str) -> StableId {
        StableId::new(s)
    }

    fn trs(x: f32, y: f32, rot: f32, sx: f32, sy: f32) -> BoneLocalTransform {
        BoneLocalTransform {
            translation: RigPoint::new(x, y),
            rotation_rad: rot,
            scale: Vec2::new(sx, sy),
            pivot: RigPoint::new(0.0, 0.0),
        }
    }

    /// hips at the origin; hand 20 units along +x, both unrotated at
    /// rest. Bind affines: hips = I, hand = T(20, 0).
    fn two_bone_skeleton() -> Skeleton {
        let mut sk = Skeleton::new("hero");
        sk.add_bone(Bone::root(
            sid("hips"),
            "Hips",
            trs(0.0, 0.0, 0.0, 1.0, 1.0),
        ))
        .unwrap();
        sk.add_bone(Bone::new(
            sid("hand"),
            "Hand",
            Some(sid("hips")),
            trs(20.0, 0.0, 0.0, 1.0, 1.0),
        ))
        .unwrap();
        sk
    }

    /// Triangle with the analytic probe vertex first: (30,10) is 10
    /// units past the hand joint along +x and 10 up.
    fn tri_mesh() -> MeshGeometry {
        MeshGeometry {
            vertices: vec![
                Vec2::new(30.0, 10.0),
                Vec2::new(20.0, 0.0),
                Vec2::new(0.0, 0.0),
            ],
            indices: vec![0, 1, 2],
        }
    }

    fn skinned_tri(weights: Vec<VertexWeights>) -> SkinnedMesh {
        SkinnedMesh::new("tri", tri_mesh(), weights)
    }

    /// Hand rotated +90° about its joint at (20, 0): the rigid hand
    /// skin map is T(20,0) ∘ R90 ∘ T(−20,0).
    fn hand_90_pose() -> Pose {
        let mut pose = Pose::new("reach");
        pose.set_rotation(sid("hand"), FRAC_PI_2);
        pose
    }

    fn assert_point(p: Vec2, x: f32, y: f32, ctx: &str) {
        assert!(
            (p.x - x).abs() <= TOL && (p.y - y).abs() <= TOL,
            "{ctx}: expected ({x}, {y}), got ({}, {})",
            p.x,
            p.y
        );
    }

    #[test]
    fn bind_pose_identity_is_exact() {
        let sk = two_bone_skeleton();
        let skinned = skinned_tri(vec![
            VertexWeights::rigid(sid("hand")),
            VertexWeights::rigid(sid("hips")),
            VertexWeights::rigid(sid("hips")),
        ]);
        // No pose: bit-exact bind mesh (the documented shortcut).
        let deformed = deform_mesh(&sk, None, &skinned).unwrap();
        assert_eq!(deformed.vertices, skinned.mesh.vertices);
        assert_eq!(deformed.indices, skinned.mesh.indices);
        // An explicit empty pose takes the matrix path and lands
        // within float composition error of the bind vertices.
        let via_matrices = deform_mesh(&sk, Some(&Pose::new("rest")), &skinned).unwrap();
        for (got, want) in via_matrices
            .vertices
            .iter()
            .zip(skinned.mesh.vertices.iter())
        {
            assert!(
                (got.x - want.x).abs() <= TOL && (got.y - want.y).abs() <= TOL,
                "empty-pose {got:?} vs bind {want:?}"
            );
        }
    }

    #[test]
    fn rigid_child_vertex_rotates_rigidly_90_degrees() {
        let sk = two_bone_skeleton();
        let skinned = skinned_tri(vec![
            VertexWeights::rigid(sid("hand")),
            VertexWeights::rigid(sid("hips")),
            VertexWeights::rigid(sid("hips")),
        ]);
        let deformed = deform_mesh(&sk, Some(&hand_90_pose()), &skinned).unwrap();
        // (30,10) rotated 90° about the hand joint (20,0):
        // (20,0) + R90·(10,10) = (20,0) + (−10,10) = (10,10).
        assert_point(deformed.vertices[0], 10.0, 10.0, "hand-rigid vertex");
        // Hips-rigid vertices do not move under a hand-only pose.
        assert_point(deformed.vertices[1], 20.0, 0.0, "hips vertex at joint");
        assert_point(deformed.vertices[2], 0.0, 0.0, "hips vertex at origin");
        assert_eq!(deformed.indices, vec![0, 1, 2]);
    }

    #[test]
    fn blend_50_50_is_the_analytic_midpoint() {
        let sk = two_bone_skeleton();
        let half = VertexWeights::normalized(
            0,
            vec![
                BoneWeight::new(sid("hips"), 1.0),
                BoneWeight::new(sid("hand"), 1.0),
            ],
        )
        .unwrap();
        let skinned = skinned_tri(vec![
            half,
            VertexWeights::rigid(sid("hips")),
            VertexWeights::rigid(sid("hips")),
        ]);
        let deformed = deform_mesh(&sk, Some(&hand_90_pose()), &skinned).unwrap();
        // 0.5·(30,10) [hips, unmoved] + 0.5·(10,10) [hand, rotated].
        assert_point(deformed.vertices[0], 20.0, 10.0, "50/50 blend");
    }

    #[test]
    fn auto_weights_glued_vertex_dominates_and_joint_blends() {
        let sk = two_bone_skeleton();
        // Bind segments: hips (0,0)–(20,0), hand (20,0)–(30,0).
        let mesh = MeshGeometry {
            vertices: vec![
                Vec2::new(25.0, 0.0), // on the hand segment
                Vec2::new(20.0, 0.0), // exactly on the shared joint
                Vec2::new(0.0, 5.0),  // near the hips segment
            ],
            indices: vec![0, 1, 2],
        };
        let weights = auto_weights(&sk, &mesh).unwrap();
        let hand_mid = weights[0].weight_of(&sid("hand")).unwrap();
        assert!(
            hand_mid > 0.99,
            "vertex on hand segment must be ~rigid to hand, got {hand_mid}"
        );
        let joint_hand = weights[1].weight_of(&sid("hand")).unwrap();
        let joint_hips = weights[1].weight_of(&sid("hips")).unwrap();
        assert!(
            (joint_hand - 0.5).abs() <= 1e-3 && (joint_hips - 0.5).abs() <= 1e-3,
            "joint vertex must blend 50/50, got hand {joint_hand} hips {joint_hips}"
        );
        let hips_near = weights[2].weight_of(&sid("hips")).unwrap();
        assert!(
            hips_near > 0.75,
            "vertex near hips segment must lean hips, got {hips_near}"
        );
        for w in &weights {
            assert!((w.sum() - 1.0).abs() <= WEIGHT_SUM_TOLERANCE);
        }
        // Seeded weights deform without error and stay finite.
        let skinned = SkinnedMesh::new("auto", mesh, weights);
        let deformed = deform_mesh(&sk, Some(&hand_90_pose()), &skinned).unwrap();
        assert!(
            deformed
                .vertices
                .iter()
                .all(|v| v.x.is_finite() && v.y.is_finite())
        );
    }

    fn apply_logged(
        reg: &mut SkinningRegistry,
        sk: &Skeleton,
        log: &mut SkinningLog,
        cmd: &SkinningCommand,
    ) {
        let inverse = apply_skinning_command(reg, sk, cmd).unwrap();
        log.record(cmd, inverse);
    }

    #[test]
    fn weight_edits_undo_redo_restore_exact_state() {
        let sk = two_bone_skeleton();
        let initial = VertexWeights::rigid(sid("hips"));
        let mut reg = SkinningRegistry::new(skinned_tri(vec![
            initial.clone(),
            VertexWeights::rigid(sid("hips")),
            VertexWeights::rigid(sid("hips")),
        ]));
        let mut log = SkinningLog::new();
        let apply = SkinningProcessorApply;

        // Set captures normalized shares: hips 1 / hand 3 raw -> .25/.75.
        let painted = VertexWeights::normalized(
            0,
            vec![
                BoneWeight::new(sid("hips"), 1.0),
                BoneWeight::new(sid("hand"), 3.0),
            ],
        )
        .unwrap();
        apply_logged(
            &mut reg,
            &sk,
            &mut log,
            &SkinningCommand::SetVertexWeights {
                vertex: 0,
                weights: painted.clone(),
                expected_revision: Some(0),
            },
        );
        assert_eq!(reg.revision(), 1);
        assert_eq!(reg.weights(0), Some(&painted));

        log.undo(&mut reg, &sk, &apply).unwrap();
        assert_eq!(reg.weights(0), Some(&initial), "undo must restore exactly");
        log.redo(&mut reg, &sk, &apply).unwrap();
        assert_eq!(reg.weights(0), Some(&painted), "redo must restore exactly");

        // AddInfluence boosts then renormalizes; its undo is exact too.
        apply_logged(
            &mut reg,
            &sk,
            &mut log,
            &SkinningCommand::AddInfluence {
                vertex: 0,
                bone: sid("hips"),
                weight: 3.0,
                expected_revision: None,
            },
        );
        // [.25 + 3, .75] / 4 = [.8125, .1875] (exact binary fractions).
        assert_eq!(
            reg.weights(0).unwrap().weight_of(&sid("hips")),
            Some(0.8125)
        );
        assert_eq!(
            reg.weights(0).unwrap().weight_of(&sid("hand")),
            Some(0.1875)
        );
        log.undo(&mut reg, &sk, &apply).unwrap();
        assert_eq!(reg.weights(0), Some(&painted));

        // RemoveInfluence renormalizes the remainder; undo exact.
        apply_logged(
            &mut reg,
            &sk,
            &mut log,
            &SkinningCommand::RemoveInfluence {
                vertex: 0,
                bone: sid("hand"),
                expected_revision: None,
            },
        );
        assert_eq!(reg.weights(0), Some(&initial));
        log.undo(&mut reg, &sk, &apply).unwrap();
        assert_eq!(reg.weights(0), Some(&painted));
        log.redo(&mut reg, &sk, &apply).unwrap();
        assert_eq!(reg.weights(0), Some(&initial));
    }

    #[test]
    fn revision_conflict_and_bad_edits_leave_state_untouched() {
        let sk = two_bone_skeleton();
        let mut reg = SkinningRegistry::new(skinned_tri(vec![
            VertexWeights::rigid(sid("hips")),
            VertexWeights::rigid(sid("hips")),
            VertexWeights::rigid(sid("hips")),
        ]));
        let before = reg.clone();

        let conflict = apply_skinning_command(
            &mut reg,
            &sk,
            &SkinningCommand::AddInfluence {
                vertex: 0,
                bone: sid("hand"),
                weight: 1.0,
                expected_revision: Some(7),
            },
        );
        assert!(
            matches!(
                conflict,
                Err(SkinningError::RevisionConflict {
                    expected: 7,
                    actual: 0
                })
            ),
            "got {conflict:?}"
        );
        assert_eq!(reg, before, "conflict must not mutate weights or revision");

        // Vertex out of range.
        let err = apply_skinning_command(
            &mut reg,
            &sk,
            &SkinningCommand::SetVertexWeights {
                vertex: 99,
                weights: VertexWeights::rigid(sid("hips")),
                expected_revision: None,
            },
        )
        .unwrap_err();
        assert!(
            matches!(err, SkinningError::VertexOutOfRange { .. }),
            "got {err:?}"
        );
        assert_eq!(reg, before);

        // Unknown bone on AddInfluence.
        let err = apply_skinning_command(
            &mut reg,
            &sk,
            &SkinningCommand::AddInfluence {
                vertex: 0,
                bone: sid("ghost"),
                weight: 1.0,
                expected_revision: None,
            },
        )
        .unwrap_err();
        assert!(
            matches!(err, SkinningError::UnknownBone { .. }),
            "got {err:?}"
        );
        assert_eq!(reg, before);

        // Removing the last remaining influence is rejected.
        let err = apply_skinning_command(
            &mut reg,
            &sk,
            &SkinningCommand::RemoveInfluence {
                vertex: 0,
                bone: sid("hips"),
                expected_revision: None,
            },
        )
        .unwrap_err();
        assert!(
            matches!(err, SkinningError::EmptyInfluences { .. }),
            "got {err:?}"
        );
        assert_eq!(reg, before);

        // Batch with one bad sub-command rolls back the whole batch.
        let err = apply_skinning_command(
            &mut reg,
            &sk,
            &SkinningCommand::Batch {
                label: "paint".to_string(),
                commands: vec![
                    SkinningCommand::AddInfluence {
                        vertex: 0,
                        bone: sid("hand"),
                        weight: 1.0,
                        expected_revision: None,
                    },
                    SkinningCommand::SetVertexWeights {
                        vertex: 99,
                        weights: VertexWeights::rigid(sid("hips")),
                        expected_revision: None,
                    },
                ],
            },
        )
        .unwrap_err();
        assert!(
            matches!(err, SkinningError::VertexOutOfRange { .. }),
            "got {err:?}"
        );
        assert_eq!(reg, before, "failed batch must roll back prefix edits");
    }

    #[test]
    fn weight_validation_rejects_every_bad_shape() {
        let sk = two_bone_skeleton();
        let bones = bone_id_set(&sk);

        // Empty list.
        assert!(matches!(
            VertexWeights::normalized(0, vec![]),
            Err(SkinningError::EmptyInfluences { .. })
        ));
        // Over the influence cap (count check fires before duplicates).
        let five: Vec<BoneWeight> = (0..5).map(|_| BoneWeight::new(sid("hips"), 1.0)).collect();
        assert!(matches!(
            VertexWeights::normalized(0, five),
            Err(SkinningError::TooManyInfluences { .. })
        ));
        // Negative, NaN, infinite and zero-sum raw weights.
        for raw in [
            vec![
                BoneWeight::new(sid("hips"), -0.5),
                BoneWeight::new(sid("hand"), 1.5),
            ],
            vec![BoneWeight::new(sid("hips"), f32::NAN)],
            vec![BoneWeight::new(sid("hips"), f32::INFINITY)],
            vec![BoneWeight::new(sid("hips"), 0.0)],
        ] {
            assert!(
                matches!(
                    VertexWeights::normalized(0, raw),
                    Err(SkinningError::InvalidWeight { .. })
                ),
                "raw case must be InvalidWeight"
            );
        }
        // Duplicate bone in one list.
        assert!(matches!(
            VertexWeights::normalized(
                0,
                vec![
                    BoneWeight::new(sid("hips"), 0.5),
                    BoneWeight::new(sid("hips"), 0.5),
                ],
            ),
            Err(SkinningError::DuplicateInfluence { .. })
        ));
        // Stored sum != 1 (capture normalization skipped).
        let unnormalized = VertexWeights {
            influences: vec![BoneWeight::new(sid("hips"), 0.5)],
        };
        assert!(matches!(
            unnormalized.validate(0, &bones),
            Err(SkinningError::WeightSumNotNormalized { .. })
        ));
        // Unknown bone, at both the vertex gate and deform.
        let ghost = VertexWeights::rigid(sid("ghost"));
        assert!(matches!(
            ghost.validate(0, &bones),
            Err(SkinningError::UnknownBone { .. })
        ));
        let skinned = skinned_tri(vec![
            ghost,
            VertexWeights::rigid(sid("hips")),
            VertexWeights::rigid(sid("hips")),
        ]);
        assert!(matches!(
            deform_mesh(&sk, None, &skinned),
            Err(SkinningError::UnknownBone { .. })
        ));
        // Weights/vertex count mismatch.
        let short = skinned_tri(vec![VertexWeights::rigid(sid("hips"))]);
        assert!(matches!(
            short.validate_against(&sk),
            Err(SkinningError::WeightCountMismatch { .. })
        ));
    }

    #[test]
    fn extreme_pose_stays_finite_with_untouched_valid_indices() {
        let sk = two_bone_skeleton();
        let half = VertexWeights::normalized(
            0,
            vec![
                BoneWeight::new(sid("hips"), 1.0),
                BoneWeight::new(sid("hand"), 1.0),
            ],
        )
        .unwrap();
        let skinned = skinned_tri(vec![
            half,
            VertexWeights::rigid(sid("hand")),
            VertexWeights::rigid(sid("hips")),
        ]);
        // Two full turns plus a 100x scale on the hand: finite math,
        // large coordinates, no NaN, indices verbatim and in range.
        let mut pose = Pose::new("extreme");
        pose.set_override(
            sid("hand"),
            BoneOverride {
                rotation_rad: Some(TAU * 2.0),
                scale: Some(Vec2::new(100.0, 100.0)),
                ..BoneOverride::default()
            },
        );
        let deformed = deform_mesh(&sk, Some(&pose), &skinned).unwrap();
        assert_eq!(deformed.indices, skinned.mesh.indices);
        let n = deformed.vertices.len() as u32;
        assert!(deformed.indices.iter().all(|&i| i < n));
        assert!(
            deformed
                .vertices
                .iter()
                .all(|v| v.x.is_finite() && v.y.is_finite())
        );
        // Hand-rigid (20,0) sits on the joint: only the scale/turn
        // about it applies, so it stays at the joint; the blended
        // probe vertex is dragged far out by the 100x hand term.
        assert_point(
            deformed.vertices[1],
            20.0,
            0.0,
            "joint vertex under extreme pose",
        );
        assert!(
            deformed.vertices[0].x.abs() > 100.0,
            "100x hand term must move the blend far out: {:?}",
            deformed.vertices[0]
        );
    }

    #[test]
    fn skinned_mesh_and_command_roundtrip_serde() {
        let skinned = skinned_tri(vec![
            VertexWeights::normalized(
                0,
                vec![
                    BoneWeight::new(sid("hips"), 1.0),
                    BoneWeight::new(sid("hand"), 1.0),
                ],
            )
            .unwrap(),
            VertexWeights::rigid(sid("hand")),
            VertexWeights::rigid(sid("hips")),
        ]);
        let json = serde_json::to_string(&skinned).unwrap();
        let back: SkinnedMesh = serde_json::from_str(&json).unwrap();
        assert_eq!(back, skinned);

        let cmd = SkinningCommand::SetVertexWeights {
            vertex: 1,
            weights: VertexWeights::rigid(sid("hand")),
            expected_revision: Some(3),
        };
        let json = serde_json::to_string(&cmd).unwrap();
        assert!(
            json.contains("\"SetVertexWeights\""),
            "tag missing in {json}"
        );
        let back: SkinningCommand = serde_json::from_str(&json).unwrap();
        assert_eq!(back, cmd);
    }
}
