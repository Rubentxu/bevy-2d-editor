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
/// `origin ± patrol_range` boundaries, where `origin` is
/// [`EnemyOrigin`] when seeded. Spawn paths that do not seed an
/// origin (the editor preview spawners) get one inserted from the
/// current position on the first run — no gameplay tick runs
/// before the first Play update, so that position is the spawn
/// position.
///
/// TASK-611: under the shared step ([`crate::runtime::WorldStepClock`])
/// the patrol advances in whole declared physics ticks —
/// `ticks_this_run` times at `tick_dt` — so the position at any
/// simulated instant is the same tick sequence whatever the draw
/// subdivision. Registrations without the step clock (bare
/// [`EnemyPatrolPlugin`]) keep the legacy single step of the
/// run's own delta.
///
/// TASK-636 (SIM-08): the reflection is versioned like the tick
/// itself. The historical 0.1 s version keeps the TASK-611
/// per-tick sequence verbatim (direction flips before the move,
/// overshoot of up to one tick at the turn included) so
/// historical replays reproduce exactly. Every other declared
/// tick — the current 60 Hz version included — reflects the
/// crossing tick's remainder: the position never leaves
/// `origin ± patrol_range` and the travelled distance is
/// conserved at the turn (the excess travels back inside the
/// same tick). Bare registrations step by the run's own delta
/// and take the conserving reflection unless that delta is the
/// historical 0.1 s step.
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
    let historical = crate::collision::is_historical_tick_dt(step_dt);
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
        if historical {
            // TASK-611 per-tick sequence, preserved verbatim for
            // the historical rules version (TASK-636 AC3).
            for _ in 0..steps {
                if t.translation.x >= origin_x + ctrl.patrol_range {
                    dir.0 = -1.0;
                } else if t.translation.x <= origin_x - ctrl.patrol_range {
                    dir.0 = 1.0;
                }
                t.translation.x += dir.0 * ctrl.speed * step_dt;
            }
        } else {
            // TASK-636: reflect the crossing tick's remainder
            // inside the same tick — position stays within
            // `origin ± patrol_range` and the travelled distance
            // is conserved at the turn. A step longer than the
            // lane bounces repeatedly (bounded loop; every exit
            // lands inside the lane except an approach from a
            // spawn outside it).
            let lo = origin_x - ctrl.patrol_range;
            let hi = origin_x + ctrl.patrol_range;
            for _ in 0..steps {
                if ctrl.patrol_range <= 0.0 {
                    t.translation.x = origin_x;
                    continue;
                }
                let mut travel = dir.0 * ctrl.speed * step_dt;
                if travel == 0.0 {
                    // A zero-length step (bare registration on a
                    // zero-delta frame) must not move or turn the
                    // patrol, even from outside the lane.
                    continue;
                }
                for _ in 0..1024 {
                    let candidate = t.translation.x + travel;
                    if candidate > hi && travel < 0.0 && t.translation.x >= hi {
                        // Spawned beyond the bound but already
                        // heading back inside: approach without
                        // reflecting.
                        t.translation.x = candidate;
                        break;
                    } else if candidate < lo && travel > 0.0 && t.translation.x <= lo {
                        t.translation.x = candidate;
                        break;
                    } else if candidate > hi {
                        let excess = candidate - hi;
                        dir.0 = if travel < 0.0 { 1.0 } else { -1.0 };
                        if excess <= hi - lo {
                            // Single bounce: the reflected
                            // position already consumed the
                            // whole tick travel.
                            t.translation.x = hi - excess;
                            break;
                        }
                        // Longer than the lane: consume up to
                        // the bound and bounce the remainder.
                        t.translation.x = hi;
                        travel = -excess;
                    } else if candidate < lo {
                        let excess = lo - candidate;
                        dir.0 = if travel < 0.0 { 1.0 } else { -1.0 };
                        if excess <= hi - lo {
                            t.translation.x = lo + excess;
                            break;
                        }
                        t.translation.x = lo;
                        travel = excess;
                    } else {
                        t.translation.x = candidate;
                        break;
                    }
                }
            }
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

    fn patrol_app_tick(tick_dt: Duration, speed: f32, range: f32) -> (App, Entity) {
        let mut app = App::new();
        add_manual_update_stack(&mut app, tick_dt, true);
        app.update(); // warm-up on the empty world
        let enemy = app
            .world_mut()
            .spawn((
                Name::new("Enemy"),
                Transform::from_translation(Vec3::ZERO),
                EnemyPatrol {
                    speed,
                    patrol_range: range,
                },
                EnemyDirection(1.0),
                EnemyOrigin(0.0),
            ))
            .id();
        (app, enemy)
    }

    /// Analytic triangle-wave position for a patrol starting at the
    /// origin heading right: travelled distance folded into
    /// `[-range, range]`.
    fn folded_position(distance: f32, range: f32) -> f32 {
        let period = 4.0 * range;
        let phase = distance.rem_euclid(period);
        if phase <= range {
            phase
        } else if phase <= 3.0 * range {
            2.0 * range - phase
        } else {
            phase - period
        }
    }

    /// TASK-636 (AC1, red before the fix): at the 60 Hz rules
    /// version a range-100 patrol must never leave
    /// `origin ± range` and must conserve the travelled distance
    /// at the turn (the excess of the crossing tick reflects back
    /// instead of overshooting one whole step).
    #[test]
    fn patrol_range_100_at_60hz_stays_in_bounds_and_conserves_distance() {
        let tick = Duration::from_secs_f32(1.0 / 60.0);
        let (mut app, enemy) = patrol_app_tick(tick, 70.0, 100.0);
        let mut max_abs = 0.0f32;
        let mut samples = Vec::new();
        for step in 1..=600usize {
            run(&mut app, 1.0 / 60.0, 1);
            let x = enemy_x(&app, enemy);
            max_abs = max_abs.max(x.abs());
            if [1usize, 85, 86, 100, 171, 172, 257, 600].contains(&step) {
                samples.push((step, x));
            }
        }
        assert!(
            max_abs <= 100.0 + 1e-4,
            "60 Hz patrol left its bounds: max |x| = {max_abs}"
        );
        for (step, x) in samples {
            let expected = folded_position(70.0 * step as f32 / 60.0, 100.0);
            assert!(
                (x - expected).abs() < 1e-3,
                "step {step}: x={x} vs distance-conserving fold {expected}"
            );
        }
    }

    /// TASK-636 (AC3 guard): the historical 10 Hz tick sequence
    /// is preserved verbatim (reflect-then-move, overshoot of one
    /// tick included) so historical replays reproduce exactly.
    #[test]
    fn patrol_historical_10hz_sequence_is_unchanged() {
        let (mut app, enemy) =
            patrol_app_tick(Duration::from_secs_f32(DEFAULT_TICK_DT_SECS), 70.0, 100.0);
        run(&mut app, DEFAULT_TICK_DT_SECS, 15);
        assert!(
            (enemy_x(&app, enemy) - 105.0).abs() < 1e-3,
            "historical tick 15 overshoots to 105, got {}",
            enemy_x(&app, enemy)
        );
        run(&mut app, DEFAULT_TICK_DT_SECS, 1);
        assert!(
            (enemy_x(&app, enemy) - 98.0).abs() < 1e-3,
            "historical tick 16 reflects then moves to 98, got {}",
            enemy_x(&app, enemy)
        );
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
