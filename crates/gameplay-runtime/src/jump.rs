//! Jump system (moved from the harness, TASK-190).
//!
//! When the user presses `KeyCode::Space`, every entity carrying
//! [`PlayerController`](crate::components::PlayerController)
//! translates along the y axis by `jump_force * JUMP_FRAME_DT`.
//! This is a witness impulse, not a physics simulator — there is no
//! gravity, no ground check, no variable jump height.
//!
//! ## Edge detection
//!
//! Bevy's `keyboard_input_system` runs in `PreUpdate` and calls
//! `ButtonInput::clear()`, which zeroes `just_pressed`/`just_released`
//! *before* `Update` runs our system. If a driver sets the press
//! directly via `ButtonInput::press()` (no `KeyboardInput` message
//! event), `just_pressed` is wiped before we can read it. To make
//! this robust without depending on `KeyboardInput` event plumbing,
//! we track the previous frame's pressed-state in [`JumpState`] and
//! detect the rising edge via `pressed()` + memory.
//!
//! ## TASK-190 `enabled` gate
//!
//! [`JumpState::enabled`] defaults to `true`. The shared bundle
//! ([`crate::runtime::add_gameplay_plugins`]) sets it from its
//! `jump_enabled` option, which is how a deliberate-failure run
//! (input applied, no impulse) is produced without forking the
//! plugin set per profile — the TASK-178 stage-diagnosis device,
//! preserved through the move.

// TASK-392: `JUMP_FRAME_DT`/`JumpState` data stay pure; the plugin
// and system are `bevy2d` execution.
#[cfg(feature = "bevy2d")]
use bevy::prelude::*;

#[cfg(feature = "bevy2d")]
use crate::components::PlayerController;

/// Fixed per-frame impulse duration. Matches the controlled-clock
/// tick ([`crate::runtime::DEFAULT_TICK_DT_SECS`]).
pub const JUMP_FRAME_DT: f32 = 0.1;

/// Resource that tracks whether `KeyCode::Space` was pressed on the
/// previous frame, plus the bundle's `jump_enabled` gate.
#[cfg_attr(feature = "bevy2d", derive(Resource))]
pub struct JumpState {
    pub space_was_pressed: bool,
    /// When `false`, `jump_system` applies no impulse (edge memory is
    /// still tracked). Defaults to `true`.
    pub enabled: bool,
}

impl Default for JumpState {
    fn default() -> Self {
        Self {
            space_was_pressed: false,
            enabled: true,
        }
    }
}

/// Bevy plugin that wires `jump_system` into the `Update` schedule.
#[cfg(feature = "bevy2d")]
pub struct JumpPlugin;

#[cfg(feature = "bevy2d")]
impl Plugin for JumpPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<JumpState>();
        app.add_systems(Update, jump_system);
    }
}

/// Applies an upward impulse to every entity carrying
/// `PlayerController` when `KeyCode::Space` transitions from released
/// to pressed (and the [`JumpState::enabled`] gate is on):
///
/// ```text
/// player.translation.y += ctrl.jump_force * JUMP_FRAME_DT
/// ```
#[cfg(feature = "bevy2d")]
pub fn jump_system(
    input: Res<ButtonInput<KeyCode>>,
    mut jump_state: ResMut<JumpState>,
    mut q: Query<(&mut Transform, &PlayerController)>,
) {
    let pressed_now = input.pressed(KeyCode::Space);
    if jump_state.enabled && pressed_now && !jump_state.space_was_pressed {
        for (mut t, ctrl) in &mut q {
            t.translation.y += ctrl.jump_force * JUMP_FRAME_DT;
        }
    }
    jump_state.space_was_pressed = pressed_now;
}
