//! Enemy patrol system (moved verbatim from the harness, TASK-190;
//! spawn-relative bounds, TASK-203).
//!
//! Every entity carrying
//! [`EnemyPatrol`](crate::components::EnemyPatrol) oscillates between
//! `origin - patrol_range` and `origin + patrol_range` along the x
//! axis at the speed declared by the component, reflecting at the
//! boundaries, where `origin` is the entity's spawn x
//! ([`EnemyOrigin`](crate::components::EnemyOrigin), seeded at
//! construction by the shared spawn paths /
//! [`crate::components::insert_missing_gameplay_markers`]).
//! Before TASK-203 the bounds were absolute `±patrol_range` from the
//! world origin, so an enemy spawned at x=-240 with range 240 swept
//! the whole level instead of its own lane (DEFECTS.md D6). The
//! per-entity direction lives in
//! [`EnemyDirection`](crate::components::EnemyDirection), seeded by
//! the shared world construction
//! ([`crate::components::GameplayComponents`]).

use bevy::prelude::*;

use crate::components::{EnemyDirection, EnemyOrigin, EnemyPatrol};
use crate::runtime::WorldStepClock;

/// Bevy plugin that wires `enemy_patrol_system` into the `Update`
/// schedule.
pub struct EnemyPatrolPlugin;

impl Plugin for EnemyPatrolPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, enemy_patrol_system);
    }
}

/// Moves every entity carrying `EnemyPatrol` along the x axis at the
/// speed declared by the component. Reflects at the
/// `origin ± patrol_range` boundaries (direction flips before the
/// move, so the position never overshoots beyond one tick), where
/// `origin` is [`EnemyOrigin`] when seeded. Spawn paths that do not
/// seed an origin (the editor preview spawners) get one inserted
/// from the current position on the first run — no gameplay tick
/// runs before the first Play update, so that position is the
/// spawn position.
///
/// TASK-611: under the shared step ([`crate::runtime::WorldStepClock`])
/// the patrol advances in whole declared physics ticks — the
/// per-tick reflect-then-move sequence above repeated
/// `ticks_this_run` times at `tick_dt` — so the position at any
/// simulated instant is the historical tick sequence whatever
/// the draw subdivision. Registrations without the step clock
/// (bare [`EnemyPatrolPlugin`]) keep the legacy single step of
/// the run's own delta.
pub fn enemy_patrol_system(
    mut commands: Commands,
    time: Res<Time>,
    clock: Option<Res<WorldStepClock>>,
    mut q: Query<(
        Entity,
        &mut Transform,
        &EnemyPatrol,
        &mut EnemyDirection,
        Option<&EnemyOrigin>,
    )>,
) {
    let (steps, step_dt) = match clock.as_deref() {
        Some(clock) if clock.ticks_this_run() > 0 => (clock.ticks_this_run(), clock.tick_dt()),
        _ => (1, time.delta_secs()),
    };
    for (entity, mut t, ctrl, mut dir, origin) in &mut q {
        // Resolve the origin once per entity, before its first
        // step: deferred inserts stay invisible for the rest of
        // this run, and later steps must reflect around the
        // spawn x, not around a mid-run position.
        let origin_x = match origin {
            Some(origin) => origin.0,
            None => {
                commands.entity(entity).insert(EnemyOrigin(t.translation.x));
                t.translation.x
            }
        };
        for _ in 0..steps {
            if t.translation.x >= origin_x + ctrl.patrol_range {
                dir.0 = -1.0;
            } else if t.translation.x <= origin_x - ctrl.patrol_range {
                dir.0 = 1.0;
            }
            t.translation.x += dir.0 * ctrl.speed * step_dt;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::EnemyOrigin;
    use crate::runtime::{DEFAULT_TICK_DT_SECS, add_manual_update_stack, set_manual_clock};
    use std::time::Duration;

    fn patrol_app() -> (App, Entity) {
        let mut app = App::new();
        add_manual_update_stack(
            &mut app,
            Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
            true,
        );
        app.update(); // warm-up on the empty world
        let enemy = app
            .world_mut()
            .spawn((
                Name::new("Enemy"),
                Transform::from_translation(Vec3::ZERO),
                EnemyPatrol {
                    speed: 70.0,
                    patrol_range: 150.0,
                },
                EnemyDirection(1.0),
                EnemyOrigin(0.0),
            ))
            .id();
        (app, enemy)
    }

    fn run(app: &mut App, frame_dt: f32, frames: usize) {
        for _ in 0..frames {
            set_manual_clock(app.world_mut(), Duration::from_secs_f32(frame_dt));
            app.update();
        }
    }

    fn enemy_x(app: &App, enemy: Entity) -> f32 {
        app.world().get::<Transform>(enemy).unwrap().translation.x
    }

    /// TASK-611 (AC2): the same physical script (3.0 s of patrol,
    /// no inputs) sampled at draw subdivisions of 0.1 s and 1/60 s
    /// must land on the same position at the same physical instant.
    /// Before the shared world-step clock, the patrol integrated
    /// the raw per-frame delta and reflected at frame granularity,
    /// so the end position depended on the draw frequency.
    #[test]
    fn patrol_position_at_same_instant_is_draw_frequency_independent() {
        let (mut coarse, e1) = patrol_app();
        run(&mut coarse, DEFAULT_TICK_DT_SECS, 30);
        let (mut fine, e2) = patrol_app();
        run(&mut fine, 1.0 / 60.0, 180);
        let x1 = enemy_x(&coarse, e1);
        let x2 = enemy_x(&fine, e2);
        assert!(
            (x1 - x2).abs() < 1e-3,
            "t=3.0s at 10 Hz ticks x={x1} vs 60 Hz draws x={x2}"
        );
    }
}
