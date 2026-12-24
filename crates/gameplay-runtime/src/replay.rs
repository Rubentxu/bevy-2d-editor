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
//!   hash supplied by the caller), the recorded tick duration
//!   (`tick_dt_nanos`, exact — playback never reads the wall
//!   clock), the declared tick count and the digest algorithm id.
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
//! ## Reachability seam
//!
//! [`crate::reachability`] plans routes over a grid with declared
//! movement primitives and executes them through these same
//! inputs; recorded executions are ordinary replays.
//!
//! **NOT_RUN in this slice:** a GUI replay viewer (scrub panel —
//! parallel C12 panels own the preview surface; the verifier's
//! typed divergence is the diagnostic contract a viewer would
//! render); selective offscreen rendering around the divergence
//! window (digests are the evidence; wiring the GPU harness into
//! the verifier is disproportionate cost); wired
//! SDK/DSL/CLI/MCP/WebMCP/Code Mode surfaces (the format is serde
//! JSON, so adapters carry it verbatim once wired — the shared
//! contract is proven by the native focal tests, the C19/C23
//! stance); descent in reachability (there is no gravity system
//! — C23 deferred body dynamics — so planned routes never go
//! down; see [`crate::reachability`]).

use std::collections::BTreeMap;
use std::time::Duration;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::lab::{Inventory, LabEvent, LabState, ShotRequest};
use crate::match_state::MatchState;
use crate::runtime::{
    SceneSnapshot, TickInput, apply_tick_input, set_manual_clock, snapshot_scene,
};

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
    /// Tick duration as recorded, in nanoseconds (exact
    /// `Duration` the recorder installed every tick).
    pub tick_dt_nanos: u64,
    /// Number of [`ReplayTick`]s the recording declares. A file
    /// whose tick list disagrees is truncated (typed error).
    pub tick_count: u64,
    /// Digest algorithm id ([`REPLAY_DIGEST_ALGO`]).
    pub digest_algo: String,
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
#[derive(Debug, Clone, PartialEq, Eq)]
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
        if h.tick_dt_nanos == 0 {
            return Err(ReplayError::InvalidFormat(
                "tick_dt_nanos is zero".to_string(),
            ));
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

/// Minimal legible field-level diff between the recorded tick
/// and the playback tick: first missing/extra entity, first
/// axis or direction mismatch, else first Lab-event or
/// state-summary mismatch. Returns a description (never empty
/// when the digests differed over these payloads).
fn diff_detail(
    expected: &ReplayTick,
    actual_snapshot: &SceneSnapshot,
    actual_lab: &[LabEvent],
    actual_summary: &str,
) -> String {
    let exp = &expected.snapshot;
    for name in exp.entities.keys() {
        if !actual_snapshot.entities.contains_key(name) {
            return format!("entity '{name}' present in recording but missing in playback");
        }
    }
    for name in actual_snapshot.entities.keys() {
        if !exp.entities.contains_key(name) {
            return format!("entity '{name}' present in playback but missing in recording");
        }
    }
    for (name, mine) in &exp.entities {
        let theirs = &actual_snapshot.entities[name];
        for axis in 0..3 {
            if mine.translation[axis].to_bits() != theirs.translation[axis].to_bits() {
                return format!(
                    "entity '{name}' axis {axis}: expected {} (bits {:08x}), actual {} (bits {:08x})",
                    mine.translation[axis],
                    mine.translation[axis].to_bits(),
                    theirs.translation[axis],
                    theirs.translation[axis].to_bits()
                );
            }
        }
        if mine.enemy_direction != theirs.enemy_direction {
            return format!(
                "entity '{name}' enemy_direction: expected {:?}, actual {:?}",
                mine.enemy_direction, theirs.enemy_direction
            );
        }
    }
    if expected.lab_events.len() != actual_lab.len() {
        return format!(
            "lab events this tick: expected {} event(s) {:?}, actual {} event(s) {:?}",
            expected.lab_events.len(),
            expected.lab_events,
            actual_lab.len(),
            actual_lab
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
            return format!("lab event {index} this tick: expected {e:?}, actual {a:?}");
        }
    }
    if expected.state_summary != actual_summary {
        return format!(
            "match/inventory summary: expected {:?}, actual {:?}",
            expected.state_summary, actual_summary
        );
    }
    "digests differ but recorded payload fields compare equal (encoding drift)".to_string()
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
pub struct ReplayRecorder {
    world_fingerprint: String,
    tick_dt: Duration,
    ticks: Vec<ReplayTick>,
}

impl ReplayRecorder {
    /// Start recording against `world_fingerprint` (C19
    /// `world_hash` or a caller-computed document hash; must be
    /// non-empty) at a fixed tick duration.
    pub fn new(world_fingerprint: impl Into<String>, tick_dt: Duration) -> Self {
        Self {
            world_fingerprint: world_fingerprint.into(),
            tick_dt,
            ticks: Vec::new(),
        }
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

/// Verify `replay` against a freshly built profile `app` whose
/// world was constructed exactly as at recording time.
///
/// Order of checks (fail-closed, first failure wins):
/// structural validation, then world-fingerprint equality
/// (tick-0 divergence), then per tick: re-queue the recorded
/// shots, apply the recorded input, install the *recorded*
/// tick duration on the manual clock (never the wall clock),
/// run one update and compare the post-tick digest. The first
/// mismatch returns [`ReplayError::Divergence`] with the tick
/// and a field-level expected-vs-actual detail.
pub fn verify_replay(
    app: &mut App,
    replay: &Replay,
    actual_world_fingerprint: &str,
) -> Result<ReplayVerdict, ReplayError> {
    replay.validate()?;
    if replay.header.world_fingerprint != actual_world_fingerprint {
        return Err(ReplayError::WorldMismatch {
            expected: replay.header.world_fingerprint.clone(),
            actual: actual_world_fingerprint.to_string(),
        });
    }
    let tick_dt = Duration::from_nanos(replay.header.tick_dt_nanos);
    let mut digests: Vec<String> = Vec::with_capacity(replay.ticks.len());
    for expected_tick in &replay.ticks {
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
            let detail = diff_detail(expected_tick, &snapshot, &lab_events, &summary);
            return Err(ReplayError::Divergence {
                tick: expected_tick.tick,
                expected_digest: expected_tick.digest.clone(),
                actual_digest,
                detail,
            });
        }
        digests.push(actual_digest);
    }
    Ok(ReplayVerdict {
        ticks_verified: digests.len() as u64,
        final_digest: digests.last().cloned().unwrap_or_default(),
        digests,
    })
}
