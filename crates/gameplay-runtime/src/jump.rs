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
//! ## TASK-600 edge latch (capture ≠ consumption)
//!
//! `just_pressed` only survives one frame: the engine clears it in
//! the next `PreUpdate`. Where the simulation does not run every
//! render frame (the window's gated `FixedUpdate` at a 100 ms step:
//! most 60/120 Hz frames run zero fixed steps), a 30 ms tap whose
//! press+release lands in step-less frames was lost before any
//! system could read it. [`observe_jump_edge`] therefore splits
//! capture from consumption: an every-frame capture system
//! ([`capture_jump_edge_system`], or the window's pause-aware
//! wrapper) records the rising edge into `pending_edge` on
//! [`JumpState`]/[`PlatformClock`]; the jump systems consume
//! (and clear) that latch only when they actually run an
//! effective step. Holding the key latches exactly one edge (the
//! previous-state memory gates re-latching). Pause, focus loss
//! and restart discard the latch via [`discard_jump_edge`] (plus
//! key release), so a tap made during pause never fires on
//! resume. Schedules without a capture system (the headless
//! bundle) keep the previous level/`just_pressed` fallback
//! unchanged: `pending_edge` simply stays `false` there.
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
use crate::components::{
    MovementOwner, PlatformBody, PlatformCollider, PlatformProfile, PlayerController,
};

/// Fixed per-frame impulse duration. Matches the controlled-clock
/// tick ([`crate::runtime::DEFAULT_TICK_DT_SECS`]).
pub const JUMP_FRAME_DT: f32 = 0.1;

/// Resource that tracks whether `KeyCode::Space` was pressed on the
/// previous frame, plus the bundle's `jump_enabled` gate.
#[cfg_attr(feature = "bevy2d", derive(Resource))]
pub struct JumpState {
    pub space_was_pressed: bool,
    /// Latched rising edge awaiting consumption by the next
    /// effective `jump_system` run (TASK-600): set by the capture
    /// system on the frame the edge is observed, cleared by
    /// `jump_system` when it consumes it. Discarded (never fired)
    /// on pause/focus-loss/restart boundaries.
    pub pending_edge: bool,
    /// When `false`, `jump_system` applies no impulse (edge memory is
    /// still tracked). Defaults to `true`.
    pub enabled: bool,
}

impl Default for JumpState {
    fn default() -> Self {
        Self {
            space_was_pressed: false,
            pending_edge: false,
            enabled: true,
        }
    }
}

/// Record one frame's Space observation into an edge latch
/// (TASK-600): a rising edge — freshly pressed, or a tap already
/// released (`just_pressed` with `pressed_now == false`) — sets
/// `pending_edge`; the previous-state memory then gates further
/// latching while the key stays held, so a hold latches exactly
/// once. Consumption (clearing `pending_edge`) is the jump
/// system's job, on the first effective step that runs.
pub fn observe_jump_edge(
    was_pressed: &mut bool,
    pending_edge: &mut bool,
    pressed_now: bool,
    just_pressed: bool,
) {
    if !*was_pressed && (pressed_now || just_pressed) {
        *pending_edge = true;
    }
    *was_pressed = pressed_now;
}

/// Drop a latched edge without firing it (TASK-600 pause/focus/
/// restart boundary): the latch clears and the previous-state
/// memory adopts `pressed_now`, so a key held through the
/// boundary does not look like a fresh press afterwards either.
pub fn discard_jump_edge(was_pressed: &mut bool, pending_edge: &mut bool, pressed_now: bool) {
    *pending_edge = false;
    *was_pressed = pressed_now;
}

/// Fixed platform sub-step (TASK-578, AC2): 1/60 s regardless of
/// render rate — the same step TASK-576 fixed for horizontal
/// movement ([`crate::movement::MOVEMENT_FIXED_DT_SECS`]). The
/// legacy headless tick (0.1 s) is exactly six sub-steps, so one
/// headless tick and one 0.1 s window fixed step run the identical
/// sub-step sequence.
pub const PLATFORM_FIXED_DT_SECS: f32 = 1.0 / 60.0;

/// Landing snap tolerance in world units, matching the preview
/// integrator's `top - 0.5` rule (TASK-147): an actor whose feet
/// started this sub-step within this distance above a top and end
/// it at or below the top lands on it.
pub const PLATFORM_LAND_EPSILON: f32 = 0.5;

/// World-space static box the platform integrator lands actors on
/// (or bonks rising actors under, when solid). Built from
/// [`crate::components::PlatformCollider::world_box`] — explicit
/// units/anchor, no texture involved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlatformRect {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    pub one_way: bool,
}

impl PlatformRect {
    pub fn from_collider(
        collider: &crate::components::PlatformCollider,
        translation: [f32; 3],
    ) -> Self {
        let [left, right, top, bottom] = collider.world_box(translation);
        Self {
            left,
            right,
            top,
            bottom,
            one_way: collider.one_way,
        }
    }
}

/// One fixed platform sub-step (TASK-578): gravity with terminal
/// clamp, position integration, swept landing on tops and (solid
/// only) underside bonk. Pure arithmetic over arrays so every route
/// — preview, headless SDK, `play-scene`, window — runs the
/// identical sequence; the preview's sprite-based integrator
/// (`integrate_step`, TASK-147) applies the same rule over
/// sprite-derived floors, this step over explicit colliders.
///
/// Landing requires falling/rising-to-rest (`vy <= 0` after
/// gravity), horizontal overlap, feet starting at/above the top
/// (within [`PLATFORM_LAND_EPSILON`]) and ending at/below it — a
/// swept crossing, so a thin floor cannot be tunnelled through at
/// any fall speed. The highest crossed top wins. One-way rects
/// use the identical landing rule (they are only ever landed on
/// from above, because rising actors have `vy > 0`); solid rects
/// additionally bonk a rising actor whose head crosses their
/// underside. Side collision stays out of scope (preview
/// precedent): actors pass through box sides. Returns `grounded`
/// after the step.
#[allow(clippy::too_many_arguments)]
pub fn platform_step(
    translation: &mut [f32; 3],
    velocity: &mut [f32; 2],
    half_size: [f32; 2],
    anchor_offset: [f32; 2],
    dt: f32,
    gravity: f32,
    max_fall_speed: f32,
    solids: &[PlatformRect],
) -> bool {
    let dt = dt.max(0.0);
    let prev_feet = translation[1] + anchor_offset[1] - half_size[1];
    let prev_head = translation[1] + anchor_offset[1] + half_size[1];
    velocity[1] = (velocity[1] - gravity * dt).max(-max_fall_speed);
    translation[0] += velocity[0] * dt;
    translation[1] += velocity[1] * dt;
    let feet = translation[1] + anchor_offset[1] - half_size[1];
    let head = translation[1] + anchor_offset[1] + half_size[1];
    let overlaps_x = |rect: &PlatformRect| {
        translation[0] + anchor_offset[0] + half_size[0] > rect.left
            && translation[0] + anchor_offset[0] - half_size[0] < rect.right
    };
    let mut grounded = false;
    if velocity[1] <= 0.0 {
        let mut landing: Option<f32> = None;
        for rect in solids {
            if overlaps_x(rect) && prev_feet >= rect.top - PLATFORM_LAND_EPSILON && feet <= rect.top
            {
                landing = Some(landing.map_or(rect.top, |top: f32| top.max(rect.top)));
            }
        }
        if let Some(top) = landing {
            translation[1] = top - anchor_offset[1] + half_size[1];
            velocity[1] = 0.0;
            grounded = true;
        }
    } else {
        let mut ceiling: Option<f32> = None;
        for rect in solids {
            if !rect.one_way
                && overlaps_x(rect)
                && prev_head <= rect.bottom + PLATFORM_LAND_EPSILON
                && head >= rect.bottom
            {
                ceiling = Some(ceiling.map_or(rect.bottom, |b: f32| b.min(rect.bottom)));
            }
        }
        if let Some(bottom) = ceiling {
            translation[1] = bottom - anchor_offset[1] - half_size[1];
            velocity[1] = 0.0;
        }
    }
    grounded
}

/// Accumulator + jump-edge memory for [`platform_profile_system`]
/// (TASK-578). Mirrors
/// [`crate::movement::MovementClock::consume`] (same epsilon, same
/// 600-step catch-up cap per call — a longer hitch discards the
/// excess instead of tunnelling or spiralling) but keeps its own
/// accumulator: the movement clock is consumed by the movement
/// system every frame, and two consumers of one accumulator would
/// halve each other's steps. Reset with the movement inputs on
/// restart/mode change ([`crate::runtime::clear_movement_inputs`])
/// and on focus loss, so no stale partial step, held key or
/// buffered jump press leaks across those boundaries.
#[cfg_attr(feature = "bevy2d", derive(Resource))]
#[derive(Debug, Default)]
pub struct PlatformClock {
    /// Simulated seconds accumulated but not yet consumed.
    pub accumulator: f32,
    /// Previous poll's Space state (rising-edge memory, TASK-576
    /// pattern): a held key launches once; a press buffered while
    /// paused/focus-lost is consumed by resetting this to `false`
    /// *and* releasing the key, never by firing on resume.
    pub space_was_pressed: bool,
    /// Latched rising edge awaiting consumption by the next
    /// effective `platform_profile_system` run (TASK-600): set by
    /// the capture system on the frame the edge is observed,
    /// cleared when the system consumes it — including on a
    /// zero-sub-step frame, where the launch velocity is already
    /// applied. Discarded on pause/focus-loss/restart boundaries
    /// (see [`PlatformClock::reset`]).
    pub pending_edge: bool,
}

impl PlatformClock {
    /// Drop the partial step and the jump-edge memory (previous
    /// state and latched pending edge).
    pub fn reset(&mut self) {
        self.accumulator = 0.0;
        self.space_was_pressed = false;
        self.pending_edge = false;
    }

    /// Add `delta` seconds; return the number of whole
    /// [`PLATFORM_FIXED_DT_SECS`] sub-steps now consumable.
    pub fn consume(&mut self, delta: f32) -> usize {
        self.accumulator += delta.max(0.0);
        // Same binary-fp epsilon guard as `MovementClock::consume`:
        // 0.1 s is exactly six steps in decimal, not in f32.
        let steps = (self.accumulator / PLATFORM_FIXED_DT_SECS + 1e-3).floor();
        if steps <= 0.0 {
            return 0;
        }
        const MAX_STEPS_PER_CALL: usize = 600;
        if steps >= MAX_STEPS_PER_CALL as f32 {
            self.accumulator = 0.0;
            return MAX_STEPS_PER_CALL;
        }
        let steps = steps as usize;
        self.accumulator -= steps as f32 * PLATFORM_FIXED_DT_SECS;
        if self.accumulator < 0.0 {
            self.accumulator = 0.0;
        }
        steps
    }
}

/// Every-frame jump-edge capture (TASK-600): run in `PreUpdate`
/// after the engine keyboard system (`InputSystems`) so the
/// frame's `just_pressed` (real winit messages re-latch it after
/// the engine `clear()`) and the `pressed` level are observed
/// exactly once per render frame and latched into
/// [`JumpState`]/[`PlatformClock`] for the simulation systems to
/// consume on their next effective step — however many render
/// frames pass without one. Does not clear `just_pressed`: the
/// consuming systems keep their tap-consumption behaviour for
/// schedules without capture. Pause-aware hosts (the window)
/// wrap the same pure helpers with their own gating instead of
/// registering this system bare.
#[cfg(feature = "bevy2d")]
pub fn capture_jump_edge_system(
    keys: Res<ButtonInput<KeyCode>>,
    mut jump: Option<ResMut<JumpState>>,
    mut clock: Option<ResMut<PlatformClock>>,
) {
    let pressed_now = keys.pressed(KeyCode::Space);
    let just_pressed = keys.just_pressed(KeyCode::Space);
    if let Some(jump) = jump.as_deref_mut() {
        observe_jump_edge(
            &mut jump.space_was_pressed,
            &mut jump.pending_edge,
            pressed_now,
            just_pressed,
        );
    }
    if let Some(clock) = clock.as_deref_mut() {
        observe_jump_edge(
            &mut clock.space_was_pressed,
            &mut clock.pending_edge,
            pressed_now,
            just_pressed,
        );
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
    mut q: Query<(
        &mut Transform,
        &PlayerController,
        Option<&MovementOwner>,
        Option<&PlatformProfile>,
    )>,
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
    //
    // TASK-600: `pending_edge` (latched by the every-frame capture
    // system) is OR-ed into the same gated pulse and cleared by
    // this run — the consumption point. Schedules without capture
    // never set it, so the fallback below reproduces the exact
    // previous semantics there. When capture ran, it already
    // advanced `space_was_pressed`, making the fallback inert
    // this frame: one pulse, exactly once.
    let just_pressed = input.just_pressed(KeyCode::Space);
    let pulse =
        jump_state.pending_edge || (!jump_state.space_was_pressed && (pressed_now || just_pressed));
    jump_state.pending_edge = false;
    if just_pressed && !pressed_now {
        input.clear_just_pressed(KeyCode::Space);
    }
    if jump_state.enabled && pulse {
        for (mut t, ctrl, owner, profile) in &mut q {
            // Single movement owner (TASK-576): logic-owned actors
            // jump through their velocity route, never twice.
            if owner == Some(&MovementOwner::Logic) {
                continue;
            }
            // TASK-578: profile actors jump through
            // `platform_profile_system` (gravity + grounded gate),
            // never through the legacy +40 impulse step, or they
            // would gain both arcs.
            if profile.is_some() {
                continue;
            }
            t.translation.y += ctrl.jump_force * JUMP_FRAME_DT;
        }
    }
    jump_state.space_was_pressed = pressed_now;
}

/// Shared platformer integrator (TASK-578): every actor carrying
/// [`PlatformProfile`] + [`PlatformBody`] is integrated here —
/// horizontal velocity from the shared action input for
/// player-owned actors (`ArrowLeft`/`ArrowRight`/`KeyA`/`KeyD` ×
/// `PlayerController.speed`, Logic-owned actors keep the velocity
/// their route wrote into the body), a grounded-gated jump launch
/// on the Space rising edge, then [`PLATFORM_FIXED_DT_SECS`]
/// sub-steps of [`platform_step`] against the explicit colliders
/// of static entities (colliders without a body/profile of their
/// own — actors never collide with each other in this profile).
///
/// Fixed order (AC2), identical in every registration (shared
/// bundle, preview Play chain, window FixedUpdate): input edge →
/// launch if grounded → sub-steps (gravity/clamp → X/Y integrate →
/// swept landing/bonk). Render rate only changes how many whole
/// sub-steps a frame consumes through [`PlatformClock`], never the
/// sequence. Actors without a profile are untouched (legacy
/// profile); profile actors are skipped by the legacy movement and
/// jump systems, so exactly one integrator moves each actor. The
/// bundle's `JumpState.enabled` deliberate-failure gate applies to
/// launches here too. An actor with a profile but no collider
/// uses the [`PlatformCollider::default`] box.
#[cfg(feature = "bevy2d")]
pub fn platform_profile_system(
    time: Res<Time>,
    mut input: ResMut<ButtonInput<KeyCode>>,
    jump_gate: Option<Res<JumpState>>,
    mut clock: Option<ResMut<PlatformClock>>,
    mut bodies: Query<(
        &mut Transform,
        &mut PlatformBody,
        &PlatformProfile,
        Option<&PlatformCollider>,
        Option<&PlayerController>,
        Option<&MovementOwner>,
    )>,
    solids: Query<(&Transform, &PlatformCollider), Without<PlatformBody>>,
) {
    let jump_enabled = jump_gate.as_ref().map(|g| g.enabled).unwrap_or(true);
    let pressed_now = input.pressed(KeyCode::Space);
    let just_pressed = input.just_pressed(KeyCode::Space);
    // Edge memory lives in the clock when present; without the
    // resource (bare registration) fall back to `just_pressed`
    // only — still exactly one launch per physical press on real
    // keyboards, but held-key drivers get one launch per frame
    // poll, mirroring the legacy fallback contract.
    let (pulse, steps) = match clock.as_deref_mut() {
        Some(clock) => {
            // TASK-600: the capture-latched `pending_edge` joins
            // the same gated pulse (see `jump_system`); this run
            // is the consumption point and clears it — including
            // on zero-sub-step frames, where the launch below has
            // already applied the velocity, and on airborne
            // presses, which stay consumed (no landing buffer),
            // exactly as the edge memory behaved before.
            let pulse =
                clock.pending_edge || (!clock.space_was_pressed && (pressed_now || just_pressed));
            clock.pending_edge = false;
            if just_pressed && !pressed_now {
                input.clear_just_pressed(KeyCode::Space);
            }
            clock.space_was_pressed = pressed_now;
            (pulse, clock.consume(time.delta_secs()))
        }
        None => (just_pressed, usize::MAX),
    };
    let mut dir = 0.0f32;
    if input.pressed(KeyCode::ArrowRight) || input.pressed(KeyCode::KeyD) {
        dir += 1.0;
    }
    if input.pressed(KeyCode::ArrowLeft) || input.pressed(KeyCode::KeyA) {
        dir -= 1.0;
    }
    let default_collider = PlatformCollider::default();
    let launch = jump_enabled && pulse;
    if launch {
        for (_t, mut body, profile, _c, _ctrl, _owner) in &mut bodies {
            if body.grounded {
                body.velocity[1] = profile.jump_velocity;
                body.grounded = false;
            }
        }
    }
    // Player-owned actors take vx from input × speed; Logic-owned
    // actors keep the vx their route (logic evaluation adapter /
    // actuator outputs) wrote into the body this tick.
    for (_t, mut body, _profile, _c, ctrl, owner) in &mut bodies {
        if let (Some(ctrl), false) = (ctrl, owner == Some(&MovementOwner::Logic)) {
            body.velocity[0] = dir * ctrl.speed;
        }
    }
    if steps == 0 {
        return;
    }
    let rects: Vec<PlatformRect> = solids
        .iter()
        .map(|(t, c)| PlatformRect::from_collider(c, t.translation.to_array()))
        .collect();
    let step_dt = if steps == usize::MAX {
        // No-clock fallback: one variable step, clamped like the
        // preview integrator's largest frame delta (0.1 s).
        let dt = time.delta_secs().clamp(0.0, 0.1);
        if dt == 0.0 {
            return;
        }
        dt
    } else {
        PLATFORM_FIXED_DT_SECS
    };
    let total_steps = if steps == usize::MAX { 1 } else { steps };
    for _ in 0..total_steps {
        for (mut t, mut body, profile, collider, _ctrl, _owner) in &mut bodies {
            let c = collider.unwrap_or(&default_collider);
            let mut translation = t.translation.to_array();
            body.grounded = platform_step(
                &mut translation,
                &mut body.velocity,
                c.half_size,
                c.anchor_offset,
                step_dt,
                profile.gravity,
                profile.max_fall_speed,
                &rects,
            );
            t.translation = Vec3::from_array(translation);
        }
    }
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

// TASK-600 characterization: the edge latch separates capture
// (every render frame) from consumption (the next effective
// step). A tap observed in step-less frames stays pending until
// a consumer clears it; a hold latches once; discard drops it.
#[cfg(all(test, feature = "bevy2d"))]
mod latch_tests {
    use super::{discard_jump_edge, observe_jump_edge};

    #[test]
    fn tap_latched_in_stepless_frames_survives_until_consumed_once() {
        let (mut was, mut pending) = (false, false);
        // Press+release inside one render frame (tap already over).
        observe_jump_edge(&mut was, &mut pending, false, true);
        assert!(pending, "tap latches on its observation frame");
        // Further step-less frames observe nothing new: the latch
        // is conserved, not re-armed and not dropped.
        for _ in 0..5 {
            observe_jump_edge(&mut was, &mut pending, false, false);
            assert!(pending, "latch conserved across step-less frames");
        }
        // The first effective step consumes it exactly once.
        let pulse = pending;
        pending = false;
        assert!(pulse);
        observe_jump_edge(&mut was, &mut pending, false, false);
        assert!(!pending, "consumed latch does not re-fire");
    }

    #[test]
    fn held_key_latches_once_until_release_and_repress() {
        let (mut was, mut pending) = (false, false);
        observe_jump_edge(&mut was, &mut pending, true, true);
        assert!(pending, "press edge latches");
        pending = false; // consumed by an effective step, still held
        for _ in 0..3 {
            observe_jump_edge(&mut was, &mut pending, true, false);
            assert!(!pending, "hold does not re-latch");
        }
        observe_jump_edge(&mut was, &mut pending, false, false);
        observe_jump_edge(&mut was, &mut pending, true, false);
        assert!(pending, "release + re-press latches again");
    }

    #[test]
    fn discard_drops_pending_and_swallows_held_key() {
        let (mut was, mut pending) = (false, false);
        observe_jump_edge(&mut was, &mut pending, false, true);
        assert!(pending);
        // Pause/focus/restart boundary while Space is held.
        discard_jump_edge(&mut was, &mut pending, true);
        assert!(!pending, "discard drops the latched edge");
        assert!(was, "held key adopted into edge memory");
        observe_jump_edge(&mut was, &mut pending, true, false);
        assert!(!pending, "held through the boundary never fires");
    }
}

// TASK-578 characterization: the shared platform profile — arc,
// landing, edges, one-way rule, grounded-only second jump, fixed
// sub-steps across render rates, thin floors, long pauses, two
// actors and restart. Fixture: actor half [24,24] centred, feet on
// a floor top at y=-224 (rest centre y=-200), preview constants
// (gravity 1400, jump 650 → continuous rise 150.9).
#[cfg(all(test, feature = "bevy2d"))]
mod platform_tests {
    use super::*;
    use crate::components::{PlatformBody, PlatformCollider, PlatformProfile, PlayerController};
    use crate::runtime::{TickInput, apply_tick_input, set_manual_clock};
    use bevy::prelude::{App, MinimalPlugins, Transform, Vec3};
    use std::time::Duration;

    const HALF: [f32; 2] = [24.0, 24.0];
    const REST_Y: f32 = -200.0;
    const FLOOR_TOP: f32 = -224.0;

    fn collider(half: [f32; 2], one_way: bool) -> PlatformCollider {
        PlatformCollider::new(half, [0.0, 0.0], one_way).unwrap()
    }

    fn platform_app() -> (App, bevy::prelude::Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(bevy::input::InputPlugin);
        app.init_resource::<JumpState>();
        app.init_resource::<PlatformClock>();
        app.init_resource::<crate::movement::MovementClock>();
        app.add_systems(
            Update,
            (
                crate::movement::player_movement_system,
                jump_system,
                platform_profile_system,
            ),
        );
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        app.update(); // warm-up: first-frame delta zero
        // Static floor: box top exactly at FLOOR_TOP, x in [-448,448].
        app.world_mut().spawn((
            Transform::from_translation(Vec3::new(0.0, FLOOR_TOP - 20.0, 0.0)),
            collider([448.0, 20.0], false),
        ));
        let player = app
            .world_mut()
            .spawn((
                Transform::from_translation(Vec3::new(0.0, REST_Y, 0.0)),
                PlayerController::default(),
                PlatformProfile::default(),
                PlatformBody {
                    grounded: true,
                    ..PlatformBody::default()
                },
                collider(HALF, false),
            ))
            .id();
        (app, player)
    }

    fn tick_dt(app: &mut App, input: TickInput, dt: Duration) {
        set_manual_clock(app.world_mut(), dt);
        apply_tick_input(app.world_mut(), &input);
        app.update();
    }

    fn tick(app: &mut App, input: TickInput) {
        tick_dt(
            app,
            input,
            Duration::from_secs_f32(crate::runtime::DEFAULT_TICK_DT_SECS),
        );
    }

    fn pos(app: &App, e: bevy::prelude::Entity) -> Vec3 {
        app.world().get::<Transform>(e).unwrap().translation
    }

    fn body(app: &App, e: bevy::prelude::Entity) -> PlatformBody {
        *app.world().get::<PlatformBody>(e).unwrap()
    }

    /// Run until grounded again (or budget out); returns apex y.
    fn run_to_landing(app: &mut App, e: bevy::prelude::Entity, max_ticks: usize) -> f32 {
        let mut apex = pos(app, e).y;
        for _ in 0..max_ticks {
            tick(app, TickInput::NONE);
            apex = apex.max(pos(app, e).y);
            if body(app, e).grounded {
                return apex;
            }
        }
        apex
    }

    #[test]
    fn jump_arc_apex_landing_and_second_jump_after_landing() {
        let (mut app, player) = platform_app();
        tick(&mut app, TickInput::NONE);
        assert!(body(&app, player).grounded, "settles grounded on floor");
        assert_eq!(pos(&app, player).y, REST_Y);

        // Leap 1: press (one tick), release, run to landing.
        tick(&mut app, TickInput::JUMP);
        let apex1 = REST_Y
            .max(pos(&app, player).y)
            .max(run_to_landing(&mut app, player, 40));
        let rise1 = apex1 - REST_Y;
        assert!(
            (130.0..=165.0).contains(&rise1),
            "apex rise {rise1} matches the TASK-555 preview arc [130,165]"
        );
        assert_eq!(pos(&app, player).y, REST_Y, "lands back on the floor top");
        assert!(body(&app, player).grounded);

        // Leap 2 after landing: same arc.
        tick(&mut app, TickInput::JUMP);
        let apex2 = run_to_landing(&mut app, player, 40);
        assert!(
            (apex2 - apex1).abs() < 1.0,
            "second jump after landing repeats the arc: {apex2} vs {apex1}"
        );
        assert_eq!(pos(&app, player).y, REST_Y);
    }

    #[test]
    fn mid_air_press_and_held_key_never_rejump() {
        let (mut app, player) = platform_app();
        tick(&mut app, TickInput::NONE);
        // Jump, keep Space HELD through the whole flight and past
        // landing: exactly one launch (edge memory), no re-jump on
        // touchdown while still held.
        tick(&mut app, TickInput::JUMP);
        let apex = run_to_landing(&mut app, player, 40);
        // run_to_landing ticks NONE (release happened); redo held
        // variant deterministically below instead.
        let _ = apex;
        // Fresh press mid-air must not launch: jump, release one
        // tick, press again airborne, compare apex to a clean jump.
        tick(&mut app, TickInput::JUMP);
        tick(&mut app, TickInput::NONE);
        tick(&mut app, TickInput::JUMP);
        let apex_midair = run_to_landing(&mut app, player, 40);
        assert!(
            (apex_midair - REST_Y - 150.9).abs() < 25.0,
            "mid-air re-press adds no second arc: apex {apex_midair}"
        );
        assert!(
            apex_midair < REST_Y + 230.0,
            "no double-height jump from the mid-air press: {apex_midair}"
        );
    }

    #[test]
    fn held_space_through_landing_does_not_rejump_until_repress() {
        let (mut app, player) = platform_app();
        tick(&mut app, TickInput::NONE);
        tick(&mut app, TickInput::JUMP);
        // Keep holding JUMP every tick until grounded again.
        let mut landed = false;
        for _ in 0..40 {
            tick(&mut app, TickInput::JUMP);
            if body(&app, player).grounded {
                landed = true;
                break;
            }
        }
        assert!(landed, "lands while held");
        // Still held one more tick: no launch (edge consumed).
        tick(&mut app, TickInput::JUMP);
        assert_eq!(pos(&app, player).y, REST_Y, "held key does not re-jump");
        assert!(body(&app, player).grounded);
        // Release + press after landing jumps again.
        tick(&mut app, TickInput::NONE);
        tick(&mut app, TickInput::JUMP);
        assert!(
            pos(&app, player).y > REST_Y,
            "re-press after landing launches"
        );
    }

    #[test]
    fn walking_off_edge_falls_and_thin_floor_catches_fast_fall() {
        let (mut app, player) = platform_app();
        tick(&mut app, TickInput::NONE);
        // Walk right past the floor edge (x=448): falls, not grounded.
        for _ in 0..60 {
            tick(&mut app, TickInput::RIGHT);
            if pos(&app, player).x > 480.0 {
                break;
            }
        }
        for _ in 0..10 {
            tick(&mut app, TickInput::RIGHT);
        }
        assert!(
            pos(&app, player).y < REST_Y - 20.0,
            "past edge falls: {:?}",
            pos(&app, player)
        );
        assert!(!body(&app, player).grounded);
        assert!(
            body(&app, player).velocity[1] >= -900.0,
            "fall speed clamped at terminal velocity"
        );

        // Thin floor (4 units thick): a fast fall lands on top.
        let (mut app2, player2) = platform_app();
        // Replace thick floor influence by spawning a thin top at -100.
        app2.world_mut().spawn((
            Transform::from_translation(Vec3::new(0.0, -102.0, 0.0)),
            collider([100.0, 2.0], false),
        ));
        app2.world_mut()
            .entity_mut(player2)
            .get_mut::<Transform>()
            .unwrap()
            .translation = Vec3::new(0.0, 300.0, 0.0);
        app2.world_mut()
            .entity_mut(player2)
            .get_mut::<PlatformBody>()
            .unwrap()
            .grounded = false;
        let mut landed = false;
        for _ in 0..40 {
            tick(&mut app2, TickInput::NONE);
            if body(&app2, player2).grounded {
                landed = true;
                break;
            }
        }
        assert!(landed, "thin floor swept landing, no tunnelling");
        assert_eq!(
            pos(&app2, player2).y,
            -100.0 + HALF[1],
            "rests on the thin floor top"
        );
    }

    #[test]
    fn one_way_platform_passes_rising_actor_and_lands_falling() {
        let (mut app, player) = platform_app();
        tick(&mut app, TickInput::NONE);
        // One-way ledge with top at -120 (80 above rest feet -224…
        // actor centre landing = -96), x in [-60,60].
        app.world_mut().spawn((
            Transform::from_translation(Vec3::new(0.0, -122.0, 0.0)),
            collider([60.0, 2.0], true),
        ));
        tick(&mut app, TickInput::JUMP);
        let mut apex = REST_Y;
        let mut landed_top: Option<f32> = None;
        for _ in 0..40 {
            tick(&mut app, TickInput::NONE);
            let y = pos(&app, player).y;
            apex = apex.max(y);
            if body(&app, player).grounded && y > REST_Y {
                landed_top = Some(y);
                break;
            }
        }
        assert!(apex > -96.0, "rose through the one-way ledge: apex {apex}");
        assert_eq!(
            landed_top,
            Some(-120.0 + HALF[1]),
            "lands on the one-way top on the way down"
        );
    }

    #[test]
    fn solid_ceiling_bonks_rising_actor() {
        let (mut app, player) = platform_app();
        tick(&mut app, TickInput::NONE);
        // Solid slab bottom at -60 (head reaches it mid-jump).
        app.world_mut().spawn((
            Transform::from_translation(Vec3::new(0.0, -40.0, 0.0)),
            collider([60.0, 20.0], false),
        ));
        tick(&mut app, TickInput::JUMP);
        let mut apex = REST_Y;
        for _ in 0..12 {
            tick(&mut app, TickInput::NONE);
            apex = apex.max(pos(&app, player).y);
        }
        assert!(
            apex < -60.0 - HALF[1] + 1.0,
            "head bonks under the slab instead of passing: apex {apex}"
        );
    }

    #[test]
    fn same_arc_at_30_60_144_render_rates_and_headless_tick() {
        // Headless tick (0.1 s/update = 6 sub-steps) reference.
        let reference = {
            let (mut app, player) = platform_app();
            tick(&mut app, TickInput::NONE);
            tick(&mut app, TickInput::JUMP);
            let apex = REST_Y.max(run_to_landing(&mut app, player, 40));
            (apex, pos(&app, player))
        };
        for (label, frame_dt) in [
            ("30fps", Duration::from_secs_f32(1.0 / 30.0)),
            ("60fps", Duration::from_secs_f32(1.0 / 60.0)),
            ("144fps", Duration::from_secs_f32(1.0 / 144.0)),
        ] {
            let (mut app, player) = platform_app();
            // Settle at this frame rate.
            for _ in 0..8 {
                tick_dt(&mut app, TickInput::NONE, frame_dt);
            }
            // Press for exactly one render frame at this rate: the
            // launch samples the same rising edge; total simulated
            // time afterwards is identical (2 s), so sub-step count
            // and therefore trajectory coincide.
            tick_dt(&mut app, TickInput::JUMP, frame_dt);
            let mut apex = pos(&app, player).y;
            let frames = (2.0 / frame_dt.as_secs_f32()).ceil() as usize;
            for _ in 0..frames {
                tick_dt(&mut app, TickInput::NONE, frame_dt);
                apex = apex.max(pos(&app, player).y);
            }
            assert!(
                (apex - reference.0).abs() <= 2.0,
                "{label}: apex {apex} vs headless {} (frame-quantised sampling tolerance)",
                reference.0
            );
            let end = pos(&app, player);
            assert!(
                (end.y - reference.1.y).abs() <= 2.0 && (end.x - reference.1.x).abs() <= 2.0,
                "{label}: resting {end:?} vs headless {:?}",
                reference.1
            );
            assert!(body(&app, player).grounded, "{label}: landed");
        }
    }

    #[test]
    fn long_pause_delta_is_capped_and_lands_without_tunnelling() {
        // Accumulator contract: a 65 s hitch consumes at most the
        // 600-step cap (10 s of sim) and discards the excess —
        // never an unbounded catch-up burst.
        let mut clock = PlatformClock::default();
        assert_eq!(clock.consume(65.0), 600);
        assert_eq!(clock.accumulator, 0.0, "excess discarded, not banked");

        // System level: Bevy's virtual clock clamps one update's
        // delta before systems see it, so the fall simply takes
        // several nominal ticks after the pause — landing swept,
        // terminal velocity never exceeded on the way down.
        let (mut app, player) = platform_app();
        app.world_mut()
            .entity_mut(player)
            .get_mut::<Transform>()
            .unwrap()
            .translation = Vec3::new(0.0, 500.0, 0.0);
        app.world_mut()
            .entity_mut(player)
            .get_mut::<PlatformBody>()
            .unwrap()
            .grounded = false;
        tick_dt(&mut app, TickInput::NONE, Duration::from_secs(5));
        let mut landed = body(&app, player).grounded;
        for _ in 0..40 {
            if landed {
                break;
            }
            tick(&mut app, TickInput::NONE);
            assert!(
                body(&app, player).velocity[1] >= -900.0,
                "fall clamped at terminal velocity after the pause"
            );
            landed = body(&app, player).grounded;
        }
        assert!(landed, "lands after the long pause, no tunnelling");
        assert_eq!(pos(&app, player).y, REST_Y);
        assert_eq!(body(&app, player).velocity[1], 0.0);
    }

    #[test]
    fn two_actors_independent_grounded_and_launch() {
        let (mut app, player) = platform_app();
        // Second actor over the pit (past x=448), airborne.
        let second = app
            .world_mut()
            .spawn((
                Transform::from_translation(Vec3::new(600.0, REST_Y, 0.0)),
                PlayerController::default(),
                PlatformProfile::default(),
                PlatformBody::default(),
                collider(HALF, false),
            ))
            .id();
        tick(&mut app, TickInput::NONE);
        assert!(body(&app, player).grounded);
        assert!(!body(&app, second).grounded, "second actor over pit falls");
        tick(&mut app, TickInput::JUMP);
        tick(&mut app, TickInput::NONE);
        assert!(pos(&app, player).y > REST_Y, "grounded actor jumps");
        let second_y = pos(&app, second).y;
        for _ in 0..3 {
            tick(&mut app, TickInput::NONE);
        }
        assert!(
            pos(&app, second).y < second_y,
            "airborne actor keeps falling (no launch)"
        );
    }

    #[test]
    fn restart_clear_zeroes_velocity_and_edge_memory() {
        let (mut app, player) = platform_app();
        tick(&mut app, TickInput::NONE);
        tick(&mut app, TickInput::JUMP);
        assert!(
            body(&app, player).velocity[1] > 0.0,
            "airborne after launch"
        );
        crate::runtime::clear_movement_inputs(app.world_mut());
        let cleared = body(&app, player);
        assert_eq!(cleared.velocity, [0.0, 0.0], "velocity reset");
        assert!(
            !cleared.grounded,
            "grounded must be re-proven after restart"
        );
        assert!(!app.world().resource::<PlatformClock>().space_was_pressed);
        // Space still physically held through the restart: the
        // cleared edge memory + released keys mean no launch until
        // a fresh press lands after touchdown.
        for _ in 0..20 {
            tick(&mut app, TickInput::NONE);
            if body(&app, player).grounded {
                break;
            }
        }
        assert!(body(&app, player).grounded, "settles back onto the floor");
        assert_eq!(pos(&app, player).y, REST_Y);
    }

    #[test]
    fn pure_step_terminal_velocity_and_resting_contact() {
        let rects = [PlatformRect {
            left: -448.0,
            right: 448.0,
            top: FLOOR_TOP,
            bottom: FLOOR_TOP - 40.0,
            one_way: false,
        }];
        let mut pos_arr = [0.0, 1000.0, 0.0];
        let mut vel = [0.0, 0.0];
        let mut grounded = false;
        for _ in 0..600 {
            grounded = platform_step(
                &mut pos_arr,
                &mut vel,
                HALF,
                [0.0, 0.0],
                PLATFORM_FIXED_DT_SECS,
                1400.0,
                900.0,
                &rects,
            );
            assert!(vel[1] >= -900.0, "never below terminal velocity");
            if grounded {
                break;
            }
        }
        assert!(grounded && pos_arr[1] == REST_Y && vel[1] == 0.0);
    }
}
