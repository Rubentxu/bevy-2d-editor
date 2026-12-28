//! Visual-only position interpolation (TASK-635, SIM-07).
//!
//! Physics in this codebase advances per declared tick
//! (`gameplay_runtime::WorldStepClock`, TASK-611) and writes the
//! actor `Transform` directly: movement, jump, patrol and the
//! preview integrator all accumulate into it, and collision,
//! sensors and snapshots read it back. The actor `Transform` is
//! therefore physics-owned state, and this module never writes
//! it. What it owns instead is a presentation triple per actor —
//! previous tick position, current tick position, and the render
//! clock's fraction inside the current tick — from which a purely
//! visual position is derived:
//!
//! `visual = lerp(prev_physics, curr_physics, alpha)`
//!
//! Guarantees, by construction:
//!
//! - **No physics contact.** [`record_visual_positions`] only
//!   *reads* `&Transform` and the read-only resources
//!   (`WorldStepClock`, `MatchState`); [`VisualInterpolationState`]
//!   holds copied `Vec3`s. No function here takes `&mut Transform`
//!   of an actor, touches a step clock accumulator, or feeds any
//!   system that consumes tick outcomes. Identical frame feeds
//!   therefore produce identical ticks, events and terminal
//!   positions with and without this layer (proven in
//!   `tests/visual_interpolation_635.rs`, traces with and without
//!   render presentation).
//! - **Camera is the applied consumer.** Both follow systems
//!   (preview and player window) write only the `Camera2d`
//!   transform — an entity no simulation system queries — with
//!   the player's interpolated position when this layer is
//!   installed, and fall back to today's verbatim copy when it
//!   is not. Sprite actors keep their physics transform for the
//!   simulation; their visual positions are exposed read-only
//!   via [`VisualInterpolationState::visual_position`] for any
//!   presentation consumer.
//! - **Bounded suspension recovery.** [`VisualClock::advance`]
//!   clamps one frame's contribution to
//!   [`MAX_VISUAL_FRAME_DT_SECS`]: returning from a suspended
//!   tab discards the excess instead of bursting through stale
//!   ticks, so the visual clock resumes inside the current tick
//!   rather than fast-forwarding the presentation.
//! - **Cleanup boundaries.** First sight of an entity (spawn /
//!   scene change) snaps `prev = curr`; entities that disappear
//!   are pruned; a `MatchState` tick decrease (restart /
//!   respawn / attempt reset) clears every track so the next
//!   record snaps; a discontinuity larger than any plausible
//!   per-tick travel (teleport) snaps instead of sweeping.
//!   [`VisualInterpolationState::snap_entity`] and
//!   [`VisualInterpolationState::clear_all`] are the explicit
//!   forms for owners of those boundaries.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

/// Largest frame delta the visual clock accepts from one render
/// frame, in seconds (0.25 s). Bevy's own virtual-time clamp
/// already bounds a resumed frame near this value; the visual
/// clock refuses to bank more than one such frame of catch-up,
/// so a suspension gap is dropped, never replayed visually.
pub const MAX_VISUAL_FRAME_DT_SECS: f32 = 0.25;

/// Absolute floor for the teleport discontinuity threshold, in
/// world units: a per-tick jump larger than this (and larger
/// than eight times the track's last per-tick travel) is a
/// teleport, not motion, and snaps instead of sweeping.
pub const SNAP_DISTANCE_PX: f32 = 128.0;

/// Presentation clock: converts render-frame deltas into the
/// fraction of the current physics tick that has elapsed,
/// bounded against suspension bursts. Mirrors the sibling
/// accumulators' binary-fp epsilon so decimal ticks land whole.
#[derive(Debug, Clone)]
pub struct VisualClock {
    tick_dt: f32,
    accumulator: f32,
    ticks_crossed_total: u64,
}

impl Default for VisualClock {
    fn default() -> Self {
        Self::new(gameplay_runtime::DEFAULT_TICK_DT_SECS)
    }
}

impl VisualClock {
    pub fn new(tick_dt: f32) -> Self {
        Self {
            tick_dt: if tick_dt > 0.0 {
                tick_dt
            } else {
                gameplay_runtime::DEFAULT_TICK_DT_SECS
            },
            accumulator: 0.0,
            ticks_crossed_total: 0,
        }
    }

    /// Declared physics tick this clock subdivides.
    pub fn tick_dt(&self) -> f32 {
        self.tick_dt
    }

    /// Fraction of the current tick elapsed, in `[0.0, 1.0)`.
    pub fn alpha(&self) -> f32 {
        (self.accumulator / self.tick_dt).clamp(0.0, 1.0)
    }

    /// Seconds banked inside the current (unfinished) tick —
    /// the presentation side of the accumulated lag: the visual
    /// position lags the newest physics tick by
    /// `tick_dt - accumulator` seconds of simulated time.
    pub fn accumulator_secs(&self) -> f32 {
        self.accumulator
    }

    /// Whole ticks crossed since construction/reset.
    pub fn ticks_crossed_total(&self) -> u64 {
        self.ticks_crossed_total
    }

    /// Retarget the tick duration (profile declaration changed);
    /// the partial tick is dropped, like every sibling reset.
    pub fn set_tick_dt(&mut self, tick_dt: f32) {
        if tick_dt > 0.0 && (tick_dt - self.tick_dt).abs() > 1e-9 {
            self.tick_dt = tick_dt;
            self.reset();
        }
    }

    /// Drop the partial tick (mode/suspension boundary).
    pub fn reset(&mut self) {
        self.accumulator = 0.0;
        self.ticks_crossed_total = 0;
    }

    /// Feed one render frame's delta; returns whole physics
    /// ticks crossed. The delta is clamped to
    /// [`MAX_VISUAL_FRAME_DT_SECS`] first — the excess of a
    /// suspended tab is discarded, so catch-up per frame is
    /// bounded by construction and the accumulator always stays
    /// below one tick after the call.
    pub fn advance(&mut self, frame_dt: f32) -> usize {
        let dt = frame_dt.max(0.0).min(MAX_VISUAL_FRAME_DT_SECS);
        self.accumulator += dt;
        let steps = (self.accumulator / self.tick_dt + 1e-3).floor();
        if steps <= 0.0 {
            return 0;
        }
        let steps = steps as usize;
        self.accumulator -= steps as f32 * self.tick_dt;
        if self.accumulator < 0.0 {
            self.accumulator = 0.0;
        }
        self.ticks_crossed_total += steps as u64;
        steps
    }
}

/// One actor's presentation triple: the physics positions at the
/// last two observed ticks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VisualPositionTrack {
    /// Physics position one tick ago (interpolation start).
    pub prev: Vec3,
    /// Newest observed physics position (interpolation end).
    pub curr: Vec3,
}

impl VisualPositionTrack {
    fn snapped(pos: Vec3) -> Self {
        Self {
            prev: pos,
            curr: pos,
        }
    }

    fn visual(&self, alpha: f32) -> Vec3 {
        self.prev.lerp(self.curr, alpha.clamp(0.0, 1.0))
    }
}

/// Presentation interpolation state (resource). Installed by the
/// preview/gameplay registration and the player window; absent
/// in bare/headless apps, where every consumer keeps its legacy
/// verbatim behaviour.
#[derive(Debug, Resource)]
pub struct VisualInterpolationState {
    clock: VisualClock,
    tracks: HashMap<Entity, VisualPositionTrack>,
    last_match_tick: Option<u64>,
}

impl Default for VisualInterpolationState {
    fn default() -> Self {
        Self {
            clock: VisualClock::default(),
            tracks: HashMap::new(),
            last_match_tick: None,
        }
    }
}

impl VisualInterpolationState {
    pub fn new(tick_dt: f32) -> Self {
        Self {
            clock: VisualClock::new(tick_dt),
            tracks: HashMap::new(),
            last_match_tick: None,
        }
    }

    /// The render clock (alpha / accumulated lag measurement).
    pub fn clock(&self) -> &VisualClock {
        &self.clock
    }

    /// Mutable clock access for owners that advance presentation
    /// time themselves (the recorder system is the usual driver).
    pub fn clock_mut(&mut self) -> &mut VisualClock {
        &mut self.clock
    }

    /// Number of actors currently tracked.
    pub fn tracked(&self) -> usize {
        self.tracks.len()
    }

    /// Record an actor's newest physics position, shifting
    /// `curr` into `prev` (called once per physics tick;
    /// unchanged positions are no-ops). First sight snaps; a
    /// teleport discontinuity snaps.
    pub fn record(&mut self, entity: Entity, physics_pos: Vec3) {
        self.record_observed(entity, physics_pos, true);
    }

    /// Record an actor's newest observed physics position.
    /// With `shift` (a whole tick crossed this frame) ordinary
    /// travel moves the pair one tick; without it, `curr`
    /// follows sub-tick physics (finer movement substeps) while
    /// `prev` stays at the last tick boundary, so the pair
    /// always spans the declared tick the alpha subdivides.
    /// First sight and teleport discontinuities snap either way.
    pub fn record_observed(&mut self, entity: Entity, physics_pos: Vec3, shift: bool) {
        match self.tracks.get_mut(&entity) {
            None => {
                self.tracks
                    .insert(entity, VisualPositionTrack::snapped(physics_pos));
            }
            Some(track) => {
                if track.curr == physics_pos {
                    return;
                }
                let last_step = track.curr.distance(track.prev);
                let jump = track.curr.distance(physics_pos);
                let threshold = SNAP_DISTANCE_PX.max(8.0 * last_step);
                if jump > threshold {
                    *track = VisualPositionTrack::snapped(physics_pos);
                } else {
                    if shift {
                        track.prev = track.curr;
                    }
                    track.curr = physics_pos;
                }
            }
        }
    }

    /// The actor's purely visual position right now, or `None`
    /// when the actor was never recorded.
    pub fn visual_position(&self, entity: Entity) -> Option<Vec3> {
        self.tracks
            .get(&entity)
            .map(|t| t.visual(self.clock.alpha()))
    }

    /// The actor's raw track (previous/newest physics copies),
    /// for presentation consumers and tests.
    pub fn track(&self, entity: Entity) -> Option<VisualPositionTrack> {
        self.tracks.get(&entity).copied()
    }

    /// Explicit teleport/respawn cleanup for one actor: the
    /// next visual position is exactly `physics_pos`.
    pub fn snap_entity(&mut self, entity: Entity, physics_pos: Vec3) {
        self.tracks
            .insert(entity, VisualPositionTrack::snapped(physics_pos));
    }

    /// Drop one actor's track (despawn cleanup).
    pub fn clear_entity(&mut self, entity: Entity) {
        self.tracks.remove(&entity);
    }

    /// Drop every track and the partial tick (scene change /
    /// attempt boundary): the next record of any actor snaps.
    pub fn clear_all(&mut self) {
        self.tracks.clear();
        self.clock.reset();
        self.last_match_tick = None;
    }

    /// Prune tracks whose actors were not seen this frame
    /// (scene-change despawns).
    pub fn retain_seen(&mut self, seen: &HashSet<Entity>) {
        self.tracks.retain(|entity, _| seen.contains(entity));
    }

    /// Observe the match tick: a decrease means a restart /
    /// respawn / attempt reset boundary was crossed, so every
    /// track is dropped and the next record snaps. Returns
    /// `true` when the boundary fired.
    pub fn observe_match_tick(&mut self, tick: u64) -> bool {
        let fired = matches!(self.last_match_tick, Some(prev) if tick < prev);
        if fired {
            self.tracks.clear();
        }
        self.last_match_tick = Some(tick);
        fired
    }
}

/// Recorder system: advances the visual clock by this frame's
/// delta and copies every non-camera actor's physics position
/// into the tracks. Read-only over the world — `&Transform`
/// queries and borrowed resources only — and a no-op when the
/// state resource is absent. Register it after the step chain
/// in the same schedule that runs physics.
pub fn record_visual_positions(
    time: Res<Time>,
    step_clock: Option<Res<gameplay_runtime::WorldStepClock>>,
    match_state: Option<Res<gameplay_runtime::MatchState>>,
    mut state: Option<ResMut<VisualInterpolationState>>,
    actors: Query<(Entity, &Transform), Without<Camera2d>>,
) {
    let Some(state) = state.as_deref_mut() else {
        return;
    };
    let tick_dt = step_clock
        .map(|c| c.tick_dt())
        .unwrap_or_else(|| gameplay_runtime::DEFAULT_TICK_DT_SECS);
    state.clock.set_tick_dt(tick_dt);
    let crossed = state.clock.advance(time.delta_secs());
    if let Some(match_state) = match_state {
        state.observe_match_tick(match_state.tick);
    }
    let mut seen: HashSet<Entity> = HashSet::with_capacity(actors.iter().len());
    for (entity, transform) in &actors {
        seen.insert(entity);
        match crossed {
            // No tick crossed: existing pairs stay untouched so
            // they always span exactly one declared tick (the
            // span alpha subdivides); only a first sight (spawn)
            // is snapped in.
            0 => {
                if state.track(entity).is_none() {
                    state.snap_entity(entity, transform.translation);
                }
            }
            1 => state.record_observed(entity, transform.translation, true),
            // Two or more ticks in one frame (suspension recovery,
            // very low render rate): showing the newest tick
            // position beats sweeping a compressed multi-tick pair
            // through one alpha span. Interpolation re-syncs on
            // the next single-tick frame.
            _ => state.snap_entity(entity, transform.translation),
        }
    }
    state.retain_seen(&seen);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suspended_frame_is_bounded_not_banked() {
        let mut clock = VisualClock::new(0.1);
        assert_eq!(clock.advance(0.05), 0);
        // A 5 s suspension gap contributes at most MAX_VISUAL_FRAME_DT_SECS.
        let crossed = clock.advance(5.0);
        assert!(
            crossed <= 3,
            "one resumed frame crosses at most ceil(0.25/0.1) ticks, got {crossed}"
        );
        assert!(clock.alpha() < 1.0);
        assert!(clock.accumulator_secs() < clock.tick_dt());
    }
}
