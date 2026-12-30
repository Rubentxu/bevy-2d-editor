//! First-divergence localisation across execution profiles
//! (TASK-789).
//!
//! A digest replay (module [`crate::replay`]) proves one profile
//! reproduces a recorded tape bit-for-bit on the recording
//! platform. It does not answer the cross-profile question this
//! module owns: *the same project, seed and per-tick input tape,
//! under the same declared fixed step, run through Play (editor
//! preview), headless (manual stack) and the distributed player
//! binary — where is the first observable difference, if any?*
//!
//! Each leg captures one [`TickFrame`] per tape tick through its
//! own adapter (the preview world reader in `editor-bevy`, the
//! manual-stack reader, or the exported binary's `--trace`
//! output). [`compare_runs`] then walks the two frame tapes in
//! tick order and reports the *first* divergence — tick, actor,
//! field, expected value, observed value — or equality over the
//! fields both legs actually observed. Fields a leg cannot
//! observe (the exported trace carries no velocity, gravity,
//! camera, animation or event stream) are reported as NOT_RUN
//! with the observing side named, never silently counted as
//! equal; a missing exported executable is likewise an honest
//! NOT_RUN at the adapter layer, never a pass borrowed from a
//! test profile.
//!
//! ## Tolerances (declared BEFORE the run, TASK-789 AC3)
//!
//! [`DECLARED_TOLERANCES`] is the per-field float contract the
//! comparator enforces; every entry names its precision and
//! units. Everything not listed there compares exactly: tick
//! indices and counts, entity presence, grounded flags, patrol
//! directions, animation playing/frame, the ordered event
//! sequence (counts and contents — observable system order),
//! score, pickups, outcome (hence match transitions) and
//! inventory balances. The run declaration ([`RunDeclaration`]:
//! world fingerprint, seed, fixed tick, rules version, tape
//! length) also compares exactly, before tick 0.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::runtime::POSITION_TOLERANCE;

/// What a run claims before a single tick executes: same
/// project (world fingerprint), same seed, same declared fixed
/// step and rules version, same tape length. Compared exactly;
/// a mismatch is a tick-0 divergence on the header field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunDeclaration {
    /// World/scene fingerprint (C19 `world_hash` or caller hash).
    pub world_fingerprint: String,
    /// Scenario seed the world was built from.
    pub seed: u64,
    /// Declared fixed tick in nanoseconds (the tape's own step).
    pub tick_dt_nanos: u64,
    /// Declared simulation rules version id (`SimulationRulesVersion::id`).
    pub simulation_rules_version: String,
    /// Number of tape ticks both legs must produce.
    pub tape_ticks: u64,
}

/// Animation observation for one actor on one tick (discrete,
/// compared exactly when both legs observe it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationFrame {
    /// Whether the clip is playing.
    pub playing: bool,
    /// Current frame index, when the leg publishes one.
    pub frame_index: Option<u32>,
}

/// One named actor's observable simulation state on one tick.
/// `None` fields are *not observed by this leg* — the comparator
/// treats a one-sided `None` as NOT_RUN coverage, never as a
/// divergence and never as equality.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActorFrame {
    /// World-space translation `[x, y, z]` (world units).
    pub translation: [f32; 3],
    /// Velocity `[vx, vy]` (world units/s), when the leg's
    /// actor carries a velocity carrier.
    pub velocity: Option<[f32; 2]>,
    /// Grounded/collision contact flag, when maintained.
    pub grounded: Option<bool>,
    /// Authored gravity (world units/s²) of the actor's
    /// platform profile, when it has one.
    pub gravity: Option<f32>,
    /// Patrol direction, when the actor patrols.
    pub enemy_direction: Option<f32>,
    /// Animation state, when the leg publishes playback.
    pub animation: Option<AnimationFrame>,
}

/// One tape tick's full observable state (the synced record a
/// debugger steps through: tape index, actors, camera, match
/// resources, events).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TickFrame {
    /// 0-based tape index (the tick every leg must agree on).
    pub tick: u64,
    /// Actors by `Name`; absence/presence compares exactly.
    pub actors: BTreeMap<String, ActorFrame>,
    /// Play camera pose `[x, y]` (world units), when observed.
    pub camera: Option<[f32; 2]>,
    /// Match score this tick (exact).
    pub score: u32,
    /// Total pickups this tick (exact).
    pub total_pickups: u32,
    /// Match outcome this tick (exact; its change is the
    /// transition).
    pub outcome: String,
    /// Inventory balances per actor, when the leg observes
    /// them (exact).
    pub inventory: Option<BTreeMap<String, BTreeMap<String, i32>>>,
    /// Lab events fired this tick, in firing order (exact
    /// sequence — the observable system order), when the leg
    /// observes the event stream.
    pub events: Option<Vec<String>>,
}

/// One declared float tolerance (TASK-789 AC3): the field it
/// governs, the absolute tolerance (`0.0` = exact), its units,
/// and why that precision is the contract — entered before any
/// run, so a passed comparison cannot quietly widen it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldTolerance {
    /// Dotted field label, e.g. `translation.y`.
    pub field: &'static str,
    /// Absolute tolerance in the field's units; `0.0` is exact.
    pub tolerance: f32,
    /// Units of the field.
    pub unit: &'static str,
    /// Justification of the precision, recorded with the entry.
    pub justification: &'static str,
}

/// The pre-run float contract for cross-profile comparison.
///
/// - `translation.*` / `camera.*`: [`POSITION_TOLERANCE`]
///   (1e-4 world units per axis, the same contract
///   `SceneSnapshot::compare` uses for two runs of one tape).
///   At scene magnitudes (≤ ~2000 wu) f32 spacing is ≤ 1.2e-4,
///   so this admits a couple of ulp of profile-path rounding
///   (manual-clock `Duration`→f32 vs `FixedUpdate` `Time`)
///   while any gameplay-visible fork (≥ 1e-3 wu) still trips.
/// - `velocity.*`: 1e-3 world units/s. Velocity magnitudes
///   reach the gravity/jump scale (~1400 wu/s, f32 spacing
///   ~1.2e-4); 1e-3 admits a few ulp of accumulation while
///   staying two orders below a 1%-of-gravity injection
///   signal (1400 * 1% * 0.1 s = 1.4 wu/s per tick at 10 Hz).
/// - `gravity`: exact (`0.0`). It is authored data, never the
///   result of integration arithmetic; every construction path
///   (document JSON, component default, BSN text) round-trips
///   f32 exactly, so any difference is a real divergence.
pub const DECLARED_TOLERANCES: &[FieldTolerance] = &[
    FieldTolerance {
        field: "translation.x",
        tolerance: POSITION_TOLERANCE,
        unit: "world units",
        justification: "POSITION_TOLERANCE (SceneSnapshot::compare contract): a couple of f32 ulp at scene magnitudes, far below any gameplay-visible fork",
    },
    FieldTolerance {
        field: "translation.y",
        tolerance: POSITION_TOLERANCE,
        unit: "world units",
        justification: "POSITION_TOLERANCE (SceneSnapshot::compare contract): a couple of f32 ulp at scene magnitudes, far below any gameplay-visible fork",
    },
    FieldTolerance {
        field: "translation.z",
        tolerance: POSITION_TOLERANCE,
        unit: "world units",
        justification: "POSITION_TOLERANCE (SceneSnapshot::compare contract): a couple of f32 ulp at scene magnitudes, far below any gameplay-visible fork",
    },
    FieldTolerance {
        field: "velocity.x",
        tolerance: 1e-3,
        unit: "world units/s",
        justification: "a few f32 ulp at gravity/jump velocity magnitudes (~1400 wu/s); two orders below a 1%-of-gravity one-tick signal at 10 Hz",
    },
    FieldTolerance {
        field: "velocity.y",
        tolerance: 1e-3,
        unit: "world units/s",
        justification: "a few f32 ulp at gravity/jump velocity magnitudes (~1400 wu/s); two orders below a 1%-of-gravity one-tick signal at 10 Hz",
    },
    FieldTolerance {
        field: "gravity",
        tolerance: 0.0,
        unit: "world units/s2",
        justification: "exact: authored data with no integration arithmetic; all construction paths round-trip f32 exactly",
    },
    FieldTolerance {
        field: "camera.x",
        tolerance: POSITION_TOLERANCE,
        unit: "world units",
        justification: "a camera pose is a world translation (POSITION_TOLERANCE, world units per axis)",
    },
    FieldTolerance {
        field: "camera.y",
        tolerance: POSITION_TOLERANCE,
        unit: "world units",
        justification: "a camera pose is a world translation (POSITION_TOLERANCE, world units per axis)",
    },
];

/// Tolerance declared for `field`, or exact (`0.0`) when the
/// field is discrete (the default for every field not listed
/// in [`DECLARED_TOLERANCES`]).
pub fn tolerance_for(field: &str) -> f32 {
    DECLARED_TOLERANCES
        .iter()
        .find(|entry| entry.field == field)
        .map(|entry| entry.tolerance)
        .unwrap_or(0.0)
}

/// A field at least one compared tick could not check because
/// a leg does not observe it. Reported verbatim in an
/// otherwise-equal verdict: NOT_RUN, never a silent pass.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotRunField {
    /// Dotted field label.
    pub field: String,
    /// Which legs observe the field (`"expected"`, `"actual"`,
    /// `"neither"`), so the gap is attributable.
    pub reason: String,
}

/// The first observable difference between two runs: first
/// tick (in declared comparison order within the tick),
/// actor (`None` for match/header-level fields), field, and
/// the expected vs observed values as legible strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FirstDivergence {
    /// Tape tick of the first difference (0 for header).
    pub tick: u64,
    /// Actor the field belongs to, when it has one.
    pub actor: Option<String>,
    /// Dotted field label, e.g. `gravity`, `translation.y`.
    pub field: String,
    /// Expected-leg value.
    pub expected: String,
    /// Actual-leg value.
    pub observed: String,
}

impl FirstDivergence {
    /// One-line legible form for debug surfaces.
    pub fn summary(&self) -> String {
        let actor = self.actor.as_deref().unwrap_or("-");
        format!(
            "tick {} actor {actor} field {}: expected {}, observed {}",
            self.tick, self.field, self.expected, self.observed
        )
    }
}

/// Outcome of [`compare_runs`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum DivergenceVerdict {
    /// Every compared field agreed on every tick;
    /// `not_run_fields` names what no tick could check.
    Equal {
        /// Ticks compared (== declared tape length).
        ticks_compared: u64,
        /// Fields compared at least once, in first-checked order.
        compared_fields: Vec<String>,
        /// Fields never observable by both legs (NOT_RUN).
        not_run_fields: Vec<NotRunField>,
    },
    /// The runs part at `FirstDivergence`; later ticks are not
    /// judged — the first fork is the localisation.
    Diverged(FirstDivergence),
}

/// Optional per-actor fields, in the order they are checked
/// within a tick (presence first, then gravity before the
/// integrated quantities it drives, so an injected gravity
/// fork is named at the tick it lands).
const ACTOR_OPTIONAL_FIELDS: &[&str] = &[
    "gravity",
    "velocity.x",
    "velocity.y",
    "grounded",
    "enemy_direction",
    "animation.playing",
    "animation.frame_index",
];

/// Frame-level optional fields, checked after the actors.
const FRAME_OPTIONAL_FIELDS: &[&str] = &["camera.x", "camera.y", "events", "inventory"];

struct Coverage {
    compared: Vec<String>,
    compared_set: BTreeSet<String>,
    expected_observes: BTreeSet<String>,
    actual_observes: BTreeSet<String>,
}

impl Coverage {
    fn new() -> Self {
        Self {
            compared: Vec::new(),
            compared_set: BTreeSet::new(),
            expected_observes: BTreeSet::new(),
            actual_observes: BTreeSet::new(),
        }
    }

    fn note(&mut self, field: &str) {
        if self.compared_set.insert(field.to_string()) {
            self.compared.push(field.to_string());
        }
    }

    fn observe_expected(&mut self, field: &str) {
        self.expected_observes.insert(field.to_string());
    }

    fn observe_actual(&mut self, field: &str) {
        self.actual_observes.insert(field.to_string());
    }

    fn not_run_fields(&self) -> Vec<NotRunField> {
        let mut candidates: Vec<&str> = Vec::new();
        candidates.extend(ACTOR_OPTIONAL_FIELDS.iter().copied());
        candidates.extend(FRAME_OPTIONAL_FIELDS.iter().copied());
        let mut out = Vec::new();
        for field in candidates {
            if self.compared_set.contains(field) {
                continue;
            }
            let reason = match (
                self.expected_observes.contains(field),
                self.actual_observes.contains(field),
            ) {
                (true, false) => "NOT_RUN: observed by expected leg only",
                (false, true) => "NOT_RUN: observed by actual leg only",
                (false, false) => "NOT_RUN: observed by neither leg",
                (true, true) => "NOT_RUN: never observed by both legs on the same tick",
            };
            out.push(NotRunField {
                field: field.to_string(),
                reason: reason.to_string(),
            });
        }
        out
    }
}

fn diverged(
    tick: u64,
    actor: Option<String>,
    field: &str,
    expected: String,
    observed: String,
) -> DivergenceVerdict {
    DivergenceVerdict::Diverged(FirstDivergence {
        tick,
        actor,
        field: field.to_string(),
        expected,
        observed,
    })
}

fn float_diverges(field: &str, expected: f32, actual: f32) -> bool {
    (expected - actual).abs() > tolerance_for(field)
}

/// Compare an expected run against an actual run over the same
/// declared tape (TASK-789 AC1–AC3).
///
/// Order of judgement (first hit wins): run declaration
/// (tick 0, `header.*`), tape length / tick alignment, then
/// per tick: actor presence, per actor in name order
/// (`gravity`, translation, velocity, grounded,
/// `enemy_direction`, animation), camera, ordered events,
/// score, total pickups, outcome, inventory. Float fields use
/// [`DECLARED_TOLERANCES`]; everything else is exact. A field
/// observed by only one leg on a tick is skipped that tick;
/// fields never jointly observed land in
/// [`DivergenceVerdict::Equal`]'s `not_run_fields`.
pub fn compare_runs(
    expected_decl: &RunDeclaration,
    expected: &[TickFrame],
    actual_decl: &RunDeclaration,
    actual: &[TickFrame],
) -> DivergenceVerdict {
    // Header first: a different world, seed, fixed step, rules
    // version or tape length invalidates every later tick.
    for (field, e, a) in [
        (
            "header.world_fingerprint",
            expected_decl.world_fingerprint.clone(),
            actual_decl.world_fingerprint.clone(),
        ),
        (
            "header.seed",
            expected_decl.seed.to_string(),
            actual_decl.seed.to_string(),
        ),
        (
            "header.tick_dt_nanos",
            expected_decl.tick_dt_nanos.to_string(),
            actual_decl.tick_dt_nanos.to_string(),
        ),
        (
            "header.simulation_rules_version",
            expected_decl.simulation_rules_version.clone(),
            actual_decl.simulation_rules_version.clone(),
        ),
        (
            "header.tape_ticks",
            expected_decl.tape_ticks.to_string(),
            actual_decl.tape_ticks.to_string(),
        ),
    ] {
        if e != a {
            return diverged(0, None, field, e, a);
        }
    }
    if expected.len() != actual.len() {
        return diverged(
            expected.len().min(actual.len()) as u64,
            None,
            "tape_length",
            expected.len().to_string(),
            actual.len().to_string(),
        );
    }

    let mut coverage = Coverage::new();
    for field in ["presence", "score", "total_pickups", "outcome"] {
        coverage.note(field);
    }
    for (index, (e_frame, a_frame)) in expected.iter().zip(actual.iter()).enumerate() {
        let tick = index as u64;
        if e_frame.tick != tick || a_frame.tick != tick {
            return diverged(
                tick,
                None,
                "tick_index",
                e_frame.tick.to_string(),
                a_frame.tick.to_string(),
            );
        }
        if let Some(found) = compare_tick(e_frame, a_frame, tick, &mut coverage) {
            return found;
        }
    }

    let not_run_fields = coverage.not_run_fields();
    DivergenceVerdict::Equal {
        ticks_compared: expected.len() as u64,
        compared_fields: coverage.compared,
        not_run_fields,
    }
}

#[allow(clippy::too_many_lines)]
fn compare_tick(
    e: &TickFrame,
    a: &TickFrame,
    tick: u64,
    coverage: &mut Coverage,
) -> Option<DivergenceVerdict> {
    // Presence is exact and checked before any field: a
    // missing/extra actor (despawned pickup, burst fragment)
    // is itself the divergence.
    for name in e.actors.keys() {
        if !a.actors.contains_key(name) {
            return Some(diverged(
                tick,
                Some(name.clone()),
                "presence",
                "present".to_string(),
                "missing".to_string(),
            ));
        }
    }
    for name in a.actors.keys() {
        if !e.actors.contains_key(name) {
            return Some(diverged(
                tick,
                Some(name.clone()),
                "presence",
                "missing".to_string(),
                "present".to_string(),
            ));
        }
    }

    for (name, e_actor) in &e.actors {
        let a_actor = &a.actors[name];
        if let Some(found) = compare_actor(name, e_actor, a_actor, tick, coverage) {
            return Some(found);
        }
    }

    // Camera pose (float, declared tolerance).
    match (e.camera, a.camera) {
        (Some(e_cam), Some(a_cam)) => {
            for (axis, field) in [(0, "camera.x"), (1, "camera.y")] {
                coverage.observe_expected(field);
                coverage.observe_actual(field);
                if float_diverges(field, e_cam[axis], a_cam[axis]) {
                    return Some(diverged(
                        tick,
                        None,
                        field,
                        e_cam[axis].to_string(),
                        a_cam[axis].to_string(),
                    ));
                }
                coverage.note(field);
            }
        }
        (Some(_), None) => {
            coverage.observe_expected("camera.x");
            coverage.observe_expected("camera.y");
        }
        (None, Some(_)) => {
            coverage.observe_actual("camera.x");
            coverage.observe_actual("camera.y");
        }
        (None, None) => {}
    }

    // Events: exact count and exact firing order (the
    // observable system order), when both legs observe them.
    match (&e.events, &a.events) {
        (Some(e_events), Some(a_events)) => {
            coverage.observe_expected("events");
            coverage.observe_actual("events");
            if e_events != a_events {
                let (expected, observed) = if e_events.len() != a_events.len() {
                    (
                        format!(
                            "{} event(s) {:?}",
                            e_events.len(),
                            e_events
                        ),
                        format!(
                            "{} event(s) {:?}",
                            a_events.len(),
                            a_events
                        ),
                    )
                } else {
                    let index = e_events
                        .iter()
                        .zip(a_events.iter())
                        .position(|(x, y)| x != y)
                        .unwrap_or(0);
                    (
                        format!("event[{index}] = {:?}", e_events[index]),
                        format!("event[{index}] = {:?}", a_events[index]),
                    )
                };
                return Some(diverged(tick, None, "events", expected, observed));
            }
            coverage.note("events");
        }
        (Some(_), None) => coverage.observe_expected("events"),
        (None, Some(_)) => coverage.observe_actual("events"),
        (None, None) => {}
    }

    // Discrete match state: exact, including the outcome
    // string whose change is a transition.
    if e.score != a.score {
        return Some(diverged(
            tick,
            None,
            "score",
            e.score.to_string(),
            a.score.to_string(),
        ));
    }
    if e.total_pickups != a.total_pickups {
        return Some(diverged(
            tick,
            None,
            "total_pickups",
            e.total_pickups.to_string(),
            a.total_pickups.to_string(),
        ));
    }
    if e.outcome != a.outcome {
        return Some(diverged(tick, None, "outcome", e.outcome.clone(), a.outcome.clone()));
    }

    // Inventory balances: exact when both legs observe them.
    match (&e.inventory, &a.inventory) {
        (Some(e_inv), Some(a_inv)) => {
            coverage.observe_expected("inventory");
            coverage.observe_actual("inventory");
            if e_inv != a_inv {
                let actor = e_inv
                    .keys()
                    .chain(a_inv.keys())
                    .find(|name| e_inv.get(*name) != a_inv.get(*name))
                    .cloned();
                return Some(diverged(
                    tick,
                    actor,
                    "inventory",
                    format!("{e_inv:?}"),
                    format!("{a_inv:?}"),
                ));
            }
            coverage.note("inventory");
        }
        (Some(_), None) => coverage.observe_expected("inventory"),
        (None, Some(_)) => coverage.observe_actual("inventory"),
        (None, None) => {}
    }

    None
}

#[allow(clippy::too_many_lines)]
fn compare_actor(
    name: &str,
    e: &ActorFrame,
    a: &ActorFrame,
    tick: u64,
    coverage: &mut Coverage,
) -> Option<DivergenceVerdict> {
    let actor = Some(name.to_string());

    // Gravity first (exact authored data): an injected gravity
    // fork is named here at the tick it lands, before the
    // velocity/position it then drives apart.
    match (e.gravity, a.gravity) {
        (Some(e_g), Some(a_g)) => {
            coverage.observe_expected("gravity");
            coverage.observe_actual("gravity");
            if float_diverges("gravity", e_g, a_g) {
                return Some(diverged(
                    tick,
                    actor,
                    "gravity",
                    e_g.to_string(),
                    a_g.to_string(),
                ));
            }
            coverage.note("gravity");
        }
        (Some(_), None) => coverage.observe_expected("gravity"),
        (None, Some(_)) => coverage.observe_actual("gravity"),
        (None, None) => {}
    }

    // Translation (float, declared tolerance per axis).
    for (axis, field) in [(0, "translation.x"), (1, "translation.y"), (2, "translation.z")] {
        if float_diverges(field, e.translation[axis], a.translation[axis]) {
            return Some(diverged(
                tick,
                actor,
                field,
                e.translation[axis].to_string(),
                a.translation[axis].to_string(),
            ));
        }
        coverage.note(field);
    }

    // Velocity (float, declared tolerance), grounded
    // (exact collision contact), patrol direction (exact).
    match (e.velocity, a.velocity) {
        (Some(e_vel), Some(a_vel)) => {
            for (axis, field) in [(0, "velocity.x"), (1, "velocity.y")] {
                coverage.observe_expected(field);
                coverage.observe_actual(field);
                if float_diverges(field, e_vel[axis], a_vel[axis]) {
                    return Some(diverged(
                        tick,
                        actor,
                        field,
                        e_vel[axis].to_string(),
                        a_vel[axis].to_string(),
                    ));
                }
                coverage.note(field);
            }
        }
        (Some(_), None) => {
            coverage.observe_expected("velocity.x");
            coverage.observe_expected("velocity.y");
        }
        (None, Some(_)) => {
            coverage.observe_actual("velocity.x");
            coverage.observe_actual("velocity.y");
        }
        (None, None) => {}
    }

    match (e.grounded, a.grounded) {
        (Some(e_g), Some(a_g)) => {
            coverage.observe_expected("grounded");
            coverage.observe_actual("grounded");
            if e_g != a_g {
                return Some(diverged(
                    tick,
                    actor,
                    "grounded",
                    e_g.to_string(),
                    a_g.to_string(),
                ));
            }
            coverage.note("grounded");
        }
        (Some(_), None) => coverage.observe_expected("grounded"),
        (None, Some(_)) => coverage.observe_actual("grounded"),
        (None, None) => {}
    }

    match (e.enemy_direction, a.enemy_direction) {
        (Some(e_dir), Some(a_dir)) => {
            coverage.observe_expected("enemy_direction");
            coverage.observe_actual("enemy_direction");
            if e_dir != a_dir {
                return Some(diverged(
                    tick,
                    actor,
                    "enemy_direction",
                    e_dir.to_string(),
                    a_dir.to_string(),
                ));
            }
            coverage.note("enemy_direction");
        }
        (Some(_), None) => coverage.observe_expected("enemy_direction"),
        (None, Some(_)) => coverage.observe_actual("enemy_direction"),
        (None, None) => {}
    }

    match (e.animation, a.animation) {
        (Some(e_anim), Some(a_anim)) => {
            coverage.observe_expected("animation.playing");
            coverage.observe_actual("animation.playing");
            coverage.observe_expected("animation.frame_index");
            coverage.observe_actual("animation.frame_index");
            if e_anim.playing != a_anim.playing {
                return Some(diverged(
                    tick,
                    actor,
                    "animation.playing",
                    e_anim.playing.to_string(),
                    a_anim.playing.to_string(),
                ));
            }
            coverage.note("animation.playing");
            if e_anim.frame_index != a_anim.frame_index {
                return Some(diverged(
                    tick,
                    actor,
                    "animation.frame_index",
                    format!("{:?}", e_anim.frame_index),
                    format!("{:?}", a_anim.frame_index),
                ));
            }
            coverage.note("animation.frame_index");
        }
        (Some(_), None) => {
            coverage.observe_expected("animation.playing");
            coverage.observe_expected("animation.frame_index");
        }
        (None, Some(_)) => {
            coverage.observe_actual("animation.playing");
            coverage.observe_actual("animation.frame_index");
        }
        (None, None) => {}
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decl() -> RunDeclaration {
        RunDeclaration {
            world_fingerprint: "w1".to_string(),
            seed: 42,
            tick_dt_nanos: 100_000_000,
            simulation_rules_version: "sim-rules-v1-10hz".to_string(),
            tape_ticks: 3,
        }
    }

    fn actor() -> ActorFrame {
        ActorFrame {
            translation: [0.0, 100.0, 0.0],
            velocity: Some([10.0, -140.0]),
            grounded: Some(false),
            gravity: Some(1400.0),
            enemy_direction: None,
            animation: None,
        }
    }

    fn frame(tick: u64) -> TickFrame {
        TickFrame {
            tick,
            actors: BTreeMap::from([("Player".to_string(), actor())]),
            camera: Some([5.0, 6.0]),
            score: 1,
            total_pickups: 1,
            outcome: "playing".to_string(),
            inventory: Some(BTreeMap::new()),
            events: Some(vec!["gun Impact".to_string()]),
        }
    }

    fn tape() -> Vec<TickFrame> {
        (0..3).map(frame).collect()
    }

    fn diverged(verdict: DivergenceVerdict) -> FirstDivergence {
        match verdict {
            DivergenceVerdict::Diverged(d) => d,
            other => panic!("expected divergence, got {other:?}"),
        }
    }

    #[test]
    fn identical_tapes_are_equal_with_not_run_for_unobserved() {
        let verdict = compare_runs(&decl(), &tape(), &decl(), &tape());
        let DivergenceVerdict::Equal {
            ticks_compared,
            compared_fields,
            not_run_fields,
        } = &verdict
        else {
            panic!("expected equal, got {verdict:?}");
        };
        assert_eq!(*ticks_compared, 3);
        for field in [
            "presence",
            "gravity",
            "translation.y",
            "velocity.y",
            "grounded",
            "camera.x",
            "events",
            "score",
            "outcome",
            "inventory",
        ] {
            assert!(compared_fields.contains(&field.to_string()), "{field}");
        }
        // Animation is observed by neither leg; enemy_direction
        // likewise. Both are honest NOT_RUN, not silent passes.
        let not_run: Vec<&str> = not_run_fields.iter().map(|f| f.field.as_str()).collect();
        assert!(not_run.contains(&"animation.playing"), "{not_run:?}");
        assert!(not_run.contains(&"enemy_direction"), "{not_run:?}");
        assert!(not_run_fields.iter().all(|f| f.reason.contains("NOT_RUN")));
    }

    #[test]
    fn injected_gravity_is_named_at_its_exact_tick() {
        let mut actual = tape();
        actual[2].actors.get_mut("Player").unwrap().gravity = Some(1540.0);
        let d = diverged(compare_runs(&decl(), &tape(), &decl(), &actual));
        assert_eq!(d.tick, 2);
        assert_eq!(d.actor.as_deref(), Some("Player"));
        assert_eq!(d.field, "gravity");
        assert_eq!(d.expected, "1400");
        assert_eq!(d.observed, "1540");
        assert_eq!(
            d.summary(),
            "tick 2 actor Player field gravity: expected 1400, observed 1540"
        );
    }

    #[test]
    fn declaration_mismatch_diverges_at_tick_zero_before_any_tick() {
        let mut other = decl();
        other.tick_dt_nanos = 16_666_667;
        let d = diverged(compare_runs(&decl(), &tape(), &other, &tape()));
        assert_eq!((d.tick, d.field.as_str()), (0, "header.tick_dt_nanos"));
        assert_eq!(d.actor, None);
    }

    #[test]
    fn float_tolerance_admits_within_and_trips_beyond() {
        let mut near = tape();
        near[1].actors.get_mut("Player").unwrap().translation[1] += POSITION_TOLERANCE / 2.0;
        assert!(matches!(
            compare_runs(&decl(), &tape(), &decl(), &near),
            DivergenceVerdict::Equal { .. }
        ));

        let mut far = tape();
        far[1].actors.get_mut("Player").unwrap().translation[1] += 1.0;
        let d = diverged(compare_runs(&decl(), &tape(), &decl(), &far));
        assert_eq!((d.tick, d.field.as_str()), (1, "translation.y"));

        // Velocity tolerance boundary: 5e-4 wu/s passes, 1.0 trips.
        let mut vel = tape();
        vel[0].actors.get_mut("Player").unwrap().velocity = Some([10.0, -139.9995]);
        assert!(matches!(
            compare_runs(&decl(), &tape(), &decl(), &vel),
            DivergenceVerdict::Equal { .. }
        ));
        vel[0].actors.get_mut("Player").unwrap().velocity = Some([10.0, -139.0]);
        let d = diverged(compare_runs(&decl(), &tape(), &decl(), &vel));
        assert_eq!((d.tick, d.field.as_str()), (0, "velocity.y"));
    }

    #[test]
    fn discrete_fields_compare_exactly_and_first_tick_wins() {
        let mut actual = tape();
        actual[1].score = 2;
        actual[2].outcome = "won".to_string();
        let d = diverged(compare_runs(&decl(), &tape(), &decl(), &actual));
        assert_eq!((d.tick, d.field.as_str()), (1, "score"));

        let mut grounded = tape();
        grounded[2].actors.get_mut("Player").unwrap().grounded = Some(true);
        let d = diverged(compare_runs(&decl(), &tape(), &decl(), &grounded));
        assert_eq!(
            (d.tick, d.field.as_str(), d.expected.as_str()),
            (2, "grounded", "false")
        );
    }

    #[test]
    fn one_sided_observation_is_not_run_never_divergence() {
        let mut actual = tape();
        for f in &mut actual {
            f.events = None;
            f.camera = None;
            f.inventory = None;
            f.actors.get_mut("Player").unwrap().velocity = None;
            f.actors.get_mut("Player").unwrap().gravity = None;
        }
        let DivergenceVerdict::Equal { not_run_fields, .. } =
            compare_runs(&decl(), &tape(), &decl(), &actual)
        else {
            panic!("one-sided fields must not diverge");
        };
        let reasons: Vec<(&str, &str)> = not_run_fields
            .iter()
            .map(|f| (f.field.as_str(), f.reason.as_str()))
            .collect();
        assert!(
            reasons.contains(&("events", "NOT_RUN: observed by expected leg only")),
            "{reasons:?}"
        );
        assert!(reasons.iter().any(|(f, _)| *f == "gravity"), "{reasons:?}");
        assert!(reasons.iter().any(|(f, _)| *f == "camera.x"), "{reasons:?}");
    }

    #[test]
    fn presence_and_event_order_and_length_are_exact() {
        let mut missing = tape();
        missing[1].actors.remove("Player");
        let d = diverged(compare_runs(&decl(), &tape(), &decl(), &missing));
        assert_eq!(
            (d.tick, d.field.as_str(), d.observed.as_str()),
            (1, "presence", "missing")
        );

        let mut reordered = tape();
        reordered[0].events = Some(vec!["b X".to_string(), "a Y".to_string()]);
        let mut expected = tape();
        expected[0].events = Some(vec!["a Y".to_string(), "b X".to_string()]);
        let d = diverged(compare_runs(&decl(), &expected, &decl(), &reordered));
        assert_eq!((d.tick, d.field.as_str()), (0, "events"));

        let short = tape()[..2].to_vec();
        let d = diverged(compare_runs(&decl(), &tape(), &decl(), &short));
        assert_eq!(
            (d.tick, d.field.as_str()),
            (2, "tape_length"),
            "header tape_ticks still agrees; the produced length does not"
        );
    }

    #[test]
    fn declared_tolerances_name_precision_units_and_reason() {
        for entry in DECLARED_TOLERANCES {
            assert!(!entry.unit.is_empty(), "{}", entry.field);
            assert!(!entry.justification.is_empty(), "{}", entry.field);
            assert!(entry.tolerance >= 0.0, "{}", entry.field);
        }
        assert_eq!(tolerance_for("gravity"), 0.0);
        assert_eq!(tolerance_for("translation.x"), POSITION_TOLERANCE);
        assert_eq!(tolerance_for("score"), 0.0, "discrete fields are exact");
    }
}
