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
pub fn enemy_patrol_system(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(
        Entity,
        &mut Transform,
        &EnemyPatrol,
        &mut EnemyDirection,
        Option<&EnemyOrigin>,
    )>,
) {
    let dt = time.delta_secs();
    for (entity, mut t, ctrl, mut dir, origin) in &mut q {
        let origin_x = match origin {
            Some(origin) => origin.0,
            None => {
                commands.entity(entity).insert(EnemyOrigin(t.translation.x));
                t.translation.x
            }
        };
        if t.translation.x >= origin_x + ctrl.patrol_range {
            dir.0 = -1.0;
        } else if t.translation.x <= origin_x - ctrl.patrol_range {
            dir.0 = 1.0;
        }
        t.translation.x += dir.0 * ctrl.speed * dt;
    }
}
