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
//! detect the rising edge via `pressed()` + memory. TASK-576 adds
//! the `just_pressed` latch to the same gated pulse so a sub-frame
//! tap (press + release between polls, `pressed()` already false)
//! still yields exactly one impulse.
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
use crate::components::{MovementOwner, PlayerController};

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
    mut input: ResMut<ButtonInput<KeyCode>>,
    mut jump_state: ResMut<JumpState>,
    mut q: Query<(&mut Transform, &PlayerController, Option<&MovementOwner>)>,
) {
    let pressed_now = input.pressed(KeyCode::Space);
    // TASK-576: a sub-frame tap (press + release between polls) leaves
    // `pressed()` false but latches `just_pressed` (real keyboard
    // events are processed after `ButtonInput::clear()` in PreUpdate,
    // so the latch survives to Update; direct `press()` drivers are
    // covered by the level edge below). The previous-frame memory
    // gates both signals, so a held key still yields exactly one
    // impulse per pulse at any render rate. A tap latch is consumed
    // (`clear_just_pressed`) so it cannot re-fire in apps whose
    // schedule never clears it; production schedules clear it in
    // PreUpdate anyway, making the consumption a no-op there.
    let just_pressed = input.just_pressed(KeyCode::Space);
    let pulse = !jump_state.space_was_pressed && (pressed_now || just_pressed);
    if just_pressed && !pressed_now {
        input.clear_just_pressed(KeyCode::Space);
    }
    if jump_state.enabled && pulse {
        for (mut t, ctrl, owner) in &mut q {
            // Single movement owner (TASK-576): logic-owned actors
            // jump through their velocity route, never twice.
            if owner == Some(&MovementOwner::Logic) {
                continue;
            }
            t.translation.y += ctrl.jump_force * JUMP_FRAME_DT;
        }
    }
    jump_state.space_was_pressed = pressed_now;
}

// TASK-576 characterization: one impulse per pulse, including a
// sub-frame tap (press + release between two polls). The held-key
// path must keep the legacy single-impulse semantics.
#[cfg(all(test, feature = "bevy2d"))]
mod tests {
    use super::*;
    use bevy::prelude::{App, MinimalPlugins, Transform, Vec3};

    fn jump_app() -> (App, bevy::prelude::Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.world_mut()
            .insert_resource(ButtonInput::<KeyCode>::default());
        app.init_resource::<JumpState>();
        app.add_systems(Update, jump_system);
        let player = app
            .world_mut()
            .spawn((
                Transform::from_translation(Vec3::ZERO),
                crate::components::PlayerController {
                    speed: 200.0,
                    jump_force: 400.0,
                },
            ))
            .id();
        (app, player)
    }

    fn y(app: &App, player: bevy::prelude::Entity) -> f32 {
        app.world().get::<Transform>(player).unwrap().translation.y
    }

    #[test]
    fn sub_frame_tap_yields_exactly_one_impulse() {
        let (mut app, player) = jump_app();
        // Press and release within the same frame (before any poll):
        // `pressed()` is false at poll time, so only the latched
        // just-pressed edge can carry this pulse.
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::Space);
            keys.release(KeyCode::Space);
        }
        app.update();
        assert_eq!(
            y(&app, player),
            400.0 * JUMP_FRAME_DT,
            "sub-frame tap applies exactly one impulse"
        );
        // No phantom repeat on the next frame.
        app.update();
        assert_eq!(y(&app, player), 400.0 * JUMP_FRAME_DT);
    }

    #[test]
    fn held_space_yields_one_impulse_until_released_and_repressed() {
        let (mut app, player) = jump_app();
        let set = |app: &mut App, pressed: bool| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            if pressed {
                keys.press(KeyCode::Space);
            } else {
                keys.release(KeyCode::Space);
            }
        };
        set(&mut app, true);
        app.update();
        app.update();
        app.update();
        assert_eq!(
            y(&app, player),
            400.0 * JUMP_FRAME_DT,
            "holding Space is one pulse: one impulse (legacy)"
        );
        set(&mut app, false);
        app.update();
        set(&mut app, true);
        app.update();
        assert_eq!(
            y(&app, player),
            2.0 * 400.0 * JUMP_FRAME_DT,
            "release + re-press is a second pulse"
        );
    }
}
