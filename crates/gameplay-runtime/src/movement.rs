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
//!
//! ## TASK-576: fixed step, shared input, single owner
//!
//! - **Fixed step** — the system consumes elapsed time through the
//!   [`MovementClock`] accumulator at [`MOVEMENT_FIXED_DT_SECS`]
//!   (1/60 s) instead of the raw per-frame delta, so the distance
//!   travelled depends on simulated time, never on the render rate.
//!   The legacy tick ([`crate::runtime::DEFAULT_TICK_DT_SECS`], 0.1 s)
//!   is exactly six fixed steps, so headless/export totals are
//!   unchanged. Apps that register this system without the clock
//!   resource fall back to the legacy variable delta.
//! - **Shared action input** — directions come from the same
//!   `ButtonInput<KeyCode>` resource every profile feeds
//!   ([`crate::runtime::apply_tick_input`] in simulation, the real
//!   keyboard in the preview); no per-route input copy exists.
//! - **Single owner** — actors whose explicit
//!   [`MovementOwner`](crate::components::MovementOwner) is `Logic`
//!   are skipped: the logic velocity route owns them and this system
//!   must not integrate them a second time. Player-only actors (the
//!   legacy scenes) are unaffected.
//! - **Reset** — mode changes and restarts clear the accumulator
//!   and the action inputs via
//!   [`crate::runtime::clear_movement_inputs`], so no stale partial
//!   step or held key leaks across a Play/Edit transition.

use bevy::prelude::*;

use crate::components::{MovementOwner, PlatformProfile, PlayerController};

/// Fixed simulation sub-step consumed by [`player_movement_system`]
/// through [`MovementClock`]: 1/60 s regardless of render rate. The
/// legacy tick (0.1 s) is exactly six of these steps.
pub const MOVEMENT_FIXED_DT_SECS: f32 = 1.0 / 60.0;

/// Accumulator resource for the fixed-step player route (TASK-576).
/// Initialized by [`crate::runtime::init_gameplay_resources`];
/// cleared on mode change/restart by
/// [`crate::runtime::clear_movement_inputs`].
#[derive(Debug, Default, Resource)]
pub struct MovementClock {
    /// Simulated seconds accumulated but not yet consumed as a
    /// whole fixed step.
    pub accumulator: f32,
}

impl MovementClock {
    /// Drop any partial step (mode change / restart boundary).
    pub fn reset(&mut self) {
        self.accumulator = 0.0;
    }

    /// Add `delta` seconds and return the whole fixed-step time now
    /// consumable (a multiple of [`MOVEMENT_FIXED_DT_SECS`]); the
    /// sub-step remainder stays accumulated. Consumption is capped
    /// per call so a long hitch cannot spiral into unbounded catch-up
    /// steps; the excess is discarded (slow-motion, matching the
    /// preview integrator's clamp philosophy).
    pub fn consume(&mut self, delta: f32) -> f32 {
        self.accumulator += delta.max(0.0);
        // Epsilon: legacy ticks are exact multiples of the step in
        // decimal (0.1 = 6 × 1/60) but not in binary floating point
        // (0.1f32 / (1/60)f32 = 5.9999995), so a bare floor would
        // systematically drop the last step of every tick.
        let steps = (self.accumulator / MOVEMENT_FIXED_DT_SECS + 1e-3).floor();
        if steps <= 0.0 {
            return 0.0;
        }
        const MAX_STEPS_PER_CALL: f32 = 600.0;
        if steps > MAX_STEPS_PER_CALL {
            self.accumulator = 0.0;
            return MAX_STEPS_PER_CALL * MOVEMENT_FIXED_DT_SECS;
        }
        let used = steps * MOVEMENT_FIXED_DT_SECS;
        self.accumulator -= used;
        if self.accumulator < 0.0 {
            self.accumulator = 0.0;
        }
        used
    }
}

/// Bevy plugin that wires `player_movement_system` into the `Update`
/// schedule.
pub struct PlayerMovementPlugin;

impl Plugin for PlayerMovementPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MovementClock>();
        app.add_systems(Update, player_movement_system);
    }
}

/// Moves every player-owned entity carrying `PlayerController` along
/// the x axis at the speed declared by the component. Reads
/// `ButtonInput<KeyCode>` for `ArrowLeft` and `ArrowRight`; if
/// neither is pressed, the system is a no-op (the fixed-step clock
/// still consumes the elapsed time so no burst follows an idle
/// stretch). Actors explicitly owned by the logic route
/// ([`MovementOwner::Logic`]) are skipped — exactly one route
/// integrates each actor (TASK-576).
pub fn player_movement_system(
    time: Res<Time>,
    input: Res<ButtonInput<KeyCode>>,
    mut clock: Option<ResMut<MovementClock>>,
    mut q: Query<(
        &mut Transform,
        &PlayerController,
        Option<&MovementOwner>,
        Option<&PlatformProfile>,
    )>,
) {
    let mut dir = 0.0;
    if input.pressed(KeyCode::ArrowRight) {
        dir += 1.0;
    }
    if input.pressed(KeyCode::ArrowLeft) {
        dir -= 1.0;
    }
    let dt = match clock.as_deref_mut() {
        Some(clock) => clock.consume(time.delta_secs()),
        None => time.delta_secs(),
    };
    if dir == 0.0 || dt == 0.0 {
        return;
    }
    for (mut t, ctrl, owner, profile) in &mut q {
        if owner == Some(&MovementOwner::Logic) {
            continue;
        }
        // TASK-578: profile actors integrate X inside the platform
        // sub-steps (same 1/60 step, one integrator per actor).
        if profile.is_some() {
            continue;
        }
        t.translation.x += dir * ctrl.speed * dt;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::PlayerController;
    use crate::jump::jump_system;
    use crate::runtime::{TickInput, apply_tick_input, set_manual_clock};
    use std::time::Duration;

    fn movement_app(reversed: bool) -> (App, bevy::prelude::Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(bevy::input::InputPlugin);
        app.init_resource::<MovementClock>();
        app.init_resource::<crate::jump::JumpState>();
        if reversed {
            app.add_systems(Update, (jump_system, player_movement_system));
        } else {
            app.add_systems(Update, (player_movement_system, jump_system));
        }
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        app.update(); // warm-up: first-frame delta is zero
        let player = app
            .world_mut()
            .spawn((
                Transform::from_translation(Vec3::ZERO),
                PlayerController::default(),
            ))
            .id();
        (app, player)
    }

    fn tick(app: &mut App, input: TickInput) {
        set_manual_clock(
            app.world_mut(),
            Duration::from_secs_f32(crate::runtime::DEFAULT_TICK_DT_SECS),
        );
        apply_tick_input(app.world_mut(), &input);
        app.update();
    }

    fn translation(app: &App, entity: bevy::prelude::Entity) -> Vec3 {
        app.world().get::<Transform>(entity).unwrap().translation
    }

    #[test]
    fn legacy_player_only_travels_speed_times_tick_time() {
        let (mut app, player) = movement_app(false);
        for _ in 0..10 {
            tick(&mut app, TickInput::RIGHT);
        }
        let dx = translation(&app, player).x;
        assert!(
            (dx - 200.0).abs() < 0.5,
            "10 legacy ticks (0.1s) at speed 200: dx={dx}"
        );
    }

    #[test]
    fn explicit_logic_owner_skips_player_route() {
        let (mut app, player) = movement_app(false);
        app.world_mut()
            .entity_mut(player)
            .insert(MovementOwner::Logic);
        for _ in 0..10 {
            tick(
                &mut app,
                TickInput {
                    left: false,
                    right: true,
                    jump: true,
                },
            );
        }
        assert_eq!(
            translation(&app, player),
            Vec3::ZERO,
            "logic-owned actor: player movement and jump must not integrate it"
        );
    }

    #[test]
    fn explicit_player_owner_keeps_legacy_motion() {
        let (mut app, player) = movement_app(false);
        app.world_mut()
            .entity_mut(player)
            .insert(MovementOwner::PlayerController);
        for _ in 0..10 {
            tick(&mut app, TickInput::RIGHT);
        }
        let dx = translation(&app, player).x;
        assert!((dx - 200.0).abs() < 0.5, "explicit player owner: dx={dx}");
    }

    #[test]
    fn registration_order_reversed_gives_same_motion() {
        let mut results = Vec::new();
        for reversed in [false, true] {
            let (mut app, player) = movement_app(reversed);
            for _ in 0..10 {
                tick(
                    &mut app,
                    TickInput {
                        left: false,
                        right: true,
                        jump: true,
                    },
                );
            }
            results.push(translation(&app, player));
        }
        assert!(
            (results[0] - results[1]).length() < 0.01,
            "system registration order must not change motion: {results:?}"
        );
        assert!(
            (results[0].x - 200.0).abs() < 0.5 && (results[0].y - 40.0).abs() < 0.01,
            "one tick second right + one jump pulse: {:?}",
            results[0]
        );
    }

    #[test]
    fn idle_time_is_consumed_not_banked() {
        let (mut app, player) = movement_app(false);
        // Idle for a full second of ticks, then one second right:
        // only the pressed second may move the actor (no burst from
        // banked idle time).
        for _ in 0..10 {
            tick(&mut app, TickInput::NONE);
        }
        for _ in 0..10 {
            tick(&mut app, TickInput::RIGHT);
        }
        let dx = translation(&app, player).x;
        assert!((dx - 200.0).abs() < 0.5, "no idle burst: dx={dx}");
    }
}
