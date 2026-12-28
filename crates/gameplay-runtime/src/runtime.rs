//! Shared simulation construction: plugin set, controlled clock,
//! per-tick inputs and snapshots (TASK-190).
//!
//! This module is the single definition every profile consumes:
//!
//! - **Plugin set** — [`add_gameplay_plugins`] /
//!   [`SharedGameplayPlugin`] register exactly the production gameplay
//!   systems (player movement, jump, enemy patrol, pickup collision,
//!   match outcome — TASK-203).
//!   Since TASK-611 every profile registers the step through the
//!   single [`add_gameplay_systems_in`] (schedule + gate + local
//!   anchors only): the editor preview
//!   (`editor_bevy::preview_runtime::add_preview_gameplay_systems`)
//!   adds Play-mode gating and its velocity-integrator/frame-end
//!   anchors, the player window registers it in `FixedUpdate` —
//!   the systems, their chain order and the step clock are never
//!   redefined per profile.
//! - **Controlled clock** — [`set_manual_clock`] installs
//!   `TimeUpdateStrategy::ManualDuration`; one `App::update()` is one
//!   explicit tick of [`DEFAULT_TICK_DT_SECS`] (0.1 s, matching the
//!   harness integration tests and `jump::JUMP_FRAME_DT`).
//! - **Inputs** — [`apply_tick_input`] writes one [`TickInput`] into
//!   the existing `ButtonInput<KeyCode>` resource (ArrowLeft /
//!   ArrowRight / Space — the keys the gameplay systems read). No
//!   new input system is introduced; the preview's real keyboard
//!   path feeds the same `ButtonInput` resource in the browser.
//! - **Snapshots** — [`snapshot_scene`] captures simulation-relevant
//!   state (translation + patrol direction) of every named entity;
//!   [`SceneSnapshot::compare`] checks equivalence under an explicit
//!   tolerance.
//!
//! ## Tolerances (TASK-173/175 lineage, reused unchanged)
//!
//! - [`POSITION_TOLERANCE`] (1e-4) compares two runs of the same
//!   inputs. Movement is `speed * dt` f32 arithmetic with a fixed dt,
//!   so replays are bit-stable in practice; the tolerance only has
//!   to absorb `Duration` ↔ f32 conversion rounding (relative error
//!   < 1e-6), and it is five orders of magnitude below one tick of
//!   player movement (200.0 * 0.1 = 20.0 world units).
//! - [`ANALYTIC_TOLERANCE`] (0.5) is for assertions against
//!   hand-computed expectations (`speed * dt * ticks`); it follows
//!   the existing harness-test convention and absorbs any residual
//!   `Time<Virtual>` first-frame semantics.
//! - Discrete state (entity presence, patrol direction ±1.0) is
//!   always compared exactly.

use std::collections::BTreeMap;
use std::time::Duration;

// TASK-392: the snapshot/input/clock types above the execution
// section are pure interpretation data; everything naming a Bevy
// `App`/`World`/system below the import block is `bevy2d`-gated
// execution. Default features keep the full runtime unchanged.
#[cfg(feature = "bevy2d")]
use bevy::ecs::schedule::{IntoSystemSet, ScheduleLabel, SystemCondition, SystemSet};
#[cfg(feature = "bevy2d")]
use bevy::input::InputPlugin;
#[cfg(feature = "bevy2d")]
use bevy::prelude::*;
#[cfg(feature = "bevy2d")]
use bevy::time::TimeUpdateStrategy;

#[cfg(feature = "bevy2d")]
use crate::collision::{pickup_burst_spawn_system, pickup_burst_system, pickup_collision_system};
#[cfg(feature = "bevy2d")]
use crate::components::EnemyDirection;
#[cfg(feature = "bevy2d")]
use crate::enemy_patrol::enemy_patrol_system;
#[cfg(feature = "bevy2d")]
use crate::jump::{JumpState, PlatformClock, jump_system, platform_profile_system};
#[cfg(feature = "bevy2d")]
use crate::lab::{
    LabState, lab_carry_system, lab_mover_system, lab_platform_system, lab_projectile_system,
    lab_sensing_system, lab_tick_system,
};
#[cfg(feature = "bevy2d")]
use crate::match_state::{MatchState, match_outcome_system};
#[cfg(feature = "bevy2d")]
use crate::movement::{MovementClock, player_movement_system};

/// Fixed simulation step for every tick: 0.1 s.
pub const DEFAULT_TICK_DT_SECS: f32 = 0.1;

/// Versioned simulation rules (TASK-633, SIM-06): the declared
/// physics-tick version a project, campaign catalog, scene,
/// replay or package runs under. Two versions exist:
///
/// - [`SimulationRulesVersion::Historical10Hz`] — the legacy
///   0.1 s tick ([`DEFAULT_TICK_DT_SECS`]) every pre-TASK-633
///   recording, project and script was authored against.
///   Declared id: `sim-rules-v1-10hz`.
/// - [`SimulationRulesVersion::Current60Hz`] — the 1/60 s tick.
///   Declared id: `sim-rules-v2-60hz`.
///
/// The effective version is always *declared* in the artifact
/// (`simulation_rules_version` in project/campaign/scene JSON,
/// in [`crate::replay::ReplayHeader`], and therefore in every
/// package that ships those files); it is never inferred
/// silently from neighbouring fields. The one declared
/// exception is absence: artifacts written before this field
/// existed carry no declaration and are read as the historical
/// version — the only tick version that ever produced them.
/// An unknown id is a typed load diagnostic
/// ([`SimulationRulesVersion::parse`]) and stops the load
/// before any tick runs.
///
/// A 100 ms token (the currency of the historical win scripts
/// and scripted drivers) equals one step at 10 Hz and six
/// steps at 60 Hz ([`SimulationRulesVersion::expand_token`]):
/// the first step carries the full token (the single jump
/// edge), the remaining steps carry the held directions with
/// jump released. Durations authored in ticks of one version
/// convert to another conserving physical time
/// ([`SimulationRulesVersion::convert_life_ticks`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SimulationRulesVersion {
    /// Historical 10 Hz rules: one 0.1 s physics tick.
    #[default]
    Historical10Hz,
    /// Current 60 Hz rules: one 1/60 s physics tick.
    Current60Hz,
}

/// The rules version artifacts without a declaration are read
/// under: the historical 10 Hz version (see
/// [`SimulationRulesVersion`]).
pub const DEFAULT_SIMULATION_RULES_VERSION: SimulationRulesVersion =
    SimulationRulesVersion::Historical10Hz;

impl SimulationRulesVersion {
    /// Every supported version, oldest first.
    pub const ALL: [Self; 2] = [Self::Historical10Hz, Self::Current60Hz];

    /// Stable declared identifier carried in JSON artifacts.
    pub fn id(&self) -> &'static str {
        match self {
            Self::Historical10Hz => "sim-rules-v1-10hz",
            Self::Current60Hz => "sim-rules-v2-60hz",
        }
    }

    /// Parse a declared identifier. Unknown ids fail with a
    /// diagnostic naming the found id and every supported one —
    /// callers stop the load with it instead of guessing.
    pub fn parse(id: &str) -> Result<Self, String> {
        match id.trim() {
            "sim-rules-v1-10hz" => Ok(Self::Historical10Hz),
            "sim-rules-v2-60hz" => Ok(Self::Current60Hz),
            other => Err(format!(
                "unknown simulation rules version '{other}': supported versions are \
                 'sim-rules-v1-10hz' (historical, tick 0.1s) and \
                 'sim-rules-v2-60hz' (tick 1/60s); refusing to load under an undeclared rules version"
            )),
        }
    }

    /// Canonical physics tick duration of this version.
    pub fn tick_dt(&self) -> Duration {
        match self {
            Self::Historical10Hz => Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
            Self::Current60Hz => Duration::from_secs_f32(1.0 / 60.0),
        }
    }

    /// Canonical physics tick duration, in seconds.
    pub fn tick_dt_secs(&self) -> f32 {
        self.tick_dt().as_secs_f32()
    }

    /// Canonical version for an exact tick duration, if any.
    /// Non-canonical durations have no version: profiles may
    /// still tick at them (TASK-611), but they cannot declare
    /// a rules version.
    pub fn from_tick_dt(tick_dt: Duration) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|version| version.tick_dt() == tick_dt)
    }

    /// Whole steps of this version inside one historical
    /// 100 ms token: 1 at 10 Hz, 6 at 60 Hz.
    pub fn steps_per_100ms(&self) -> u32 {
        let token_nanos = Self::Historical10Hz.tick_dt().as_nanos();
        let step_nanos = self.tick_dt().as_nanos().max(1);
        ((token_nanos + step_nanos / 2) / step_nanos) as u32
    }

    /// Expand one 100 ms [`TickInput`] token into this
    /// version's steps: the first step carries the token
    /// unchanged (the single jump edge), later steps carry the
    /// held directions with jump released, so one token can
    /// never present more than one jump edge.
    pub fn expand_token(&self, token: TickInput) -> Vec<TickInput> {
        let steps = self.steps_per_100ms().max(1) as usize;
        (0..steps)
            .map(|index| {
                if index == 0 {
                    token
                } else {
                    TickInput {
                        left: token.left,
                        right: token.right,
                        jump: false,
                    }
                }
            })
            .collect()
    }

    /// Physical duration, in seconds, of `life_ticks` ticks
    /// counted under this version.
    pub fn life_duration_secs(&self, life_ticks: u32) -> f32 {
        life_ticks as f32 * self.tick_dt_secs()
    }

    /// Ticks of this version spanning `duration_secs` (rounded
    /// to nearest; zero stays zero).
    pub fn ticks_for_duration(&self, duration_secs: f32) -> u32 {
        if duration_secs <= 0.0 {
            return 0;
        }
        (duration_secs / self.tick_dt_secs()).round() as u32
    }

    /// Convert a lifetime counted in ticks of `from` into
    /// ticks of this version, conserving physical duration
    /// (rounded to nearest, minimum one tick for a positive
    /// lifetime). Historical→current is exact (×6);
    /// current→historical rounds to the nearest 100 ms unit.
    pub fn convert_life_ticks(&self, life_ticks: u32, from: Self) -> u32 {
        if life_ticks == 0 {
            return 0;
        }
        let from_nanos = from.tick_dt().as_nanos();
        let to_nanos = self.tick_dt().as_nanos().max(1);
        let converted = (life_ticks as u128 * from_nanos + to_nanos / 2) / to_nanos;
        converted.max(1) as u32
    }
}

/// Position tolerance for comparing two runs of the same inputs.
/// See the module docs for the rationale.
pub const POSITION_TOLERANCE: f32 = 1e-4;

/// Tolerance for assertions against hand-computed analytic positions.
pub const ANALYTIC_TOLERANCE: f32 = 0.5;

/// Keys held during one tick. `true` means the key is pressed for the
/// whole tick; [`apply_tick_input`] releases every key not listed, so
/// each tick is fully described by its `TickInput`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TickInput {
    pub left: bool,
    pub right: bool,
    pub jump: bool,
}

impl TickInput {
    pub const NONE: Self = Self {
        left: false,
        right: false,
        jump: false,
    };
    pub const LEFT: Self = Self {
        left: true,
        right: false,
        jump: false,
    };
    pub const RIGHT: Self = Self {
        left: false,
        right: true,
        jump: false,
    };
    pub const JUMP: Self = Self {
        left: false,
        right: false,
        jump: true,
    };
}

/// Simulation-relevant state of one named entity at a point in time.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EntitySnapshot {
    pub translation: [f32; 3],
    /// `Some(dir)` for patrolling enemies, `None` otherwise.
    pub enemy_direction: Option<f32>,
}

/// Simulation state of every named entity, keyed by `Name`. Absence of
/// a name (e.g. a despawned `Pickup`) is itself compared state.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SceneSnapshot {
    pub entities: BTreeMap<String, EntitySnapshot>,
}

impl SceneSnapshot {
    /// Translation of the entity called `name`, if it currently exists.
    pub fn translation(&self, name: &str) -> Option<[f32; 3]> {
        self.entities.get(name).map(|e| e.translation)
    }

    /// Compare against `other`: identical entity sets, positions within
    /// `position_tolerance` on every axis, patrol directions exactly
    /// equal. Returns a descriptive error on the first divergence.
    pub fn compare(&self, other: &Self, position_tolerance: f32) -> Result<(), String> {
        for name in self.entities.keys() {
            if !other.entities.contains_key(name) {
                return Err(format!(
                    "entity '{name}' present in first snapshot but missing in second"
                ));
            }
        }
        for name in other.entities.keys() {
            if !self.entities.contains_key(name) {
                return Err(format!(
                    "entity '{name}' present in second snapshot but missing in first"
                ));
            }
        }
        for (name, mine) in &self.entities {
            let theirs = &other.entities[name];
            for axis in 0..3 {
                let diff = (mine.translation[axis] - theirs.translation[axis]).abs();
                if diff > position_tolerance {
                    return Err(format!(
                        "entity '{name}' axis {axis} differs by {diff} \
                         ({} vs {}), tolerance {position_tolerance}",
                        mine.translation[axis], theirs.translation[axis]
                    ));
                }
            }
            if mine.enemy_direction != theirs.enemy_direction {
                return Err(format!(
                    "entity '{name}' enemy_direction differs: {:?} vs {:?}",
                    mine.enemy_direction, theirs.enemy_direction
                ));
            }
        }
        Ok(())
    }
}

/// Snapshot simulation state (translation + patrol direction) of
/// every named entity in `world`.
#[cfg(feature = "bevy2d")]
pub fn snapshot_scene(world: &World) -> SceneSnapshot {
    let mut entities = BTreeMap::new();
    for entity in world.iter_entities() {
        let entity = entity.id();
        let (Some(name), Some(transform)) =
            (world.get::<Name>(entity), world.get::<Transform>(entity))
        else {
            continue;
        };
        entities.insert(
            name.as_str().to_string(),
            EntitySnapshot {
                translation: transform.translation.to_array(),
                enemy_direction: world.get::<EnemyDirection>(entity).map(|d| d.0),
            },
        );
    }
    SceneSnapshot { entities }
}

/// Apply one tick's input to the `ButtonInput<KeyCode>` resource:
/// listed keys are pressed, every other gameplay key is released.
/// Requires `InputPlugin` to have created the resource.
#[cfg(feature = "bevy2d")]
pub fn apply_tick_input(world: &mut World, input: &TickInput) {
    let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
    for (key, held) in [
        (KeyCode::ArrowLeft, input.left),
        (KeyCode::ArrowRight, input.right),
        (KeyCode::Space, input.jump),
    ] {
        if held {
            keys.press(key);
        } else {
            keys.release(key);
        }
    }
}

/// Clear the shared action inputs and the fixed-step accumulator
/// (TASK-576, AC2): the jump edge memory resets
/// (`JumpState::space_was_pressed = false`), every gameplay key is
/// released in the `ButtonInput<KeyCode>` resource, and the
/// [`MovementClock`] partial step is dropped. Called on match
/// reset/restart ([`crate::match_state::reset_match_state`] /
/// `restore_match_state`) and on editor mode changes, so no stale
/// held key or banked fraction of a step leaks across the boundary.
/// Tolerates worlds where any of the resources was never installed.
#[cfg(feature = "bevy2d")]
pub fn clear_movement_inputs(world: &mut World) {
    if let Some(mut clock) = world.get_resource_mut::<MovementClock>() {
        clock.reset();
    }
    // TASK-611: the shared world-step accumulator resets with the
    // same boundary — no partial physics tick leaks across a
    // mode change or restart.
    if let Some(mut clock) = world.get_resource_mut::<WorldStepClock>() {
        clock.reset();
    }
    // TASK-578: the platform profile's accumulator/edge memory and
    // every body's velocity reset with the same boundary; bodies
    // start ungrounded and must re-prove floor contact this run
    // (no phantom jump from a stale grounded flag or fall speed).
    if let Some(mut clock) = world.get_resource_mut::<PlatformClock>() {
        clock.reset();
    }
    {
        let mut q = world.query::<&mut crate::components::PlatformBody>();
        for mut body in q.iter_mut(world) {
            body.velocity = [0.0, 0.0];
            body.grounded = false;
        }
    }
    if let Some(mut jump) = world.get_resource_mut::<JumpState>() {
        jump.space_was_pressed = false;
        // TASK-600: a latched jump edge must not survive the
        // reset boundary either (restart discards pending input).
        jump.pending_edge = false;
    }
    if let Some(mut keys) = world.get_resource_mut::<ButtonInput<KeyCode>>() {
        keys.release(KeyCode::ArrowLeft);
        keys.release(KeyCode::ArrowRight);
        keys.release(KeyCode::Space);
    }
}

/// Install the controlled clock: every subsequent `App::update()`
/// advances simulation time by exactly `dt`. Requires the time
/// plugin (`MinimalPlugins` or `DefaultPlugins`) to have created
/// the `TimeUpdateStrategy` resource.
#[cfg(feature = "bevy2d")]
pub fn set_manual_clock(world: &mut World, dt: Duration) {
    *world.resource_mut::<TimeUpdateStrategy>() = TimeUpdateStrategy::ManualDuration(dt);
}

/// Authority of the shared world step (TASK-611): the physics
/// tick every profile steps the world by, whatever the draw
/// frequency. One run of the step chain samples contacts and
/// the match outcome and advances patrols by whole ticks of
/// `tick_dt`; render frames only feed the accumulator
/// ([`advance_world_step_clock`]). The default is the legacy
/// 0.1 s tick ([`DEFAULT_TICK_DT_SECS`]) — the semantics every
/// historical recording carries — declared per profile at
/// construction ([`add_manual_update_stack`],
/// [`set_world_step_tick_dt`], the window's `Time<Fixed>`).
/// Frame numbers never stand in for physical time: a 60 Hz
/// draw subdivides one 0.1 s tick into six frames and the tick
/// still lands whole, on the same simulated instant, in every
/// profile. Schedules that register step systems without the
/// advance system (bare plugins) keep the legacy per-run
/// behaviour: consumers fall back to one step of the run's own
/// delta when `ticks_this_run == 0` (or the resource is absent).
#[cfg(feature = "bevy2d")]
#[derive(Debug, Resource)]
pub struct WorldStepClock {
    tick_dt: f32,
    accumulator: f32,
    ticks_this_run: usize,
}

#[cfg(feature = "bevy2d")]
impl Default for WorldStepClock {
    fn default() -> Self {
        Self {
            tick_dt: DEFAULT_TICK_DT_SECS,
            accumulator: 0.0,
            ticks_this_run: 0,
        }
    }
}

#[cfg(feature = "bevy2d")]
impl WorldStepClock {
    pub fn new(tick_dt: f32) -> Self {
        Self {
            tick_dt: if tick_dt > 0.0 {
                tick_dt
            } else {
                DEFAULT_TICK_DT_SECS
            },
            accumulator: 0.0,
            ticks_this_run: 0,
        }
    }

    /// Declared physics tick duration, in seconds.
    pub fn tick_dt(&self) -> f32 {
        self.tick_dt
    }

    /// Whole physics ticks the last [`advance_world_step_clock`]
    /// run made consumable (0 on frames between ticks).
    pub fn ticks_this_run(&self) -> usize {
        self.ticks_this_run
    }

    /// Drop the partial tick and this run's count (mode change /
    /// restart boundary; see [`clear_movement_inputs`]).
    pub fn reset(&mut self) {
        self.accumulator = 0.0;
        self.ticks_this_run = 0;
    }

    /// Add `delta` seconds of frame time and return the whole
    /// ticks now consumable. Mirrors the sibling accumulators'
    /// contract (binary-fp epsilon so decimal ticks such as
    /// 0.1 s = one tick are not under-counted; catch-up capped
    /// at 10 s of ticks per run, excess discarded — a long
    /// hitch slows the world instead of spiralling).
    pub fn consume(&mut self, delta: f32) -> usize {
        self.accumulator += delta.max(0.0);
        let steps = (self.accumulator / self.tick_dt + 1e-3).floor();
        if steps <= 0.0 {
            self.ticks_this_run = 0;
            return 0;
        }
        let max_steps = (10.0 / self.tick_dt).ceil() as usize;
        if steps >= max_steps as f32 {
            self.accumulator = 0.0;
            self.ticks_this_run = max_steps;
            return max_steps;
        }
        let steps = steps as usize;
        self.accumulator -= steps as f32 * self.tick_dt;
        if self.accumulator < 0.0 {
            self.accumulator = 0.0;
        }
        self.ticks_this_run = steps;
        steps
    }
}

/// Declare the physics tick version of a profile (TASK-611):
/// installs/replaces the [`WorldStepClock`] tick duration.
/// Draw subdivisions (`set_manual_clock` per frame, real frame
/// deltas) never redefine it — only profile construction does
/// ([`add_manual_update_stack`] forwards its tick here; 60 Hz
/// profiles pass `1.0 / 60.0`). A zero duration is ignored.
#[cfg(feature = "bevy2d")]
pub fn set_world_step_tick_dt(world: &mut World, dt: Duration) {
    let secs = dt.as_secs_f32();
    if secs <= 0.0 {
        return;
    }
    match world.get_resource_mut::<WorldStepClock>() {
        Some(mut clock) => {
            clock.tick_dt = secs;
            clock.reset();
        }
        None => {
            world.insert_resource(WorldStepClock::new(secs));
        }
    }
}

/// First system of the shared step chain (TASK-611): converts
/// this run's frame delta into whole physics ticks on
/// [`WorldStepClock`]. The tick-gated systems behind it
/// (patrol, pickup, burst, match) read
/// [`WorldStepClock::ticks_this_run`] and act only on tick
/// boundaries, so their observable sequence depends on
/// simulated time and the declared tick version — never on how
/// many draw frames subdivided it.
#[cfg(feature = "bevy2d")]
pub fn advance_world_step_clock(time: Res<Time>, mut clock: Option<ResMut<WorldStepClock>>) {
    if let Some(clock) = clock.as_deref_mut() {
        clock.consume(time.delta_secs());
    }
}

/// Run condition for the tick-gated step systems (TASK-611):
/// true when this run crossed at least one whole physics tick.
/// Worlds without the clock (bare plugin registrations) keep
/// the legacy every-run behaviour.
#[cfg(feature = "bevy2d")]
pub fn world_step_tick_active(clock: Option<Res<WorldStepClock>>) -> bool {
    match clock {
        Some(clock) => clock.ticks_this_run() > 0,
        None => true,
    }
}

/// Initialize the resources the gameplay systems need (`JumpState`,
/// `MatchState`). Split from system registration so the editor
/// preview can gate and order the systems itself while still
/// consuming this crate's resource setup (TASK-190).
#[cfg(feature = "bevy2d")]
pub fn init_gameplay_resources(app: &mut App) {
    app.init_resource::<JumpState>();
    app.init_resource::<MovementClock>();
    app.init_resource::<WorldStepClock>();
    app.init_resource::<PlatformClock>();
    app.init_resource::<MatchState>();
    // Lab observable state (TASK-229): inert until Lab behaviours
    // are spawned, so pre-existing profiles are unaffected.
    app.init_resource::<LabState>();
    // TASK-655: pickup-collection facts for the optional burst
    // presentation, registered here so every profile consuming
    // the shared resources shares one message buffer.
    app.add_message::<crate::collision::PickupCollected>();
}

/// Anchor type for a missing profile-local predecessor or
/// successor in [`add_gameplay_systems_in`] (pass
/// `None::<NoStepAnchor>`): the option is never inspected, the
/// type only satisfies the anchor bounds. Never registered as
/// a set — ordering against an empty set would cycle.
#[cfg(feature = "bevy2d")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, SystemSet)]
pub struct NoStepAnchor;

/// Unconditional gate for profiles with no schedule policy of
/// their own (headless manual stack, exports).
#[cfg(feature = "bevy2d")]
fn world_step_always() -> bool {
    true
}

/// The single world-step registration (TASK-611): every profile
/// — headless/export (`Update`), editor preview Play (`Update`,
/// gated), player window (`FixedUpdate`, gated) — registers the
/// production step through here, so system set, event order and
/// clock authority exist exactly once. Profiles differ only in
/// schedule, run condition and local anchors:
///
/// - `condition` gates the whole step (Play mode, window
///   pause/restart suppression, or always);
/// - `predecessor`/`predecessor2`/`successor` are profile-local
///   systems the step must run after/before (the preview's
///   velocity integrator and animation playback, and its
///   frame-end events; `None` when none — two predecessor slots
///   because Bevy 0.20 has no system-tuple set for `.after()`);
/// - the step clock ([`advance_world_step_clock`]) runs first
///   and the tick-gated systems behind it (patrol, pickup,
///   burst, match) act only on whole physics ticks of the
///   declared tick version — draw frequency changes how many
///   frames feed the accumulator, never the tick sequence.
///
/// Fixed order inside the step (TASK-578/611): step clock →
/// legacy movement/jump (profile actors skipped) → platform
/// integrator (input edge → launch → 1/60 sub-steps → swept
/// landing) → patrol → Lab chain → pickup collection (sees
/// post-landing positions) → pickup burst → match outcome last,
/// explicitly chained after pickup so this tick's despawns are
/// flushed before the score/win evaluation reads them — in
/// every executor, not only single-threaded ones. The Lab chain
/// keeps its per-run cadence (its own tick counter); on
/// tick-gated profiles it runs per frame between ticks.
#[cfg(feature = "bevy2d")]
#[allow(clippy::too_many_arguments)]
pub fn add_gameplay_systems_in<S, M, C, PM, PM2, QM, P, P2, Q>(
    app: &mut App,
    schedule: S,
    condition: C,
    predecessor: Option<P>,
    predecessor2: Option<P2>,
    successor: Option<Q>,
) where
    S: ScheduleLabel + Clone + Send + Sync + 'static,
    M: 'static,
    C: SystemCondition<M> + Clone + Send + Sync + 'static,
    PM: 'static,
    PM2: 'static,
    QM: 'static,
    P: IntoSystemSet<PM> + Clone + Send + Sync + 'static,
    P2: IntoSystemSet<PM2> + Clone + Send + Sync + 'static,
    Q: IntoSystemSet<QM> + Clone + Send + Sync + 'static,
{
    let step = (
        advance_world_step_clock,
        player_movement_system,
        jump_system,
        platform_profile_system,
        enemy_patrol_system.run_if(world_step_tick_active),
        pickup_collision_system.run_if(world_step_tick_active),
        // TASK-569/655: pickup burst fragments, spawned by the
        // presentation system from the collision system's
        // PickupCollected fact (chained, so the spawns flush
        // before the aging system below; unnamed, so
        // snapshots/replay hashes never see them).
        pickup_burst_spawn_system
            .after(pickup_collision_system)
            .run_if(world_step_tick_active),
        pickup_burst_system
            .after(pickup_burst_spawn_system)
            .run_if(world_step_tick_active),
        match_outcome_system.run_if(world_step_tick_active),
    )
        .chain()
        .run_if(condition.clone());
    let step = match predecessor {
        Some(predecessor) => step.after(predecessor),
        None => step,
    };
    let step = match predecessor2 {
        Some(predecessor2) => step.after(predecessor2),
        None => step,
    };
    let step = match successor {
        Some(successor) => step.before(successor),
        None => step,
    };
    app.add_systems(schedule.clone(), step);
    // Lab chain (TASK-229): after movement/jump/patrol (sensors see
    // post-move positions), before pickup collision and match
    // outcome (carried/granted state is visible the same tick).
    // Inert when no Lab behaviour is spawned.
    app.add_systems(
        schedule,
        (
            lab_tick_system,
            lab_platform_system,
            lab_carry_system,
            lab_mover_system,
            lab_projectile_system,
            lab_sensing_system,
        )
            .chain()
            .run_if(condition)
            .after(player_movement_system)
            .after(jump_system)
            .after(platform_profile_system)
            .after(enemy_patrol_system)
            .before(pickup_collision_system),
    );
}

/// Register the production gameplay systems in `Update` with no
/// gate or anchors — the headless/export form of
/// [`add_gameplay_systems_in`].
#[cfg(feature = "bevy2d")]
pub fn add_gameplay_systems(app: &mut App) {
    add_gameplay_systems_in::<_, _, _, (), (), (), NoStepAnchor, NoStepAnchor, NoStepAnchor>(
        app,
        Update,
        world_step_always,
        None,
        None,
        None,
    );
}

/// The single gameplay plugin-set definition: resources + systems,
/// with the jump gate applied. `jump_enabled: false` produces a run
/// where jump input is applied but no impulse fires (deliberate
/// failure / stage diagnosis), without changing the registered set.
#[cfg(feature = "bevy2d")]
pub fn add_gameplay_plugins(app: &mut App, jump_enabled: bool) {
    init_gameplay_resources(app);
    add_gameplay_systems(app);
    app.world_mut().resource_mut::<JumpState>().enabled = jump_enabled;
}

/// Bevy plugin form of [`add_gameplay_plugins`] — the bundle headless,
/// export and other native profiles add to their `App`.
#[derive(Debug, Clone, Copy)]
#[cfg(feature = "bevy2d")]
pub struct SharedGameplayPlugin {
    pub jump_enabled: bool,
}

#[cfg(feature = "bevy2d")]
impl Default for SharedGameplayPlugin {
    fn default() -> Self {
        Self { jump_enabled: true }
    }
}

#[cfg(feature = "bevy2d")]
impl Plugin for SharedGameplayPlugin {
    fn build(&self, app: &mut App) {
        add_gameplay_plugins(app, self.jump_enabled);
    }
}

/// Convenience for native manual-update profiles: `MinimalPlugins`
/// + `InputPlugin` + the shared gameplay bundle under a controlled
/// clock. The caller still spawns the scene (loader, generated code
/// or preview construction) and drives ticks with
/// [`apply_tick_input`] + `App::update()`.
#[cfg(feature = "bevy2d")]
pub fn add_manual_update_stack(app: &mut App, tick_dt: Duration, jump_enabled: bool) {
    app.add_plugins(MinimalPlugins);
    app.add_plugins(InputPlugin);
    add_gameplay_plugins(app, jump_enabled);
    set_manual_clock(app.world_mut(), tick_dt);
    // TASK-611: this stack's tick IS the physics tick version
    // (one update = one tick in manual profiles, replays
    // included); declare it on the step clock authority.
    set_world_step_tick_dt(app.world_mut(), tick_dt);
}

// TASK-392: these unit tests drive execution helpers
// (`snapshot_scene`, `apply_tick_input`, marker insertion), so
// they run under the default `bevy2d` profile.
#[cfg(all(test, feature = "bevy2d"))]
mod tests {
    use super::*;
    use crate::components::{
        EnemyDirection, EnemyOrigin, EnemyPatrol, Goal, Hazard, Pickup, PlatformBody,
        PlatformCollider, PlatformProfile, PlayerController, insert_missing_gameplay_markers,
    };
    use crate::match_state::{MatchOutcome, MatchState, reset_match_state};

    fn entity(x: f32, dir: Option<f32>) -> EntitySnapshot {
        EntitySnapshot {
            translation: [x, 0.0, 0.0],
            enemy_direction: dir,
        }
    }

    fn snap(pairs: &[(&str, EntitySnapshot)]) -> SceneSnapshot {
        SceneSnapshot {
            entities: pairs
                .iter()
                .map(|(name, e)| (name.to_string(), e.clone()))
                .collect(),
        }
    }

    #[test]
    fn compare_identical_snapshots_passes() {
        let a = snap(&[
            ("Player", entity(60.0, None)),
            ("Enemy", entity(30.0, Some(1.0))),
        ]);
        let b = a.clone();
        assert!(a.compare(&b, POSITION_TOLERANCE).is_ok());
    }

    #[test]
    fn compare_within_tolerance_passes_and_beyond_fails() {
        let a = snap(&[("Player", entity(60.0, None))]);
        let near = snap(&[("Player", entity(60.0 + POSITION_TOLERANCE / 2.0, None))]);
        assert!(a.compare(&near, POSITION_TOLERANCE).is_ok());

        let far = snap(&[("Player", entity(61.0, None))]);
        let err = a.compare(&far, POSITION_TOLERANCE).unwrap_err();
        assert!(err.contains("Player"), "error names the entity: {err}");
    }

    #[test]
    fn compare_detects_missing_entity() {
        let a = snap(&[("Player", entity(0.0, None)), ("Pickup", entity(0.0, None))]);
        let b = snap(&[("Player", entity(0.0, None))]);
        assert!(a.compare(&b, POSITION_TOLERANCE).is_err());
        assert!(b.compare(&a, POSITION_TOLERANCE).is_err());
    }

    #[test]
    fn compare_detects_direction_mismatch() {
        let a = snap(&[("Enemy", entity(150.0, Some(1.0)))]);
        let b = snap(&[("Enemy", entity(150.0, Some(-1.0)))]);
        assert!(a.compare(&b, POSITION_TOLERANCE).is_err());
    }

    #[test]
    fn apply_tick_input_presses_listed_keys_only() {
        let mut world = World::new();
        world.insert_resource(ButtonInput::<KeyCode>::default());
        apply_tick_input(
            &mut world,
            &TickInput {
                left: false,
                right: true,
                jump: true,
            },
        );
        let keys = world.resource::<ButtonInput<KeyCode>>();
        assert!(keys.pressed(KeyCode::ArrowRight));
        assert!(keys.pressed(KeyCode::Space));
        assert!(!keys.pressed(KeyCode::ArrowLeft));

        apply_tick_input(&mut world, &TickInput::NONE);
        let keys = world.resource::<ButtonInput<KeyCode>>();
        assert!(!keys.pressed(KeyCode::ArrowRight));
        assert!(!keys.pressed(KeyCode::Space));
    }

    #[test]
    fn snapshot_scene_reads_name_transform_and_direction() {
        let mut world = World::new();
        world.spawn((
            Name::new("Enemy"),
            Transform::from_translation(Vec3::new(12.0, 3.0, 0.0)),
            EnemyPatrol::default(),
            EnemyDirection(-1.0),
        ));
        world.spawn((Name::new("Player"), Transform::default()));
        let snapshot = snapshot_scene(&world);
        assert_eq!(snapshot.translation("Enemy"), Some([12.0, 3.0, 0.0]));
        assert_eq!(snapshot.entities["Enemy"].enemy_direction, Some(-1.0),);
        assert_eq!(snapshot.entities["Player"].enemy_direction, None);
    }

    #[test]
    fn missing_markers_are_inserted_by_name_rule() {
        let mut world = World::new();
        let enemy = world
            .spawn((Name::new("Enemy"), EnemyPatrol::default()))
            .id();
        let pickup = world.spawn(Name::new("Pickup")).id();
        insert_missing_gameplay_markers(&mut world);
        assert_eq!(
            world.get::<EnemyDirection>(enemy),
            Some(&EnemyDirection::default())
        );
        assert!(world.get::<Pickup>(pickup).is_some());
        // Idempotent: a second pass changes nothing.
        insert_missing_gameplay_markers(&mut world);
        assert_eq!(
            world.get::<EnemyDirection>(enemy),
            Some(&EnemyDirection::default())
        );
    }

    #[test]
    fn gameplay_components_from_components_parses_and_marks() {
        use serde_json::json;
        let resolved = crate::components::GameplayComponents::from_components(
            "Player",
            [
                ("game.PlayerController", &json!({"speed": 123.0})),
                ("editor.Name", &json!({"name": "Player"})),
            ],
        );
        assert_eq!(
            resolved.player_controller,
            Some(PlayerController {
                speed: 123.0,
                jump_force: 400.0,
            })
        );
        assert!(!resolved.pickup);

        let enemy = crate::components::GameplayComponents::from_components(
            "Enemy",
            [("game.EnemyPatrol", &json!({}))],
        );
        assert_eq!(enemy.enemy_patrol, Some(EnemyPatrol::default()));
        assert_eq!(enemy.enemy_direction, Some(EnemyDirection::default()));

        let pickup = crate::components::GameplayComponents::from_components("Pickup", []);
        assert!(pickup.pickup);
    }

    #[test]
    fn clear_movement_inputs_drops_accumulator_edge_and_keys() {
        use crate::jump::JumpState;
        use crate::movement::MovementClock;
        let mut world = World::new();
        world.insert_resource(ButtonInput::<KeyCode>::default());
        world.insert_resource(MovementClock { accumulator: 0.01 });
        world.insert_resource(JumpState {
            space_was_pressed: true,
            pending_edge: true,
            enabled: true,
        });
        apply_tick_input(
            &mut world,
            &TickInput {
                left: true,
                right: true,
                jump: true,
            },
        );
        clear_movement_inputs(&mut world);
        assert_eq!(world.resource::<MovementClock>().accumulator, 0.0);
        assert!(!world.resource::<JumpState>().space_was_pressed);
        assert!(
            !world.resource::<JumpState>().pending_edge,
            "TASK-600: latched edge discarded on clear"
        );
        let keys = world.resource::<ButtonInput<KeyCode>>();
        assert!(!keys.pressed(KeyCode::ArrowLeft));
        assert!(!keys.pressed(KeyCode::ArrowRight));
        assert!(!keys.pressed(KeyCode::Space));
        // Tolerates a bare world with none of the resources.
        clear_movement_inputs(&mut World::new());
    }

    // ── TASK-611 shared-step equivalence harness ─────────────────
    // The same world + per-tick input script driven through the
    // three profile shapes that register the shared step:
    // headless manual stack (Update), preview-like Update with
    // subdivided draws, and the window shape (FixedUpdate +
    // Time<Fixed>). Traces record snapshot + score/outcome/tick
    // after every physics tick and stop at the first terminal
    // outcome (drivers never feed past it).

    fn step_test_always() -> bool {
        true
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum StepShape {
        Headless,
        UpdateDraw,
        FixedDraw,
    }

    #[derive(Debug, Clone, PartialEq)]
    struct TickRecord {
        snapshot: SceneSnapshot,
        score: u32,
        outcome: MatchOutcome,
        tick: u64,
    }

    fn step_shape_app(shape: StepShape, tick_dt: Duration, draw_dt: Duration) -> App {
        let mut app = App::new();
        match shape {
            StepShape::Headless => {
                add_manual_update_stack(&mut app, tick_dt, true);
            }
            StepShape::UpdateDraw => {
                app.add_plugins(MinimalPlugins);
                app.add_plugins(bevy::input::InputPlugin);
                init_gameplay_resources(&mut app);
                add_gameplay_systems(&mut app);
                set_world_step_tick_dt(app.world_mut(), tick_dt);
                set_manual_clock(app.world_mut(), draw_dt);
            }
            StepShape::FixedDraw => {
                app.add_plugins(MinimalPlugins);
                app.add_plugins(bevy::input::InputPlugin);
                init_gameplay_resources(&mut app);
                app.insert_resource(bevy::time::Time::<bevy::time::Fixed>::from_duration(
                    tick_dt,
                ));
                add_gameplay_systems_in(
                    &mut app,
                    FixedUpdate,
                    step_test_always,
                    None::<NoStepAnchor>,
                    None::<NoStepAnchor>,
                    None::<NoStepAnchor>,
                );
                set_world_step_tick_dt(app.world_mut(), tick_dt);
                set_manual_clock(app.world_mut(), draw_dt);
            }
        }
        app.update(); // warm-up on the empty world
        app
    }

    fn run_script(
        shape: StepShape,
        tick_dt: Duration,
        draw_dt: Duration,
        script: &[TickInput],
        spawn: &dyn Fn(&mut World),
    ) -> Vec<TickRecord> {
        let mut app = step_shape_app(shape, tick_dt, draw_dt);
        spawn(app.world_mut());
        reset_match_state(app.world_mut());
        let draws_per_tick =
            ((tick_dt.as_secs_f32() / draw_dt.as_secs_f32()).round() as usize).max(1);
        let mut trace = Vec::new();
        for input in script {
            for _ in 0..draws_per_tick {
                apply_tick_input(app.world_mut(), input);
                set_manual_clock(app.world_mut(), draw_dt);
                app.update();
            }
            let world = app.world();
            let state = world.resource::<MatchState>();
            trace.push(TickRecord {
                snapshot: snapshot_scene(world),
                score: state.score,
                outcome: state.outcome,
                tick: state.tick,
            });
            if state.outcome.is_terminal() {
                break; // AC4: stop at the first terminal result.
            }
        }
        trace
    }

    fn assert_traces_equal(case: &str, reference: &[TickRecord], other: &[TickRecord]) {
        assert_eq!(
            reference.len(),
            other.len(),
            "{case}: tick counts {} vs {}",
            reference.len(),
            other.len()
        );
        for (index, (expected, actual)) in reference.iter().zip(other).enumerate() {
            expected
                .snapshot
                .compare(&actual.snapshot, 1e-2)
                .unwrap_or_else(|e| panic!("{case} tick {index} snapshot: {e}"));
            assert_eq!(
                (expected.score, expected.outcome, expected.tick),
                (actual.score, actual.outcome, actual.tick),
                "{case} tick {index} (score, outcome, tick)"
            );
        }
    }

    fn shape_runs(
        tick_dt: Duration,
        draws: &[f32],
        script: &[TickInput],
        spawn: &dyn Fn(&mut World),
    ) -> Vec<(String, Vec<TickRecord>)> {
        let mut runs = Vec::new();
        let headless = run_script(StepShape::Headless, tick_dt, tick_dt, script, spawn);
        runs.push(("headless".to_string(), headless));
        for draw_secs in draws {
            let draw_dt = Duration::from_secs_f32(*draw_secs);
            for shape in [StepShape::UpdateDraw, StepShape::FixedDraw] {
                let trace = run_script(shape, tick_dt, draw_dt, script, spawn);
                runs.push((format!("{shape:?}@{draw_secs}"), trace));
            }
        }
        runs
    }

    fn named(world: &mut World, name: &'static str, x: f32, y: f32) -> Entity {
        world
            .spawn((
                Name::new(name),
                Transform::from_translation(Vec3::new(x, y, 0.0)),
            ))
            .id()
    }

    /// TASK-611 AC2 (legacy route): one script — run right, one
    /// jump tick, collect grounded + airborne pickups, pass a
    /// hazard airborne, win at the goal — under the legacy 0.1 s
    /// tick version at five draw subdivisions × two schedules.
    /// Position, score, contacts (pickup presence in snapshots)
    /// and outcome must match the headless trace tick by tick.
    #[test]
    fn shared_step_draw_independent_legacy_route() {
        fn spawn(world: &mut World) {
            world.spawn((
                Name::new("Player"),
                Transform::from_translation(Vec3::ZERO),
                PlayerController::default(),
            ));
            world.spawn((
                Name::new("Pickup"),
                Transform::from_translation(Vec3::new(60.0, 0.0, 0.0)),
                Pickup,
            ));
            world.spawn((
                Name::new("Pickup"),
                Transform::from_translation(Vec3::new(180.0, 40.0, 0.0)),
                Pickup,
            ));
            let hazard = named(world, "Hazard", 300.0, 0.0);
            world.entity_mut(hazard).insert(Hazard);
            let goal = named(world, "Goal", 400.0, 40.0);
            world.entity_mut(goal).insert(Goal);
            let enemy = named(world, "Enemy", 0.0, 100.0);
            world
                .entity_mut(enemy)
                .insert(EnemyPatrol {
                    speed: 70.0,
                    patrol_range: 150.0,
                })
                .insert(EnemyDirection(1.0))
                .insert(EnemyOrigin(0.0));
        }
        let mut script = vec![TickInput::RIGHT; 30];
        script[5] = TickInput {
            left: false,
            right: true,
            jump: true,
        };
        let tick_dt = Duration::from_secs_f32(DEFAULT_TICK_DT_SECS);
        let runs = shape_runs(
            tick_dt,
            &[DEFAULT_TICK_DT_SECS, 1.0 / 30.0, 1.0 / 60.0],
            &script,
            &spawn,
        );
        let (label, reference) = &runs[0];
        assert_eq!(label, "headless");
        assert_eq!(
            reference.last().unwrap().outcome,
            MatchOutcome::Win,
            "script wins in the reference shape"
        );
        assert_eq!(reference.last().unwrap().score, 2);
        for (label, trace) in &runs[1..] {
            assert_traces_equal(&format!("legacy@{label}"), reference, trace);
        }
    }

    /// TASK-611 AC2 (platform route): a profile actor settles,
    /// jumps, lands, walks and jumps again on an explicit floor
    /// while a pickup scores and a far patrol patrols. Same
    /// subdivisions/schedules as the legacy route; landing,
    /// grounded rest height and patrol turn must coincide tick
    /// by tick.
    #[test]
    fn shared_step_draw_independent_platform_route() {
        fn spawn(world: &mut World) {
            world.spawn((
                Name::new("Floor"),
                Transform::from_translation(Vec3::new(0.0, -244.0, 0.0)),
                PlatformCollider::new([448.0, 20.0], [0.0, 0.0], false).unwrap(),
            ));
            world.spawn((
                Name::new("Player"),
                Transform::from_translation(Vec3::new(0.0, -200.0, 0.0)),
                PlayerController::default(),
                PlatformProfile::default(),
                PlatformBody {
                    grounded: true,
                    ..PlatformBody::default()
                },
                PlatformCollider::new([24.0, 24.0], [0.0, 0.0], false).unwrap(),
            ));
            world.spawn((
                Name::new("Pickup"),
                Transform::from_translation(Vec3::new(0.0, -200.0, 0.0)),
                Pickup,
            ));
            let enemy = named(world, "Enemy", 4000.0, 100.0);
            world
                .entity_mut(enemy)
                .insert(EnemyPatrol {
                    speed: 70.0,
                    patrol_range: 150.0,
                })
                .insert(EnemyDirection(1.0))
                .insert(EnemyOrigin(4000.0));
        }
        let mut script = vec![TickInput::NONE; 2];
        script.push(TickInput::JUMP);
        script.extend([TickInput::NONE; 16]);
        script.extend([TickInput::RIGHT; 8]);
        script.push(TickInput {
            left: false,
            right: true,
            jump: true,
        });
        script.extend([TickInput::NONE; 16]);
        let tick_dt = Duration::from_secs_f32(DEFAULT_TICK_DT_SECS);
        let runs = shape_runs(
            tick_dt,
            &[DEFAULT_TICK_DT_SECS, 1.0 / 30.0, 1.0 / 60.0],
            &script,
            &spawn,
        );
        let reference = &runs[0].1;
        assert_eq!(
            reference.len(),
            script.len(),
            "no terminal: full script runs"
        );
        assert_eq!(reference.last().unwrap().outcome, MatchOutcome::Playing);
        assert_eq!(reference.last().unwrap().score, 1, "start pickup collected");
        let rest = reference
            .last()
            .unwrap()
            .snapshot
            .translation("Player")
            .unwrap();
        assert!(
            (rest[1] - -200.0).abs() < 0.5,
            "actor rests on floor: {rest:?}"
        );
        for (label, trace) in &runs[1..] {
            assert_traces_equal(&format!("platform@{label}"), reference, trace);
        }
    }

    // ── TASK-611 AC4: ten R19 cases at the 60 Hz tick version ────
    // Declared physics tick 1/60 in every shape; compared tick by
    // tick (snapshot, score, outcome, tick) until the first
    // terminal result, which stops the script. Cases 1/6/10 win
    // alternatives; 2/3/4/8/9 defeat (hazard, enemy, fast enemy,
    // fall, arriving patrol); 5 never contacts (near miss);
    // 7 passes the door locked, collects beyond it and wins on
    // the way back. Contact windows keep their original sizes
    // (`ACTOR_OVERLAP_HALF` 32, `PICKUP_HITBOX_HALF` 16) — the
    // fast crossings are caught by the 60 Hz tick sampling, not
    // by shrinking anything (AC3).

    fn r19_player(world: &mut World, x: f32, y: f32, speed: f32) {
        world.spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::new(x, y, 0.0)),
            PlayerController {
                speed,
                jump_force: 400.0,
            },
        ));
    }

    fn r19_enemy(world: &mut World, x: f32, y: f32, speed: f32, range: f32, dir: f32) {
        let enemy = named(world, "Enemy", x, y);
        world
            .entity_mut(enemy)
            .insert(EnemyPatrol {
                speed,
                patrol_range: range,
            })
            .insert(EnemyDirection(dir))
            .insert(EnemyOrigin(x));
    }

    fn r19_pickup(world: &mut World, x: f32, y: f32) {
        let e = named(world, "Pickup", x, y);
        world.entity_mut(e).insert(Pickup);
    }

    fn r19_goal(world: &mut World, x: f32, y: f32) {
        let e = named(world, "Goal", x, y);
        world.entity_mut(e).insert(Goal);
    }

    fn r19_win_same_tick(world: &mut World) {
        r19_player(world, 0.0, 0.0, 200.0);
        r19_pickup(world, 200.0, 0.0);
        r19_goal(world, 200.0, 0.0);
    }

    fn r19_hazard(world: &mut World) {
        r19_player(world, 0.0, 0.0, 200.0);
        let e = named(world, "Hazard", 100.0, 0.0);
        world.entity_mut(e).insert(Hazard);
    }

    fn r19_enemy_still(world: &mut World) {
        r19_player(world, 0.0, 0.0, 200.0);
        r19_enemy(world, 100.0, 0.0, 0.0, 10.0, 1.0);
    }

    fn r19_fast_crossing(world: &mut World) {
        r19_player(world, 0.0, 0.0, 200.0);
        r19_enemy(world, 360.0, 0.0, 900.0, 10_000.0, -1.0);
    }

    fn r19_near_miss(world: &mut World) {
        r19_player(world, 0.0, 0.0, 200.0);
        r19_enemy(world, 100.0, 40.0, 0.0, 10.0, 1.0);
    }

    fn r19_fast_door(world: &mut World) {
        r19_player(world, 0.0, 0.0, 600.0);
        r19_pickup(world, 200.0, 0.0);
        r19_goal(world, 200.0, 0.0);
    }

    fn r19_door_blocked_return(world: &mut World) {
        r19_player(world, 0.0, 0.0, 200.0);
        r19_goal(world, 100.0, 0.0);
        r19_pickup(world, 300.0, 0.0);
    }

    fn r19_fall(world: &mut World) {
        world.spawn((
            Name::new("Floor"),
            Transform::from_translation(Vec3::new(0.0, -244.0, 0.0)),
            PlatformCollider::new([448.0, 20.0], [0.0, 0.0], false).unwrap(),
        ));
        world.spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::new(-400.0, -200.0, 0.0)),
            PlayerController::default(),
            PlatformProfile::default(),
            PlatformBody {
                grounded: true,
                ..PlatformBody::default()
            },
            PlatformCollider::new([24.0, 24.0], [0.0, 0.0], false).unwrap(),
        ));
    }

    fn r19_patrol_arrives(world: &mut World) {
        r19_player(world, 0.0, 0.0, 200.0);
        r19_enemy(world, -100.0, 0.0, 120.0, 10_000.0, 1.0);
    }

    fn r19_jump_over_hazard(world: &mut World) {
        r19_player(world, 0.0, 0.0, 200.0);
        let e = named(world, "Hazard", 160.0, 0.0);
        world.entity_mut(e).insert(Hazard);
        r19_pickup(world, 120.0, 40.0);
        r19_pickup(world, 240.0, 40.0);
        r19_goal(world, 320.0, 40.0);
    }

    #[test]
    fn sixty_hz_r19_cases_match_tick_by_tick() {
        struct Case {
            name: &'static str,
            expected: MatchOutcome,
            final_score: u32,
            spawn: fn(&mut World),
            script: Vec<TickInput>,
        }
        let right = |n: usize| vec![TickInput::RIGHT; n];
        let mut jump_script = right(5);
        jump_script.push(TickInput {
            left: false,
            right: true,
            jump: true,
        });
        jump_script.extend(right(114));
        let mut return_script = right(90);
        return_script.extend([TickInput::LEFT; 70]);
        let cases = [
            Case {
                name: "win-pickup-and-goal-same-tick",
                expected: MatchOutcome::Win,
                final_score: 1,
                spawn: r19_win_same_tick,
                script: right(120),
            },
            Case {
                name: "hazard-defeat",
                expected: MatchOutcome::LoseHazard,
                final_score: 0,
                spawn: r19_hazard,
                script: right(60),
            },
            Case {
                name: "enemy-contact-defeat",
                expected: MatchOutcome::LoseEnemy,
                final_score: 0,
                spawn: r19_enemy_still,
                script: right(60),
            },
            Case {
                name: "fast-enemy-crossing-caught",
                expected: MatchOutcome::LoseEnemy,
                final_score: 0,
                spawn: r19_fast_crossing,
                script: right(60),
            },
            Case {
                name: "near-miss-no-contact",
                expected: MatchOutcome::Playing,
                final_score: 0,
                spawn: r19_near_miss,
                script: right(60),
            },
            Case {
                name: "fast-door-passage-win",
                expected: MatchOutcome::Win,
                final_score: 1,
                spawn: r19_fast_door,
                script: right(60),
            },
            Case {
                name: "door-locked-then-return-win",
                expected: MatchOutcome::Win,
                final_score: 1,
                spawn: r19_door_blocked_return,
                script: return_script,
            },
            Case {
                name: "fall-defeat",
                expected: MatchOutcome::LoseFall,
                final_score: 0,
                spawn: r19_fall,
                script: right(400),
            },
            Case {
                name: "patrol-reaches-idle-player",
                expected: MatchOutcome::LoseEnemy,
                final_score: 0,
                spawn: r19_patrol_arrives,
                script: vec![TickInput::NONE; 60],
            },
            Case {
                name: "jump-over-hazard-win",
                expected: MatchOutcome::Win,
                final_score: 2,
                spawn: r19_jump_over_hazard,
                script: jump_script,
            },
        ];
        let tick_dt = Duration::from_secs_f32(1.0 / 60.0);
        for case in &cases {
            let runs = shape_runs(
                tick_dt,
                &[1.0 / 60.0, 1.0 / 120.0],
                &case.script,
                &case.spawn,
            );
            let reference = &runs[0].1;
            let last = reference.last().expect("non-empty trace");
            assert_eq!(
                last.outcome, case.expected,
                "{}: reference outcome",
                case.name
            );
            assert_eq!(last.score, case.final_score, "{}: final score", case.name);
            if case.expected.is_terminal() {
                assert!(
                    reference[..reference.len() - 1]
                        .iter()
                        .all(|r| r.outcome == MatchOutcome::Playing),
                    "{}: simulation stopped at the FIRST terminal tick",
                    case.name
                );
            } else {
                assert_eq!(
                    reference.len(),
                    case.script.len(),
                    "{}: non-terminal case runs the full script",
                    case.name
                );
            }
            for (label, trace) in &runs[1..] {
                assert_traces_equal(&format!("{}@{label}", case.name), reference, trace);
            }
        }
    }
}
