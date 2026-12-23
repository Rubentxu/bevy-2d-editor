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
//! - Covers only the gameplay the Rust harness already executes
//!   (player movement, jump impulse, enemy patrol, pickup despawn).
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
use bevy::input::InputPlugin;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use editor_model::scene_asset::SceneAssetDocument;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::components::{EditorSpriteAsset, EnemyDirection, EnemyPatrol, Pickup, PlayerController};
use crate::observability::{
    CausalEvent, EventKind, EventQuery, JumpDiagnosis, MAX_RECORDED_EVENTS, ReceiptOutcome,
    ReceiptTolerances, RunMetrics, ValidationReceipt, diagnose_jump as diagnose_jump_in,
    inputs_hash, metrics_for, query_event_log, scene_revision as scene_revision_of,
};
use crate::{
    EnemyPatrolPlugin, JumpPlugin, PickupCollisionPlugin, PlayerMovementPlugin, spawn_all_assets,
};

/// Fixed simulation step for every tick: 0.1 s, matching the harness
/// integration tests and `jump::JUMP_FRAME_DT`.
pub const DEFAULT_TICK_DT_SECS: f32 = 0.1;

/// Position tolerance for comparing two replays of the same inputs.
/// See the module docs for the rationale.
pub const POSITION_TOLERANCE: f32 = 1e-4;

/// Tolerance for assertions against hand-computed analytic positions
/// (existing harness-test convention). See the module docs.
pub const ANALYTIC_TOLERANCE: f32 = 0.5;

/// Keys held during one tick. `true` means the key is pressed for the
/// whole tick; the runner releases every key not listed, so each tick
/// is fully described by its `TickInput`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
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
#[derive(Debug, Clone, PartialEq)]
pub struct EntitySnapshot {
    pub translation: [f32; 3],
    /// `Some(dir)` for patrolling enemies, `None` otherwise.
    pub enemy_direction: Option<f32>,
}

/// Simulation state of every named entity, keyed by `Name`. Absence of
/// a name (e.g. a despawned `Pickup`) is itself compared state.
#[derive(Debug, Clone, Default, PartialEq)]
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
    /// Register `JumpPlugin`. Disabling it lets a test provoke a
    /// failed jump (input applied, no impulse) without touching
    /// production systems — TASK-178 stage diagnosis.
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
        app.add_plugins(MinimalPlugins);
        app.add_plugins(InputPlugin);
        app.add_plugins(PlayerMovementPlugin);
        if options.jump_enabled {
            app.add_plugins(JumpPlugin);
        }
        app.add_plugins((EnemyPatrolPlugin, PickupCollisionPlugin));
        *app.world_mut().resource_mut::<TimeUpdateStrategy>() =
            TimeUpdateStrategy::ManualDuration(tick_dt);
        // Warm-up on the still-empty world: establishes
        // Time<Real>::last_update with zero effective delta. Spawning
        // afterwards guarantees construction itself runs no gameplay
        // system over the scene (no patrol step, no pickup despawn).
        app.update();
        spawn_all_assets(app.world_mut(), assets_by_path);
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
        // Spawn heights define groundedness for transition events.
        let initial = runner.snapshot();
        for name in runner.role_names().0 {
            if let Some(snapshot) = initial.entities.get(&name) {
                runner
                    .ground_y
                    .insert(name.clone(), snapshot.translation[1]);
                runner.airborne.insert(name, false);
            }
        }
        runner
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
        {
            let mut keys = self.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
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
        *self.app.world_mut().resource_mut::<TimeUpdateStrategy>() =
            TimeUpdateStrategy::ManualDuration(self.tick_dt);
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
    /// default tolerances + metrics snapshot).
    pub fn receipt(&self, outcome: ReceiptOutcome) -> ValidationReceipt {
        ValidationReceipt {
            run_id: self.run_id.clone(),
            scene_revision: self.scene_revision.clone(),
            inputs_hash: inputs_hash(&self.inputs),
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
    /// every named entity.
    pub fn snapshot(&self) -> SceneSnapshot {
        let world = self.app.world();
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

    /// Escape hatch for probes/assertions on the live world.
    pub fn world(&self) -> &World {
        self.app.world()
    }

    /// Escape hatch for probes/assertions on the live world.
    pub fn world_mut(&mut self) -> &mut World {
        self.app.world_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(x: f32, dir: Option<f32>) -> EntitySnapshot {
        EntitySnapshot {
            translation: [x, 0.0, 0.0],
            enemy_direction: dir,
        }
    }

    fn snapshot(pairs: &[(&str, EntitySnapshot)]) -> SceneSnapshot {
        SceneSnapshot {
            entities: pairs
                .iter()
                .map(|(name, e)| (name.to_string(), e.clone()))
                .collect(),
        }
    }

    #[test]
    fn compare_identical_snapshots_passes() {
        let a = snapshot(&[
            ("Player", entity(60.0, None)),
            ("Enemy", entity(30.0, Some(1.0))),
        ]);
        let b = a.clone();
        assert!(a.compare(&b, POSITION_TOLERANCE).is_ok());
    }

    #[test]
    fn compare_within_tolerance_passes_and_beyond_fails() {
        let a = snapshot(&[("Player", entity(60.0, None))]);
        let near = snapshot(&[("Player", entity(60.0 + POSITION_TOLERANCE / 2.0, None))]);
        assert!(a.compare(&near, POSITION_TOLERANCE).is_ok());

        let far = snapshot(&[("Player", entity(61.0, None))]);
        let err = a.compare(&far, POSITION_TOLERANCE).unwrap_err();
        assert!(err.contains("Player"), "error names the entity: {err}");
    }

    #[test]
    fn compare_detects_missing_entity() {
        // E.g. a Pickup despawned in one replay but alive in the other.
        let a = snapshot(&[("Player", entity(0.0, None)), ("Pickup", entity(0.0, None))]);
        let b = snapshot(&[("Player", entity(0.0, None))]);
        assert!(a.compare(&b, POSITION_TOLERANCE).is_err());
        assert!(b.compare(&a, POSITION_TOLERANCE).is_err());
    }

    #[test]
    fn compare_detects_direction_mismatch() {
        let a = snapshot(&[("Enemy", entity(150.0, Some(1.0)))]);
        let b = snapshot(&[("Enemy", entity(150.0, Some(-1.0)))]);
        assert!(a.compare(&b, POSITION_TOLERANCE).is_err());
    }
}
