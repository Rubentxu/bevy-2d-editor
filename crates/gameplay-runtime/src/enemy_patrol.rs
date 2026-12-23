//! Enemy patrol system (moved verbatim from the harness, TASK-190).
//!
//! Every entity carrying
//! [`EnemyPatrol`](crate::components::EnemyPatrol) oscillates between
//! `-patrol_range` and `+patrol_range` along the x axis at the speed
//! declared by the component, reflecting at the boundaries. The
//! per-entity direction lives in
//! [`EnemyDirection`](crate::components::EnemyDirection), seeded by
//! the shared world construction
//! ([`crate::components::GameplayComponents`]).

use bevy::prelude::*;

use crate::components::{EnemyDirection, EnemyPatrol};

/// Bevy plugin that wires `enemy_patrol_system` into the `Update`
/// schedule.
pub struct EnemyPatrolPlugin;

impl Plugin for EnemyPatrolPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, enemy_patrol_system);
    }
}

/// Moves every entity carrying `EnemyPatrol` along the x axis at the
/// speed declared by the component. Reflects at the `±patrol_range`
/// boundaries (direction flips before the move, so the position never
/// overshoots beyond one tick).
pub fn enemy_patrol_system(
    time: Res<Time>,
    mut q: Query<(&mut Transform, &EnemyPatrol, &mut EnemyDirection)>,
) {
    let dt = time.delta_secs();
    for (mut t, ctrl, mut dir) in &mut q {
        if t.translation.x >= ctrl.patrol_range {
            dir.0 = -1.0;
        } else if t.translation.x <= -ctrl.patrol_range {
            dir.0 = 1.0;
        }
        t.translation.x += dir.0 * ctrl.speed * dt;
    }
}
