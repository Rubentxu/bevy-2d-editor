//! Replay recording and verification over the shared runtime
//! (TASK-231, composable-studio C25).
//!
//! A replay is an inputs-only transcript of one technical match:
//! the world fingerprint in the header, then per tick the
//! [`TickInput`] actually applied, the Lab [`ShotRequest`] queue
//! actually pending before that tick, and a digest of the state
//! the tick produced. Poses are never recorded (the C11 rule): the
//! controlled clock integrates them again on playback, so a
//! replay that verifies proves the *inputs* reproduce the match
//! under the registered systems, in any profile that registers
//! the same systems (headless manual stack, editor preview).
//!
//! ## Format (`REPLAY_FORMAT_VERSION` = 1, serde JSON)
//!
//! - [`ReplayHeader`]: format version, runtime-systems version,
//!   world fingerprint (the C19 canonical `world_hash` of
//!   `editor_model::world_studio::GeneratedWorld`, or a document
//!   hash supplied by the caller), the declared simulation
//!   rules version (TASK-633, [`SimulationRulesVersion`]), the
//!   recorded tick duration (`tick_dt_nanos`, exact — playback
//!   never reads the wall clock), the declared tick count and
//!   the digest algorithm id. An unknown rules version, or one
//!   contradicting `tick_dt_nanos`, fails validation before
//!   any tick runs; files recorded before the field existed
//!   read as the historical version (see the version type).
//! - [`ReplayTick`]: 0-based index, input, queued shots,
//!   post-tick [`SceneSnapshot`], the Lab events fired that tick,
//!   a match/inventory state summary and the tick digest. The
//!   snapshot/events/summary are the *expected* side of the
//!   divergence diagnostic: on mismatch the verifier reports the
//!   first divergent tick and the first differing field, never a
//!   silent failure.
//!
//! ## Digest (`sha256-canon-v1`)
//!
//! SHA-256 (lowercase hex) over a canonical UTF-8 payload:
//! `tick=<replay index>`, one line per snapshot entity (sorted by
//! name; `f32::to_bits` hex per axis plus patrol-direction bits),
//! one line per Lab event fired that tick (behaviour + `Debug`
//! of the typed kind), then the match/inventory summary lines.
//! Float *bits* (not decimals) keep positions exact; Lab kinds
//! use `Debug`, whose float formatting is the std shortest
//! round-trip representation — deterministic on every platform.
//! Changing any ingredient bumps [`REPLAY_DIGEST_ALGO`].
//!
//! ## Shot queue (the C23 warning)
//!
//! Shots queued between ticks through [`LabState::queue_shot`]
//! spawn inside the next tick's projectile system. The recorder
//! peeks [`LabState::pending_shot_requests`] *before* each tick
//! and stores the clones on that tick; the verifier re-queues
//! them before the tick. A replay without the queue loses every
//! projectile — there is a test proving exactly that divergence.
//!
//! ## Determinism limits (declared next to the digest, TASK-254)
//!
//! [`REPLAY_DETERMINISM_LIMITS`] is the machine-readable form of
//! this contract; every adapter surface prints it verbatim next
//! to the digest algorithm id. In short: bit-exact on the
//! recording platform/binary; cross-platform playback is *not*
//! promised bit-identical (compiler FMA contraction and Bevy
//! schedule order may fork f32 results), so a cross-platform
//! digest mismatch is a platform divergence to inspect with
//! [`inspect_replay`], not by itself proof of a gameplay bug.
//! No wall clock, no hash-map iteration order and no addresses
//! enter the payload; the only transcendental-adjacent operation
//! in the registered systems today is IEEE-754 `sqrt`
//! (correctly rounded). Adding `sin`/`cos`/`exp`/`pow` systems
//! requires re-declaring the limits and bumping
//! [`REPLAY_RUNTIME_VERSION`].
//!
//! ## Pickup effect observation (TASK-806)
//!
//! [`observe_pickup_effects`] replays a verified tape and,
//! per collected pickup, reports the collection tick
//! (instant), the pickup's exact pre-tick position (origin)
//! and the observed fragment presence window (first/last
//! present tick, disappearance tick) read live from
//! `PickupBurst` entities during playback. The declared
//! scope of this visualisation is
//! [`PICKUP_EFFECT_OBSERVATION_SCOPE`]: fragments are
//! unnamed presentation and never enter snapshots or
//! digests, so verification stays presentation-blind while
//! the observation still isolates one pickup's effect.
//!
//! ## Reachability seam
//!
//! [`crate::reachability`] plans routes over a grid with declared
//! movement primitives and executes them through these same
//! inputs; recorded executions are ordinary replays. Descent is
//! **NOT_RUN**: there is no gravity system (C23 deferred body
//! dynamics), so planned routes never go down — the planner
//! does not promise reachability it cannot execute.
//!
//! ## Surfaces (TASK-254, TASK-267)
//!
//! The serde-JSON format is carried verbatim by the native
//! surfaces in `editor-application`: the `editor-playtest-cli`
//! binary, the persistent SDK server (`playtest.*` methods) and
//! the MCP server (`playtest.*` tools) all call
//! [`inspect_replay`] over the same core — there is no second
//! simulator. The default verification world is the reference
//! Lab ([`build_reference_lab_app`]); since TASK-267 a caller
//! may instead supply any user scene document, whose world
//! fingerprint `editor-application::playtest` derives from the
//! document and whose `App` it builds through the harness
//! loader — this core only ever compares header fingerprint vs
//! the supplied actual fingerprint, so document-backed and Lab
//! playback share this exact path. GUI replay viewing (scrub
//! panel) and GPU capture of the render window remain **NOT_RUN** (see
//! [`render_window`]: the plan is computed here; pixel capture
//! is the harness's concern and is declared, with its cause, by
//! the surfaces that report it).

#[cfg(feature = "bevy2d")]
use std::collections::BTreeMap;
use std::time::Duration;

// TASK-392: replay *data* (header/ticks/verdict/errors), structural
// validation, the canonical digest over recorded payloads, the
// first-difference diff and the render-window plan are pure
// interpretation; recording/playback over a Bevy `App` (recorder,
// `run_inspection`, `verify_replay`/`inspect_replay*`,
// `build_reference_lab_app`) is `bevy2d` execution — same core,
// gated, never duplicated.
#[cfg(feature = "bevy2d")]
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[cfg(feature = "bevy2d")]
use crate::collision::PickupBurst;
#[cfg(feature = "bevy2d")]
use crate::components::{EnemyDirection, EnemyOrigin, EnemyPatrol, Pickup, PlayerController};
use crate::lab::LabEvent;
#[cfg(not(feature = "bevy2d"))]
use crate::lab::ShotRequest;
#[cfg(feature = "bevy2d")]
use crate::lab::{Door, ImpactTarget, Inventory, LabState, MovingPlatform, ShotRequest};
#[cfg(feature = "bevy2d")]
use crate::match_state::{MatchState, reset_match_state};
use crate::runtime::{
    DEFAULT_SIMULATION_RULES_VERSION, DEFAULT_TICK_DT_SECS, SceneSnapshot, SimulationRulesVersion,
    TickInput,
};
#[cfg(feature = "bevy2d")]
use crate::runtime::{add_manual_update_stack, apply_tick_input, set_manual_clock, snapshot_scene};

/// Replay file format version. Bump on any breaking change to
/// [`ReplayHeader`]/[`ReplayTick`] shape or semantics.
pub const REPLAY_FORMAT_VERSION: u32 = 1;
/// Version of the registered gameplay systems bundle
/// ([`crate::runtime::add_gameplay_systems`]) semantics. Bump
/// when a system changes behaviour (movement speeds are data;
/// integration rules are not) — old replays then fail loudly
/// with [`ReplayError::UnsupportedVersion`] instead of silently
/// diverging everywhere.
pub const REPLAY_RUNTIME_VERSION: u32 = 1;
/// Digest algorithm identifier carried in every header. The
/// verifier rejects unknown ids before running a single tick.
pub const REPLAY_DIGEST_ALGO: &str = "sha256-canon-v1";

/// World fingerprint of the canonical reference Lab world
/// ([`build_reference_lab_app`]) the CLI/SDK/MCP surfaces verify
/// against when the caller supplies no document-backed world.
pub const REFERENCE_LAB_FINGERPRINT: &str = "lab-scenario-world-v1";

/// Default tick radius of the divergence inspection window
/// ([`inspect_replay`]): two ticks either side of the first
/// divergent tick, clipped to the recording.
pub const DEFAULT_DIVERGENCE_WINDOW_RADIUS: u64 = 2;

/// Declared determinism limits of [`REPLAY_DIGEST_ALGO`]
/// (TASK-254), printed verbatim by every surface next to the
/// digest id. Changing any ingredient bumps
/// [`REPLAY_RUNTIME_VERSION`] and re-declares this list.
pub const REPLAY_DETERMINISM_LIMITS: &[&str] = &[
    "bit-exact on the recording platform and binary (same world construction order, same REPLAY_RUNTIME_VERSION)",
    "cross-platform playback is NOT promised bit-identical: compiler FMA contraction and Bevy schedule order may fork f32 results; a cross-platform digest mismatch is a platform divergence to inspect, not by itself proof of a gameplay bug",
    "no wall clock enters playback: the recorded tick_dt_nanos is installed on the manual clock every tick",
    "no hash-map iteration order or memory addresses in the digest payload (BTreeMap canonical order; Lab kinds via Debug shortest round-trip formatting)",
    "the only transcendental-adjacent operation in the registered systems is IEEE-754 correctly-rounded sqrt; adding sin/cos/exp/pow systems requires re-declaring these limits and bumping REPLAY_RUNTIME_VERSION",
    "verification requires the identical world fingerprint and runtime version; unknown format/runtime/digest_algo ids fail typed before any tick runs",
    "the header declares its simulation rules version (TASK-633): playback runs the recorded version's tick, an unknown version or one contradicting tick_dt_nanos fails typed before any tick, and pre-versioning recordings read as the historical 10 Hz version",
    "coordinates compare under POSITION_TOLERANCE (1e-4 world units per axis, SceneSnapshot::compare) when two runs are checked for equivalence; Lab events, entity presence, match outcome and counts always compare exactly; the tick digest is bit-exact only on the recording platform/binary and cross-platform playback must never be required to reproduce it bit-for-bit — inspect the first divergence (tick, entity, field) instead (TASK-634)",
];

/// Serde default for [`ReplayHeader::simulation_rules_version`]:
/// the historical version id (see the field docs for the
/// declared absence rule).
fn default_simulation_rules_version_id() -> String {
    DEFAULT_SIMULATION_RULES_VERSION.id().to_string()
}

/// Replay header: everything playback needs that is not per-tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayHeader {
    /// [`REPLAY_FORMAT_VERSION`] at recording time.
    pub format_version: u32,
    /// [`REPLAY_RUNTIME_VERSION`] at recording time.
    pub runtime_version: u32,
    /// World/scene fingerprint the recording was taken against
    /// (C19 `world_hash` or caller-supplied document hash).
    /// Playback against a different fingerprint diverges at
    /// tick 0 before any input is consumed.
    pub world_fingerprint: String,
    /// Declared simulation rules version id (TASK-633;
    /// [`SimulationRulesVersion::id`]). Files recorded before
    /// this field existed omit it and read as the historical
    /// version ([`DEFAULT_SIMULATION_RULES_VERSION`]) — the
    /// declared absence rule, never an inference from
    /// `tick_dt_nanos`, which validation cross-checks against
    /// the declared version's canonical tick.
    #[serde(default = "default_simulation_rules_version_id")]
    pub simulation_rules_version: String,
    /// Tick duration as recorded, in nanoseconds (exact
    /// `Duration` the recorder installed every tick).
    pub tick_dt_nanos: u64,
    /// Number of [`ReplayTick`]s the recording declares. A file
    /// whose tick list disagrees is truncated (typed error).
    pub tick_count: u64,
    /// Digest algorithm id ([`REPLAY_DIGEST_ALGO`]).
    pub digest_algo: String,
}

impl ReplayHeader {
    /// The declared simulation rules version, parsed typed:
    /// unknown ids return the [`SimulationRulesVersion::parse`]
    /// diagnostic instead of a guessed version.
    pub fn declared_rules_version(&self) -> Result<SimulationRulesVersion, String> {
        SimulationRulesVersion::parse(&self.simulation_rules_version)
    }

    /// Package-layer incompatibility of this header (TASK-634),
    /// if any: the first header field playback cannot accept,
    /// named with its expected vs recorded value. Pure header
    /// check mirroring [`Replay::validate`]'s version rules —
    /// no tick runs and no world is needed. Surfaces that open
    /// the divergence window for a *package* failure (unknown
    /// or contradicted simulation-rules revision, unsupported
    /// format/runtime/digest) report tick 0 (before any tick),
    /// no entity (the header itself) and this field, using the
    /// same window shape as a simulation divergence.
    pub fn package_incompatibility(&self) -> Option<PackageContrast> {
        if self.format_version != REPLAY_FORMAT_VERSION {
            return Some(PackageContrast {
                field: "header.format_version",
                expected: REPLAY_FORMAT_VERSION.to_string(),
                actual: self.format_version.to_string(),
            });
        }
        if self.runtime_version != REPLAY_RUNTIME_VERSION {
            return Some(PackageContrast {
                field: "header.runtime_version",
                expected: REPLAY_RUNTIME_VERSION.to_string(),
                actual: self.runtime_version.to_string(),
            });
        }
        if self.digest_algo != REPLAY_DIGEST_ALGO {
            return Some(PackageContrast {
                field: "header.digest_algo",
                expected: REPLAY_DIGEST_ALGO.to_string(),
                actual: self.digest_algo.clone(),
            });
        }
        let rules_version = match self.declared_rules_version() {
            Ok(version) => version,
            Err(_) => {
                return Some(PackageContrast {
                    field: "header.simulation_rules_version",
                    expected: SimulationRulesVersion::ALL
                        .iter()
                        .map(|version| version.id())
                        .collect::<Vec<_>>()
                        .join(", "),
                    actual: self.simulation_rules_version.clone(),
                });
            }
        };
        if self.tick_dt_nanos == 0 {
            return Some(PackageContrast {
                field: "header.tick_dt_nanos",
                expected: "> 0".to_string(),
                actual: "0".to_string(),
            });
        }
        // Same 1 ms slack as `validate`: absorbs Duration↔f32
        // conversion noise, never a version-sized gap.
        const RULES_TICK_TOLERANCE_NANOS: u64 = 1_000_000;
        let canonical_nanos = rules_version.tick_dt().as_nanos() as u64;
        if self.tick_dt_nanos.abs_diff(canonical_nanos) > RULES_TICK_TOLERANCE_NANOS {
            return Some(PackageContrast {
                field: "header.tick_dt_nanos",
                expected: format!(
                    "{}ns for declared version '{}'",
                    canonical_nanos,
                    rules_version.id()
                ),
                actual: self.tick_dt_nanos.to_string(),
            });
        }
        if self.world_fingerprint.trim().is_empty() {
            return Some(PackageContrast {
                field: "header.world_fingerprint",
                expected: "non-empty".to_string(),
                actual: self.world_fingerprint.clone(),
            });
        }
        None
    }
}

/// One package-layer incompatibility (TASK-634): the header
/// field playback refused, with expected vs recorded values.
/// Tick is always 0 (the failure precedes every tick) and
/// there is no entity — the header is the divergent "entity".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackageContrast {
    /// Dotted header field, e.g. `header.simulation_rules_version`.
    pub field: &'static str,
    /// Value(s) this build can play back.
    pub expected: String,
    /// Value recorded in the file.
    pub actual: String,
}

/// One recorded tick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplayTick {
    /// 0-based replay index (the tick playback reports).
    pub tick: u64,
    /// Input applied on this tick.
    pub input: TickInput,
    /// Lab shots pending *before* this tick (queued between the
    /// previous tick and this one), in queue order. Playback
    /// re-queues them before the tick's update.
    pub shots: Vec<ShotRequest>,
    /// Post-tick snapshot (expected side of the diagnostic).
    pub snapshot: SceneSnapshot,
    /// Lab events fired during this tick, in log order.
    pub lab_events: Vec<LabEvent>,
    /// Canonical match/inventory summary lines (part of the
    /// digest payload after the snapshot/lab lines).
    pub state_summary: String,
    /// [`REPLAY_DIGEST_ALGO`] hex digest of this tick.
    pub digest: String,
}

/// A complete recording: header + per-tick transcript.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Replay {
    /// Recording header.
    pub header: ReplayHeader,
    /// Per-tick transcript, in order.
    pub ticks: Vec<ReplayTick>,
}

/// Playback success report: how far verification got and the
/// per-tick digests the *actual* run produced (the differential
/// contract compares these across adapters, B14-style).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReplayVerdict {
    /// Ticks verified (== header tick count on success).
    pub ticks_verified: u64,
    /// Digest of the final tick.
    pub final_digest: String,
    /// Actual per-tick digests, in tick order.
    pub digests: Vec<String>,
}

/// Typed replay failures. Divergence is never silent: every
/// mismatch names the first divergent tick and the first
/// differing field (expected vs actual).
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ReplayError {
    /// Format version, runtime version or digest algorithm of
    /// the file is not one this build can verify.
    #[error("unsupported replay version: {kind} found {found}, supported {supported}")]
    UnsupportedVersion {
        /// `"format"`, `"runtime"` or digest-algorithm id.
        kind: String,
        /// Version/algorithm found in the file.
        found: String,
        /// Version/algorithm this build supports.
        supported: String,
    },
    /// The actual world's fingerprint differs from the header:
    /// divergence at tick 0, before any input is consumed.
    #[error("world fingerprint mismatch at tick 0: expected {expected}, actual {actual}")]
    WorldMismatch {
        /// Fingerprint recorded in the header.
        expected: String,
        /// Fingerprint of the world being verified against.
        actual: String,
    },
    /// First tick whose post-tick digest differs from the
    /// recording, with a minimal field-level diagnostic.
    #[error(
        "replay divergence at tick {tick}: {detail} (expected digest {expected_digest}, actual {actual_digest})"
    )]
    Divergence {
        /// 0-based replay tick of the first mismatch.
        tick: u64,
        /// Recorded digest at that tick.
        expected_digest: String,
        /// Digest the playback run produced at that tick.
        actual_digest: String,
        /// First differing field, expected vs actual.
        detail: String,
    },
    /// The tick list disagrees with the header's declared count
    /// (truncated file or truncated transcript).
    #[error("truncated replay: header declares {expected_ticks} ticks, file carries {found_ticks}")]
    Truncated {
        /// `header.tick_count`.
        expected_ticks: u64,
        /// `ticks.len()` actually present.
        found_ticks: u64,
    },
    /// Malformed file: unparsable JSON, non-sequential tick
    /// indices, zero tick duration, empty recording, invalid
    /// shot, or a profile missing the Lab resource.
    #[error("invalid replay: {0}")]
    InvalidFormat(String),
    /// Shots are still pending in the recording app's
    /// [`LabState`] at finish time: they were queued between
    /// ticks but never ticked, so no tick carries them and a
    /// finished replay would silently lose them.
    #[error("unrecorded pending shots at finish: {count} shot(s) queued but never ticked")]
    UnrecordedShots {
        /// Number of pending shots left over.
        count: usize,
    },
}

impl Replay {
    /// Serialize to JSON (pretty). Every adapter surface
    /// (GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode) carries this exact
    /// document verbatim; no per-surface shape exists.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("replay encoding cannot fail")
    }

    /// Parse a replay document, failing typed on malformed JSON.
    /// Structural validation (versions, truncation, indices)
    /// happens in [`Replay::validate`] / [`verify_replay`].
    pub fn from_json(text: &str) -> Result<Self, ReplayError> {
        serde_json::from_str(text)
            .map_err(|e| ReplayError::InvalidFormat(format!("cannot parse replay JSON: {e}")))
    }

    /// Structural checks that need no running world: versions,
    /// digest algorithm, tick duration, declared vs present
    /// tick count, sequential indices, shot sanity.
    pub fn validate(&self) -> Result<(), ReplayError> {
        let h = &self.header;
        if h.format_version != REPLAY_FORMAT_VERSION {
            return Err(ReplayError::UnsupportedVersion {
                kind: "format".to_string(),
                found: h.format_version.to_string(),
                supported: REPLAY_FORMAT_VERSION.to_string(),
            });
        }
        if h.runtime_version != REPLAY_RUNTIME_VERSION {
            return Err(ReplayError::UnsupportedVersion {
                kind: "runtime".to_string(),
                found: h.runtime_version.to_string(),
                supported: REPLAY_RUNTIME_VERSION.to_string(),
            });
        }
        if h.digest_algo != REPLAY_DIGEST_ALGO {
            return Err(ReplayError::UnsupportedVersion {
                kind: "digest_algo".to_string(),
                found: h.digest_algo.clone(),
                supported: REPLAY_DIGEST_ALGO.to_string(),
            });
        }
        // TASK-633: the declared rules version must be known
        // and must agree with the recorded tick duration —
        // playback never reinterprets a recording under a
        // different tick version than the one it declares.
        let rules_version =
            h.declared_rules_version()
                .map_err(|diagnostic| ReplayError::UnsupportedVersion {
                    kind: "simulation_rules".to_string(),
                    found: h.simulation_rules_version.clone(),
                    supported: format!(
                        "{} (diagnostic: {diagnostic})",
                        SimulationRulesVersion::ALL
                            .iter()
                            .map(|version| version.id())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                })?;
        if h.tick_dt_nanos == 0 {
            return Err(ReplayError::InvalidFormat(
                "tick_dt_nanos is zero".to_string(),
            ));
        }
        // 1 ms of slack absorbs Duration↔f32 conversion noise
        // in hand-written headers; a version mismatch differs
        // by ~83 ms and is caught here.
        const RULES_TICK_TOLERANCE_NANOS: u64 = 1_000_000;
        let canonical_nanos = rules_version.tick_dt().as_nanos() as u64;
        if h.tick_dt_nanos.abs_diff(canonical_nanos) > RULES_TICK_TOLERANCE_NANOS {
            return Err(ReplayError::InvalidFormat(format!(
                "declared simulation rules version '{}' ticks at {}ns but the recording \
                 carries tick_dt_nanos={}: refusing to reinterpret the recording under \
                 a different tick version",
                rules_version.id(),
                canonical_nanos,
                h.tick_dt_nanos
            )));
        }
        if h.world_fingerprint.trim().is_empty() {
            return Err(ReplayError::InvalidFormat(
                "world_fingerprint is empty: a replay without a world identity cannot be verified"
                    .to_string(),
            ));
        }
        if h.tick_count == 0 {
            return Err(ReplayError::InvalidFormat(
                "empty replay: header declares zero ticks".to_string(),
            ));
        }
        if self.ticks.len() as u64 != h.tick_count {
            return Err(ReplayError::Truncated {
                expected_ticks: h.tick_count,
                found_ticks: self.ticks.len() as u64,
            });
        }
        for (index, tick) in self.ticks.iter().enumerate() {
            if tick.tick != index as u64 {
                return Err(ReplayError::InvalidFormat(format!(
                    "non-sequential tick index at position {index}: tick field is {}",
                    tick.tick
                )));
            }
            for shot in &tick.shots {
                if shot.life_ticks == 0 {
                    return Err(ReplayError::InvalidFormat(format!(
                        "tick {} carries a shot with life_ticks == 0",
                        tick.tick
                    )));
                }
            }
        }
        Ok(())
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Digest (declared algorithm: sha256-canon-v1)
// ─────────────────────────────────────────────────────────────────────────

// TASK-392: pure helpers whose only callers are the gated playback
// execution; present (and compiled) in both profiles.
#[cfg_attr(not(feature = "bevy2d"), allow(dead_code))]
fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xF) as usize] as char);
    }
    out
}

/// Canonical summary lines for the match resource (when the
/// profile installed one) and every named entity's Lab
/// inventory. Part of the digest payload *and* stored per tick
/// so a divergence diagnostic can show expected vs actual.
#[cfg(feature = "bevy2d")]
fn state_summary(world: &World, replay_tick: u64) -> String {
    let mut out = String::new();
    if let Some(m) = world.get_resource::<MatchState>() {
        // The tick is replay-relative, not `MatchState::tick`:
        // profiles differ in warm-up updates before tick 0, and
        // the digest must be identical across adapters (B14).
        out.push_str(&format!(
            "match score={} total={} outcome={} tick={}\n",
            m.score,
            m.total_pickups,
            m.outcome.as_str(),
            replay_tick
        ));
    }
    // Inventories keyed by entity name, sorted (BTreeMap):
    // despawned actors contribute nothing, which is itself state.
    let mut inventories: BTreeMap<String, &BTreeMap<String, i32>> = BTreeMap::new();
    for entity in world.iter_entities() {
        let entity = entity.id();
        let (Some(name), Some(inv)) = (world.get::<Name>(entity), world.get::<Inventory>(entity))
        else {
            continue;
        };
        inventories.insert(name.as_str().to_string(), &inv.balances);
    }
    for (name, balances) in inventories {
        out.push_str(&format!("inv {name}"));
        for (resource, amount) in balances {
            out.push_str(&format!(" {resource}={amount}"));
        }
        out.push('\n');
    }
    out
}

/// Lab events fired during the tick that just ran (the log tail
/// stamped with the current Lab tick), in log order.
#[cfg(feature = "bevy2d")]
fn lab_events_this_tick(world: &World) -> Vec<LabEvent> {
    let Some(lab) = world.get_resource::<LabState>() else {
        return Vec::new();
    };
    let current = lab.tick();
    lab.events()
        .iter()
        .filter(|e| e.tick == current)
        .cloned()
        .collect()
}

/// Compute the `sha256-canon-v1` digest of one post-tick state.
#[cfg_attr(not(feature = "bevy2d"), allow(dead_code))]
fn tick_digest(
    replay_tick: u64,
    snapshot: &SceneSnapshot,
    lab_events: &[LabEvent],
    summary: &str,
) -> String {
    let mut payload = String::from("c25-digest-v1\n");
    payload.push_str(&format!("tick={replay_tick}\n"));
    // BTreeMap iteration is sorted by name: canonical order.
    for (name, entity) in &snapshot.entities {
        let dir = entity
            .enemy_direction
            .map(|d| format!("{:08x}", d.to_bits()))
            .unwrap_or_else(|| "-".to_string());
        payload.push_str(&format!(
            "ent {name} {:08x} {:08x} {:08x} {dir}\n",
            entity.translation[0].to_bits(),
            entity.translation[1].to_bits(),
            entity.translation[2].to_bits()
        ));
    }
    for event in lab_events {
        // Replay-relative tick, not the Lab tick: warm-up counts
        // differ per profile and must not fork the digest.
        payload.push_str(&format!(
            "lab {} {} {:?}\n",
            replay_tick, event.behavior, event.kind
        ));
    }
    payload.push_str(summary);
    hex(&Sha256::digest(payload.as_bytes()))
}

/// Structured form of the first field-level difference between
/// the recorded tick and the playback tick (TASK-254). The
/// human-readable [`DivergenceReport::detail`] string is derived
/// from the same comparison, so both forms always agree; this
/// structured form is what the playtest copilot consumes (e.g.
/// an [`EntityAxis`](Self::EntityAxis) mismatch against a
/// document entity becomes a proposed correction).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum FirstDifference {
    /// Entity present in the recording, absent in playback.
    EntityMissingInPlayback {
        /// Entity name (`Name` key in the snapshot).
        name: String,
    },
    /// Entity present in playback, absent in the recording.
    EntityExtraInPlayback {
        /// Entity name (`Name` key in the snapshot).
        name: String,
    },
    /// First axis (0=x, 1=y, 2=z) whose f32 bits differ.
    EntityAxis {
        /// Entity name.
        name: String,
        /// Axis index: 0, 1 or 2.
        axis: usize,
        /// Recorded translation component.
        expected: f32,
        /// Playback translation component.
        actual: f32,
    },
    /// Patrol direction differs.
    EnemyDirection {
        /// Entity name.
        name: String,
        /// Recorded direction (`None` for non-enemies).
        expected: Option<f32>,
        /// Playback direction.
        actual: Option<f32>,
    },
    /// Lab event count or content differs this tick.
    LabEvents {
        /// Events recorded for the tick.
        expected_count: usize,
        /// Events the playback run fired.
        actual_count: usize,
    },
    /// Match/inventory summary lines differ.
    StateSummary,
    /// Digests differ but every compared payload field is equal
    /// (encoding/digest drift, named loudly instead of silently).
    EncodingDrift,
}

impl FirstDifference {
    /// Entity named by this difference, if any (display name
    /// from the runtime snapshot; document identity resolution
    /// stays the caller's layer, TASK-268). `None` for
    /// Lab-event, summary and encoding differences.
    pub fn entity_name(&self) -> Option<&str> {
        match self {
            Self::EntityMissingInPlayback { name }
            | Self::EntityExtraInPlayback { name }
            | Self::EntityAxis { name, .. }
            | Self::EnemyDirection { name, .. } => Some(name),
            Self::LabEvents { .. } | Self::StateSummary | Self::EncodingDrift => None,
        }
    }

    /// Stable field label of the divergent field (TASK-634):
    /// `translation.x|y|z`, `enemy_direction`, `presence`,
    /// `lab_events`, `state_summary` or `digest`. This is the
    /// "campo" every surface shows next to tick and entity; it
    /// names the observed field only, never a proven cause.
    pub fn field_label(&self) -> String {
        match self {
            Self::EntityAxis { axis, .. } => match axis {
                0 => "translation.x".to_string(),
                1 => "translation.y".to_string(),
                2 => "translation.z".to_string(),
                other => format!("translation[{other}]"),
            },
            Self::EnemyDirection { .. } => "enemy_direction".to_string(),
            Self::EntityMissingInPlayback { .. } | Self::EntityExtraInPlayback { .. } => {
                "presence".to_string()
            }
            Self::LabEvents { .. } => "lab_events".to_string(),
            Self::StateSummary => "state_summary".to_string(),
            Self::EncodingDrift => "digest".to_string(),
        }
    }

    /// Stable snake_case kind code of this difference kind.
    pub fn contrast_kind(&self) -> &'static str {
        match self {
            Self::EntityAxis { .. } => "entity_axis",
            Self::EnemyDirection { .. } => "enemy_direction",
            Self::EntityMissingInPlayback { .. } | Self::EntityExtraInPlayback { .. } => {
                "entity_presence"
            }
            Self::LabEvents { .. } => "lab_events",
            Self::StateSummary => "state_summary",
            Self::EncodingDrift => "encoding_drift",
        }
    }
}

/// Minimal legible field-level diff between the recorded tick
/// and the playback tick: first missing/extra entity, first
/// axis or direction mismatch, else first Lab-event or
/// state-summary mismatch. Returns the legible detail plus its
/// structured form (never empty when the digests differed over
/// these payloads).
#[cfg_attr(not(feature = "bevy2d"), allow(dead_code))]
fn first_difference(
    expected: &ReplayTick,
    actual_snapshot: &SceneSnapshot,
    actual_lab: &[LabEvent],
    actual_summary: &str,
) -> (String, FirstDifference) {
    let exp = &expected.snapshot;
    for name in exp.entities.keys() {
        if !actual_snapshot.entities.contains_key(name) {
            return (
                format!("entity '{name}' present in recording but missing in playback"),
                FirstDifference::EntityMissingInPlayback { name: name.clone() },
            );
        }
    }
    for name in actual_snapshot.entities.keys() {
        if !exp.entities.contains_key(name) {
            return (
                format!("entity '{name}' present in playback but missing in recording"),
                FirstDifference::EntityExtraInPlayback { name: name.clone() },
            );
        }
    }
    for (name, mine) in &exp.entities {
        let theirs = &actual_snapshot.entities[name];
        for axis in 0..3 {
            if mine.translation[axis].to_bits() != theirs.translation[axis].to_bits() {
                return (
                    format!(
                        "entity '{name}' axis {axis}: expected {} (bits {:08x}), actual {} (bits {:08x})",
                        mine.translation[axis],
                        mine.translation[axis].to_bits(),
                        theirs.translation[axis],
                        theirs.translation[axis].to_bits()
                    ),
                    FirstDifference::EntityAxis {
                        name: name.clone(),
                        axis,
                        expected: mine.translation[axis],
                        actual: theirs.translation[axis],
                    },
                );
            }
        }
        if mine.enemy_direction != theirs.enemy_direction {
            return (
                format!(
                    "entity '{name}' enemy_direction: expected {:?}, actual {:?}",
                    mine.enemy_direction, theirs.enemy_direction
                ),
                FirstDifference::EnemyDirection {
                    name: name.clone(),
                    expected: mine.enemy_direction,
                    actual: theirs.enemy_direction,
                },
            );
        }
    }
    if expected.lab_events.len() != actual_lab.len() {
        return (
            format!(
                "lab events this tick: expected {} event(s) {:?}, actual {} event(s) {:?}",
                expected.lab_events.len(),
                expected.lab_events,
                actual_lab.len(),
                actual_lab
            ),
            FirstDifference::LabEvents {
                expected_count: expected.lab_events.len(),
                actual_count: actual_lab.len(),
            },
        );
    }
    for (index, (e, a)) in expected
        .lab_events
        .iter()
        .zip(actual_lab.iter())
        .enumerate()
    {
        // Compare behaviour + kind, ignoring the Lab tick stamp
        // (warm-up-relative; the digest normalizes it away too).
        if e.behavior != a.behavior || e.kind != a.kind {
            return (
                format!("lab event {index} this tick: expected {e:?}, actual {a:?}"),
                FirstDifference::LabEvents {
                    expected_count: expected.lab_events.len(),
                    actual_count: actual_lab.len(),
                },
            );
        }
    }
    if expected.state_summary != actual_summary {
        return (
            format!(
                "match/inventory summary: expected {:?}, actual {:?}",
                expected.state_summary, actual_summary
            ),
            FirstDifference::StateSummary,
        );
    }
    (
        "digests differ but recorded payload fields compare equal (encoding drift)".to_string(),
        FirstDifference::EncodingDrift,
    )
}

// ─────────────────────────────────────────────────────────────────────────
// Recorder (lives in the runtime, over any profile's App)
// ─────────────────────────────────────────────────────────────────────────

/// Records one technical match over an already-built `App`
/// (headless manual stack or editor preview registration — the
/// recorder only needs `apply_tick_input`, the controlled clock
/// and the Lab resource, all present in both profiles).
///
/// Typical use: build the profile app exactly as production
/// does (warm-up update included), construct the recorder with
/// the world's fingerprint and tick duration, then per tick
/// optionally [`queue_shot`](Self::queue_shot) and
/// [`record_tick`](Self::record_tick). Finish with
/// [`finish_with_app`](Self::finish_with_app) so shots queued
/// but never ticked fail loudly instead of vanishing.
#[cfg(feature = "bevy2d")]
pub struct ReplayRecorder {
    world_fingerprint: String,
    tick_dt: Duration,
    rules_version: SimulationRulesVersion,
    ticks: Vec<ReplayTick>,
}

#[cfg(feature = "bevy2d")]
impl ReplayRecorder {
    /// Start recording against `world_fingerprint` (C19
    /// `world_hash` or a caller-computed document hash; must be
    /// non-empty) at a fixed tick duration.
    ///
    /// TASK-633: the recording declares the simulation rules
    /// version of its tick. A canonical tick
    /// ([`SimulationRulesVersion::from_tick_dt`]) declares its
    /// own version; a legacy custom tick keeps the historical
    /// declaration (and will be flagged by validation's
    /// consistency cross-check at playback if its duration
    /// contradicts the declaration). Use
    /// [`with_simulation_rules_version`](Self::with_simulation_rules_version)
    /// to declare explicitly.
    pub fn new(world_fingerprint: impl Into<String>, tick_dt: Duration) -> Self {
        Self {
            world_fingerprint: world_fingerprint.into(),
            rules_version: SimulationRulesVersion::from_tick_dt(tick_dt)
                .unwrap_or(DEFAULT_SIMULATION_RULES_VERSION),
            tick_dt,
            ticks: Vec::new(),
        }
    }

    /// Declare the simulation rules version stamped into the
    /// finished header (TASK-633), overriding the tick-derived
    /// default of [`new`](Self::new).
    pub fn with_simulation_rules_version(mut self, version: SimulationRulesVersion) -> Self {
        self.rules_version = version;
        self
    }

    /// Ticks recorded so far.
    pub fn ticks_recorded(&self) -> u64 {
        self.ticks.len() as u64
    }

    /// Queue a Lab shot between ticks (the real
    /// [`LabState::queue_shot`] path). It is captured onto the
    /// next recorded tick by the peek in
    /// [`record_tick`](Self::record_tick) — recording never
    /// drains the queue itself; the projectile system does.
    pub fn queue_shot(&self, app: &mut App, shot: ShotRequest) {
        if let Some(mut lab) = app.world_mut().get_resource_mut::<LabState>() {
            lab.queue_shot(shot);
        }
    }

    /// Capture the pending shot queue, apply `input` under the
    /// recorded clock, run one tick and store the transcript
    /// entry (input + shots + snapshot + events + digest).
    pub fn record_tick(&mut self, app: &mut App, input: TickInput) {
        let shots: Vec<ShotRequest> = app
            .world()
            .get_resource::<LabState>()
            .map(|lab| lab.pending_shot_requests().to_vec())
            .unwrap_or_default();
        apply_tick_input(app.world_mut(), &input);
        set_manual_clock(app.world_mut(), self.tick_dt);
        app.update();

        let snapshot = snapshot_scene(app.world());
        let lab_events = lab_events_this_tick(app.world());
        let tick = self.ticks.len() as u64;
        let summary = state_summary(app.world(), tick);
        let digest = tick_digest(tick, &snapshot, &lab_events, &summary);
        self.ticks.push(ReplayTick {
            tick,
            input,
            shots,
            snapshot,
            lab_events,
            state_summary: summary,
            digest,
        });
    }

    /// Finish the recording. Prefer
    /// [`finish_with_app`](Self::finish_with_app): this form
    /// cannot see shots queued directly on the app after the
    /// last tick, so those would be lost silently.
    pub fn finish(self) -> Replay {
        let tick_count = self.ticks.len() as u64;
        Replay {
            header: ReplayHeader {
                format_version: REPLAY_FORMAT_VERSION,
                runtime_version: REPLAY_RUNTIME_VERSION,
                world_fingerprint: self.world_fingerprint,
                simulation_rules_version: self.rules_version.id().to_string(),
                tick_dt_nanos: self.tick_dt.as_nanos() as u64,
                tick_count,
                digest_algo: REPLAY_DIGEST_ALGO.to_string(),
            },
            ticks: self.ticks,
        }
    }

    /// Finish, failing typed if the recording app still holds
    /// pending shots (queued but never ticked — they belong to
    /// no recorded tick and would be lost).
    pub fn finish_with_app(self, app: &App) -> Result<Replay, ReplayError> {
        let pending = app
            .world()
            .get_resource::<LabState>()
            .map(|lab| lab.pending_shots())
            .unwrap_or(0);
        if pending > 0 {
            return Err(ReplayError::UnrecordedShots { count: pending });
        }
        Ok(self.finish())
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Player / verifier (controlled clock: recorded dt only)
// ─────────────────────────────────────────────────────────────────────────

/// Verification status of one tick inside an inspection window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowStatus {
    /// Playback verified this tick before the divergence.
    Verified,
    /// First divergent tick.
    Divergent,
    /// After the divergence: not reached by playback (the run
    /// stops at the first mismatch, by design).
    NotReached,
}

/// One expected-side tick of a divergence inspection window:
/// the recorded snapshot/digest plus how playback treated it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WindowTick {
    /// 0-based replay tick.
    pub tick: u64,
    /// Recorded post-tick digest.
    pub expected_digest: String,
    /// Recorded post-tick snapshot (expected side).
    pub snapshot: SceneSnapshot,
    /// Verified / divergent / not-reached status.
    pub status: WindowStatus,
}

/// First-divergence inspection (TASK-254): the typed diagnostic
/// every surface renders — expected vs actual at the first
/// divergent tick, the verified prefix length, and the window
/// of recorded ticks around the divergence.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DivergenceReport {
    /// 0-based replay tick of the first mismatch.
    pub tick: u64,
    /// Recorded digest at that tick.
    pub expected_digest: String,
    /// Digest the playback run produced at that tick.
    pub actual_digest: String,
    /// Legible expected-vs-actual detail (see [`first_difference`]).
    pub detail: String,
    /// Structured form of `detail`.
    pub first_difference: FirstDifference,
    /// Ticks verified cleanly before `tick`.
    pub ticks_verified_before: u64,
    /// The full recorded tick at the divergence (expected side).
    pub expected_tick: ReplayTick,
    /// Playback post-tick snapshot (actual side).
    pub actual_snapshot: SceneSnapshot,
    /// Lab events playback fired on the divergent tick.
    pub actual_lab_events: Vec<LabEvent>,
    /// Playback match/inventory summary on the divergent tick.
    pub actual_summary: String,
    /// Recorded ticks in `[tick - radius, tick + radius]`,
    /// clipped to the recording, with per-tick status.
    pub window: Vec<WindowTick>,
}

impl DivergenceReport {
    /// Entity named by the first difference, if any.
    pub fn entity_name(&self) -> Option<&str> {
        self.first_difference.entity_name()
    }

    /// Stable field label of the first divergent field.
    pub fn field_label(&self) -> String {
        self.first_difference.field_label()
    }

    /// Stable snake_case kind code of the first difference.
    pub fn contrast_kind(&self) -> &'static str {
        self.first_difference.contrast_kind()
    }
}

/// Outcome of [`inspect_replay`]: either the whole recording
/// verified, or the first divergence with its full report.
/// Structural failures (versions, truncation, world mismatch,
/// malformed input, missing Lab resource) stay
/// [`ReplayError`]s — they are not divergences.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum InspectionOutcome {
    /// Every tick verified.
    Verified(ReplayVerdict),
    /// First divergent tick, inspected.
    Diverged(DivergenceReport),
}

/// One tick of a render-window plan ([`render_window`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RenderWindowTick {
    /// 0-based replay tick to render.
    pub tick: u64,
    /// Recorded digest of that tick (the frame's evidence id).
    pub expected_digest: String,
    /// `"before"`, `"divergence"` or `"after"` relative to the
    /// centre tick.
    pub relation: String,
}

/// Render-window plan around a centre tick (TASK-254): the
/// ticks a harness should capture around the first divergence.
/// The plan is pure data over the recording; GPU pixel capture
/// is the harness's concern (the offscreen runner) and surfaces
/// declare it NOT_RUN with its cause until wired to a world
/// built from the same assets as the recording.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RenderWindow {
    /// Centre tick the window was planned around.
    pub center_tick: u64,
    /// Radius used (clipped at the recording bounds).
    pub radius: u64,
    /// Ticks to render, in order.
    pub ticks: Vec<RenderWindowTick>,
}

/// Plan the render window `[center - radius, center + radius]`
/// clipped to the recording's tick range.
pub fn render_window(replay: &Replay, center_tick: u64, radius: u64) -> RenderWindow {
    let lo = center_tick.saturating_sub(radius);
    let hi = center_tick.saturating_add(radius);
    let ticks = replay
        .ticks
        .iter()
        .filter(|t| t.tick >= lo && t.tick <= hi)
        .map(|t| RenderWindowTick {
            tick: t.tick,
            expected_digest: t.digest.clone(),
            relation: if t.tick < center_tick {
                "before".to_string()
            } else if t.tick > center_tick {
                "after".to_string()
            } else {
                "divergence".to_string()
            },
        })
        .collect();
    RenderWindow {
        center_tick,
        radius,
        ticks,
    }
}

/// Declared scope of [`PickupEffectReport`] (TASK-806),
/// printed verbatim by surfaces next to the observation: what
/// the pickup-effect visualisation in the replay does and
/// does not claim.
pub const PICKUP_EFFECT_OBSERVATION_SCOPE: &[&str] = &[
    "observation runs over a verified replay playback (every tick digest-checked); a divergent tape fails typed and reports no effect",
    "a collection's instant is the replay tick whose update despawned the pickup (present in the named snapshot before the tick, absent after) and its origin is the pickup's exact pre-tick transform",
    "burst fragments are unnamed presentation entities: they never enter the SceneSnapshot, the tick digest or the match summary, whether or not presentation systems are registered",
    "fragment presence and disappearance are read live from PickupBurst entities during playback and require the presentation systems; with effects off every fragment count is 0 while instant and origin still observe",
    "per-collection fragment counts and disappearance ticks are exact for an isolated pickup; overlapping bursts share the global per-tick fragment count series",
    "scope is one continuous recorded match: no restart/restore inside the tape (restart cleanup itself is pinned by the match-state tests)",
];

/// One collected pickup isolated in a replay (TASK-806): the
/// instant its collection tick ran, where it happened, and
/// the live fragment window observed for its burst. See
/// [`PICKUP_EFFECT_OBSERVATION_SCOPE`] for what each field
/// does and does not claim.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PickupEffectObservation {
    /// Snapshot name of the collected pickup (e.g. `"Pickup"`).
    pub pickup_name: String,
    /// Replay tick whose update collected (despawned) it.
    pub collected_tick: u64,
    /// Exact pickup position before that tick (`[x, y, z]`).
    pub origin: [f32; 3],
    /// Live fragments spawned by that tick
    /// (`fragments_after - fragments_before` on the collection
    /// tick; exactly `BURST_FRAGMENTS` for an isolated pickup
    /// with presentation on, 0 with presentation off).
    pub fragments_at_collection_tick: usize,
    /// First tick at/after collection whose post-tick live
    /// fragment count exceeded the pre-collection baseline;
    /// `None` when presentation is off.
    pub first_present_tick: Option<u64>,
    /// Last tick in the tape whose post-tick live fragment
    /// count exceeded the baseline; `None` when presentation
    /// is off.
    pub last_present_tick: Option<u64>,
    /// First tick after presence whose post-tick live
    /// fragment count returned to the pre-collection
    /// baseline — the observed disappearance. `None` when
    /// presentation is off or the tape ends before the burst
    /// expires (truncation is reported, never invented).
    pub disappeared_tick: Option<u64>,
}

/// Post-hoc pickup-effect reading of one verified replay
/// (TASK-806), produced by [`observe_pickup_effects`]: the
/// verification verdict plus, per collection, the isolated
/// origin/instant/fragment window, and the global per-tick
/// live fragment counts in tape order.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PickupEffectReport {
    /// Ticks verified (== header tick count on success).
    pub ticks_verified: u64,
    /// Digest of the final tick.
    pub final_digest: String,
    /// Live `PickupBurst` fragment count after each tick, in
    /// tape order (all zeros with presentation off).
    pub fragment_count_by_tick: Vec<usize>,
    /// One entry per collected pickup, in collection order.
    pub observations: Vec<PickupEffectObservation>,
}

/// Per-tick raw readings behind [`PickupEffectReport`]
/// (TASK-806), collected inside the shared playback core
/// when observation is requested: named pickups present
/// before the tick (exact transforms) and live fragment
/// counts bracketing the tick's update.
#[cfg(feature = "bevy2d")]
struct EffectTickReading {
    tick: u64,
    pickups_before: BTreeMap<String, [f32; 3]>,
    fragments_before: usize,
    fragments_after: usize,
}

/// Live named pickups before a tick (TASK-806): name →
/// exact transform, the origin source for a collection on
/// that tick. Same-named pickups keep the last transform
/// seen (snapshots collapse them the same way; see
/// `match_state` score counting for the component-query
/// counterpart).
#[cfg(feature = "bevy2d")]
fn named_pickups_before(world: &World) -> BTreeMap<String, [f32; 3]> {
    let mut out = BTreeMap::new();
    for entity in world.iter_entities() {
        let entity = entity.id();
        let (Some(name), Some(transform)) =
            (world.get::<Name>(entity), world.get::<Transform>(entity))
        else {
            continue;
        };
        if world.get::<Pickup>(entity).is_some() {
            out.insert(name.as_str().to_string(), transform.translation.to_array());
        }
    }
    out
}

/// Live burst-fragment count (TASK-806 observation): the
/// presentation entities a snapshot can never see.
#[cfg(feature = "bevy2d")]
fn burst_fragment_count(world: &World) -> usize {
    world
        .iter_entities()
        .filter(|e| world.get::<PickupBurst>(e.id()).is_some())
        .count()
}

/// Build the [`PickupEffectReport`] from a verified playback:
/// a collection is a named pickup present before its tick
/// and absent from that tick's verified snapshot; its
/// fragment window is read from the live counts around the
/// pre-collection baseline (TASK-806).
#[cfg(feature = "bevy2d")]
fn pickup_effect_report(
    replay: &Replay,
    readings: &[EffectTickReading],
    verdict: &ReplayVerdict,
) -> PickupEffectReport {
    let fragment_count_by_tick: Vec<usize> = readings.iter().map(|r| r.fragments_after).collect();
    let mut observations = Vec::new();
    for reading in readings {
        let after = &replay.ticks[reading.tick as usize].snapshot;
        for (name, origin) in &reading.pickups_before {
            if after.entities.contains_key(name) {
                continue;
            }
            let baseline = reading.fragments_before;
            let mut first_present = None;
            let mut last_present = None;
            let mut disappeared = None;
            for later in readings.iter().filter(|r| r.tick >= reading.tick) {
                if later.fragments_after > baseline {
                    if first_present.is_none() {
                        first_present = Some(later.tick);
                    }
                    last_present = Some(later.tick);
                } else if first_present.is_some() {
                    disappeared = Some(later.tick);
                    break;
                }
            }
            observations.push(PickupEffectObservation {
                pickup_name: name.clone(),
                collected_tick: reading.tick,
                origin: *origin,
                fragments_at_collection_tick: reading
                    .fragments_after
                    .saturating_sub(reading.fragments_before),
                first_present_tick: first_present,
                last_present_tick: last_present,
                disappeared_tick: disappeared,
            });
        }
    }
    PickupEffectReport {
        ticks_verified: verdict.ticks_verified,
        final_digest: verdict.final_digest.clone(),
        fragment_count_by_tick,
        observations,
    }
}

/// Shared playback core behind [`verify_replay`],
/// [`inspect_replay_with_window`] and [`observe_pickup_effects`].
/// Fail-closed order: structural
/// validation, world-fingerprint equality (tick-0 divergence),
/// then per tick re-queue shots, apply the recorded input,
/// install the *recorded* tick duration, run one update and
/// compare the post-tick digest. The first mismatch stops the
/// run and returns the full [`DivergenceReport`].
#[cfg(feature = "bevy2d")]
fn run_inspection(
    app: &mut App,
    replay: &Replay,
    actual_world_fingerprint: &str,
    window_radius: u64,
    collect_effect_readings: bool,
) -> Result<(InspectionOutcome, Vec<EffectTickReading>), ReplayError> {
    replay.validate()?;
    if replay.header.world_fingerprint != actual_world_fingerprint {
        return Err(ReplayError::WorldMismatch {
            expected: replay.header.world_fingerprint.clone(),
            actual: actual_world_fingerprint.to_string(),
        });
    }
    let tick_dt = Duration::from_nanos(replay.header.tick_dt_nanos);
    let mut digests: Vec<String> = Vec::with_capacity(replay.ticks.len());
    let mut readings: Vec<EffectTickReading> = Vec::new();
    for expected_tick in &replay.ticks {
        // TASK-806: bracket the update with the pre-tick
        // pickup presence and fragment baseline when the
        // caller requested the effect observation.
        let effect_before = collect_effect_readings.then(|| {
            (
                named_pickups_before(app.world()),
                burst_fragment_count(app.world()),
            )
        });
        // Re-queue this tick's shots on the real Lab resource.
        match app.world_mut().get_resource_mut::<LabState>() {
            Some(mut lab) => {
                for shot in &expected_tick.shots {
                    lab.queue_shot(shot.clone());
                }
            }
            None => {
                return Err(ReplayError::InvalidFormat(
                    "profile app has no LabState resource (init_gameplay_resources must run)"
                        .to_string(),
                ));
            }
        }
        apply_tick_input(app.world_mut(), &expected_tick.input);
        set_manual_clock(app.world_mut(), tick_dt);
        app.update();

        let snapshot = snapshot_scene(app.world());
        let lab_events = lab_events_this_tick(app.world());
        let summary = state_summary(app.world(), expected_tick.tick);
        let actual_digest = tick_digest(expected_tick.tick, &snapshot, &lab_events, &summary);
        if actual_digest != expected_tick.digest {
            let (detail, first_difference) =
                first_difference(expected_tick, &snapshot, &lab_events, &summary);
            let tick = expected_tick.tick;
            let lo = tick.saturating_sub(window_radius);
            let hi = tick.saturating_add(window_radius);
            let window = replay
                .ticks
                .iter()
                .filter(|t| t.tick >= lo && t.tick <= hi)
                .map(|t| WindowTick {
                    tick: t.tick,
                    expected_digest: t.digest.clone(),
                    snapshot: t.snapshot.clone(),
                    status: if t.tick < tick {
                        WindowStatus::Verified
                    } else if t.tick == tick {
                        WindowStatus::Divergent
                    } else {
                        WindowStatus::NotReached
                    },
                })
                .collect();
            return Ok((
                InspectionOutcome::Diverged(DivergenceReport {
                    tick,
                    expected_digest: expected_tick.digest.clone(),
                    actual_digest,
                    detail,
                    first_difference,
                    ticks_verified_before: digests.len() as u64,
                    expected_tick: expected_tick.clone(),
                    actual_snapshot: snapshot,
                    actual_lab_events: lab_events,
                    actual_summary: summary,
                    window,
                }),
                readings,
            ));
        }
        if let Some((pickups_before, fragments_before)) = effect_before {
            readings.push(EffectTickReading {
                tick: expected_tick.tick,
                pickups_before,
                fragments_before,
                fragments_after: burst_fragment_count(app.world()),
            });
        }
        digests.push(actual_digest);
    }
    Ok((
        InspectionOutcome::Verified(ReplayVerdict {
            ticks_verified: digests.len() as u64,
            final_digest: digests.last().cloned().unwrap_or_default(),
            digests,
        }),
        readings,
    ))
}

/// Verify `replay` against a freshly built profile `app` whose
/// world was constructed exactly as at recording time. The first
/// mismatch returns [`ReplayError::Divergence`] with the tick
/// and a field-level expected-vs-actual detail; use
/// [`inspect_replay`] for the full structured report.
#[cfg(feature = "bevy2d")]
pub fn verify_replay(
    app: &mut App,
    replay: &Replay,
    actual_world_fingerprint: &str,
) -> Result<ReplayVerdict, ReplayError> {
    match run_inspection(app, replay, actual_world_fingerprint, 0, false)? {
        (InspectionOutcome::Verified(verdict), _) => Ok(verdict),
        (InspectionOutcome::Diverged(report), _) => Err(ReplayError::Divergence {
            tick: report.tick,
            expected_digest: report.expected_digest,
            actual_digest: report.actual_digest,
            detail: report.detail,
        }),
    }
}

/// Inspect `replay` against a freshly built profile `app`:
/// like [`verify_replay`], but a divergence returns the full
/// [`DivergenceReport`] (expected vs actual at the first
/// divergent tick plus the ±[`DEFAULT_DIVERGENCE_WINDOW_RADIUS`]
/// window) instead of the typed error. Structural failures
/// remain [`ReplayError`]s.
#[cfg(feature = "bevy2d")]
pub fn inspect_replay(
    app: &mut App,
    replay: &Replay,
    actual_world_fingerprint: &str,
) -> Result<InspectionOutcome, ReplayError> {
    inspect_replay_with_window(
        app,
        replay,
        actual_world_fingerprint,
        DEFAULT_DIVERGENCE_WINDOW_RADIUS,
    )
}

/// [`inspect_replay`] with an explicit window radius.
#[cfg(feature = "bevy2d")]
pub fn inspect_replay_with_window(
    app: &mut App,
    replay: &Replay,
    actual_world_fingerprint: &str,
    window_radius: u64,
) -> Result<InspectionOutcome, ReplayError> {
    let (outcome, _) = run_inspection(app, replay, actual_world_fingerprint, window_radius, false)?;
    Ok(outcome)
}

/// Replay `replay` on `app` and isolate every collected
/// pickup's burst (TASK-806, AC1): like [`verify_replay`]
/// (a divergent tape fails with the same typed
/// [`ReplayError::Divergence`]), plus a
/// [`PickupEffectReport`] naming each collection's instant,
/// exact origin and observed fragment-disappearance tick.
/// The observation is presentation-side only — fragments
/// never enter snapshots/digests — and its declared limits
/// are [`PICKUP_EFFECT_OBSERVATION_SCOPE`]. Playback with
/// presentation off still verifies and still reports
/// instant/origin, with every fragment count at zero.
#[cfg(feature = "bevy2d")]
pub fn observe_pickup_effects(
    app: &mut App,
    replay: &Replay,
    actual_world_fingerprint: &str,
) -> Result<PickupEffectReport, ReplayError> {
    let (outcome, readings) = run_inspection(app, replay, actual_world_fingerprint, 0, true)?;
    match outcome {
        InspectionOutcome::Verified(verdict) => {
            Ok(pickup_effect_report(replay, &readings, &verdict))
        }
        InspectionOutcome::Diverged(report) => Err(ReplayError::Divergence {
            tick: report.tick,
            expected_digest: report.expected_digest,
            actual_digest: report.actual_digest,
            detail: report.detail,
        }),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Canonical reference Lab world (CLI/SDK/MCP verification world)
// ─────────────────────────────────────────────────────────────────────────

/// Tick duration of the reference world (the shared
/// [`DEFAULT_TICK_DT_SECS`]).
pub fn reference_tick_dt() -> Duration {
    Duration::from_secs_f32(DEFAULT_TICK_DT_SECS)
}

/// Build the canonical reference Lab app on the manual update
/// stack: player on a moving platform, an impact target granting
/// a key, a key door, and a patrolling enemy — every digest
/// ingredient exercised. This is the one world construction the
/// native playtest surfaces (CLI/SDK/MCP, TASK-254) verify
/// replays against when the caller supplies no document-backed
/// `App`; its fingerprint is [`REFERENCE_LAB_FINGERPRINT`]. The
/// recorder and the verifier share it, so a recording made here
/// verifies here bit-for-bit on this platform.
#[cfg(feature = "bevy2d")]
pub fn build_reference_lab_app() -> App {
    let mut app = App::new();
    add_manual_update_stack(&mut app, reference_tick_dt(), true);
    app.update(); // warm-up on the empty world (both profiles do)
    {
        let world = app.world_mut();
        world.spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::new(0.0, 26.0, 0.0)),
            PlayerController::default(),
            Inventory::default(),
        ));
        world.spawn((
            Name::new("Platform"),
            Transform::from_translation(Vec3::new(0.0, 0.0, 0.0)),
            // Narrow platform: the player is carried while
            // inside its support span, then outruns it on foot
            // (+20/tick net). The door/target at y=26 outside
            // the span are never carried.
            MovingPlatform::new(100.0, 10_000.0, 80.0, 10.0),
        ));
        world.spawn((
            Name::new("TargetDummy"),
            Transform::from_translation(Vec3::new(150.0, 26.0, 0.0)),
            ImpactTarget {
                half_x: 10.0,
                half_y: 10.0,
                grant_resource: Some("key".to_string()),
                grant_amount: 1,
            },
        ));
        world.spawn((
            Name::new("Door"),
            Transform::from_translation(Vec3::new(300.0, 26.0, 0.0)),
            Door::new("key", 1, 16.0, 32.0),
        ));
        world.spawn((
            Name::new("Enemy"),
            Transform::from_translation(Vec3::new(200.0, 120.0, 0.0)),
            EnemyPatrol::default(),
            EnemyDirection::default(),
            EnemyOrigin(200.0),
        ));
    }
    reset_match_state(app.world_mut());
    app
}
