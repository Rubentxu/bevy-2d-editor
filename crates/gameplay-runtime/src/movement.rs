//! Player movement system (moved verbatim from the harness, TASK-190).
//!
//! When the user presses the arrow keys, every entity carrying
//! [`PlayerController`](crate::components::PlayerController)
//! translates along the x axis at the speed declared by the
//! component (round-tripped from the editor-authored
//! `game.PlayerController` schema). This is the production gameplay
//! system the preview, headless and export profiles all run; profiles
//! differ only in how they register it (see
//! [`crate::runtime::add_gameplay_plugins`]).

use bevy::prelude::*;

use crate::components::PlayerController;

/// Bevy plugin that wires `player_movement_system` into the `Update`
/// schedule.
pub struct PlayerMovementPlugin;

impl Plugin for PlayerMovementPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, player_movement_system);
    }
}

/// Moves every entity carrying `PlayerController` along the x axis at
/// the speed declared by the component. Reads `ButtonInput<KeyCode>`
/// for `ArrowLeft` and `ArrowRight`; if neither is pressed, the system
/// is a no-op.
pub fn player_movement_system(
    time: Res<Time>,
    input: Res<ButtonInput<KeyCode>>,
    mut q: Query<(&mut Transform, &PlayerController)>,
) {
    let mut dir = 0.0;
    if input.pressed(KeyCode::ArrowRight) {
        dir += 1.0;
    }
    if input.pressed(KeyCode::ArrowLeft) {
        dir -= 1.0;
    }
    if dir == 0.0 {
        return;
    }
    let dt = time.delta_secs();
    for (mut t, ctrl) in &mut q {
        t.translation.x += dir * ctrl.speed * dt;
    }
}
