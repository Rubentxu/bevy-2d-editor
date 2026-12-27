//! Shared simulation construction: plugin set, controlled clock,
//! per-tick inputs and snapshots (TASK-190).
//!
//! This module is the single definition every profile consumes:
//!
//! - **Plugin set** — [`add_gameplay_plugins`] /
//!   [`SharedGameplayPlugin`] register exactly the production gameplay
//!   systems (player movement, jump, enemy patrol, pickup collision,
//!   match outcome — TASK-203).
//!   The editor preview registers the same four systems through
//!   `editor_bevy::preview_runtime::add_preview_gameplay_systems`,
//!   adding only its own ordering/gating policy (Play mode only,
//!   after the preview velocity integrator, before frame-end
//!   events) — the systems themselves are never redefined.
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
#[cfg(feature = "bevy2d")]
use std::time::Duration;

// TASK-392: the snapshot/input/clock types above the execution
// section are pure interpretation data; everything naming a Bevy
// `App`/`World`/system below the import block is `bevy2d`-gated
// execution. Default features keep the full runtime unchanged.
#[cfg(feature = "bevy2d")]
use bevy::input::InputPlugin;
#[cfg(feature = "bevy2d")]
use bevy::prelude::*;
#[cfg(feature = "bevy2d")]
use bevy::time::TimeUpdateStrategy;

#[cfg(feature = "bevy2d")]
use crate::collision::{pickup_burst_system, pickup_collision_system};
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

/// Initialize the resources the gameplay systems need (`JumpState`,
/// `MatchState`). Split from system registration so the editor
/// preview can gate and order the systems itself while still
/// consuming this crate's resource setup (TASK-190).
#[cfg(feature = "bevy2d")]
pub fn init_gameplay_resources(app: &mut App) {
    app.init_resource::<JumpState>();
    app.init_resource::<MovementClock>();
    app.init_resource::<PlatformClock>();
    app.init_resource::<MatchState>();
    // Lab observable state (TASK-229): inert until Lab behaviours
    // are spawned, so pre-existing profiles are unaffected.
    app.init_resource::<LabState>();
}

/// Register the production gameplay systems in `Update`: player
/// movement, jump, enemy patrol, pickup collision (canonical tuple,
/// unchanged since TASK-190), then the match-outcome system
/// (TASK-203) explicitly ordered after all four so overlaps see
/// post-move positions and the score sees this tick's pickup
/// despawns flushed (see [`crate::match_state`]). Profiles that
/// need their own schedule policy (the preview) register the same
/// system functions with ordering/gating instead of calling this.
#[cfg(feature = "bevy2d")]
pub fn add_gameplay_systems(app: &mut App) {
    // TASK-578 fixed order (AC2): legacy movement/jump (profile
    // actors skipped) → platform integrator (input edge → launch →
    // 1/60 sub-steps → swept landing) → patrol/lab → pickup
    // collection sees post-landing positions → match outcome last.
    app.add_systems(
        Update,
        (
            player_movement_system,
            jump_system,
            platform_profile_system,
            enemy_patrol_system,
            pickup_collision_system,
            // TASK-569: pickup burst fragments (spawned by the
            // collision system above, advanced here; unnamed, so
            // snapshots/replay hashes never see them).
            pickup_burst_system.after(pickup_collision_system),
        ),
    );
    // Lab chain (TASK-229): after movement/jump/patrol (sensors see
    // post-move positions), before pickup collision and match
    // outcome (carried/granted state is visible the same tick).
    // Inert when no Lab behaviour is spawned.
    app.add_systems(
        Update,
        (
            lab_tick_system,
            lab_platform_system,
            lab_carry_system,
            lab_mover_system,
            lab_projectile_system,
            lab_sensing_system,
        )
            .chain()
            .after(player_movement_system)
            .after(jump_system)
            .after(platform_profile_system)
            .after(enemy_patrol_system)
            .before(pickup_collision_system),
    );
    app.add_systems(
        Update,
        match_outcome_system
            .after(player_movement_system)
            .after(jump_system)
            .after(platform_profile_system)
            .after(enemy_patrol_system)
            .after(pickup_collision_system)
            .after(lab_sensing_system),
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
}

// TASK-392: these unit tests drive execution helpers
// (`snapshot_scene`, `apply_tick_input`, marker insertion), so
// they run under the default `bevy2d` profile.
#[cfg(all(test, feature = "bevy2d"))]
mod tests {
    use super::*;
    use crate::components::{
        EnemyPatrol, Pickup, PlayerController, insert_missing_gameplay_markers,
    };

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
}
