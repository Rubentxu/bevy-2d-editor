//! Pickup collision system (moved verbatim from the harness, TASK-190).
//!
//! Despawns any entity carrying the
//! [`Pickup`](crate::components::Pickup) marker when the player
//! overlaps it within a fixed hitbox.

// TASK-392: the hitbox constant stays pure; plugin/system are
// `bevy2d` execution.
#[cfg(feature = "bevy2d")]
use bevy::prelude::*;

#[cfg(feature = "bevy2d")]
use crate::components::{Pickup, PlayerController};

/// Bevy plugin that wires `pickup_collision_system` into the `Update`
/// schedule.
#[cfg(feature = "bevy2d")]
pub struct PickupCollisionPlugin;

#[cfg(feature = "bevy2d")]
impl Plugin for PickupCollisionPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, pickup_collision_system);
    }
}

/// Hitbox half-extent (px). The sample's sprites are 32×32, so 16 px
/// covers the central half. Generous for testing, narrow enough for
/// precision in normal play.
pub const PICKUP_HITBOX_HALF: f32 = 16.0;

/// Despawns every `Pickup` entity within `PICKUP_HITBOX_HALF` of the
/// player in both axes.
///
/// The system tolerates zero or multiple players (uses `single()`,
/// which returns Err if the query doesn't match exactly one). The
/// sample declares exactly one Player entity, so this is the natural
/// shape. If the count diverges, the system is a no-op.
#[cfg(feature = "bevy2d")]
pub fn pickup_collision_system(
    mut commands: Commands,
    q_player: Query<&Transform, With<PlayerController>>,
    q_pickups: Query<(Entity, &Transform), With<Pickup>>,
) {
    let Ok(player_t) = q_player.single() else {
        return;
    };
    let px = player_t.translation.x;
    let py = player_t.translation.y;
    for (pickup_e, pickup_t) in &q_pickups {
        let dx = (px - pickup_t.translation.x).abs();
        let dy = (py - pickup_t.translation.y).abs();
        if dx < PICKUP_HITBOX_HALF && dy < PICKUP_HITBOX_HALF {
            commands.entity(pickup_e).despawn();
        }
    }
}
