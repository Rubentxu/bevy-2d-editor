//! World Studio — procedural biomes, caves, scatter, splines and layered
//! world generation (TASK-225, composable-studio C19).
//!
//! A generated world is a layered document built from the repo's existing
//! layer types (no parallel tile/IntGrid model is introduced):
//!
//! - an [`IntGridLayer`] of biome/material values (one `i32` per cell),
//! - a [`TileLayer`] **derived** from that IntGrid by Wang edge-mask rules
//!   (see [`derive_wang_tiles`]),
//! - object placements (prefabs scattered by Poisson-disc, vegetation from
//!   an L-system),
//! - portals (typed region-to-region transitions, see [`Portal`]).
//!
//! ## Determinism contract
//!
//! Generation is a pure function of `(seed, generator_version, params)`:
//! the seed is **mandatory** ([`WorldStudioError::MissingSeed`]), the
//! algorithm version is carried in the [`WorldManifest`] and in the C09/C02
//! recipe definition ([`world_recipe_definition`]), and every random draw
//! comes from an integer hash / splitmix stream defined here — never from
//! `HashMap` iteration order, wall time or thread scheduling. Same seed +
//! version + parameters ⇒ identical [`GeneratedWorld`] and identical
//! canonical world hash (the C25-replay seam: a world is reproducible from
//! its manifest alone).
//!
//! ## Declared generation rules
//!
//! - **Biomes (height + moisture)**: per-column elevation from seeded
//!   value-noise fBm; the surface cell of a column is grass or sand by
//!   moisture/elevation, the next two cells are dirt (sand under a sand
//!   surface), deeper cells are stone; cells above the surface are empty,
//!   except below the sea line on low columns, which are water. Exact
//!   thresholds are in [`generate`]'s documentation.
//! - **Caves**: cellular automata restricted to cells that were solid
//!   after the biome step (air above the surface is never filled). After
//!   the declared number of steps, isolated single-cell cave pockets
//!   (an empty cell with no empty orthogonal neighbour) are restored to
//!   stone; if the automaton would erase *all* solid or *all* cave cells
//!   of the mask, the pre-CA solid mask is kept instead. That is the
//!   declared connectivity guarantee: caves are pockets of size ≥ 2
//!   inside a surviving solid mass — full region connectivity is **not**
//!   claimed.
//! - **Poisson-disc scatter**: Bridson's algorithm over the valid
//!   (surface) cells; acceptance requires the minimum distance in both
//!   continuous space and snapped cell-centre space, so the declared
//!   `prop_min_dist` holds for the emitted cells themselves.
//! - **Splines**: C03 Catmull-Rom paths ([`Path2D::from_catmull_rom`])
//!   flattened and resampled every ¼ cell, stamping a disc of the
//!   declared radius/value into the IntGrid (rivers, roads).
//! - **L-system vegetation**: the classic tree rule `F → FF+[+F-F-F]-[-F+F+F]`
//!   walked by a turtle from a declared base cell; branch endpoints in
//!   non-solid cells become `vegetation.tree` placements.
//! - **Wang tiles**: 4-edge mask over same-value neighbours
//!   (`local_index = biome * 16 + mask`, bits N/E/S/W). Adjacent cells
//!   always agree on their shared edge bit by construction, so a derived
//!   world has zero incompatible edges. Corner bits are a declared
//!   non-goal of this subset (16 tiles per biome, not the 47-tile blob).
//!
//! ## Override policy (declared, tested)
//!
//! Hand edits go through [`WorldStudioState::paint_override`], which
//! records the cell value with author/timestamp/reason provenance.
//! [`regenerate_from_state`] rebuilds the deterministic world from the
//! stored parameters and then reapplies **every** override on top:
//! overridden cells keep their hand value (and provenance) across
//! regeneration, every other cell is exactly the fresh deterministic
//! generation, and the Wang tile layer is re-derived from the effective
//! (overridden) grid. Overrides survive until [`WorldStudioState::clear_override`]
//! / [`WorldStudioState::clear_all_overrides`] removes them explicitly.
//! Directly mutating a generated world's IntGrid without recording an
//! override is *not* preserved by regeneration — that is the declared
//! policy, mirroring the C02 human-override rule at cell granularity.
//! Overrides move only cells: scattered objects are re-scattered
//! deterministically and portals come from the state verbatim.
//!
//! ## Region regeneration review (TASK-771)
//!
//! [`preview_regeneration`] compares the current effective world with
//! a candidate regeneration over one [`WorldRegion`] — IntGrid cells,
//! derived tiles and placements — without mutating anything, so a
//! preview can simply be discarded (dropping it leaves the document
//! byte-identical). The preview carries a `review_hash` binding the
//! exact reviewed diff to the state it was computed from.
//! [`adopt_regeneration`] refuses a seed change that would replace
//! recorded overrides unless a current reviewed preview backs it
//! ([`WorldStudioError::UnreviewedChanges`]); with no overrides a seed
//! change adopts directly. The saved [`WorldStudioState`] (the
//! manifest) alone reproduces the world and its canonical hash.
//!
//! ## Collisions and portals (reused seams, no new engine)
//!
//! Terrain colliders are baked through C17 ([`AuthoredCollider::bake`])
//! from per-region silhouettes traced over the solid cells
//! ([`terrain_colliders`]); contact is sensor-level detection via
//! `contact_between` — there is deliberately no body dynamics here (C23
//! owns that decision, exactly as C17 declared). Portal transitions are
//! pure world logic ([`apply_portal_transition`]): standing on a portal's
//! source cell in its source region relocates the actor to the typed
//! destination (region + cell).
//!
//! ## Import subsets (roundtrip, typed failures outside them)
//!
//! - **Tiled JSON** (the format the repo's importer already accepts;
//!   TMX/XML is rejected): single tileset, array-encoded tile data,
//!   tile layers + object groups. The model carries one tile layer,
//!   so stacked tile layers import only when they flatten without
//!   loss (disjoint/identical cells); a layer painting a different
//!   tile over an occupied cell is
//!   [`WorldStudioError::UnsupportedFormat`], never a silent
//!   order-dependent overwrite (TASK-696). Objects of type `portal`
//!   with `target_region`/`target_x`/`target_y` properties become
//!   portals.
//! - **LDtk JSON**: single-level projects (one world, one level),
//!   IntGrid layers (with value identifiers), Entities layers, and
//!   AutoLayer *rule definitions* — preserved verbatim for roundtrip
//!   and declared **not applied** (application would need the full
//!   47-tile rule semantics; the Mask16 derivation above is the
//!   applied autotile). Generated tile layers from an LDtk IntGrid use
//!   that same Mask16 derivation.
//!
//! Anything outside a declared subset (TMX/XML, infinite/encoded Tiled
//! data, flipped-tile gid flags, multi-tileset/multi-level files,
//! AutoLayer generated tiles, unrepresentable exports) is a typed
//! [`WorldStudioError`], never a silent drop.
//!
//! ## Publication and surfaces
//!
//! [`WorldStudioState`] persists under [`WORLD_STUDIO_KEY`] in
//! `SceneDocument::extension_data` and mutates only through
//! `Command::SetWorldStudioState`, so generation parameters, overrides
//! and portals ride the document operation log (undo/redo) like the
//! C12/C14/C17 studio states. Worlds also publish through the C02
//! candidate pipeline as the `world.generate` recipe
//! ([`WorldRecipeExecutor`]): the artifact is the canonical (sorted)
//! JSON of the generated world and its fingerprint covers seed +
//! version + parameters.
//!
//! Explicitly **NOT_RUN** in this slice:
//!
//! - **GUI panel**: no React World Studio panel is added. C16/C18 run
//!   in parallel worktrees with their own panels; a half-panel here
//!   would collide with them. The exercised surfaces are the pure core,
//!   the document command and the C02 recipe; the panel is follow-up
//!   work on top of [`WorldStudioState`] (list biomes / generate /
//!   paint IntGrid / view overrides map 1:1 onto its fields).
//! - **SDK/DSL/CLI/MCP/WebMCP/Code Mode adapters**: NOT_RUN as separate
//!   surfaces (same stance as C02/C03/C17). All types are serde so
//!   adapters can carry them verbatim once wired; the shared contract
//!   is proven by the native focal tests.
//! - **Runtime play-scene teleport**: NOT_RUN. Portal logic is proven
//!   at the world-logic level; wiring it into `gameplay-runtime`
//!   movement is C23/play-scene work, not duplicated here.
//! - **LDtk AutoLayer application** and **47-tile corner Wang**: see
//!   the import-subset section above.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use thiserror::Error;

use crate::document::{SceneDocument, Vec2};
use crate::geometry::{Affine2D, FillRule, Path2D, Silhouette};
use crate::ids::{LayerId, StableId};
use crate::int_grid::{IntGridCell, IntGridCoord, IntGridLayer};
use crate::physics::{
    AlphaImage, AuthoredCollider, BakeOptions, ColliderRole, ColliderSource, CollisionFilter,
    PhysicsMaterial, TraceOptions, trace_alpha,
};
use crate::principal::Principal;
use crate::recipes::{RecipeContext, RecipeDefinition, RecipeExecutor, RecipeId};
use crate::tile_layer::TileLayer;
use crate::tileset::{TileCoord, TileRef, TilesetId};
use crate::time::Timestamp;

// ─────────────────────────────────────────────────────────────────────────
// Constants and errors
// ─────────────────────────────────────────────────────────────────────────

/// `extension_data` key the world studio state persists under.
pub const WORLD_STUDIO_KEY: &str = "world_studio";
/// Format version of [`WorldStudioState`] / [`GeneratedWorld`] JSON.
pub const WORLD_STUDIO_FORMAT_VERSION: u32 = 1;
/// Generator algorithm version carried in every [`WorldManifest`] and in
/// the C02 recipe definition. Raising it changes every world hash even
/// for the same seed (the C09 cache-invalidation rule).
pub const WORLD_GENERATOR_VERSION: u32 = 1;
/// Recipe id of the world-generation recipe in the C02 registry.
pub const WORLD_RECIPE_ID: &str = "world.generate";
/// Function kind dispatched by [`WorldRecipeExecutor`].
pub const WORLD_RECIPE_KIND: &str = "world.generate";
/// Default tileset id stamped on derived tile layers.
pub const DEFAULT_WORLD_TILESET: &str = "world_tileset";
/// Prefab id emitted for L-system vegetation endpoints.
pub const VEGETATION_PREFAB: &str = "vegetation.tree";
/// Prefab id prefix emitted for Poisson-scattered props.
pub const PROP_PREFAB_PREFIX: &str = "prop";

/// Biome/material values stored in the IntGrid. `0` is empty/air and is
/// not stored as a cell (sparse grid); every other value is a tile.
pub const BIOME_EMPTY: i32 = 0;
/// Grass surface.
pub const BIOME_GRASS: i32 = 1;
/// Dirt subsurface.
pub const BIOME_DIRT: i32 = 2;
/// Stone (deep subsurface / cave pockets restored to solid).
pub const BIOME_STONE: i32 = 3;
/// Sand surface / beach / spline-carved path material.
pub const BIOME_SAND: i32 = 4;
/// Water (sea cells and spline-carved rivers).
pub const BIOME_WATER: i32 = 5;

/// All declared biome values (for validation of spline carve values).
pub const BIOMES: [i32; 6] = [
    BIOME_EMPTY,
    BIOME_GRASS,
    BIOME_DIRT,
    BIOME_STONE,
    BIOME_SAND,
    BIOME_WATER,
];

/// True when a biome value blocks movement in terrain colliders:
/// grass/dirt/stone/sand are solid ground; empty and water are not.
pub fn is_solid_biome(value: i32) -> bool {
    matches!(value, BIOME_GRASS | BIOME_DIRT | BIOME_STONE | BIOME_SAND)
}

/// Errors returned by world generation, overrides, colliders, portals
/// and import/export. Degenerate or out-of-subset input always fails
/// loudly here — never a silently truncated world.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum WorldStudioError {
    /// Generation was requested without a seed. Worlds must be
    /// reproducible from their manifest (C25 replay seam), so a seed is
    /// mandatory input, never invented from time or entropy.
    #[error("missing seed: world generation requires an explicit seed")]
    MissingSeed,
    /// A generation parameter is outside its declared valid range.
    #[error("invalid world generation parameter: {0}")]
    InvalidParam(String),
    /// The input (or requested export) is outside the declared import
    /// subset for its format.
    #[error("unsupported world format feature: {0}")]
    UnsupportedFormat(String),
    /// The input bytes are not well-formed for the declared subset.
    #[error("world parse error: {0}")]
    Parse(String),
    /// Studio state validation failed (duplicate portal id, out-of-grid
    /// override, unsupported format version, …).
    #[error("invalid world studio state: {0}")]
    InvalidState(String),
    /// A new seed would replace hand edits, but no current reviewed
    /// region diff backs the change (TASK-771 AC3). The state is left
    /// untouched; compute [`preview_regeneration`] for the region,
    /// review its diff, and adopt with that preview.
    #[error("unreviewed seed change: {0}")]
    UnreviewedChanges(String),
    /// Underlying C17 physics error while baking terrain colliders.
    #[error(transparent)]
    Physics(#[from] crate::physics::PhysicsError),
}

// ─────────────────────────────────────────────────────────────────────────
// Deterministic integer hash, RNG stream and value noise
// ─────────────────────────────────────────────────────────────────────────

/// SplitMix64 finalizer: the single integer hash behind every noise
/// lattice and RNG stream in this module. Pure `u64` arithmetic, so
/// results are identical on every platform and every run.
fn splitmix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Deterministic RNG stream (splitmix64 output sequence). Used wherever
/// generation draws sequential random values (cave fill, Poisson
/// sampling, L-system jitter): call order is fixed by the algorithms,
/// so the stream is part of the reproducibility contract.
#[derive(Debug, Clone)]
struct DetRng {
    state: u64,
}

impl DetRng {
    fn new(seed: u64, salt: u64) -> Self {
        Self {
            state: splitmix64(seed ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
        }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        splitmix64(self.state)
    }

    /// Uniform float in `[0, 1)` from the top 53 bits.
    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn next_f32(&mut self) -> f32 {
        self.next_f64() as f32
    }
}

/// Hashed value-noise lattice point in `[0, 1)`: integer hash of
/// `(seed, salt, ix, iy)` — no permutation table to version or drift.
fn lattice_value(seed: u64, salt: u64, ix: i32, iy: i32) -> f64 {
    let mut h = seed;
    h ^= salt.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= (ix as u32 as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= (iy as u32 as u64).wrapping_mul(0x85EB_CA77_C2B2_AE63);
    (splitmix64(h) >> 11) as f64 / (1u64 << 53) as f64
}

fn smoothstep(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// Seeded 2D value noise in `[0, 1)`: bilinear interpolation of the
/// hashed lattice with smoothstep weights.
fn value_noise(seed: u64, salt: u64, x: f64, y: f64) -> f64 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = smoothstep(x - ix as f64);
    let fy = smoothstep(y - iy as f64);
    let v00 = lattice_value(seed, salt, ix, iy);
    let v10 = lattice_value(seed, salt, ix + 1, iy);
    let v01 = lattice_value(seed, salt, ix, iy + 1);
    let v11 = lattice_value(seed, salt, ix + 1, iy + 1);
    let top = v00 + (v10 - v00) * fx;
    let bottom = v01 + (v11 - v01) * fx;
    top + (bottom - top) * fy
}

/// Fractal Brownian motion over [`value_noise`]: `octaves` summed
/// octaves (lacunarity 2, gain 0.5), normalized to `[0, 1)`. Pure
/// `f64` arithmetic in a fixed order — identical bits on every run.
fn fbm(seed: u64, salt: u64, x: f64, y: f64, octaves: u32) -> f64 {
    let mut sum = 0.0f64;
    let mut amp = 1.0f64;
    let mut freq = 1.0f64;
    let mut norm = 0.0f64;
    for _ in 0..octaves.max(1) {
        sum += amp * value_noise(seed, salt, x * freq, y * freq);
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm
}

// Salts separating the independent noise fields of one generation.
const SALT_ELEVATION: u64 = 0xE1E5_0001;
const SALT_MOISTURE: u64 = 0xE1E5_0002;
const SALT_CAVES: u64 = 0xE1E5_0003;
const SALT_POISSON: u64 = 0xE1E5_0004;

// ─────────────────────────────────────────────────────────────────────────
// Generation parameters
// ─────────────────────────────────────────────────────────────────────────

/// One spline carve: a C03 Catmull-Rom spline (points in grid
/// coordinates: x right, y down, row 0 = top, matching IntGrid rows)
/// stamped into the IntGrid as a disc of `radius` cells with `value`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplineCarve {
    /// Spline control points in cell coordinates.
    pub points: Vec<Vec2>,
    /// Stamp radius in cells (0 = the centreline cells only).
    pub radius: i32,
    /// Biome value stamped along the spline (e.g. [`BIOME_WATER`] for a
    /// river, [`BIOME_SAND`] for a road, [`BIOME_EMPTY`] to cut through).
    pub value: i32,
    /// Closed loop spline (the path wraps from last point to first).
    #[serde(default)]
    pub closed: bool,
}

/// L-system vegetation parameters (see the module-level rule).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LSystemParams {
    /// Expansion iterations (0 = the axiom alone; capped at 6).
    pub iterations: u32,
    /// Branching angle in degrees (1..=180).
    pub angle_deg: f32,
    /// Turtle step length in cells (0.25..=8).
    pub step: f32,
    /// Trunk base cell `(x, y)` in grid coordinates.
    pub base: (i32, i32),
}

/// Every input of one deterministic generation. `seed` is mandatory:
/// [`WorldGenParams::new`] takes it explicitly and [`Self::validate`]
/// rejects `None` (a hand-deserialized params value) with
/// [`WorldStudioError::MissingSeed`] instead of inventing entropy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldGenParams {
    /// Mandatory generation seed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// World width in cells (4..=512).
    pub width: u32,
    /// World height in cells (4..=512; area ≤ 262144).
    pub height: u32,
    /// Sea line as an elevation fraction (0..=1, default 0.66): columns
    /// whose elevation is below it flood with water up to the sea row.
    #[serde(default = "default_sea_level_frac")]
    pub sea_level_frac: f32,
    /// Initial cave fill probability inside solid ground (0..=0.9).
    #[serde(default = "default_cave_fill")]
    pub cave_fill_prob: f32,
    /// Cellular-automaton steps for caves (0 = no cave carving; ≤ 16).
    #[serde(default = "default_cave_steps")]
    pub cave_steps: u32,
    /// Spline carves applied after biomes and caves, in declared order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spline_carves: Vec<SplineCarve>,
    /// Maximum Poisson-scattered props (0 = no scatter; ≤ 4096).
    #[serde(default = "default_max_props")]
    pub max_props: u32,
    /// Minimum distance between scattered props, in cells (1..=64).
    #[serde(default = "default_prop_min_dist")]
    pub prop_min_dist: f32,
    /// L-system vegetation, when declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lsystem: Option<LSystemParams>,
    /// Tileset id stamped on the derived tile layer and in the manifest.
    #[serde(default = "default_tileset_id")]
    pub tileset_id: String,
    /// Tile size in pixels (metadata for importers; 1..=256).
    #[serde(default = "default_tile_px")]
    pub tile_width_px: u32,
    /// Tile height in pixels (metadata for importers; 1..=256).
    #[serde(default = "default_tile_px")]
    pub tile_height_px: u32,
    /// Portals placed into the generated world (authored, not generated).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub portals: Vec<Portal>,
}

fn default_sea_level_frac() -> f32 {
    0.66
}
fn default_cave_fill() -> f32 {
    0.45
}
fn default_cave_steps() -> u32 {
    4
}
fn default_max_props() -> u32 {
    24
}
fn default_prop_min_dist() -> f32 {
    2.5
}
fn default_tileset_id() -> String {
    DEFAULT_WORLD_TILESET.to_string()
}
fn default_tile_px() -> u32 {
    16
}

impl WorldGenParams {
    /// Parameters with the declared defaults for one seed and world size.
    pub fn new(seed: u64, width: u32, height: u32) -> Self {
        Self {
            seed: Some(seed),
            width,
            height,
            sea_level_frac: default_sea_level_frac(),
            cave_fill_prob: default_cave_fill(),
            cave_steps: default_cave_steps(),
            spline_carves: Vec::new(),
            max_props: default_max_props(),
            prop_min_dist: default_prop_min_dist(),
            lsystem: None,
            tileset_id: default_tileset_id(),
            tile_width_px: default_tile_px(),
            tile_height_px: default_tile_px(),
            portals: Vec::new(),
        }
    }

    /// Range validation, including the mandatory seed. Every failure is
    /// a typed [`WorldStudioError`]; generation never clamps silently.
    pub fn validate(&self) -> Result<(), WorldStudioError> {
        if self.seed.is_none() {
            return Err(WorldStudioError::MissingSeed);
        }
        let bad = |msg: String| WorldStudioError::InvalidParam(msg);
        if !(4..=512).contains(&self.width) {
            return Err(bad(format!("width {} outside 4..=512", self.width)));
        }
        if !(4..=512).contains(&self.height) {
            return Err(bad(format!("height {} outside 4..=512", self.height)));
        }
        if (self.width as u64) * (self.height as u64) > 262_144 {
            return Err(bad("world area exceeds 262144 cells".to_string()));
        }
        if !self.sea_level_frac.is_finite() || !(0.0..=1.0).contains(&self.sea_level_frac) {
            return Err(bad(format!(
                "sea_level_frac {} outside [0, 1]",
                self.sea_level_frac
            )));
        }
        if !self.cave_fill_prob.is_finite() || !(0.0..=0.9).contains(&self.cave_fill_prob) {
            return Err(bad(format!(
                "cave_fill_prob {} outside [0, 0.9]",
                self.cave_fill_prob
            )));
        }
        if self.cave_steps > 16 {
            return Err(bad(format!("cave_steps {} exceeds 16", self.cave_steps)));
        }
        if self.max_props > 4096 {
            return Err(bad(format!("max_props {} exceeds 4096", self.max_props)));
        }
        if !self.prop_min_dist.is_finite() || !(1.0..=64.0).contains(&self.prop_min_dist) {
            return Err(bad(format!(
                "prop_min_dist {} outside [1, 64]",
                self.prop_min_dist
            )));
        }
        if !(1..=256).contains(&self.tile_width_px) || !(1..=256).contains(&self.tile_height_px) {
            return Err(bad(format!(
                "tile size {}x{} outside 1..=256",
                self.tile_width_px, self.tile_height_px
            )));
        }
        for carve in &self.spline_carves {
            if carve.points.len() < 2 {
                return Err(bad("spline carve needs at least 2 points".to_string()));
            }
            if !(0..=8).contains(&carve.radius) {
                return Err(bad(format!("spline radius {} outside 0..=8", carve.radius)));
            }
            if !BIOMES.contains(&carve.value) {
                return Err(bad(format!(
                    "spline value {} is not a declared biome",
                    carve.value
                )));
            }
            for p in &carve.points {
                if !p.x.is_finite() || !p.y.is_finite() {
                    return Err(bad("spline point is non-finite".to_string()));
                }
            }
        }
        if let Some(ls) = &self.lsystem {
            if ls.iterations > 6 {
                return Err(bad(format!(
                    "l-system iterations {} exceeds 6",
                    ls.iterations
                )));
            }
            if !ls.angle_deg.is_finite() || !(1.0..=180.0).contains(&ls.angle_deg) {
                return Err(bad(format!(
                    "l-system angle {} outside [1, 180]",
                    ls.angle_deg
                )));
            }
            if !ls.step.is_finite() || !(0.25..=8.0).contains(&ls.step) {
                return Err(bad(format!("l-system step {} outside [0.25, 8]", ls.step)));
            }
        }
        validate_portals(&self.portals)?;
        Ok(())
    }
}

/// Shared portal-list validation: unique ids, non-empty regions.
fn validate_portals(portals: &[Portal]) -> Result<(), WorldStudioError> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for portal in portals {
        if portal.id.is_empty() {
            return Err(WorldStudioError::InvalidState(
                "portal id must not be empty".to_string(),
            ));
        }
        if !seen.insert(portal.id.as_str()) {
            return Err(WorldStudioError::InvalidState(format!(
                "duplicate portal id '{}'",
                portal.id
            )));
        }
        if portal.source_region.is_empty() || portal.target_region.is_empty() {
            return Err(WorldStudioError::InvalidState(format!(
                "portal '{}' regions must not be empty",
                portal.id
            )));
        }
    }
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────
// Portals, placements, manifest and the generated world
// ─────────────────────────────────────────────────────────────────────────

/// A typed link between two regions of a world: standing on
/// `source_cell` while in `source_region` transitions the actor to
/// `target_cell` in `target_region` (see [`apply_portal_transition`]).
/// With `bidirectional`, the reverse hop (from the target cell back to
/// the source) is equally valid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Portal {
    /// Stable portal identity (unique within a world/state).
    pub id: String,
    /// Region the actor must be in to use this portal forward.
    pub source_region: String,
    /// Region the actor arrives in.
    pub target_region: String,
    /// Source cell `(x, y)` in grid coordinates.
    pub source_cell: (i32, i32),
    /// Arrival cell `(x, y)` in grid coordinates.
    pub target_cell: (i32, i32),
    /// Whether the target cell also links back to the source.
    #[serde(default)]
    pub bidirectional: bool,
}

/// Result of a portal hop: where the actor ended up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalTransition {
    /// Portal that fired.
    pub portal_id: String,
    /// Region after the hop.
    pub region: String,
    /// Cell after the hop `(x, y)`.
    pub cell: (i32, i32),
}

/// How a prefab placement entered the world (provenance for review).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlacementSource {
    /// Scattered by the Poisson-disc generator.
    Poisson,
    /// Grown by the L-system turtle walk.
    LSystem,
    /// Placed by hand (or by an importer) outside the generators.
    Authored,
}

/// One prefab instance placed on the object layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrefabPlacement {
    /// Prefab identity (e.g. `"prop.3"`, `"vegetation.tree"`, `"entity_7"`).
    pub prefab_id: String,
    /// Cell `(x, y)` in grid coordinates.
    pub cell: (i32, i32),
    /// Placement provenance.
    pub source: PlacementSource,
}

/// Where a world came from: the C09 reproducibility manifest. A
/// generated world always carries `seed: Some(..)` and
/// `generator_version == WORLD_GENERATOR_VERSION`; an imported world
/// carries `seed: None` and version 0 (it was not generated). The
/// `world_hash` is the canonical content hash ([`GeneratedWorld::world_hash`])
/// at build time — the value C25 replay asserts against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldManifest {
    /// Generator algorithm version (0 for imported worlds).
    pub generator_version: u32,
    /// Mandatory generation seed (`None` only for imported worlds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// World width in cells.
    pub width: u32,
    /// World height in cells.
    pub height: u32,
    /// Tile width in pixels.
    pub tile_width_px: u32,
    /// Tile height in pixels.
    pub tile_height_px: u32,
    /// Tileset id of the derived tile layer.
    pub tileset_id: String,
    /// Canonical content hash (lowercase SHA-256 hex) at build time.
    pub world_hash: String,
}

/// An LDtk AutoLayer rule definition preserved through import/export.
/// Rules are data in the declared subset; applying them is NOT_RUN
/// (see the module docs) — the applied autotile is the Mask16 Wang
/// derivation over the IntGrid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedAutoRule {
    /// 3×3 pattern, row-major (-1 any, 0 empty, 1 filled).
    pub pattern: [i32; 9],
    /// Tileset-relative tile ids placed when the pattern matches.
    #[serde(default)]
    pub tile_ids: Vec<i32>,
    /// Probability of firing (0..=1).
    #[serde(default)]
    pub chance: f32,
}

/// One fully materialized world: manifest + layered content. This is
/// the artifact generation produces, importers produce and exporters
/// consume; equality of two worlds is content equality (the roundtrip
/// criterion).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneratedWorld {
    /// Reproducibility manifest.
    pub manifest: WorldManifest,
    /// Level identifier (`"Level"` for generated worlds, the LDtk level
    /// identifier for LDtk imports).
    #[serde(default = "default_level_id")]
    pub level_id: String,
    /// Biome/material IntGrid (sparse: empty cells are absent).
    pub int_grid: IntGridLayer,
    /// Wang-derived (or imported) tile layer.
    pub tile_layer: TileLayer,
    /// Prefab placements on the object layer (canonically sorted).
    #[serde(default)]
    pub objects: Vec<PrefabPlacement>,
    /// Portals defined in this world.
    #[serde(default)]
    pub portals: Vec<Portal>,
    /// LDtk AutoLayer rules preserved verbatim (empty for generated
    /// and Tiled worlds).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_rules: Vec<ImportedAutoRule>,
}

fn default_level_id() -> String {
    "Level".to_string()
}

impl GeneratedWorld {
    /// Biome value at `(x, y)`; empty/absent cells read as
    /// [`BIOME_EMPTY`], out-of-grid reads as empty too.
    pub fn value_at(&self, x: i32, y: i32) -> i32 {
        self.int_grid
            .get_cell(x, y)
            .map(|c| c.value)
            .unwrap_or(BIOME_EMPTY)
    }

    /// Canonical content hash: SHA-256 over a framed encoding of the
    /// manifest identity plus every layer's content in sorted order.
    /// `HashMap` storage order never leaks into the hash, so equal
    /// worlds hash equally in any process.
    pub fn world_hash(&self) -> String {
        fn frame(hasher: &mut Sha256, bytes: &[u8]) {
            hasher.update((bytes.len() as u64).to_le_bytes());
            hasher.update(bytes);
        }
        let m = &self.manifest;
        let mut hasher = Sha256::new();
        frame(&mut hasher, &m.generator_version.to_le_bytes());
        frame(
            &mut hasher,
            &m.seed.map(|s| s.to_le_bytes()).unwrap_or_default(),
        );
        frame(&mut hasher, &m.width.to_le_bytes());
        frame(&mut hasher, &m.height.to_le_bytes());
        frame(&mut hasher, &m.tile_width_px.to_le_bytes());
        frame(&mut hasher, &m.tile_height_px.to_le_bytes());
        frame(&mut hasher, m.tileset_id.as_bytes());
        frame(&mut hasher, self.level_id.as_bytes());
        // IntGrid cells, sorted by (y, x).
        let mut cells: Vec<&IntGridCell> = self.int_grid.values.values().collect();
        cells.sort_by_key(|c| (c.y, c.x));
        frame(&mut hasher, &(cells.len() as u64).to_le_bytes());
        for c in cells {
            frame(&mut hasher, &c.x.to_le_bytes());
            frame(&mut hasher, &c.y.to_le_bytes());
            frame(&mut hasher, &c.value.to_le_bytes());
            frame(
                &mut hasher,
                c.identifier.as_deref().unwrap_or("").as_bytes(),
            );
        }
        // Tile layer entries, sorted by (y, x).
        let mut tiles: Vec<((i32, i32), &TileRef)> = self
            .tile_layer
            .grid
            .iter()
            .map(|(coord, t)| ((coord.x, coord.y), t))
            .collect();
        tiles.sort_by_key(|(coord, _)| (coord.1, coord.0));
        frame(&mut hasher, &(tiles.len() as u64).to_le_bytes());
        for ((x, y), t) in tiles {
            frame(&mut hasher, &x.to_le_bytes());
            frame(&mut hasher, &y.to_le_bytes());
            frame(&mut hasher, t.tileset_id.as_bytes());
            frame(&mut hasher, &t.local_index.to_le_bytes());
        }
        // Objects, sorted by (cell, prefab).
        let mut objects: Vec<&PrefabPlacement> = self.objects.iter().collect();
        objects.sort_by(|a, b| a.cell.cmp(&b.cell).then(a.prefab_id.cmp(&b.prefab_id)));
        frame(&mut hasher, &(objects.len() as u64).to_le_bytes());
        for o in objects {
            frame(&mut hasher, &o.cell.0.to_le_bytes());
            frame(&mut hasher, &o.cell.1.to_le_bytes());
            frame(&mut hasher, o.prefab_id.as_bytes());
        }
        // Portals, sorted by id.
        let mut portals: Vec<&Portal> = self.portals.iter().collect();
        portals.sort_by(|a, b| a.id.cmp(&b.id));
        frame(&mut hasher, &(portals.len() as u64).to_le_bytes());
        for p in portals {
            frame(&mut hasher, p.id.as_bytes());
            frame(&mut hasher, p.source_region.as_bytes());
            frame(&mut hasher, p.target_region.as_bytes());
            frame(&mut hasher, &p.source_cell.0.to_le_bytes());
            frame(&mut hasher, &p.source_cell.1.to_le_bytes());
            frame(&mut hasher, &p.target_cell.0.to_le_bytes());
            frame(&mut hasher, &p.target_cell.1.to_le_bytes());
            frame(&mut hasher, &[u8::from(p.bidirectional)]);
        }
        // Auto rules, in declared order.
        frame(&mut hasher, &(self.auto_rules.len() as u64).to_le_bytes());
        for r in &self.auto_rules {
            for v in r.pattern {
                frame(&mut hasher, &v.to_le_bytes());
            }
            frame(&mut hasher, &(r.tile_ids.len() as u64).to_le_bytes());
            for t in &r.tile_ids {
                frame(&mut hasher, &t.to_le_bytes());
            }
            frame(&mut hasher, &r.chance.to_bits().to_le_bytes());
        }
        hex::encode(hasher.finalize())
    }

    /// Refresh the manifest hash after content mutation (generation and
    /// import call this before publishing a world).
    pub fn refresh_manifest_hash(&mut self) {
        let hash = self.world_hash();
        self.manifest.world_hash = hash;
    }

    /// Canonical JSON bytes for the C02 candidate artifact: the same
    /// value as serde JSON, but with every map emitted in sorted order
    /// so identical worlds produce byte-identical artifacts (the raw
    /// `HashMap` serde order is per-process and must not leak into a
    /// published fingerprint).
    pub fn to_canonical_json(&self) -> String {
        let mut cells: Vec<&IntGridCell> = self.int_grid.values.values().collect();
        cells.sort_by_key(|c| (c.y, c.x));
        let cell_values: Vec<serde_json::Value> = cells
            .iter()
            .map(|c| {
                serde_json::json!({
                    "x": c.x, "y": c.y, "value": c.value,
                    "identifier": c.identifier,
                })
            })
            .collect();
        let mut tiles: Vec<(&TileCoord, &TileRef)> = self.tile_layer.grid.iter().collect();
        tiles.sort_by_key(|(coord, _)| (coord.y, coord.x));
        let tile_values: Vec<serde_json::Value> = tiles
            .iter()
            .map(|(coord, t)| {
                serde_json::json!({
                    "x": coord.x, "y": coord.y,
                    "tileset_id": t.tileset_id, "local_index": t.local_index,
                })
            })
            .collect();
        let mut objects: Vec<&PrefabPlacement> = self.objects.iter().collect();
        objects.sort_by(|a, b| a.cell.cmp(&b.cell).then(a.prefab_id.cmp(&b.prefab_id)));
        let object_values: Vec<serde_json::Value> = objects
            .iter()
            .map(|o| {
                serde_json::json!({
                    "prefab_id": o.prefab_id, "cell": o.cell, "source": o.source,
                })
            })
            .collect();
        let mut portals: Vec<&Portal> = self.portals.iter().collect();
        portals.sort_by(|a, b| a.id.cmp(&b.id));
        let portal_values: Vec<serde_json::Value> = portals
            .iter()
            .map(|p| serde_json::to_value(p).unwrap_or(serde_json::Value::Null))
            .collect();
        serde_json::json!({
            "manifest": serde_json::to_value(&self.manifest)
                .unwrap_or(serde_json::Value::Null),
            "level_id": self.level_id,
            "int_grid_cells": cell_values,
            "tiles": tile_values,
            "objects": object_values,
            "portals": portal_values,
            "auto_rules": serde_json::to_value(&self.auto_rules)
                .unwrap_or(serde_json::Value::Null),
        })
        .to_string()
    }

    /// Structural validation: dimensions agree across layers, portals
    /// valid, objects in bounds. Content hashes are *not* rechecked
    /// here (the manifest hash is a build-time record).
    pub fn validate(&self) -> Result<(), WorldStudioError> {
        let bad = |msg: String| WorldStudioError::InvalidState(msg);
        if self.int_grid.grid_width != self.manifest.width
            || self.int_grid.grid_height != self.manifest.height
        {
            return Err(bad("int-grid dimensions disagree with manifest".to_string()));
        }
        if self.tile_layer.grid_width != self.manifest.width
            || self.tile_layer.grid_height != self.manifest.height
        {
            return Err(bad(
                "tile-layer dimensions disagree with manifest".to_string()
            ));
        }
        validate_portals(&self.portals)?;
        let (w, h) = (self.manifest.width as i32, self.manifest.height as i32);
        for o in &self.objects {
            if o.cell.0 < 0 || o.cell.1 < 0 || o.cell.0 >= w || o.cell.1 >= h {
                return Err(bad(format!(
                    "placement '{}' at {:?} outside the world",
                    o.prefab_id, o.cell
                )));
            }
        }
        Ok(())
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Wang tile derivation (Mask16, zero incompatible edges by construction)
// ─────────────────────────────────────────────────────────────────────────

/// Wang mask of one cell: bit 0 (N) set when the north neighbour holds
/// the same biome value, bit 1 (E), bit 2 (S), bit 3 (W) likewise.
/// Out-of-grid neighbours count as different.
pub fn wang_mask(grid: &dyn Fn(i32, i32) -> i32, x: i32, y: i32) -> u32 {
    let v = grid(x, y);
    let mut mask = 0u32;
    if grid(x, y - 1) == v {
        mask |= 1;
    }
    if grid(x + 1, y) == v {
        mask |= 2;
    }
    if grid(x, y + 1) == v {
        mask |= 4;
    }
    if grid(x - 1, y) == v {
        mask |= 8;
    }
    mask
}

/// Tile index of a Wang cell: `biome * 16 + mask` (16 tiles per biome).
pub fn wang_tile_index(biome: i32, mask: u32) -> u32 {
    (biome.max(0) as u32) * 16 + (mask & 0xF)
}

/// Derive the tile layer of a world from its IntGrid: every non-empty
/// cell paints its Mask16 Wang tile. Adjacent cells agree on their
/// shared edge bit by construction (`east == west` of the neighbour,
/// `north == south` of the neighbour), so incompatible edges are zero
/// for any grid — the derivation, not a repair pass, guarantees it.
pub fn derive_wang_tiles(int_grid: &IntGridLayer, tileset_id: &str, layer_id: &str) -> TileLayer {
    let mut layer = TileLayer::with_dimensions(
        LayerId::new(layer_id.to_string()),
        "Wang Tiles".to_string(),
        TilesetId::new(tileset_id.to_string()),
        int_grid.grid_width,
        int_grid.grid_height,
    );
    let value_at = |x: i32, y: i32| -> i32 {
        int_grid
            .get_cell(x, y)
            .map(|c| c.value)
            .unwrap_or(BIOME_EMPTY)
    };
    let mut painted: Vec<IntGridCell> = int_grid.values.values().cloned().collect();
    painted.sort_by_key(|c| (c.y, c.x));
    for cell in painted {
        if cell.value == BIOME_EMPTY {
            continue;
        }
        let mask = wang_mask(&value_at, cell.x, cell.y);
        layer.paint_tile(
            TileCoord::new(cell.x, cell.y),
            TileRef {
                tileset_id: tileset_id.to_string(),
                local_index: wang_tile_index(cell.value, mask),
            },
        );
    }
    layer
}

// ─────────────────────────────────────────────────────────────────────────
// Generation: biomes, caves, splines, Poisson scatter, L-system
// ─────────────────────────────────────────────────────────────────────────

/// Dense grid used inside generation (row-major, y down). Generation
/// works dense and only materializes the sparse [`IntGridLayer`] at the
/// end, so rules never depend on `HashMap` order.
struct DenseGrid {
    width: i32,
    height: i32,
    cells: Vec<i32>,
}

impl DenseGrid {
    fn new(width: i32, height: i32) -> Self {
        Self {
            width,
            height,
            cells: vec![BIOME_EMPTY; (width.max(0) * height.max(0)) as usize],
        }
    }
    fn idx(&self, x: i32, y: i32) -> usize {
        (y * self.width + x) as usize
    }
    fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.width && y < self.height
    }
    fn get(&self, x: i32, y: i32) -> i32 {
        if self.in_bounds(x, y) {
            self.cells[self.idx(x, y)]
        } else {
            BIOME_EMPTY
        }
    }
    fn set(&mut self, x: i32, y: i32, v: i32) {
        if self.in_bounds(x, y) {
            let i = self.idx(x, y);
            self.cells[i] = v;
        }
    }
}

/// Generate a world deterministically from `params` (seed mandatory).
///
/// Pipeline, in order: biome heightmap → cave cellular automata →
/// spline carves → Poisson prop scatter → L-system vegetation → Wang
/// tile derivation. Portals come verbatim from `params.portals`.
/// Same `(seed, WORLD_GENERATOR_VERSION, params)` ⇒ identical world
/// and identical canonical hash, in any process.
pub fn generate(params: &WorldGenParams) -> Result<GeneratedWorld, WorldStudioError> {
    params.validate()?;
    let seed = params.seed.expect("validate() rejects a missing seed");
    let (w, h) = (params.width as i32, params.height as i32);
    let mut grid = DenseGrid::new(w, h);

    // (a) Biomes by elevation + moisture. Elevation is a per-column fBm
    // profile; the surface row is `(h-1) - floor(elev * (h-1))`.
    let sea_row = (h - 1) - ((params.sea_level_frac as f64) * (h - 1) as f64).floor() as i32;
    for x in 0..w {
        let elev = fbm(seed, SALT_ELEVATION, x as f64 * 0.045, 3.7, 4);
        let surf =
            ((h - 1) as f64 - (elev * (h - 1) as f64).floor()).clamp(0.0, (h - 1) as f64) as i32;
        let mut top_biome = BIOME_GRASS;
        for y in 0..h {
            if y < surf {
                // Air, except flooded low columns at/below the sea row.
                if y >= sea_row && elev < params.sea_level_frac as f64 {
                    grid.set(x, y, BIOME_WATER);
                }
                continue;
            }
            let depth = y - surf;
            let moisture = fbm(seed, SALT_MOISTURE, x as f64 * 0.06, y as f64 * 0.06, 4);
            let value = if depth == 0 {
                top_biome = if (elev < params.sea_level_frac as f64 && moisture > 0.35)
                    || moisture < 0.30
                {
                    BIOME_SAND
                } else {
                    BIOME_GRASS
                };
                top_biome
            } else if depth == 1 {
                if top_biome == BIOME_SAND {
                    BIOME_SAND
                } else {
                    BIOME_DIRT
                }
            } else if depth == 2 {
                BIOME_DIRT
            } else {
                BIOME_STONE
            };
            grid.set(x, y, value);
        }
    }

    // (b) Caves inside the solid mask only.
    if params.cave_steps > 0 {
        apply_caves(&mut grid, seed, params.cave_fill_prob, params.cave_steps);
    }

    // (d) Spline carves in declared order (later carves win overlaps).
    for carve in &params.spline_carves {
        apply_spline_carve(&mut grid, carve)?;
    }

    // Materialize the sparse IntGrid (row-major scan, empty skipped).
    let mut int_grid = IntGridLayer::new(
        LayerId::new("world_biomes".to_string()),
        "Biomes".to_string(),
    )
    .with_identifier("Biomes")
    .with_dimensions(params.width, params.height);
    for y in 0..h {
        for x in 0..w {
            let v = grid.get(x, y);
            if v != BIOME_EMPTY {
                int_grid.values.insert(
                    IntGridCoord::new(x, y),
                    IntGridCell {
                        x,
                        y,
                        value: v,
                        identifier: Some(biome_identifier(v).to_string()),
                    },
                );
            }
        }
    }

    // (c) Poisson-scattered props on surface cells.
    let mut objects: Vec<PrefabPlacement> = Vec::new();
    if params.max_props > 0 {
        let valid: BTreeSet<(i32, i32)> = surface_cells(&grid);
        let cells = poisson_disc(
            &valid,
            params.width as f32,
            params.height as f32,
            params.prop_min_dist,
            params.max_props as usize,
            seed,
        );
        for (i, cell) in cells.iter().enumerate() {
            objects.push(PrefabPlacement {
                prefab_id: format!("{PROP_PREFAB_PREFIX}.{}", i + 1),
                cell: *cell,
                source: PlacementSource::Poisson,
            });
        }
    }

    // (e) L-system vegetation endpoints.
    if let Some(ls) = &params.lsystem {
        for cell in lsystem_endpoints(ls, w, h) {
            if !is_solid_biome(grid.get(cell.0, cell.1)) {
                objects.push(PrefabPlacement {
                    prefab_id: VEGETATION_PREFAB.to_string(),
                    cell,
                    source: PlacementSource::LSystem,
                });
            }
        }
    }
    objects.sort_by(|a, b| a.cell.cmp(&b.cell).then(a.prefab_id.cmp(&b.prefab_id)));
    objects.dedup_by(|a, b| a.cell == b.cell && a.prefab_id == b.prefab_id);

    let tile_layer = derive_wang_tiles(&int_grid, &params.tileset_id, "world_tiles");
    let mut world = GeneratedWorld {
        manifest: WorldManifest {
            generator_version: WORLD_GENERATOR_VERSION,
            seed: Some(seed),
            width: params.width,
            height: params.height,
            tile_width_px: params.tile_width_px,
            tile_height_px: params.tile_height_px,
            tileset_id: params.tileset_id.clone(),
            world_hash: String::new(),
        },
        level_id: default_level_id(),
        int_grid,
        tile_layer,
        objects,
        portals: params.portals.clone(),
        auto_rules: Vec::new(),
    };
    world.refresh_manifest_hash();
    world.validate()?;
    Ok(world)
}

/// Stable string identifier of a biome value (IntGrid cell identifiers,
/// LDtk `intGridDef` names).
pub fn biome_identifier(value: i32) -> &'static str {
    match value {
        BIOME_GRASS => "grass",
        BIOME_DIRT => "dirt",
        BIOME_STONE => "stone",
        BIOME_SAND => "sand",
        BIOME_WATER => "water",
        _ => "empty",
    }
}

/// Reverse of [`biome_identifier`] for importers; `None` for names
/// outside the declared biome vocabulary.
pub fn biome_from_identifier(name: &str) -> Option<i32> {
    match name {
        "empty" => Some(BIOME_EMPTY),
        "grass" => Some(BIOME_GRASS),
        "dirt" => Some(BIOME_DIRT),
        "stone" => Some(BIOME_STONE),
        "sand" => Some(BIOME_SAND),
        "water" => Some(BIOME_WATER),
        _ => None,
    }
}

/// Cave cellular automata over the solid mask. Initial fill: each solid
/// cell survives with probability `1 - fill` (a seeded draw in row-major
/// order) and is carved otherwise. Each step: a mask cell is solid iff
/// at least 5 of its 3×3 neighbourhood (itself included) are solid.
/// Postconditions (declared guarantee): no isolated single-cell cave
/// pockets, and if the result would erase all solid or all cave cells
/// the original solid mask is restored.
fn apply_caves(grid: &mut DenseGrid, seed: u64, fill_prob: f32, steps: u32) {
    let original: Vec<bool> = grid.cells.iter().map(|&v| is_solid_biome(v)).collect();
    let mut rng = DetRng::new(seed, SALT_CAVES);
    let mut solid: Vec<bool> = Vec::with_capacity(original.len());
    for (i, &was_solid) in original.iter().enumerate() {
        let _ = i;
        if was_solid {
            solid.push(rng.next_f32() >= fill_prob);
        } else {
            solid.push(false);
        }
    }
    let (w, h) = (grid.width, grid.height);
    let at = |state: &[bool], x: i32, y: i32| -> bool {
        if x < 0 || y < 0 || x >= w || y >= h {
            // Outside the mask counts solid: caves stay enclosed.
            true
        } else {
            state[(y * w + x) as usize]
        }
    };
    for _ in 0..steps {
        let mut next = vec![false; solid.len()];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                if !original[i] {
                    continue;
                }
                let mut count = 0u32;
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if at(&solid, x + dx, y + dy) {
                            count += 1;
                        }
                    }
                }
                next[i] = count >= 5;
            }
        }
        solid = next;
    }
    // Remove isolated single-cell pockets (empty mask cell whose four
    // orthogonal neighbours are all solid/outside).
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if original[i] && !solid[i] {
                let neighbours_empty =
                    [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]
                        .iter()
                        .any(|&(nx, ny)| {
                            nx >= 0 && ny >= 0 && nx < w && ny < h && !solid[(ny * w + nx) as usize]
                        });
                if !neighbours_empty {
                    solid[i] = true;
                }
            }
        }
    }
    let solid_left = original
        .iter()
        .zip(solid.iter())
        .filter(|pair| *pair.0 && *pair.1)
        .count();
    let cave_left = original
        .iter()
        .zip(solid.iter())
        .filter(|pair| *pair.0 && !*pair.1)
        .count();
    let final_solid = if solid_left == 0 || cave_left == 0 {
        original.clone()
    } else {
        solid
    };
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if original[i] && !final_solid[i] {
                grid.set(x, y, BIOME_EMPTY);
            }
        }
    }
}

/// Surface cells of a dense grid: solid cells whose cell above is not
/// solid (terrain tops, including cave ceilings). The valid set for
/// prop scatter.
fn surface_cells(grid: &DenseGrid) -> BTreeSet<(i32, i32)> {
    let mut out = BTreeSet::new();
    for y in 0..grid.height {
        for x in 0..grid.width {
            if is_solid_biome(grid.get(x, y)) && !is_solid_biome(grid.get(x, y - 1)) {
                out.insert((x, y));
            }
        }
    }
    out
}

/// Stamp one spline carve: flatten the Catmull-Rom path (C03), resample
/// every polyline segment every ¼ cell so straight runs stamp densely,
/// and paint a disc of `radius` around each sample (cell centres within
/// `radius + 0.5`). Out-of-grid samples stamp nothing (clipped, never
/// an error — the centreline inside the grid is what tests assert).
fn apply_spline_carve(grid: &mut DenseGrid, carve: &SplineCarve) -> Result<(), WorldStudioError> {
    let path = Path2D::from_catmull_rom(&carve.points, carve.closed);
    let subs = path
        .flatten(0.25)
        .map_err(|e| WorldStudioError::Parse(format!("spline flatten failed: {e}")))?;
    let stamp = |grid: &mut DenseGrid, cx: f32, cy: f32| {
        let r = carve.radius;
        let reach = r as f32 + 0.5;
        for dy in -r - 1..=r + 1 {
            for dx in -r - 1..=r + 1 {
                let cell_x = cx.floor() as i32 + dx;
                let cell_y = cy.floor() as i32 + dy;
                let dist = (((cell_x as f32 + 0.5) - cx).powi(2)
                    + ((cell_y as f32 + 0.5) - cy).powi(2))
                .sqrt();
                if dist <= reach {
                    grid.set(cell_x, cell_y, carve.value);
                }
            }
        }
    };
    for sub in &subs {
        let pts = &sub.points;
        if pts.is_empty() {
            continue;
        }
        if pts.len() == 1 {
            stamp(grid, pts[0].x, pts[0].y);
            continue;
        }
        let segments: &[(Vec2, Vec2)] = if sub.closed {
            // flatten() repeats the start point on Close; treat pairs
            // uniformly (a duplicated end stamps the start cell again).
            &pts.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()
        } else {
            &pts.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()
        };
        for &(a, b) in segments {
            let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
            let n = (len / 0.25).ceil().max(1.0) as u32;
            for i in 0..=n {
                let t = i as f32 / n as f32;
                stamp(grid, a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            }
        }
    }
    Ok(())
}

/// Poisson-disc scatter (Bridson) restricted to `valid` cells.
///
/// Samples the annulus `[min_dist, 2·min_dist)` around active points in
/// the continuous `[0, width) × [0, height)` domain, snaps candidates
/// to cell centres, and accepts a candidate only when it is a valid
/// cell, unoccupied, and at least `min_dist` from every accepted point
/// in **both** continuous and snapped-centre distance — so the emitted
/// cells themselves honour the declared minimum distance. Deterministic
/// for a given seed; `max_points` caps the result. Returns cells sorted.
pub fn poisson_disc(
    valid: &BTreeSet<(i32, i32)>,
    width: f32,
    height: f32,
    min_dist: f32,
    max_points: usize,
    seed: u64,
) -> Vec<(i32, i32)> {
    if valid.is_empty() || max_points == 0 || min_dist <= 0.0 || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let mut rng = DetRng::new(seed, SALT_POISSON);
    let dist2 = |a: (f32, f32), b: (f32, f32)| -> f32 { (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2) };
    let far_enough =
        |points: &[(f32, f32)], cells: &[(i32, i32)], p: (f32, f32), cell: (i32, i32)| -> bool {
            let centre = (cell.0 as f32 + 0.5, cell.1 as f32 + 0.5);
            points.iter().all(|&q| dist2(p, q) >= min_dist * min_dist)
                && cells.iter().all(|&c| {
                    dist2(centre, (c.0 as f32 + 0.5, c.1 as f32 + 0.5)) >= min_dist * min_dist
                })
        };

    // First point: uniform sample over the valid cells (sorted order).
    let valid_vec: Vec<(i32, i32)> = valid.iter().copied().collect();
    let first = valid_vec[(rng.next_f64() * valid_vec.len() as f64).floor() as usize];
    let mut points: Vec<(f32, f32)> = vec![(first.0 as f32 + 0.5, first.1 as f32 + 0.5)];
    let mut cells: Vec<(i32, i32)> = vec![first];
    let mut occupied: BTreeSet<(i32, i32)> = BTreeSet::from([first]);
    let mut active: Vec<usize> = vec![0];

    while !active.is_empty() && cells.len() < max_points {
        let active_idx = (rng.next_f64() * active.len() as f64).floor() as usize;
        let anchor = points[active[active_idx.min(active.len() - 1)]];
        let mut accepted = false;
        for _ in 0..30 {
            if cells.len() >= max_points {
                break;
            }
            let radius = min_dist * (1.0 + rng.next_f32());
            let angle = rng.next_f32() * std::f32::consts::TAU;
            let p = (
                anchor.0 + radius * angle.cos(),
                anchor.1 + radius * angle.sin(),
            );
            if p.0 < 0.0 || p.1 < 0.0 || p.0 >= width || p.1 >= height {
                continue;
            }
            let cell = (p.0.floor() as i32, p.1.floor() as i32);
            // Sampled cell first; when it is not valid (the usual case
            // on thin surface sets), snap to the nearest valid cell
            // within the 5×5 neighbourhood — still annulus-driven, but
            // the scatter actually lands on terrain.
            let mut candidates: Vec<(i32, i32)> = Vec::new();
            if valid.contains(&cell) && !occupied.contains(&cell) {
                candidates.push(cell);
            } else {
                for dy in -2..=2 {
                    for dx in -2..=2 {
                        let cand = (cell.0 + dx, cell.1 + dy);
                        if valid.contains(&cand) && !occupied.contains(&cand) {
                            candidates.push(cand);
                        }
                    }
                }
                candidates.sort_by_key(|&c| {
                    let centre = (c.0 as f32 + 0.5, c.1 as f32 + 0.5);
                    (dist2(centre, p) * 1000.0) as i64
                });
            }
            for cand in candidates {
                let centre = (cand.0 as f32 + 0.5, cand.1 as f32 + 0.5);
                if far_enough(&points, &cells, centre, cand) {
                    occupied.insert(cand);
                    cells.push(cand);
                    points.push(centre);
                    active.push(points.len() - 1);
                    accepted = true;
                    break;
                }
            }
        }
        if !accepted {
            active.swap_remove(active_idx.min(active.len() - 1));
        }
    }
    cells.sort();
    cells
}

/// L-system expansion of the declared tree rule (axiom `F`,
/// `F → FF+[+F-F-F]-[-F+F+F]`). Returns the expansion string; the
/// caller walks it. Exposed so tests can pin the expansion itself.
pub fn lsystem_expand(iterations: u32) -> String {
    let mut current = String::from("F");
    for _ in 0..iterations {
        let mut next = String::with_capacity(current.len() * 2);
        for ch in current.chars() {
            if ch == 'F' {
                next.push_str("FF+[+F-F-F]-[-F+F+F]");
            } else {
                next.push(ch);
            }
        }
        current = next;
        if current.len() > 500_000 {
            break;
        }
    }
    current
}

/// Turtle-walk the expanded L-system from `base` (heading up: decreasing
/// y in grid coordinates) and collect the endpoint cell of every `F`
/// segment, in walk order, deduplicated, clipped to the grid.
/// Segments that leave the grid are walked but not collected.
pub fn lsystem_endpoints(params: &LSystemParams, width: i32, height: i32) -> Vec<(i32, i32)> {
    let program = lsystem_expand(params.iterations);
    let angle = params.angle_deg.to_radians();
    let mut pos = (params.base.0 as f32 + 0.5, params.base.1 as f32 + 0.5);
    // Heading angle from straight up, clockwise positive in y-down space:
    // direction = (sin θ, -cos θ).
    let mut heading: f32 = 0.0;
    let mut stack: Vec<((f32, f32), f32)> = Vec::new();
    let mut seen: BTreeSet<(i32, i32)> = BTreeSet::new();
    let mut out: Vec<(i32, i32)> = Vec::new();
    for ch in program.chars() {
        match ch {
            'F' => {
                let dir = (heading.sin(), -heading.cos());
                pos = (pos.0 + dir.0 * params.step, pos.1 + dir.1 * params.step);
                let cell = (pos.0.floor() as i32, pos.1.floor() as i32);
                if cell.0 >= 0
                    && cell.1 >= 0
                    && cell.0 < width
                    && cell.1 < height
                    && seen.insert(cell)
                {
                    out.push(cell);
                }
            }
            '+' => heading += angle,
            '-' => heading -= angle,
            '[' => stack.push((pos, heading)),
            ']' => {
                if let Some((p, h)) = stack.pop() {
                    pos = p;
                    heading = h;
                }
            }
            _ => {}
        }
    }
    out
}

// ─────────────────────────────────────────────────────────────────────────
// Overrides, studio state and regeneration
// ─────────────────────────────────────────────────────────────────────────

/// One hand edit over a generated cell, with full provenance. Overrides
/// are the only hand edits regeneration promises to keep (see the
/// module-level policy).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CellOverride {
    /// Cell `(x, y)` in grid coordinates.
    pub cell: (i32, i32),
    /// Hand-authored biome value (0 clears the cell to empty).
    pub value: i32,
    /// Optional IntGrid identifier for the value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
    /// Who made the edit (typed authorship).
    pub author: Principal,
    /// When the edit was made.
    pub at: Timestamp,
    /// Why the edit exists (reviewable provenance, may be empty).
    #[serde(default)]
    pub reason: String,
}

/// Apply overrides on top of a world's IntGrid and re-derive its Wang
/// tile layer from the effective grid, then refresh the manifest hash.
/// The tile layer identity/dimensions are preserved. Object placements
/// and portals are untouched (declared policy).
pub fn apply_overrides(world: &mut GeneratedWorld, overrides: &[CellOverride]) {
    for ov in overrides {
        let (x, y) = ov.cell;
        if ov.value == BIOME_EMPTY {
            world.int_grid.values.remove(&IntGridCoord::new(x, y));
        } else {
            let identifier = ov
                .identifier
                .clone()
                .or_else(|| Some(biome_identifier(ov.value).to_string()));
            world.int_grid.values.insert(
                IntGridCoord::new(x, y),
                IntGridCell {
                    x,
                    y,
                    value: ov.value,
                    identifier,
                },
            );
        }
    }
    let tileset_id = world.manifest.tileset_id.clone();
    let layer_id = world.tile_layer.id.as_str().to_string();
    world.tile_layer = derive_wang_tiles(&world.int_grid, &tileset_id, &layer_id);
    world.refresh_manifest_hash();
}

/// Persisted World Studio state: last generation parameters, cell
/// overrides (with provenance) and portals. Regeneration is a pure
/// function of this state ([`regenerate_from_state`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldStudioState {
    /// Schema version of this state (see [`WORLD_STUDIO_FORMAT_VERSION`]).
    #[serde(default = "default_world_version")]
    pub version: u32,
    /// Parameters of the last generation (`None` = never generated).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<WorldGenParams>,
    /// Hand edits, at most one per cell, sorted by cell.
    #[serde(default)]
    pub overrides: Vec<CellOverride>,
    /// Authored portals (also mirrored into generation parameters at
    /// regeneration time so the generated world carries them).
    #[serde(default)]
    pub portals: Vec<Portal>,
}

fn default_world_version() -> u32 {
    WORLD_STUDIO_FORMAT_VERSION
}

impl Default for WorldStudioState {
    fn default() -> Self {
        Self {
            version: WORLD_STUDIO_FORMAT_VERSION,
            params: None,
            overrides: Vec::new(),
            portals: Vec::new(),
        }
    }
}

impl WorldStudioState {
    /// Record (or replace) the hand edit of one cell. Painting a cell
    /// outside the generation grid is a typed error.
    pub fn paint_override(
        &mut self,
        cell: (i32, i32),
        value: i32,
        author: Principal,
        at: Timestamp,
        reason: impl Into<String>,
    ) -> Result<(), WorldStudioError> {
        if let Some(params) = &self.params {
            let (w, h) = (params.width as i32, params.height as i32);
            if cell.0 < 0 || cell.1 < 0 || cell.0 >= w || cell.1 >= h {
                return Err(WorldStudioError::InvalidState(format!(
                    "override cell {cell:?} outside the {}x{} grid",
                    params.width, params.height
                )));
            }
        }
        if !BIOMES.contains(&value) {
            return Err(WorldStudioError::InvalidParam(format!(
                "override value {value} is not a declared biome"
            )));
        }
        let entry = CellOverride {
            cell,
            value,
            identifier: Some(biome_identifier(value).to_string()),
            author,
            at,
            reason: reason.into(),
        };
        match self.overrides.iter_mut().find(|o| o.cell == cell) {
            Some(slot) => *slot = entry,
            None => {
                self.overrides.push(entry);
                self.overrides.sort_by_key(|o| o.cell);
            }
        }
        Ok(())
    }

    /// Remove the override of one cell, returning it with provenance.
    pub fn clear_override(&mut self, cell: (i32, i32)) -> Option<CellOverride> {
        let pos = self.overrides.iter().position(|o| o.cell == cell)?;
        Some(self.overrides.remove(pos))
    }

    /// Remove every override (the explicit "lose hand edits" action).
    pub fn clear_all_overrides(&mut self) -> Vec<CellOverride> {
        std::mem::take(&mut self.overrides)
    }

    /// The recorded override of one cell, if any.
    pub fn override_at(&self, cell: (i32, i32)) -> Option<&CellOverride> {
        self.overrides.iter().find(|o| o.cell == cell)
    }

    /// Replace the authored portal list (validated; on error the state
    /// is unchanged).
    pub fn set_portals(&mut self, portals: Vec<Portal>) -> Result<(), WorldStudioError> {
        validate_portals(&portals)?;
        self.portals = portals;
        Ok(())
    }

    /// Whole-state validation: supported version, generation params
    /// (seed present once generation ran), overrides in-grid and unique,
    /// portals valid.
    pub fn validate(&self) -> Result<(), WorldStudioError> {
        let bad = |msg: String| WorldStudioError::InvalidState(msg);
        if self.version != WORLD_STUDIO_FORMAT_VERSION {
            return Err(bad(format!(
                "unsupported world studio version {} (expected {})",
                self.version, WORLD_STUDIO_FORMAT_VERSION
            )));
        }
        if let Some(params) = &self.params {
            params.validate()?;
            let (w, h) = (params.width as i32, params.height as i32);
            let mut seen: BTreeSet<(i32, i32)> = BTreeSet::new();
            for ov in &self.overrides {
                if ov.cell.0 < 0 || ov.cell.1 < 0 || ov.cell.0 >= w || ov.cell.1 >= h {
                    return Err(bad(format!(
                        "override cell {:?} outside the {}x{} grid",
                        ov.cell, params.width, params.height
                    )));
                }
                if !seen.insert(ov.cell) {
                    return Err(bad(format!("duplicate override for cell {:?}", ov.cell)));
                }
            }
        } else if !self.overrides.is_empty() {
            return Err(bad(
                "overrides without generation parameters have no grid to bind to".to_string(),
            ));
        }
        validate_portals(&self.portals)?;
        Ok(())
    }
}

/// Regenerate the world from a studio state: fresh deterministic
/// generation from the stored parameters (with the state's portals),
/// then every recorded override reapplied on top. Overrides therefore
/// survive regeneration byte-for-byte at their cells while the rest of
/// the world is exactly the fresh generation. Fails when the state was
/// never generated (no parameters) or the parameters are invalid.
pub fn regenerate_from_state(state: &WorldStudioState) -> Result<GeneratedWorld, WorldStudioError> {
    state.validate()?;
    let mut params = state.params.clone().ok_or_else(|| {
        WorldStudioError::InvalidState(
            "cannot regenerate: the state holds no generation parameters".to_string(),
        )
    })?;
    params.portals = state.portals.clone();
    let mut world = generate(&params)?;
    if !state.overrides.is_empty() {
        apply_overrides(&mut world, &state.overrides);
    }
    Ok(world)
}

// ─────────────────────────────────────────────────────────────────────────
// Region regeneration review (TASK-771): pure diff + reviewed adoption
// ─────────────────────────────────────────────────────────────────────────

/// A rectangular cell region of a generated world (top-left `x`/`y`
/// plus `width`×`height` in cells). The unit a user picks in Mundo to
/// compare a candidate regeneration against the current world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldRegion {
    /// Left column of the region.
    pub x: i32,
    /// Top row of the region.
    pub y: i32,
    /// Region width in cells (must be ≥ 1 and stay in bounds).
    pub width: u32,
    /// Region height in cells (must be ≥ 1 and stay in bounds).
    pub height: u32,
}

impl WorldRegion {
    /// True when `cell` lies inside the region.
    pub fn contains(&self, cell: (i32, i32)) -> bool {
        cell.0 >= self.x
            && cell.1 >= self.y
            && (cell.0 as i64) < self.x as i64 + self.width as i64
            && (cell.1 as i64) < self.y as i64 + self.height as i64
    }

    /// Region cells in row-major order (top row first, left to right).
    pub fn cells(&self) -> Vec<(i32, i32)> {
        let mut cells = Vec::with_capacity((self.width as usize) * (self.height as usize));
        for dy in 0..self.height as i32 {
            for dx in 0..self.width as i32 {
                cells.push((self.x + dx, self.y + dy));
            }
        }
        cells
    }

    fn validate_in(&self, width: u32, height: u32) -> Result<(), WorldStudioError> {
        let bad = |msg: String| WorldStudioError::InvalidParam(msg);
        if self.width == 0 || self.height == 0 {
            return Err(bad("region must cover at least one cell".to_string()));
        }
        if self.x < 0
            || self.y < 0
            || self.x as i64 + self.width as i64 > width as i64
            || self.y as i64 + self.height as i64 > height as i64
        {
            return Err(bad(format!(
                "region ({}, {}) {}x{} outside the {}x{} grid",
                self.x, self.y, self.width, self.height, width, height
            )));
        }
        Ok(())
    }
}

/// One IntGrid cell whose biome value differs between two worlds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntGridCellChange {
    /// Cell `(x, y)` in grid coordinates.
    pub cell: (i32, i32),
    /// Value in the current world (0 = empty).
    pub before: i32,
    /// Value in the candidate world (0 = empty).
    pub after: i32,
}

/// The tile identity at one cell (tileset + local index).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileChangeValue {
    /// Tileset id carrying the tile.
    pub tileset_id: String,
    /// Tileset-local tile index.
    pub local_index: u32,
}

/// One cell whose derived/imported tile differs between two worlds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileCellChange {
    /// Cell `(x, y)` in grid coordinates.
    pub cell: (i32, i32),
    /// Tile in the current world (`None` = no tile painted).
    pub before: Option<TileChangeValue>,
    /// Tile in the candidate world (`None` = no tile painted).
    pub after: Option<TileChangeValue>,
}

/// The per-layer differences between two equal-sized worlds over one
/// region. Portals are authored data carried verbatim by both worlds,
/// so they are deliberately not part of the diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldRegionDiff {
    /// Region the diff was computed over.
    pub region: WorldRegion,
    /// IntGrid cells with different biome values, row-major.
    pub int_grid: Vec<IntGridCellChange>,
    /// Cells whose tile differs, row-major.
    pub tiles: Vec<TileCellChange>,
    /// Placements present only in the candidate (canonically sorted).
    pub placements_added: Vec<PrefabPlacement>,
    /// Placements present only in the current world (canonically sorted).
    pub placements_removed: Vec<PrefabPlacement>,
}

impl WorldRegionDiff {
    /// True when the two worlds agree everywhere in the region.
    pub fn is_empty(&self) -> bool {
        self.int_grid.is_empty()
            && self.tiles.is_empty()
            && self.placements_added.is_empty()
            && self.placements_removed.is_empty()
    }
}

/// Compare `current` against `candidate` over `region`: pure read, no
/// mutation of either world. Both worlds must share dimensions and the
/// region must lie inside them; every failure is a typed error.
pub fn diff_world_region(
    current: &GeneratedWorld,
    candidate: &GeneratedWorld,
    region: &WorldRegion,
) -> Result<WorldRegionDiff, WorldStudioError> {
    if current.manifest.width != candidate.manifest.width
        || current.manifest.height != candidate.manifest.height
    {
        return Err(WorldStudioError::InvalidParam(format!(
            "cannot diff worlds of different sizes: {}x{} vs {}x{}",
            current.manifest.width,
            current.manifest.height,
            candidate.manifest.width,
            candidate.manifest.height
        )));
    }
    region.validate_in(current.manifest.width, current.manifest.height)?;

    let tile_at = |world: &GeneratedWorld, x: i32, y: i32| -> Option<TileChangeValue> {
        world.tile_layer.get_tile(&TileCoord::new(x, y)).map(|t| {
            TileChangeValue {
                tileset_id: t.tileset_id.clone(),
                local_index: t.local_index,
            }
        })
    };

    let mut int_grid = Vec::new();
    let mut tiles = Vec::new();
    for (x, y) in region.cells() {
        let before_v = current.value_at(x, y);
        let after_v = candidate.value_at(x, y);
        if before_v != after_v {
            int_grid.push(IntGridCellChange {
                cell: (x, y),
                before: before_v,
                after: after_v,
            });
        }
        let before_t = tile_at(current, x, y);
        let after_t = tile_at(candidate, x, y);
        if before_t != after_t {
            tiles.push(TileCellChange {
                cell: (x, y),
                before: before_t,
                after: after_t,
            });
        }
    }

    // Placements compare as (cell, prefab, source) sets inside the
    // region; a moved placement therefore reads as one removal plus
    // one addition.
    let in_region = |world: &GeneratedWorld| -> Vec<PrefabPlacement> {
        let mut objs: Vec<PrefabPlacement> = world
            .objects
            .iter()
            .filter(|o| region.contains(o.cell))
            .cloned()
            .collect();
        objs.sort_by(|a, b| a.cell.cmp(&b.cell).then(a.prefab_id.cmp(&b.prefab_id)));
        objs.dedup();
        objs
    };
    let current_objs = in_region(current);
    let candidate_objs = in_region(candidate);
    let placements_added: Vec<PrefabPlacement> = candidate_objs
        .iter()
        .filter(|o| !current_objs.contains(o))
        .cloned()
        .collect();
    let placements_removed: Vec<PrefabPlacement> = current_objs
        .iter()
        .filter(|o| !candidate_objs.contains(o))
        .cloned()
        .collect();

    Ok(WorldRegionDiff {
        region: *region,
        int_grid,
        tiles,
        placements_added,
        placements_removed,
    })
}

/// A discardable regeneration review for one region (TASK-771): the
/// diff between the current effective world and a candidate
/// regeneration, the manual override cells the candidate would
/// replace, and a `review_hash` binding this exact review to the
/// state and candidate it was computed from. Computing or dropping a
/// preview never mutates the state or any document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldRegenerationPreview {
    /// Region that was reviewed.
    pub region: WorldRegion,
    /// Canonical hash of the current effective world.
    pub current_hash: String,
    /// Canonical hash of the raw candidate world (no overrides applied).
    pub candidate_hash: String,
    /// True when the candidate seed differs from the saved manifest.
    pub seed_changed: bool,
    /// IntGrid/tile/placement differences inside the region.
    pub diff: WorldRegionDiff,
    /// Override cells inside the region whose hand value the raw
    /// candidate differs from — the manual changes a seed change
    /// would replace and the review exists to surface.
    pub manual_cells: Vec<(i32, i32)>,
    /// SHA-256 binding (current hash, candidate hash, region, seed
    /// change flag, manual cells). Adoption recomputes it; a stale or
    /// foreign preview never matches.
    pub review_hash: String,
}

fn review_hash_of(
    current_hash: &str,
    candidate_hash: &str,
    region: &WorldRegion,
    seed_changed: bool,
    manual_cells: &[(i32, i32)],
) -> String {
    fn frame(hasher: &mut Sha256, bytes: &[u8]) {
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    }
    let mut hasher = Sha256::new();
    frame(&mut hasher, current_hash.as_bytes());
    frame(&mut hasher, candidate_hash.as_bytes());
    frame(&mut hasher, &region.x.to_le_bytes());
    frame(&mut hasher, &region.y.to_le_bytes());
    frame(&mut hasher, &region.width.to_le_bytes());
    frame(&mut hasher, &region.height.to_le_bytes());
    frame(&mut hasher, &[u8::from(seed_changed)]);
    frame(&mut hasher, &(manual_cells.len() as u64).to_le_bytes());
    for &(x, y) in manual_cells {
        frame(&mut hasher, &x.to_le_bytes());
        frame(&mut hasher, &y.to_le_bytes());
    }
    hex::encode(hasher.finalize())
}

/// Preview a candidate regeneration over `region` without mutating
/// `state`: the current world is [`regenerate_from_state`] (overrides
/// applied); the candidate is the raw [`generate`] of
/// `candidate_params` with the state's portals. A missing candidate
/// seed fails typed ([`WorldStudioError::MissingSeed`]) before any
/// generation, and a state with no saved manifest cannot preview.
pub fn preview_regeneration(
    state: &WorldStudioState,
    candidate_params: &WorldGenParams,
    region: &WorldRegion,
) -> Result<WorldRegenerationPreview, WorldStudioError> {
    state.validate()?;
    let stored = state.params.as_ref().ok_or_else(|| {
        WorldStudioError::InvalidState(
            "cannot preview: the state holds no saved generation manifest".to_string(),
        )
    })?;
    candidate_params.validate()?;
    let current = regenerate_from_state(state)?;
    let mut effective = candidate_params.clone();
    effective.portals = state.portals.clone();
    let candidate = generate(&effective)?;
    let diff = diff_world_region(&current, &candidate, region)?;
    let manual_cells: Vec<(i32, i32)> = state
        .overrides
        .iter()
        .filter(|ov| {
            region.contains(ov.cell)
                && candidate.value_at(ov.cell.0, ov.cell.1) != ov.value
        })
        .map(|ov| ov.cell)
        .collect();
    let seed_changed = effective.seed != stored.seed;
    let review_hash = review_hash_of(
        &current.world_hash(),
        &candidate.world_hash(),
        region,
        seed_changed,
        &manual_cells,
    );
    Ok(WorldRegenerationPreview {
        region: *region,
        current_hash: current.world_hash(),
        candidate_hash: candidate.world_hash(),
        seed_changed,
        diff,
        manual_cells,
        review_hash,
    })
}

/// Adopt `candidate_params` as the state's manifest and regenerate.
///
/// Seed-change gate (TASK-771 AC3): when the candidate seed differs
/// from the saved one **and** hand overrides exist, `reviewed` must be
/// a preview regenerated from the current state whose `review_hash`
/// still matches — otherwise [`WorldStudioError::UnreviewedChanges`]
/// and the state is left untouched. With no overrides (or no seed
/// change) adoption proceeds directly. On success the parameters are
/// replaced and the world regenerated per the declared override
/// policy (overrides reapplied, everything else exactly the new
/// deterministic generation). A missing seed fails typed
/// ([`WorldStudioError::MissingSeed`]) via parameter validation.
pub fn adopt_regeneration(
    state: &mut WorldStudioState,
    candidate_params: &WorldGenParams,
    reviewed: Option<&WorldRegenerationPreview>,
) -> Result<GeneratedWorld, WorldStudioError> {
    candidate_params.validate()?;
    state.validate()?;
    let seed_changed = match &state.params {
        Some(stored) => stored.seed != candidate_params.seed,
        None => false,
    };
    if seed_changed && !state.overrides.is_empty() {
        let preview = reviewed.ok_or_else(|| {
            WorldStudioError::UnreviewedChanges(
                "a new seed would replace manual overrides without a reviewed region diff"
                    .to_string(),
            )
        })?;
        let expected = preview_regeneration(state, candidate_params, &preview.region)?;
        if expected.review_hash != preview.review_hash {
            return Err(WorldStudioError::UnreviewedChanges(
                "the reviewed preview no longer matches the current state and candidate"
                    .to_string(),
            ));
        }
    }
    let mut effective = candidate_params.clone();
    effective.portals = state.portals.clone();
    state.params = Some(effective);
    regenerate_from_state(state)
}

impl SceneDocument {
    /// The persisted world studio state, when this document has one
    /// (absent key or malformed stored value both yield `None`,
    /// mirroring `physics_studio()`; the raw value stays preserved in
    /// `extension_data` either way).
    pub fn world_studio(&self) -> Option<WorldStudioState> {
        match self.extension_data.get(WORLD_STUDIO_KEY) {
            Some(value) => serde_json::from_value(value.clone()).ok(),
            None => None,
        }
    }

    /// Store (or with `None`, remove) the world studio state. An
    /// invalid state is still stored verbatim — validation is the
    /// command gate, mirroring `set_physics_studio`.
    pub fn set_world_studio(&mut self, state: Option<WorldStudioState>) {
        match state {
            None => {
                self.extension_data.remove(WORLD_STUDIO_KEY);
            }
            Some(state) => {
                if let Ok(value) = serde_json::to_value(&state) {
                    self.extension_data
                        .insert(WORLD_STUDIO_KEY.to_string(), value);
                }
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Portal transitions (pure world logic)
// ─────────────────────────────────────────────────────────────────────────

/// Resolve a portal hop for an actor standing at `cell` in `region`:
/// the forward portal whose source matches, or — for bidirectional
/// portals — the reverse hop from the target cell. First declared
/// match wins (portal lists are validated for unique ids, not cells).
pub fn apply_portal_transition(
    portals: &[Portal],
    region: &str,
    cell: (i32, i32),
) -> Option<PortalTransition> {
    for portal in portals {
        if portal.source_region == region && portal.source_cell == cell {
            return Some(PortalTransition {
                portal_id: portal.id.clone(),
                region: portal.target_region.clone(),
                cell: portal.target_cell,
            });
        }
        if portal.bidirectional && portal.target_region == region && portal.target_cell == cell {
            return Some(PortalTransition {
                portal_id: portal.id.clone(),
                region: portal.source_region.clone(),
                cell: portal.source_cell,
            });
        }
    }
    None
}

// ─────────────────────────────────────────────────────────────────────────
// C02 recipe integration (candidate publication of generated worlds)
// ─────────────────────────────────────────────────────────────────────────

/// The `world.generate` recipe definition (kind + generator version).
/// Binding it in a [`crate::recipes::RecipeRegistry`] with the params
/// JSON as the single input asset publishes generated worlds through
/// the existing candidate/atomic-publication pipeline.
pub fn world_recipe_definition() -> RecipeDefinition {
    RecipeDefinition::new(
        RecipeId::new(WORLD_RECIPE_ID),
        WORLD_RECIPE_KIND,
        WORLD_GENERATOR_VERSION,
    )
}

/// [`RecipeExecutor`] that generates a world from the derivative's
/// effective params (a [`WorldGenParams`] JSON value; the seed must be
/// present there or in the recipe defaults) and returns its canonical
/// JSON bytes ([`GeneratedWorld::to_canonical_json`]). Generation
/// failures become executor errors, which the registry records without
/// touching the previously published artifact.
#[derive(Debug, Default, Clone, Copy)]
pub struct WorldRecipeExecutor;

impl RecipeExecutor for WorldRecipeExecutor {
    fn generate(&self, ctx: &RecipeContext) -> Result<Vec<u8>, String> {
        let params: WorldGenParams = serde_json::from_value(ctx.params.clone())
            .map_err(|e| format!("world parameters are not a WorldGenParams: {e}"))?;
        let world = generate(&params).map_err(|e| e.to_string())?;
        Ok(world.to_canonical_json().into_bytes())
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Terrain colliders (C17 baking over solid regions)
// ─────────────────────────────────────────────────────────────────────────

/// 4-connected components of the solid cells of a world. Cells inside a
/// component are row-major sorted; components are sorted by their first
/// cell, so the result — and every collider id derived from it — is
/// identical for identical worlds in any process.
pub fn solid_components(world: &GeneratedWorld) -> Vec<Vec<(i32, i32)>> {
    let solid: BTreeSet<(i32, i32)> = world
        .int_grid
        .values
        .values()
        .filter(|c| is_solid_biome(c.value))
        .map(|c| (c.x, c.y))
        .collect();
    let mut remaining = solid;
    let mut components: Vec<Vec<(i32, i32)>> = Vec::new();
    while let Some(&start) = remaining.iter().next() {
        let mut stack = vec![start];
        remaining.remove(&start);
        let mut cells: Vec<(i32, i32)> = Vec::new();
        while let Some((x, y)) = stack.pop() {
            cells.push((x, y));
            for next in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if remaining.remove(&next) {
                    stack.push(next);
                }
            }
        }
        cells.sort_by_key(|&(x, y)| (y, x));
        components.push(cells);
    }
    components.sort_by_key(|cells| (cells[0].1, cells[0].0));
    components
}

/// Bake terrain colliders for a world through C17: one
/// [`AuthoredCollider`] per solid region (4-connected component),
/// silhouetted by tracing the region's cell blocks with
/// [`trace_alpha`] and given a stable id (`terrain_<index>` in sorted
/// component order) with a deterministic bake hash.
///
/// Declared fallback: a region whose blocks touch only diagonally at a
/// lattice pinch (rejected by the C17 tracer as an unsupported
/// topology) is baked as one 1×1 rect collider per cell instead —
/// same union area, still stable ids/hashes, no silent loss.
///
/// Coordinates: y-up cell units scaled by `cell_size`; grid cell
/// `(x, y)` (y down, row 0 top) covers world rect
/// `[x·cs, (x+1)·cs] × [(H-1-y)·cs, (H-y)·cs]`. Contact with these
/// colliders is sensor-level detection (`contact_between`) — the C17
/// seam; no body dynamics is introduced here.
pub fn terrain_colliders(
    world: &GeneratedWorld,
    cell_size: f32,
) -> Result<Vec<AuthoredCollider>, WorldStudioError> {
    if !cell_size.is_finite() || cell_size <= 0.0 {
        return Err(WorldStudioError::InvalidParam(format!(
            "cell_size must be finite and > 0, got {cell_size}"
        )));
    }
    let height = world.manifest.height as i32;
    let scale = Affine2D::scale(Vec2::new(cell_size, cell_size));
    let filter = CollisionFilter {
        membership: crate::physics::LAYER_WORLD,
        mask: crate::physics::LAYER_ALL,
    };
    let mut colliders: Vec<AuthoredCollider> = Vec::new();

    let rect_source = |min_x: i32, min_y_up: i32| -> ColliderSource {
        let pts = vec![
            Vec2::new(min_x as f32 * cell_size, min_y_up as f32 * cell_size),
            Vec2::new((min_x + 1) as f32 * cell_size, min_y_up as f32 * cell_size),
            Vec2::new(
                (min_x + 1) as f32 * cell_size,
                (min_y_up + 1) as f32 * cell_size,
            ),
            Vec2::new(min_x as f32 * cell_size, (min_y_up + 1) as f32 * cell_size),
        ];
        ColliderSource::Polygon(crate::geometry::ColliderPolygon { points: pts })
    };

    for (index, cells) in solid_components(world).iter().enumerate() {
        let min_x = cells.iter().map(|c| c.0).min().unwrap();
        let max_x = cells.iter().map(|c| c.0).max().unwrap();
        let min_y = cells.iter().map(|c| c.1).min().unwrap();
        let max_y = cells.iter().map(|c| c.1).max().unwrap();
        let (cw, ch) = (max_x - min_x + 1, max_y - min_y + 1);
        let mut alpha = vec![0u8; (cw * ch) as usize];
        for &(x, y) in cells {
            alpha[((y - min_y) * cw + (x - min_x)) as usize] = 255;
        }
        let image =
            AlphaImage::new(cw as u32, ch as u32, alpha).map_err(WorldStudioError::Physics)?;
        match trace_alpha(&image, &TraceOptions::default()) {
            Ok(local) => {
                // Local traced coords are crop-local y-up; translate to
                // global y-up cell coords, then scale to world units.
                let y_offset = height - 1 - max_y;
                let translate = Affine2D::translation(Vec2::new(min_x as f32, y_offset as f32));
                // World = Scale(cs) ∘ Translate(offset): move the crop
                // into global cell coords first, then scale to units.
                let global = scale.compose(&translate);
                let silhouette = Silhouette {
                    contours: local.contours,
                    fill_rule: FillRule::NonZero,
                };
                let moved = global.apply_to_silhouette(&silhouette);
                let collider = AuthoredCollider::bake(
                    StableId::new(format!("terrain_{index}")),
                    None,
                    ColliderRole::Solid,
                    PhysicsMaterial::default(),
                    filter,
                    ColliderSource::Silhouette(moved),
                    BakeOptions::default(),
                )?;
                colliders.push(collider);
            }
            Err(crate::physics::PhysicsError::Geometry(
                crate::geometry::GeometryError::UnsupportedTopology(_),
            )) => {
                // Diagonal pinch: declared per-cell fallback (see docs).
                for &(x, y) in cells {
                    let collider = AuthoredCollider::bake(
                        StableId::new(format!("terrain_{index}_cell_{x}_{y}")),
                        None,
                        ColliderRole::Solid,
                        PhysicsMaterial::default(),
                        filter,
                        rect_source(x, height - 1 - y),
                        BakeOptions::default(),
                    )?;
                    colliders.push(collider);
                }
            }
            Err(e) => return Err(WorldStudioError::Physics(e)),
        }
    }
    Ok(colliders)
}

// ─────────────────────────────────────────────────────────────────────────
// Import / export subsets (Tiled JSON, LDtk JSON)
// ─────────────────────────────────────────────────────────────────────────

fn json_get<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    v.get(key)
}

fn json_u32(v: &serde_json::Value, key: &str, ctx: &str) -> Result<u32, WorldStudioError> {
    v.get(key)
        .and_then(|x| x.as_u64())
        .filter(|n| *n <= u32::MAX as u64)
        .map(|n| n as u32)
        .ok_or_else(|| WorldStudioError::Parse(format!("{ctx}: missing/invalid '{key}'")))
}

fn json_i64(v: &serde_json::Value, key: &str) -> Option<i64> {
    v.get(key).and_then(|x| x.as_i64())
}

fn json_f64(v: &serde_json::Value, key: &str) -> Option<f64> {
    v.get(key).and_then(|x| x.as_f64())
}

fn json_str(v: &serde_json::Value, key: &str) -> Option<String> {
    v.get(key).and_then(|x| x.as_str()).map(str::to_string)
}

/// Assemble an imported world with its canonical manifest (version 0,
/// no seed — it was authored elsewhere, not generated).
fn build_imported_world(
    width: u32,
    height: u32,
    tile_width_px: u32,
    tile_height_px: u32,
    tileset_id: &str,
    level_id: &str,
    int_grid: IntGridLayer,
    tile_layer: TileLayer,
    mut objects: Vec<PrefabPlacement>,
    portals: Vec<Portal>,
    auto_rules: Vec<ImportedAutoRule>,
) -> Result<GeneratedWorld, WorldStudioError> {
    objects.sort_by(|a, b| a.cell.cmp(&b.cell).then(a.prefab_id.cmp(&b.prefab_id)));
    objects.dedup();
    let mut world = GeneratedWorld {
        manifest: WorldManifest {
            generator_version: 0,
            seed: None,
            width,
            height,
            tile_width_px,
            tile_height_px,
            tileset_id: tileset_id.to_string(),
            world_hash: String::new(),
        },
        level_id: level_id.to_string(),
        int_grid,
        tile_layer,
        objects,
        portals,
        auto_rules,
    };
    world.refresh_manifest_hash();
    world.validate()?;
    Ok(world)
}

fn empty_int_grid(width: u32, height: u32) -> IntGridLayer {
    IntGridLayer::new(
        LayerId::new("world_biomes".to_string()),
        "Biomes".to_string(),
    )
    .with_identifier("Biomes")
    .with_dimensions(width, height)
}

fn empty_tile_layer(width: u32, height: u32, tileset_id: &str) -> TileLayer {
    TileLayer::with_dimensions(
        LayerId::new("world_tiles".to_string()),
        "Wang Tiles".to_string(),
        TilesetId::new(tileset_id.to_string()),
        width,
        height,
    )
}

/// A Tiled **global** tile id, exactly as written in a tilelayer's
/// `data` array: `0` is the empty cell, any other value addresses a
/// tile across the map's tilesets. Deliberately a distinct type
/// from [`LocalTileIndex`]: the two are related only by the
/// checked `firstgid` shift in [`TiledGid::local_index`] /
/// [`LocalTileIndex::to_tiled_gid`], never by a bare cast — an
/// unchecked `gid as u32` silently truncated a raw value such as
/// 4_294_967_297 (2^32 + 1) to gid 1 (local index 0) instead of
/// rejecting it as the out-of-range input it is (TASK-719).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TiledGid(u32);

impl TiledGid {
    /// The empty-cell gid.
    pub const EMPTY: TiledGid = TiledGid(0);

    /// Validate a raw JSON number as a gid. Range is checked here,
    /// *before* the flipped-flag mask or the `firstgid` shift see
    /// the value: anything above `u32::MAX` is a
    /// [`WorldStudioError::Parse`] naming the raw value, never a
    /// truncation.
    pub fn from_raw(raw: u64) -> Result<Self, WorldStudioError> {
        u32::try_from(raw).map(TiledGid).map_err(|_| {
            WorldStudioError::Parse(format!("gid {raw} exceeds the u32 range of a Tiled gid"))
        })
    }

    /// The raw global id.
    pub fn get(self) -> u32 {
        self.0
    }

    /// Whether this is the empty cell (gid 0).
    pub fn is_empty(self) -> bool {
        self == TiledGid::EMPTY
    }

    /// Resolve this gid against a tileset's `firstgid` to its
    /// 0-based index within that tileset. Gid 0 (empty) resolves
    /// to `None`; a flipped-tile flag bit keeps the existing
    /// `UnsupportedFormat` rejection, and a nonzero gid below
    /// `firstgid` keeps the existing `Parse` rejection.
    pub fn local_index(self, firstgid: u32) -> Result<Option<LocalTileIndex>, WorldStudioError> {
        if self.0 & 0xE000_0000 != 0 {
            return Err(WorldStudioError::UnsupportedFormat(
                "flipped-tile gid flags are outside the declared subset".to_string(),
            ));
        }
        if self.is_empty() {
            return Ok(None);
        }
        match self.0.checked_sub(firstgid) {
            Some(local) => Ok(Some(LocalTileIndex(local))),
            None => Err(WorldStudioError::Parse(format!(
                "gid {} below tileset firstgid {firstgid}",
                self.0
            ))),
        }
    }
}

/// A tile's 0-based index **within its own tileset** — the value
/// stored as [`TileRef::local_index`](crate::tileset::TileRef) and
/// produced by the Wang derivation. Distinct from [`TiledGid`]:
/// converting to a global id needs the tileset's `firstgid` and
/// can overflow, which [`LocalTileIndex::to_tiled_gid`] checks
/// instead of wrapping (TASK-719).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LocalTileIndex(u32);

impl LocalTileIndex {
    /// Wrap a local index already known to be local (e.g. one read
    /// from a [`TileRef`](crate::tileset::TileRef)).
    pub fn new(local_index: u32) -> Self {
        LocalTileIndex(local_index)
    }

    /// The 0-based index within the tileset.
    pub fn get(self) -> u32 {
        self.0
    }

    /// The global Tiled gid under `firstgid`, or
    /// [`WorldStudioError::UnsupportedFormat`] when the addition
    /// overflows `u32` (e.g. local `u32::MAX` under firstgid 1 has
    /// no gid: it would wrap to gid 0, the empty cell).
    pub fn to_tiled_gid(self, firstgid: u32) -> Result<TiledGid, WorldStudioError> {
        self.0.checked_add(firstgid).map(TiledGid).ok_or_else(|| {
            WorldStudioError::UnsupportedFormat(format!(
                "local tile index {} has no Tiled gid under firstgid {firstgid}: \
                 the sum exceeds the u32 range of a Tiled gid",
                self.0
            ))
        })
    }
}

/// Import a Tiled **JSON** map into the world model.
///
/// Declared subset: finite maps, one tileset, array-encoded tile data
/// (no base64/flipped flags), `tilelayer` and `objectgroup` layers.
/// Portal objects carry `target_region`/`target_x`/`target_y`
/// properties. Anything else — TMX/XML bytes, infinite maps, encoded
/// data, extra tilesets, image/group layers — is
/// [`WorldStudioError::UnsupportedFormat`], never a silent drop.
///
/// The world model represents a **single** tile layer, so stacked
/// `tilelayer`s are representable only when they flatten into that
/// one grid without cell loss or change: disjoint non-empty cells,
/// empty layers, and overlaps carrying the identical tile. A later
/// layer painting a *different* tile over an already painted cell
/// is outside the subset: it fails with
/// [`WorldStudioError::UnsupportedFormat`] during validation of that
/// layer, **before** any of its cells are painted — never as the
/// silent, order-dependent overwrite (last layer wins) it produced
/// before this rule existed. Full multi-layer support is a non-goal
/// of this subset; disjoint/identical inputs merge losslessly
/// because cell content is all the single [`TileLayer`] carries.
pub fn import_tiled(json_text: &str) -> Result<GeneratedWorld, WorldStudioError> {
    let trimmed = json_text.trim_start();
    if trimmed.starts_with("<?xml") || trimmed.starts_with("<map") || trimmed.starts_with('<') {
        return Err(WorldStudioError::UnsupportedFormat(
            "TMX/XML maps are outside the declared subset (Tiled JSON only)".to_string(),
        ));
    }
    let root: serde_json::Value = serde_json::from_str(json_text)
        .map_err(|e| WorldStudioError::Parse(format!("invalid Tiled JSON: {e}")))?;
    if root.get("type").and_then(|t| t.as_str()) == Some("tmx") {
        return Err(WorldStudioError::UnsupportedFormat(
            "TMX-encoded JSON is outside the declared subset".to_string(),
        ));
    }
    if root.get("infinite").and_then(|b| b.as_bool()) == Some(true) {
        return Err(WorldStudioError::UnsupportedFormat(
            "infinite Tiled maps are outside the declared subset".to_string(),
        ));
    }
    let width = json_u32(&root, "width", "tiled map")?;
    let height = json_u32(&root, "height", "tiled map")?;
    let tile_w = json_u32(&root, "tilewidth", "tiled map")?;
    let tile_h = json_u32(&root, "tileheight", "tiled map")?;
    if width == 0 || height == 0 || tile_w == 0 || tile_h == 0 {
        return Err(WorldStudioError::Parse(
            "tiled map dimensions must be positive".to_string(),
        ));
    }
    let tilesets = root
        .get("tilesets")
        .and_then(|t| t.as_array())
        .ok_or_else(|| WorldStudioError::Parse("tiled map: missing 'tilesets'".to_string()))?;
    if tilesets.len() != 1 {
        return Err(WorldStudioError::UnsupportedFormat(format!(
            "declared subset carries exactly one tileset, found {}",
            tilesets.len()
        )));
    }
    let firstgid = json_u32(&tilesets[0], "firstgid", "tiled tileset").unwrap_or(1);
    let tileset_id = json_str(&tilesets[0], "name")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_WORLD_TILESET.to_string());

    let layers = root
        .get("layers")
        .and_then(|l| l.as_array())
        .ok_or_else(|| WorldStudioError::Parse("tiled map: missing 'layers'".to_string()))?;

    let mut tile_layer = empty_tile_layer(width, height, &tileset_id);
    let mut objects: Vec<PrefabPlacement> = Vec::new();
    let mut portals: Vec<Portal> = Vec::new();
    let mut tile_layers_seen: usize = 0;

    for layer in layers {
        let layer_type = json_str(layer, "type").unwrap_or_default();
        match layer_type.as_str() {
            "tilelayer" => {
                tile_layers_seen += 1;
                let layer_name = json_str(layer, "name")
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("tilelayer #{tile_layers_seen}"));
                let lw = json_u32(layer, "width", "tilelayer").unwrap_or(width);
                let lh = json_u32(layer, "height", "tilelayer").unwrap_or(height);
                if lw != width || lh != height {
                    return Err(WorldStudioError::UnsupportedFormat(
                        "tile layer size differs from map size (subset limit)".to_string(),
                    ));
                }
                let data = layer.get("data").ok_or_else(|| {
                    WorldStudioError::Parse("tilelayer: missing 'data'".to_string())
                })?;
                let data = data.as_array().ok_or_else(|| {
                    WorldStudioError::UnsupportedFormat(
                        "encoded (non-array) tile data is outside the declared subset".to_string(),
                    )
                })?;
                if data.len() != (width * height) as usize {
                    return Err(WorldStudioError::Parse(format!(
                        "tilelayer data has {} cells, expected {}",
                        data.len(),
                        width * height
                    )));
                }
                // Validate the whole layer against the content
                // accumulated from earlier tile layers *before*
                // painting any of it (TASK-696): a later layer that
                // paints a different tile over an occupied cell is
                // not representable in the single tile layer of the
                // world model and must fail loudly instead of
                // silently overwriting the earlier content — the
                // old paint-as-you-go loop made the result depend
                // on layer order. Disjoint cells, empty cells and
                // overlaps with the identical tile flatten without
                // loss, so they stay inside the subset.
                let mut cells_to_paint: Vec<(TileCoord, TileRef)> = Vec::new();
                for (i, cell) in data.iter().enumerate() {
                    let raw_gid = cell.as_u64().ok_or_else(|| {
                        WorldStudioError::Parse(
                            "tilelayer data holds a non-integer gid".to_string(),
                        )
                    })?;
                    // TASK-719: range-validate the raw gid before
                    // the flipped-flag mask or the firstgid shift
                    // see it (`TiledGid::from_raw` runs first), then
                    // resolve gid -> local index through the typed
                    // constructor. Gid 0 (empty) resolves to None.
                    let gid = TiledGid::from_raw(raw_gid)?;
                    let Some(local) = gid.local_index(firstgid)? else {
                        continue;
                    };
                    let coord =
                        TileCoord::new((i as u32 % width) as i32, (i as u32 / width) as i32);
                    let tile = TileRef {
                        tileset_id: tileset_id.clone(),
                        local_index: local.get(),
                    };
                    if let Some(existing) = tile_layer.get_tile(&coord) {
                        if *existing != tile {
                            return Err(WorldStudioError::UnsupportedFormat(format!(
                                "tile layer '{layer_name}' paints a different tile over \
                                 cell ({}, {}) already painted by an earlier tile layer: \
                                 the world model represents a single tile layer, so \
                                 overlapping different tiles cannot be imported without \
                                 loss; merge or remove one layer in Tiled",
                                coord.x, coord.y
                            )));
                        }
                    }
                    cells_to_paint.push((coord, tile));
                }
                for (coord, tile) in cells_to_paint {
                    tile_layer.paint_tile(coord, tile);
                }
            }
            "objectgroup" => {
                let objs = layer
                    .get("objects")
                    .and_then(|o| o.as_array())
                    .ok_or_else(|| {
                        WorldStudioError::Parse("objectgroup: missing 'objects'".to_string())
                    })?;
                for obj in objs {
                    let x_px = json_f64(obj, "x").unwrap_or(0.0);
                    let y_px = json_f64(obj, "y").unwrap_or(0.0);
                    let cell = (
                        (x_px / tile_w as f64).floor() as i32,
                        (y_px / tile_h as f64).floor() as i32,
                    );
                    let obj_type = json_str(obj, "type").unwrap_or_default();
                    let mut props: std::collections::BTreeMap<String, serde_json::Value> =
                        std::collections::BTreeMap::new();
                    if let Some(arr) = obj.get("properties").and_then(|p| p.as_array()) {
                        for p in arr {
                            if let (Some(name), Some(value)) =
                                (json_str(p, "name"), p.get("value").cloned())
                            {
                                props.insert(name, value);
                            }
                        }
                    }
                    if obj_type == "portal" {
                        let target_region = props
                            .get("target_region")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| {
                                WorldStudioError::Parse(
                                    "portal object missing 'target_region' property".to_string(),
                                )
                            })?
                            .to_string();
                        let target_x =
                            props
                                .get("target_x")
                                .and_then(|v| v.as_i64())
                                .ok_or_else(|| {
                                    WorldStudioError::Parse(
                                        "portal object missing 'target_x' property".to_string(),
                                    )
                                })? as i32;
                        let target_y =
                            props
                                .get("target_y")
                                .and_then(|v| v.as_i64())
                                .ok_or_else(|| {
                                    WorldStudioError::Parse(
                                        "portal object missing 'target_y' property".to_string(),
                                    )
                                })? as i32;
                        let region = props
                            .get("region")
                            .and_then(|v| v.as_str())
                            .unwrap_or("main")
                            .to_string();
                        let bidirectional = props
                            .get("bidirectional")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        portals.push(Portal {
                            id: format!("portal_{}_{}", cell.0, cell.1),
                            source_region: region,
                            target_region,
                            source_cell: cell,
                            target_cell: (target_x, target_y),
                            bidirectional,
                        });
                    } else {
                        let prefab_id = if !obj_type.is_empty() {
                            obj_type
                        } else if let Some(tpl) = json_str(obj, "template") {
                            tpl.rsplit('/')
                                .next()
                                .unwrap_or("object")
                                .to_string()
                                .trim_end_matches(".json")
                                .to_string()
                        } else {
                            format!("object_{}", json_i64(obj, "id").unwrap_or(0))
                        };
                        objects.push(PrefabPlacement {
                            prefab_id,
                            cell,
                            source: PlacementSource::Authored,
                        });
                    }
                }
            }
            other => {
                return Err(WorldStudioError::UnsupportedFormat(format!(
                    "layer type '{other}' is outside the declared subset"
                )));
            }
        }
    }
    validate_portals(&portals)?;
    build_imported_world(
        width,
        height,
        tile_w,
        tile_h,
        &tileset_id,
        "Level",
        empty_int_grid(width, height),
        tile_layer,
        objects,
        portals,
        Vec::new(),
    )
}

/// Export a world to Tiled JSON (the declared subset above).
///
/// Requires an empty IntGrid (Tiled has no biome grid in this subset):
/// a world carrying IntGrid cells fails with
/// [`WorldStudioError::UnsupportedFormat`] instead of losing them —
/// export such worlds to LDtk. Portal placements are emitted as
/// `portal` objects with the declared properties; every other
/// placement becomes a typed object. Reimporting the output rebuilds
/// an equal world (placements return as `Authored`).
pub fn export_tiled(world: &GeneratedWorld) -> Result<String, WorldStudioError> {
    if !world.int_grid.values.is_empty() {
        return Err(WorldStudioError::UnsupportedFormat(
            "world carries IntGrid cells, which the Tiled subset cannot represent; export LDtk instead"
                .to_string(),
        ));
    }
    let (w, h) = (world.manifest.width, world.manifest.height);
    let mut data: Vec<u32> = vec![0; (w * h) as usize];
    for (coord, tile) in &world.tile_layer.grid {
        if coord.x < 0 || coord.y < 0 || coord.x >= w as i32 || coord.y >= h as i32 {
            continue;
        }
        // TASK-719: the export emits firstgid 1 (below), so the gid
        // is `local_index + 1` — through the checked typed
        // conversion, never a wrapping `+ 1` (local `u32::MAX`
        // would wrap to gid 0, silently losing the tile, or panic
        // on overflow in debug builds).
        let gid = LocalTileIndex::new(tile.local_index)
            .to_tiled_gid(1)
            .map_err(|e| match e {
                WorldStudioError::UnsupportedFormat(msg) => WorldStudioError::UnsupportedFormat(
                    format!("cell ({}, {}): {msg}", coord.x, coord.y),
                ),
                other => other,
            })?;
        data[(coord.y as u32 * w + coord.x as u32) as usize] = gid.get();
    }
    let mut tiled_objects: Vec<serde_json::Value> = Vec::new();
    let mut next_id = 1u32;
    for o in &world.objects {
        tiled_objects.push(serde_json::json!({
            "id": next_id,
            "type": o.prefab_id,
            "x": o.cell.0 as f64 * world.manifest.tile_width_px as f64,
            "y": o.cell.1 as f64 * world.manifest.tile_height_px as f64,
            "width": world.manifest.tile_width_px,
            "height": world.manifest.tile_height_px,
        }));
        next_id += 1;
    }
    for p in &world.portals {
        tiled_objects.push(serde_json::json!({
            "id": next_id,
            "type": "portal",
            "x": p.source_cell.0 as f64 * world.manifest.tile_width_px as f64,
            "y": p.source_cell.1 as f64 * world.manifest.tile_height_px as f64,
            "width": world.manifest.tile_width_px,
            "height": world.manifest.tile_height_px,
            "properties": [
                {"name": "region", "type": "string", "value": p.source_region},
                {"name": "target_region", "type": "string", "value": p.target_region},
                {"name": "target_x", "type": "int", "value": p.target_cell.0},
                {"name": "target_y", "type": "int", "value": p.target_cell.1},
                {"name": "bidirectional", "type": "bool", "value": p.bidirectional},
            ],
        }));
        next_id += 1;
    }
    let map = serde_json::json!({
        "type": "map",
        "tiledversion": "1.10.0",
        "width": w,
        "height": h,
        "tilewidth": world.manifest.tile_width_px,
        "tileheight": world.manifest.tile_height_px,
        "infinite": false,
        "layers": [
            {
                "type": "tilelayer", "name": "Ground",
                "width": w, "height": h, "data": data,
            },
            {
                "type": "objectgroup", "name": "Objects",
                "objects": tiled_objects,
            },
        ],
        "tilesets": [{"firstgid": 1, "name": world.manifest.tileset_id}],
    });
    Ok(map.to_string())
}

/// Import an LDtk JSON project (single level) into the world model.
///
/// Declared subset: one world with exactly one level; `IntGrid`
/// layers (with `intGridDef` value identifiers), `Entities` layers,
/// and `AutoLayer` rule definitions (preserved verbatim in
/// `auto_rules`, application NOT_RUN — see module docs). The tile
/// layer is derived from the IntGrid with the Mask16 Wang rules.
/// Entities carrying `target_region`/`target_x`/`target_y` fields
/// become portals. Everything else (multi-level projects, `Tiles`
/// layers, generated auto-layer tiles) is
/// [`WorldStudioError::UnsupportedFormat`].
pub fn import_ldtk(json_text: &str) -> Result<GeneratedWorld, WorldStudioError> {
    let root: serde_json::Value = serde_json::from_str(json_text)
        .map_err(|e| WorldStudioError::Parse(format!("invalid LDtk JSON: {e}")))?;
    let version = json_str(&root, "ldtkVersion").ok_or_else(|| {
        WorldStudioError::Parse("LDtk project: missing 'ldtkVersion'".to_string())
    })?;
    let major: u32 = version
        .split('.')
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| WorldStudioError::Parse(format!("unparseable ldtkVersion '{version}'")))?;
    if major != 1 {
        return Err(WorldStudioError::UnsupportedFormat(format!(
            "LDtk schema {version} is outside the declared subset (1.x)"
        )));
    }
    // Collect levels: exactly one across the whole project.
    let mut levels: Vec<&serde_json::Value> = Vec::new();
    if let Some(worlds) = root.get("worlds").and_then(|w| w.as_array()) {
        if worlds.len() != 1 {
            return Err(WorldStudioError::UnsupportedFormat(format!(
                "declared subset carries exactly one world, found {}",
                worlds.len()
            )));
        }
        if let Some(ls) = worlds[0].get("levels").and_then(|l| l.as_array()) {
            levels.extend(ls.iter());
        }
    } else if let Some(ls) = root.get("levels").and_then(|l| l.as_array()) {
        levels.extend(ls.iter());
    }
    if levels.len() != 1 {
        return Err(WorldStudioError::UnsupportedFormat(format!(
            "declared subset carries exactly one level, found {}",
            levels.len()
        )));
    }
    let level = levels[0];
    let level_id = json_str(level, "identifier").unwrap_or_else(|| "Level".to_string());
    let px_wid = json_i64(level, "pxWid").unwrap_or(0);
    let px_hei = json_i64(level, "pxHei").unwrap_or(0);
    let layers = level
        .get("layerInstances")
        .and_then(|l| l.as_array())
        .ok_or_else(|| {
            WorldStudioError::Parse("LDtk level: missing 'layerInstances'".to_string())
        })?;

    let mut int_grid: Option<IntGridLayer> = None;
    let mut objects: Vec<PrefabPlacement> = Vec::new();
    let mut portals: Vec<Portal> = Vec::new();
    let mut auto_rules: Vec<ImportedAutoRule> = Vec::new();
    let mut grid_size_px: i64 = 0;
    let mut width_cells: u32 = 0;
    let mut height_cells: u32 = 0;

    for layer in layers {
        let layer_type = json_str(layer, "__type").unwrap_or_default();
        match layer_type.as_str() {
            "IntGrid" => {
                if int_grid.is_some() {
                    return Err(WorldStudioError::UnsupportedFormat(
                        "declared subset carries one IntGrid layer".to_string(),
                    ));
                }
                let cx = json_i64(layer, "cx").unwrap_or(0);
                let cy = json_i64(layer, "cy").unwrap_or(0);
                if cx <= 0 || cy <= 0 || cx > 512 || cy > 512 {
                    return Err(WorldStudioError::Parse(format!(
                        "IntGrid layer has invalid cell size {cx}x{cy}"
                    )));
                }
                width_cells = cx as u32;
                height_cells = cy as u32;
                grid_size_px = json_i64(layer, "gridSize").unwrap_or(0);
                // Value identifiers from intGridDef, by value.
                let mut ident_by_value: std::collections::BTreeMap<i64, String> =
                    std::collections::BTreeMap::new();
                if let Some(def) = json_get(layer, "intGridDef") {
                    if let Some(vals) = def.get("values").and_then(|v| v.as_array()) {
                        for entry in vals {
                            if let (Some(value), Some(ident)) =
                                (json_i64(entry, "value"), json_str(entry, "identifier"))
                            {
                                ident_by_value.insert(value, ident);
                            }
                        }
                    }
                }
                let layer_name =
                    json_str(layer, "identifier").unwrap_or_else(|| "Biomes".to_string());
                let mut grid =
                    IntGridLayer::new(LayerId::new("world_biomes".to_string()), layer_name.clone())
                        .with_identifier(layer_name)
                        .with_dimensions(width_cells, height_cells);
                let cells = layer
                    .get("intGrid")
                    .and_then(|c| c.as_array())
                    .ok_or_else(|| {
                        WorldStudioError::Parse("IntGrid layer: missing 'intGrid'".to_string())
                    })?;
                for cell in cells {
                    let coord = cell
                        .get("coord")
                        .and_then(|c| c.as_array())
                        .ok_or_else(|| {
                            WorldStudioError::Parse("IntGrid cell: missing 'coord'".to_string())
                        })?;
                    if coord.len() != 2 {
                        return Err(WorldStudioError::Parse(
                            "IntGrid cell: 'coord' must be [x, y]".to_string(),
                        ));
                    }
                    let x = coord[0].as_i64().ok_or_else(|| {
                        WorldStudioError::Parse("IntGrid coord x is not an integer".to_string())
                    })? as i32;
                    let y = coord[1].as_i64().ok_or_else(|| {
                        WorldStudioError::Parse("IntGrid coord y is not an integer".to_string())
                    })? as i32;
                    let v = json_i64(cell, "v").ok_or_else(|| {
                        WorldStudioError::Parse("IntGrid cell: missing 'v'".to_string())
                    })? as i32;
                    let identifier = ident_by_value.get(&(v as i64)).cloned();
                    grid.values.insert(
                        IntGridCoord::new(x, y),
                        IntGridCell {
                            x,
                            y,
                            value: v,
                            identifier,
                        },
                    );
                }
                int_grid = Some(grid);
            }
            "Entities" => {
                let entities = layer
                    .get("entityInstances")
                    .and_then(|e| e.as_array())
                    .ok_or_else(|| {
                        WorldStudioError::Parse(
                            "Entities layer: missing 'entityInstances'".to_string(),
                        )
                    })?;
                for ent in entities {
                    let cell = (
                        json_i64(ent, "gridX").unwrap_or(0) as i32,
                        json_i64(ent, "gridY").unwrap_or(0) as i32,
                    );
                    let mut fields: std::collections::BTreeMap<String, serde_json::Value> =
                        std::collections::BTreeMap::new();
                    if let Some(arr) = ent.get("fieldInstances").and_then(|f| f.as_array()) {
                        for f in arr {
                            if let (Some(name), Some(value)) =
                                (json_str(f, "__identifier"), f.get("__value").cloned())
                            {
                                fields.insert(name, value);
                            }
                        }
                    }
                    if fields.contains_key("target_region") {
                        let target_region = fields["target_region"]
                            .as_str()
                            .ok_or_else(|| {
                                WorldStudioError::Parse(
                                    "portal entity: 'target_region' is not a string".to_string(),
                                )
                            })?
                            .to_string();
                        let target_x =
                            fields
                                .get("target_x")
                                .and_then(|v| v.as_i64())
                                .ok_or_else(|| {
                                    WorldStudioError::Parse(
                                        "portal entity: missing 'target_x' field".to_string(),
                                    )
                                })? as i32;
                        let target_y =
                            fields
                                .get("target_y")
                                .and_then(|v| v.as_i64())
                                .ok_or_else(|| {
                                    WorldStudioError::Parse(
                                        "portal entity: missing 'target_y' field".to_string(),
                                    )
                                })? as i32;
                        let region = fields
                            .get("region")
                            .and_then(|v| v.as_str())
                            .unwrap_or(level_id.as_str())
                            .to_string();
                        let bidirectional = fields
                            .get("bidirectional")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        portals.push(Portal {
                            id: format!("portal_{}_{}", cell.0, cell.1),
                            source_region: region,
                            target_region,
                            source_cell: cell,
                            target_cell: (target_x, target_y),
                            bidirectional,
                        });
                    } else {
                        let prefab_id = json_str(ent, "__identifier")
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| {
                                format!("entity_{}", json_i64(ent, "entityId").unwrap_or(0))
                            });
                        objects.push(PrefabPlacement {
                            prefab_id,
                            cell,
                            source: PlacementSource::Authored,
                        });
                    }
                }
            }
            "AutoLayer" => {
                if let Some(tiles) = layer.get("autoLayerTiles").and_then(|t| t.as_array()) {
                    if !tiles.is_empty() {
                        return Err(WorldStudioError::UnsupportedFormat(
                            "generated AutoLayer tiles are outside the declared subset (rules only)"
                                .to_string(),
                        ));
                    }
                }
                if let Some(rules) = layer.get("autoRuleDef").and_then(|r| r.as_array()) {
                    for rule in rules {
                        let pattern_arr = rule
                            .get("pattern")
                            .and_then(|p| p.as_array())
                            .ok_or_else(|| {
                                WorldStudioError::Parse(
                                    "autoRuleDef: missing 'pattern'".to_string(),
                                )
                            })?;
                        if pattern_arr.len() != 9 {
                            return Err(WorldStudioError::UnsupportedFormat(format!(
                                "autoRuleDef pattern has {} cells; the subset declares 3x3 (9)",
                                pattern_arr.len()
                            )));
                        }
                        let mut pattern = [0i32; 9];
                        for (i, v) in pattern_arr.iter().enumerate() {
                            pattern[i] = v.as_i64().ok_or_else(|| {
                                WorldStudioError::Parse(
                                    "autoRuleDef pattern cell is not an integer".to_string(),
                                )
                            })? as i32;
                        }
                        let tile_ids: Vec<i32> = rule
                            .get("tileIds")
                            .or_else(|| rule.get("tile_ids"))
                            .and_then(|t| t.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|v| v.as_i64().map(|n| n as i32))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let chance =
                            rule.get("chance").and_then(|c| c.as_f64()).unwrap_or(1.0) as f32;
                        auto_rules.push(ImportedAutoRule {
                            pattern,
                            tile_ids,
                            chance,
                        });
                    }
                }
            }
            other => {
                return Err(WorldStudioError::UnsupportedFormat(format!(
                    "LDtk layer type '{other}' is outside the declared subset"
                )));
            }
        }
    }

    if width_cells == 0 || height_cells == 0 {
        // No IntGrid layer: fall back to pixel size / grid size hints.
        if grid_size_px <= 0 || px_wid <= 0 || px_hei <= 0 {
            return Err(WorldStudioError::Parse(
                "LDtk level carries no IntGrid layer to size the world".to_string(),
            ));
        }
        width_cells = (px_wid / grid_size_px) as u32;
        height_cells = (px_hei / grid_size_px) as u32;
    }
    if grid_size_px <= 0 {
        grid_size_px = 16;
    }
    let grid = int_grid.unwrap_or_else(|| empty_int_grid(width_cells, height_cells));
    validate_portals(&portals)?;
    let tile_layer = derive_wang_tiles(&grid, DEFAULT_WORLD_TILESET, "world_tiles");
    build_imported_world(
        width_cells,
        height_cells,
        grid_size_px as u32,
        grid_size_px as u32,
        DEFAULT_WORLD_TILESET,
        &level_id,
        grid,
        tile_layer,
        objects,
        portals,
        auto_rules,
    )
}

/// First cell (in `(y, x)` order) where two tile layers disagree,
/// with each side's tile (`None` when that layer has no tile there).
/// Used by [`export_ldtk`] (TASK-708) to name the exact cell whose
/// terrain the LDtk subset cannot represent.
fn first_tile_divergence<'a>(
    actual: &'a TileLayer,
    derived: &'a TileLayer,
) -> Option<(TileCoord, Option<&'a TileRef>, Option<&'a TileRef>)> {
    // Fast path: identical grids need no allocation or ordering.
    if actual.grid == derived.grid {
        return None;
    }
    let mut coords: Vec<&TileCoord> = actual.grid.keys().collect();
    coords.sort_by_key(|c| (c.y, c.x));
    for coord in coords {
        let held = actual.grid.get(coord);
        let derived_tile = derived.grid.get(coord);
        if held != derived_tile {
            return Some((coord.clone(), held, derived_tile));
        }
    }
    let mut extra: Vec<&TileCoord> = derived
        .grid
        .keys()
        .filter(|c| !actual.grid.contains_key(*c))
        .collect();
    extra.sort_by_key(|c| (c.y, c.x));
    extra
        .first()
        .map(|c| ((*c).clone(), None, derived.grid.get(*c)))
}

/// Export a world to LDtk JSON (the declared subset above).
///
/// Requires authored placements only (`Poisson`/`LSystem` placements
/// have no LDtk field-exact representation in this subset and fail
/// typed instead of silently changing provenance). The tile layer is
/// not exported — it is derived from the IntGrid on reimport by the
/// same Mask16 rules — so the world's tile layer must already be
/// exactly that derivation: a tile layer carrying terrain the
/// IntGrid does not derive (a Tiled import with painted tiles over
/// an empty IntGrid, or a hand-painted/erased tile) fails with
/// [`WorldStudioError::UnsupportedFormat`] naming the first
/// divergent cell, before anything is written, instead of losing
/// the terrain silently (TASK-708). AutoLayer rules are written
/// back verbatim.
pub fn export_ldtk(world: &GeneratedWorld) -> Result<String, WorldStudioError> {
    for o in &world.objects {
        if o.source != PlacementSource::Authored {
            return Err(WorldStudioError::UnsupportedFormat(format!(
                "placement '{}' has source {:?}; the LDtk subset exports authored placements only",
                o.prefab_id, o.source
            )));
        }
    }
    // TASK-708: the subset writes the IntGrid only and the tile
    // layer is re-derived from it on reimport, so a tile layer that
    // is not exactly that derivation — a Tiled import (painted tiles
    // over an empty IntGrid) or a hand-painted/erased tile — would
    // lose (or invent) terrain across an export/import roundtrip.
    // Fail closed before writing anything instead of emitting an
    // empty or divergent IntGrid.
    let derived = derive_wang_tiles(
        &world.int_grid,
        world.tile_layer.tileset_id.as_str(),
        "world_tiles",
    );
    if let Some((coord, actual, expected)) = first_tile_divergence(&world.tile_layer, &derived) {
        let describe = |t: Option<&TileRef>| match t {
            Some(t) => format!("tile '{}' local {}", t.tileset_id, t.local_index),
            None => "no tile".to_string(),
        };
        return Err(WorldStudioError::UnsupportedFormat(format!(
            "tile layer is not representable in the LDtk subset: cell ({}, {}) holds {}, \
             but deriving Wang tiles from the IntGrid yields {}; LDtk export writes the \
             IntGrid only and re-derives terrain on import, so the painted terrain would \
             not survive the roundtrip — export Tiled instead, or restore the tile layer \
             to its IntGrid derivation",
            coord.x,
            coord.y,
            describe(actual),
            describe(expected)
        )));
    }
    let (w, h) = (world.manifest.width, world.manifest.height);
    let gs = world.manifest.tile_width_px;
    // IntGrid cells + definitions, canonically sorted.
    let mut cells: Vec<&IntGridCell> = world.int_grid.values.values().collect();
    cells.sort_by_key(|c| (c.y, c.x));
    let int_grid_values: Vec<serde_json::Value> = cells
        .iter()
        .map(|c| serde_json::json!({"coord": [c.x, c.y], "v": c.value}))
        .collect();
    let mut defs: std::collections::BTreeMap<i32, String> = std::collections::BTreeMap::new();
    for c in &cells {
        if let Some(ident) = &c.identifier {
            defs.entry(c.value).or_insert_with(|| ident.clone());
        }
    }
    let int_grid_def = serde_json::json!({
        "identifier": "Biomes",
        "values": defs.iter().map(|(v, ident)| serde_json::json!({"value": v, "identifier": ident})).collect::<Vec<_>>(),
    });
    let mut layers: Vec<serde_json::Value> = vec![serde_json::json!({
        "__type": "IntGrid",
        "identifier": world.int_grid.name,
        "cx": w, "cy": h, "gridSize": gs,
        "intGrid": int_grid_values,
        "intGridDef": int_grid_def,
    })];
    if !world.auto_rules.is_empty() {
        layers.push(serde_json::json!({
            "__type": "AutoLayer",
            "identifier": "AutoBiomes",
            "cx": w, "cy": h, "gridSize": gs,
            "autoRuleDef": world.auto_rules.iter().map(|r| serde_json::json!({
                "pattern": r.pattern, "tileIds": r.tile_ids, "chance": r.chance,
            })).collect::<Vec<_>>(),
        }));
    }
    let mut entities: Vec<serde_json::Value> = Vec::new();
    for o in &world.objects {
        entities.push(serde_json::json!({
            "__identifier": o.prefab_id,
            "entityId": 0,
            "gridX": o.cell.0, "gridY": o.cell.1,
            "px": [o.cell.0 * gs as i32, o.cell.1 * gs as i32],
            "fieldInstances": [],
        }));
    }
    for p in &world.portals {
        entities.push(serde_json::json!({
            "__identifier": "Portal",
            "entityId": 0,
            "gridX": p.source_cell.0, "gridY": p.source_cell.1,
            "px": [p.source_cell.0 * gs as i32, p.source_cell.1 * gs as i32],
            "fieldInstances": [
                {"__identifier": "region", "__type": "F_String", "__value": p.source_region},
                {"__identifier": "target_region", "__type": "F_String", "__value": p.target_region},
                {"__identifier": "target_x", "__type": "F_Int", "__value": p.target_cell.0},
                {"__identifier": "target_y", "__type": "F_Int", "__value": p.target_cell.1},
                {"__identifier": "bidirectional", "__type": "F_Bool", "__value": p.bidirectional},
            ],
        }));
    }
    layers.push(serde_json::json!({
        "__type": "Entities",
        "identifier": "Entities",
        "cx": w, "cy": h, "gridSize": gs,
        "entityInstances": entities,
    }));
    let project = serde_json::json!({
        "ldtkVersion": "1.5.0",
        "worlds": [{
            "identifier": "World",
            "levels": [{
                "identifier": world.level_id,
                "uid": 0,
                "worldX": 0, "worldY": 0,
                "pxWid": w * gs, "pxHei": h * gs,
                "__neighbours": [],
                "layerInstances": layers,
            }],
        }],
    });
    Ok(project.to_string())
}
