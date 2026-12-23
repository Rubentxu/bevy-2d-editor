//! Headless Bevy runtime with a controlled clock (TASK-173).
//!
//! `HeadlessRunner` executes a real editor-authored scene — the same
//! `platformer-minimal` sample JSON the windowed preview consumes,
//! spawned through [`crate::spawn_all_assets`] — with the same Bevy
//! gameplay systems the preview demonstrates, but with no window, no
//! renderer and no wall-clock sleeps:
//!
//! - Plugins: `MinimalPlugins` + `InputPlugin` (no `WinitPlugin`, no
//!   render plugins) plus the existing gameplay plugins
//!   (`PlayerMovementPlugin`, `JumpPlugin`, `EnemyPatrolPlugin`,
//!   `PickupCollisionPlugin`). This module adds **no** gameplay or
//!   physics of its own; it only orchestrates those systems.
//! - Clock: `TimeUpdateStrategy::ManualDuration` with a fixed tick
//!   duration, so every `App::update()` advances simulation time by
//!   exactly one tick of [`DEFAULT_TICK_DT_SECS`] seconds. The
//!   constructor runs one warm-up update on the still-empty world
//!   (zero effective delta) to establish `Time<Real>`'s
//!   `last_update` before spawning the scene, mirroring the
//!   `advance()` helper in the sibling integration tests
//!   (`tests/player_movement.rs`, `tests/jump.rs`, …) — construction
//!   itself advances no gameplay system over the scene.
//! - Inputs: one [`TickInput`] per tick, applied to the existing
//!   `ButtonInput<KeyCode>` resource (ArrowLeft / ArrowRight / Space —
//!   the keys the sample gameplay already reads). No new input system
//!   is introduced.
//!
//! ## Why the harness and not `editor-bevy`'s `start_engine`
//!
//! `editor_bevy::preview_runtime::start_engine` is `#[cfg(wasm32)]`
//! and builds `DefaultPlugins` with a `WindowPlugin` canvas — it
//! cannot run natively headless without forking the preview. The
//! harness is the established native witness for the same scene JSON
//! and the same Bevy 0.20.1 system model (TASK-147, TASK-149,
//! TASK-159 lineage), so the controlled clock lives here and reuses
//! those systems verbatim instead of duplicating physics.
//!
//! ## TASK-190: shared runtime
//!
//! The plugin set, clock, tick inputs and snapshots this runner
//! consumes are defined once in `gameplay-runtime` (the crate this
//! module re-exports them from for compatibility). The editor
//! preview registers the same systems in Play mode, and the
//! compiled-export profile runs the same bundle over the generated
//! spawn code — see `tests/shared_runtime_equivalence.rs`. This
//! runner adds only causal recording (TASK-178) on top.
//!
//! ## Tolerances
//!
//! - [`POSITION_TOLERANCE`] (1e-4) compares two runs of the same
//!   binary with the same inputs. Movement here is `speed * dt` f32
//!   arithmetic with a fixed dt, so replays are bit-stable in
//!   practice; the tolerance only has to absorb `Duration` ↔ f32
//!   conversion rounding (relative error < 1e-6), and it is five
//!   orders of magnitude below one tick of player movement
//!   (200.0 * 0.1 = 20.0 world units).
//! - [`ANALYTIC_TOLERANCE`] (0.5) is for assertions against
//!   hand-computed expectations (`speed * dt * ticks`); it follows
//!   the existing harness-test convention and absorbs any residual
//!   `Time<Virtual>` first-frame semantics.
//! - Discrete state (entity presence, patrol direction ±1.0) is
//!   always compared exactly.
//!
//! ## Limits
//!
//! - Covers the gameplay the shared runtime executes (player
//!   movement, jump impulse, enemy patrol, pickup despawn, and —
//!   since TASK-203 — score/win/lose/restart match state).
//!   Nothing was ported from the frontend: the sample has no
//!   duplicate gameplay physics in TypeScript (only editor UI
//!   keyboard navigation), so there was nothing to port.
//! - No rendering at all: offscreen PNG capture of this same
//!   scene/simulation lives in [`crate::offscreen`] (TASK-179),
//!   layered on the same systems without touching this runner.
//!   Causal observability (TASK-178) records per-tick events
//!   derived from these systems; see [`crate::observability`].
//! - Determinism is scoped to this process/binary and these systems:
//!   no randomness, no wall-clock reads, fixed `App::update()` order.
//!   Query iteration order cannot affect the result because each
//!   entity's motion depends only on its own components and constants.

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use editor_model::scene_asset::SceneAssetDocument;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::components::{EditorSpriteAsset, EnemyPatrol, Pickup, PlayerController};
use crate::observability::{
    CausalEvent, EventKind, EventQuery, JumpDiagnosis, MAX_RECORDED_EVENTS,
    RUNTIME_PROTOCOL_VERSION, RUNTIME_STACK_VERSION, ReceiptOutcome, ReceiptTolerances, RunMetrics,
    ValidationReceipt, current_artefact_id, diagnose_jump as diagnose_jump_in, inputs_hash,
    metrics_for, query_event_log, scene_revision as scene_revision_of,
};
use crate::spawn_all_assets;
use gameplay_runtime::{
    MatchOutcome, MatchState, add_manual_update_stack, apply_tick_input, reset_match_state,
    restore_match_state, set_manual_clock, snapshot_scene,
};

// TASK-190: the controlled-clock constants, tick inputs and snapshot
// types are defined once in `gameplay-runtime` (shared with the
// preview and export profiles) and re-exported here so every
// existing `crate::headless::*` / crate-root path keeps working.
pub use gameplay_runtime::{
    ANALYTIC_TOLERANCE, DEFAULT_TICK_DT_SECS, EntitySnapshot, POSITION_TOLERANCE, SceneSnapshot,
    TickInput,
};

/// Process-wide run counter for default correlation ids.
static RUN_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Float-delta threshold below which a translation change is not an
/// observable movement/impulse event. Real deltas are one tick of
/// `speed * dt` (≥ 6 world units in the sample), far above this.
const EVENT_DELTA_EPSILON: f32 = 1e-6;

/// Construction options for [`HeadlessRunner::with_options`].
#[derive(Debug, Clone)]
pub struct HeadlessOptions {
    /// Fixed tick duration in seconds (default 0.1).
    pub tick_dt_secs: f32,
    /// Enable the shared jump system (`JumpState.enabled` in the
    /// TASK-190 bundle). Disabling it lets a test provoke a failed
    /// jump (input applied, no impulse) without touching production
    /// systems — TASK-178 stage diagnosis, preserved through the
    /// shared-runtime move.
    pub jump_enabled: bool,
    /// Correlation id for the run; `None` generates `run-<n>` from a
    /// process counter.
    pub run_id: Option<String>,
}

impl Default for HeadlessOptions {
    fn default() -> Self {
        Self {
            tick_dt_secs: DEFAULT_TICK_DT_SECS,
            jump_enabled: true,
            run_id: None,
        }
    }
}

/// Headless runner: one real scene, the existing gameplay plugins, a
/// fixed-step manual clock and explicit per-tick inputs. Every tick
/// also appends causal events to an in-memory log (TASK-178; see
/// [`crate::observability`]) derived from the input applied and the
/// before/after snapshot diff.
pub struct HeadlessRunner {
    app: App,
    tick_dt: Duration,
    run_id: String,
    scene_revision: String,
    tick_count: u64,
    inputs: Vec<TickInput>,
    events: Vec<CausalEvent>,
    events_truncated: bool,
    /// Spawn height (y) per controlled entity, for grounded/airborne
    /// transition derivation.
    ground_y: BTreeMap<String, f32>,
    airborne: BTreeMap<String, bool>,
}

impl HeadlessRunner {
    /// Build with the default tick duration ([`DEFAULT_TICK_DT_SECS`]).
    pub fn new(assets_by_path: &BTreeMap<String, SceneAssetDocument>) -> Self {
        Self::with_options(assets_by_path, HeadlessOptions::default())
    }

    /// Build with an explicit tick duration. Runs one warm-up update
    /// on the empty world so `Time<Real>` has a `last_update` before
    /// the first real tick, then spawns every asset through the same
    /// loader the windowed witness uses (zero effective delta:
    /// nothing moves during construction).
    pub fn with_tick_dt(
        assets_by_path: &BTreeMap<String, SceneAssetDocument>,
        tick_dt_secs: f32,
    ) -> Self {
        Self::with_options(
            assets_by_path,
            HeadlessOptions {
                tick_dt_secs,
                ..HeadlessOptions::default()
            },
        )
    }

    /// Build with explicit [`HeadlessOptions`]. Computes the scene
    /// revision (SHA-256 content hash, TASK-172 style) that stamps
    /// every recorded event and receipt for this run.
    pub fn with_options(
        assets_by_path: &BTreeMap<String, SceneAssetDocument>,
        options: HeadlessOptions,
    ) -> Self {
        assert!(
            options.tick_dt_secs > 0.0,
            "tick duration must be positive, got {}",
            options.tick_dt_secs
        );
        let tick_dt = Duration::from_secs_f32(options.tick_dt_secs);
        let mut app = App::new();
        // TASK-190: MinimalPlugins + InputPlugin + the shared
        // gameplay bundle (jump gate from options) + manual clock,
        // all from `gameplay-runtime` — the same construction the
        // export profile runs.
        add_manual_update_stack(&mut app, tick_dt, options.jump_enabled);
        // Warm-up on the still-empty world: establishes
        // Time<Real>::last_update with zero effective delta. Spawning
        // afterwards guarantees construction itself runs no gameplay
        // system over the scene (no patrol step, no pickup despawn).
        app.update();
        spawn_all_assets(app.world_mut(), assets_by_path);
        // TASK-203: begin the match over the spawned scene (capture
        // the initial state for `restart()`, count pickups for the
        // score). Construction itself still runs no gameplay system
        // over the scene — the capture is a pure read.
        reset_match_state(app.world_mut());
        let run_id = options
            .run_id
            .unwrap_or_else(|| format!("run-{}", RUN_COUNTER.fetch_add(1, Ordering::SeqCst)));
        let mut runner = Self {
            app,
            tick_dt,
            run_id,
            scene_revision: scene_revision_of(assets_by_path),
            tick_count: 0,
            inputs: Vec::new(),
            events: Vec::new(),
            events_truncated: false,
            ground_y: BTreeMap::new(),
            airborne: BTreeMap::new(),
        };
        runner.init_ground_tracking();
        runner
    }

    /// (Re)derive spawn heights / groundedness from the live world
    /// (construction and [`Self::restart`]).
    fn init_ground_tracking(&mut self) {
        self.ground_y.clear();
        self.airborne.clear();
        let initial = self.snapshot();
        for name in self.role_names().0 {
            if let Some(snapshot) = initial.entities.get(&name) {
                self.ground_y.insert(name.clone(), snapshot.translation[1]);
                self.airborne.insert(name, false);
            }
        }
    }

    /// The fixed duration advanced by every tick.
    pub fn tick_dt(&self) -> Duration {
        self.tick_dt
    }

    /// Advance exactly one tick: apply `input` to `ButtonInput` and run
    /// one `App::update()` under the manual clock. The tick is also
    /// recorded causally (TASK-178): input applied, plus every
    /// movement/impulse/patrol/pickup effect derived from the
    /// before/after snapshot diff.
    pub fn tick(&mut self, input: TickInput) {
        let before = self.snapshot();
        let (controlled, patrol, pickups) = self.role_names();
        apply_tick_input(self.app.world_mut(), &input);
        set_manual_clock(self.app.world_mut(), self.tick_dt);
        self.app.update();
        let after = self.snapshot();
        self.record_tick(input, &controlled, &patrol, &pickups, &before, &after);
        self.inputs.push(input);
        self.tick_count += 1;
    }

    /// Names of entities by gameplay role, from the live world:
    /// controlled (`PlayerController`), patrolling (`EnemyPatrol`),
    /// pickups (`Pickup`).
    fn role_names(&self) -> (BTreeSet<String>, BTreeSet<String>, BTreeSet<String>) {
        let world = self.app.world();
        let mut controlled = BTreeSet::new();
        let mut patrol = BTreeSet::new();
        let mut pickups = BTreeSet::new();
        for entity in world.iter_entities() {
            let entity = entity.id();
            let Some(name) = world.get::<Name>(entity) else {
                continue;
            };
            let name = name.as_str().to_string();
            if world.get::<PlayerController>(entity).is_some() {
                controlled.insert(name.clone());
            }
            if world.get::<EnemyPatrol>(entity).is_some() {
                patrol.insert(name.clone());
            }
            if world.get::<Pickup>(entity).is_some() {
                pickups.insert(name);
            }
        }
        (controlled, patrol, pickups)
    }

    fn push_event(&mut self, tick: u64, entity: Option<String>, kind: EventKind) {
        if self.events.len() >= MAX_RECORDED_EVENTS {
            self.events_truncated = true;
            return;
        }
        let seq = self.events.len() as u64;
        self.events.push(CausalEvent {
            seq,
            tick,
            run_id: self.run_id.clone(),
            scene_revision: self.scene_revision.clone(),
            entity,
            kind,
        });
    }

    /// Derive this tick's causal events from the snapshot diff.
    fn record_tick(
        &mut self,
        input: TickInput,
        controlled: &BTreeSet<String>,
        patrol: &BTreeSet<String>,
        pickups: &BTreeSet<String>,
        before: &SceneSnapshot,
        after: &SceneSnapshot,
    ) {
        let tick = self.tick_count;
        let controlled_entity = controlled.iter().next().cloned();
        self.push_event(
            tick,
            controlled_entity,
            EventKind::InputApplied {
                left: input.left,
                right: input.right,
                jump: input.jump,
            },
        );
        for (name, before_e) in &before.entities {
            let Some(after_e) = after.entities.get(name) else {
                if pickups.contains(name) {
                    self.push_event(tick, Some(name.clone()), EventKind::PickupCollected);
                }
                continue;
            };
            let dx = after_e.translation[0] - before_e.translation[0];
            let dy = after_e.translation[1] - before_e.translation[1];
            if controlled.contains(name) {
                if dx.abs() > EVENT_DELTA_EPSILON {
                    self.push_event(
                        tick,
                        Some(name.clone()),
                        EventKind::Movement { delta_x: dx },
                    );
                }
                if dy.abs() > EVENT_DELTA_EPSILON {
                    self.push_event(
                        tick,
                        Some(name.clone()),
                        EventKind::JumpImpulse {
                            delta_y: dy,
                            resulting_y: after_e.translation[1],
                        },
                    );
                }
                if let Some(ground_y) = self.ground_y.get(name).copied() {
                    let now_airborne = after_e.translation[1] > ground_y + EVENT_DELTA_EPSILON;
                    let was_airborne = self.airborne.get(name).copied().unwrap_or(false);
                    if now_airborne && !was_airborne {
                        self.push_event(
                            tick,
                            Some(name.clone()),
                            EventKind::Airborne {
                                y: after_e.translation[1],
                            },
                        );
                    } else if !now_airborne && was_airborne {
                        self.push_event(
                            tick,
                            Some(name.clone()),
                            EventKind::Grounded {
                                y: after_e.translation[1],
                            },
                        );
                    }
                    self.airborne.insert(name.clone(), now_airborne);
                }
            }
            if patrol.contains(name) {
                if let (Some(was), Some(now)) = (before_e.enemy_direction, after_e.enemy_direction)
                {
                    if was != now {
                        self.push_event(
                            tick,
                            Some(name.clone()),
                            EventKind::PatrolReflected { new_direction: now },
                        );
                    }
                }
                if dx.abs() > EVENT_DELTA_EPSILON {
                    self.push_event(
                        tick,
                        Some(name.clone()),
                        EventKind::PatrolStep {
                            delta_x: dx,
                            direction: after_e.enemy_direction.unwrap_or(0.0),
                        },
                    );
                }
            }
        }
    }

    /// Advance one tick per entry of `inputs`, in order.
    pub fn run(&mut self, inputs: &[TickInput]) {
        for input in inputs {
            self.tick(*input);
        }
    }

    /// Correlation id of this run (stamped on every event/receipt).
    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    /// SHA-256 revision of the executed scene.
    pub fn scene_revision(&self) -> &str {
        &self.scene_revision
    }

    /// Ticks executed so far (== inputs applied).
    pub fn tick_count(&self) -> u64 {
        self.tick_count
    }

    /// Live match state (TASK-203): score, outcome and ticks from
    /// the shared runtime's `MatchState` resource — product state
    /// every profile (headless, persistent SDK, `play-scene`,
    /// compiled export) reads identically.
    pub fn match_state(&self) -> &MatchState {
        self.app.world().resource::<MatchState>()
    }

    /// Current match outcome (`Playing` until a win/lose system
    /// latches a terminal result; see `gameplay-runtime`).
    pub fn match_outcome(&self) -> MatchOutcome {
        self.match_state().outcome
    }

    /// Pickups collected so far.
    pub fn score(&self) -> u32 {
        self.match_state().score
    }

    /// Restart the match (TASK-203): restore the initial entity
    /// state captured at construction (despawned pickups respawn,
    /// transforms/directions reset, score/outcome zeroed by the
    /// shared runtime) and reset this runner's tick/input/event
    /// bookkeeping, so the run replays from tick 0. Replaces the
    /// old "build a fresh runner" workaround.
    pub fn restart(&mut self) {
        restore_match_state(self.app.world_mut());
        self.tick_count = 0;
        self.inputs.clear();
        self.events.clear();
        self.events_truncated = false;
        self.init_ground_tracking();
    }

    /// Input applied on each tick, in order.
    pub fn inputs(&self) -> &[TickInput] {
        &self.inputs
    }

    /// Full recorded causal log for this run. Prefer
    /// [`Self::query_events`] for selective questions; this slice is
    /// for diagnosis/receipt plumbing.
    pub fn events(&self) -> &[CausalEvent] {
        &self.events
    }

    /// Selective, bounded query over the recorded log (TASK-178):
    /// filter by entity/kind/tick range, paginate by offset+limit.
    pub fn query_events(&self, query: &EventQuery) -> crate::observability::EventPage {
        query_event_log(&self.events, query)
    }

    /// Counters derived from this run's recorded log; reconciles
    /// with [`Self::query_events`] totals by construction.
    pub fn metrics(&self) -> RunMetrics {
        metrics_for(
            &self.events,
            &self.run_id,
            &self.scene_revision,
            self.tick_count,
            self.inputs.len() as u64,
            self.events_truncated,
        )
    }

    /// Spawn height (ground reference) of a controlled entity.
    pub fn ground_y(&self, entity: &str) -> Option<f32> {
        self.ground_y.get(entity).copied()
    }

    /// Stage-by-stage diagnosis of the jump attempt recorded at
    /// `tick` for `entity` (see [`crate::observability::diagnose_jump`]).
    pub fn diagnose_jump(&self, tick: u64, entity: &str) -> JumpDiagnosis {
        let ground_y = self.ground_y.get(entity).copied().unwrap_or(0.0);
        diagnose_jump_in(&self.events, tick, entity, ground_y)
    }

    /// Issue a validation receipt binding `outcome` to this run's
    /// artefact identity (scene revision + input-sequence hash +
    /// default tolerances + metrics snapshot) and, per TASK-197,
    /// to the executable artefact that ran and the runtime
    /// environment (stack version + protocol version).
    pub fn receipt(&self, outcome: ReceiptOutcome) -> ValidationReceipt {
        ValidationReceipt {
            run_id: self.run_id.clone(),
            scene_revision: self.scene_revision.clone(),
            inputs_hash: inputs_hash(&self.inputs),
            artefact_id: current_artefact_id(),
            runtime_version: RUNTIME_STACK_VERSION.to_string(),
            protocol_version: RUNTIME_PROTOCOL_VERSION,
            tick_dt_secs: self.tick_dt.as_secs_f32(),
            tolerances: ReceiptTolerances::default(),
            ticks_executed: self.tick_count,
            metrics: self.metrics(),
            outcome,
        }
    }

    /// Remove every presentation-only component (`Sprite`,
    /// `EditorSpriteAsset`) without consuming a simulation tick, so a
    /// replay can prove the simulation does not depend on presentation
    /// data. Gameplay systems never query these components; the runner
    /// itself has no render plugins at all.
    pub fn strip_presentation(&mut self) {
        self.app
            .world_mut()
            .run_system_once(
                |mut commands: Commands,
                 q: Query<Entity, Or<(With<Sprite>, With<EditorSpriteAsset>)>>| {
                    for entity in &q {
                        commands
                            .entity(entity)
                            .remove::<Sprite>()
                            .remove::<EditorSpriteAsset>();
                    }
                },
            )
            .expect("headless: strip-presentation system must run");
    }

    /// Snapshot simulation state (translation + patrol direction) of
    /// every named entity. Delegates to the shared
    /// [`gameplay_runtime::snapshot_scene`] (TASK-190) so every
    /// profile snapshots identically.
    pub fn snapshot(&self) -> SceneSnapshot {
        snapshot_scene(self.app.world())
    }

    /// Escape hatch for probes/assertions on the live world.
    pub fn world(&self) -> &World {
        self.app.world()
    }

    /// Escape hatch for probes/assertions on the live world.
    pub fn world_mut(&mut self) -> &mut World {
        self.app.world_mut()
    }
}

// TASK-190: the snapshot-compare unit tests moved with their
// implementation to `gameplay-runtime::runtime` (they now run under
// `cargo test -p gameplay-runtime`); this module keeps no duplicate.
