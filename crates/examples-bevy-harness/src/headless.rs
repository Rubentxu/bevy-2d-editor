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
//! - No offscreen rendering/PNG (TASK-179), no causal observability
//!   (TASK-178), no testing SDK (TASK-175).
//! - Determinism is scoped to this process/binary and these systems:
//!   no randomness, no wall-clock reads, fixed `App::update()` order.
//!   Query iteration order cannot affect the result because each
//!   entity's motion depends only on its own components and constants.

use bevy::ecs::system::RunSystemOnce;
use bevy::input::InputPlugin;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use editor_model::scene_asset::SceneAssetDocument;
use std::collections::BTreeMap;
use std::time::Duration;

use crate::components::{EditorSpriteAsset, EnemyDirection};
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

/// Headless runner: one real scene, the existing gameplay plugins, a
/// fixed-step manual clock and explicit per-tick inputs.
pub struct HeadlessRunner {
    app: App,
    tick_dt: Duration,
}

impl HeadlessRunner {
    /// Build with the default tick duration ([`DEFAULT_TICK_DT_SECS`]).
    pub fn new(assets_by_path: &BTreeMap<String, SceneAssetDocument>) -> Self {
        Self::with_tick_dt(assets_by_path, DEFAULT_TICK_DT_SECS)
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
        assert!(
            tick_dt_secs > 0.0,
            "tick duration must be positive, got {tick_dt_secs}"
        );
        let tick_dt = Duration::from_secs_f32(tick_dt_secs);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(InputPlugin);
        app.add_plugins((
            PlayerMovementPlugin,
            JumpPlugin,
            EnemyPatrolPlugin,
            PickupCollisionPlugin,
        ));
        *app.world_mut().resource_mut::<TimeUpdateStrategy>() =
            TimeUpdateStrategy::ManualDuration(tick_dt);
        // Warm-up on the still-empty world: establishes
        // Time<Real>::last_update with zero effective delta. Spawning
        // afterwards guarantees construction itself runs no gameplay
        // system over the scene (no patrol step, no pickup despawn).
        app.update();
        spawn_all_assets(app.world_mut(), assets_by_path);
        Self { app, tick_dt }
    }

    /// The fixed duration advanced by every tick.
    pub fn tick_dt(&self) -> Duration {
        self.tick_dt
    }

    /// Advance exactly one tick: apply `input` to `ButtonInput` and run
    /// one `App::update()` under the manual clock.
    pub fn tick(&mut self, input: TickInput) {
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
    }

    /// Advance one tick per entry of `inputs`, in order.
    pub fn run(&mut self, inputs: &[TickInput]) {
        for input in inputs {
            self.tick(*input);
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
        let a = snapshot(&[("Player", entity(60.0, None)), ("Enemy", entity(30.0, Some(1.0)))]);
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
