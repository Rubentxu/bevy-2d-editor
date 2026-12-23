//! Typed bone clips: curves, events, blending, layers and baking
//! (TASK-214, composable-studio C08).
//!
//! A [`BoneClip`] animates a C04 [`Skeleton`](crate::rig::Skeleton) over
//! time: per-bone tracks with typed channels (rotation / translation /
//! scale), keyframes with a per-segment [`Easing`], named markers and
//! events, and a declared [`LoopMode`]. Sampling is **pure** —
//! [`BoneClip::sample`] maps an explicit time to a C04
//! [`Pose`](crate::rig::Pose) with no playback state, so headless and
//! preview consumers evaluate the identical function (the Bevy seam
//! in `editor-bevy::rig` only forwards the sampled pose to
//! `apply_rig_pose`). The sampled pose is the base pose the C05
//! `solve_rig` pipeline consumes; this module does not alter it.
//!
//! ## Time units (declared, never ambiguous)
//!
//! All clip times are **milliseconds** as `f32` (`duration_ms`,
//! keyframe `time_ms`, event times, sample times). There is no frame
//! notion inside a clip: "frames" enter only through baking, where an
//! explicit fps converts to a millisecond step. [`ElapsedMs`] can be
//! converted by the caller (`ElapsedMs.0 as f32`); the raster
//! [`AnimationClip`](crate::animation_clip::AnimationClip) format is a
//! separate, unchanged type — this module extends, never replaces it.
//!
//! ## Sampling semantics
//!
//! - Rotation interpolates along the **shortest arc**; translation and
//!   scale interpolate component-wise (linear in the eased parameter).
//! - The easing stored on a keyframe shapes the segment *starting* at
//!   that keyframe. Before the first / after the last key of a channel
//!   the edge value holds.
//! - [`LoopMode::Once`]: `t > duration_ms` is an error (loud, never a
//!   silent clamp). [`LoopMode::Loop`]: time wraps modulo the duration,
//!   so `sample(duration) == sample(0)` exactly; when the extreme
//!   keyframes differ the wrap is a real discontinuity —
//!   [`BoneClip::is_seamless`] reports it; nothing hides it.
//!   [`LoopMode::PingPong`]: time folds on a `2 * duration` period.
//! - Negative or non-finite times are errors in every mode.
//!
//! ## Composition
//!
//! [`blend_poses`] / [`sample_transition`] mix two poses/clips with a
//! weight `w ∈ [0, 1]` (shortest-arc for rotation, rest-filled for
//! fields a pose does not override). [`compose_layers`] stacks
//! [`ClipLayer`]s in slice order with override/additive modes and an
//! optional per-layer bone mask. [`bake_composition`] freezes any such
//! composition into a new editable [`BoneClip`].
//!
//! ## Events
//!
//! Markers and events fire on **forward playhead crossings** of the
//! half-open interval `(prev, new]` — the same convention as the raster
//! clip's `marker_crossings`. Backward motion and seeks emit nothing;
//! [`ClipEventCursor`] rebases on seek so each crossing emits exactly
//! once per traversal. Sampling is stateless; the cursor is the only
//! (caller-owned) playback state, and it lives outside the clip.
//!
//! ## Surface parity
//!
//! Typed model + pure functions + the Bevy preview seam only. No
//! SDK/GUI/DSL/CLI/MCP/WebMCP/Code Mode op is wired in this slice —
//! those surfaces are **NOT_RUN** (declared, not passed): the human
//! Animation Studio is C12/TASK-218 and export wiring is C19.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use thiserror::Error;

use crate::composition::RigPoint;
use crate::document::Vec2;
use crate::ids::StableId;
use crate::rig::{Bone, BoneOverride, Pose, RigError, Skeleton};

/// Errors from bone-clip validation, sampling, blending, layering,
/// retargeting and baking. Every variant is loud: invalid clips,
/// out-of-range times and missing retarget bones are reported, never
/// clamped away or silently dropped.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum BoneClipError {
    /// The clip (or a bake/blend parameter) is structurally invalid:
    /// zero duration, unsorted or out-of-range keys, non-finite or
    /// zero-scale values, duplicate names/tracks, bad fps/window…
    #[error("invalid bone clip: {0}")]
    Invalid(String),
    /// Sample time cannot be resolved on this clip (negative,
    /// non-finite, or past the end of a `Once` clip).
    #[error(
        "sample time {t_ms} ms is out of range for clip '{clip}' (duration {duration_ms} ms, loop mode {loop_mode:?})"
    )]
    TimeOutOfRange {
        /// Clip name (diagnostics only).
        clip: String,
        /// Offending time in milliseconds.
        t_ms: f32,
        /// Clip duration in milliseconds.
        duration_ms: f32,
        /// Clip loop mode.
        loop_mode: LoopMode,
    },
    /// Blend weight outside `[0, 1]` or non-finite.
    #[error("blend weight {0} is outside [0, 1]")]
    InvalidWeight(f32),
    /// A sampled/composed pose failed C04 rig validation (unknown
    /// bone, bad effective transform).
    #[error("rig error: {0}")]
    Rig(#[from] RigError),
}

/// How a [`BoneClip`] resolves times outside `[0, duration]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LoopMode {
    /// Play once; sampling past the duration is an error.
    #[default]
    Once,
    /// Wrap modulo the duration (`sample(duration) == sample(0)`).
    Loop,
    /// Fold back and forth on a `2 * duration` period.
    PingPong,
}

/// Segment easing: maps a normalized segment parameter `u ∈ [0, 1]` to
/// the interpolation parameter. The declared set is linear, smoothstep
/// and quadratic/cubic ease-in/ease-out — typed, serde-stable
/// (`snake_case`) and unit-tested against analytic values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Easing {
    /// `u`
    #[default]
    Linear,
    /// `u²(3 − 2u)` (zero slope at both ends).
    Smoothstep,
    /// `u²`
    EaseInQuad,
    /// `1 − (1 − u)²`
    EaseOutQuad,
    /// `u³`
    EaseInCubic,
    /// `1 − (1 − u)³`
    EaseOutCubic,
}

impl Easing {
    /// All easings, in declaration order (for UI/DSL enumeration).
    pub const ALL: [Easing; 6] = [
        Easing::Linear,
        Easing::Smoothstep,
        Easing::EaseInQuad,
        Easing::EaseOutQuad,
        Easing::EaseInCubic,
        Easing::EaseOutCubic,
    ];

    /// Stable `snake_case` name (the serde spelling).
    pub fn name(self) -> &'static str {
        match self {
            Easing::Linear => "linear",
            Easing::Smoothstep => "smoothstep",
            Easing::EaseInQuad => "ease_in_quad",
            Easing::EaseOutQuad => "ease_out_quad",
            Easing::EaseInCubic => "ease_in_cubic",
            Easing::EaseOutCubic => "ease_out_cubic",
        }
    }

    /// Parse a stable name; unknown names are an explicit error
    /// listing the valid set (never a silent fallback to linear).
    pub fn from_name(name: &str) -> Result<Easing, BoneClipError> {
        Easing::ALL
            .into_iter()
            .find(|e| e.name() == name)
            .ok_or_else(|| {
                BoneClipError::Invalid(format!(
                    "unknown easing '{name}' (valid: {})",
                    Easing::ALL
                        .iter()
                        .map(|e| e.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            })
    }

    /// Evaluate the easing at `u` (clamped to `[0, 1]` first).
    pub fn apply(self, u: f32) -> f32 {
        let u = u.clamp(0.0, 1.0);
        match self {
            Easing::Linear => u,
            Easing::Smoothstep => u * u * (3.0 - 2.0 * u),
            Easing::EaseInQuad => u * u,
            Easing::EaseOutQuad => 1.0 - (1.0 - u) * (1.0 - u),
            Easing::EaseInCubic => u * u * u,
            Easing::EaseOutCubic => {
                let v = 1.0 - u;
                1.0 - v * v * v
            }
        }
    }
}

/// A typed animation channel on a bone track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipChannel {
    /// Z rotation (radians, shortest-arc interpolation).
    Rotation,
    /// Translation in parent space (rig units).
    Translation,
    /// Per-axis scale.
    Scale,
}

impl ClipChannel {
    /// All channels, in declaration order.
    pub const ALL: [ClipChannel; 3] = [
        ClipChannel::Rotation,
        ClipChannel::Translation,
        ClipChannel::Scale,
    ];

    /// Stable `snake_case` name (the serde spelling).
    pub fn name(self) -> &'static str {
        match self {
            ClipChannel::Rotation => "rotation",
            ClipChannel::Translation => "translation",
            ClipChannel::Scale => "scale",
        }
    }

    /// Parse a stable name; unknown names are an explicit error.
    pub fn from_name(name: &str) -> Result<ClipChannel, BoneClipError> {
        ClipChannel::ALL
            .into_iter()
            .find(|c| c.name() == name)
            .ok_or_else(|| {
                BoneClipError::Invalid(format!(
                    "unknown clip channel '{name}' (valid: {})",
                    ClipChannel::ALL
                        .iter()
                        .map(|c| c.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            })
    }
}

fn default_easing() -> Easing {
    Easing::Linear
}

/// One rotation keyframe. `easing` shapes the segment from this key to
/// the next; the last key's easing is inert.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RotationKey {
    /// Key time in milliseconds from clip start, within `[0, duration]`.
    pub time_ms: f32,
    /// Rotation around z, radians counter-clockwise (y-up).
    pub rotation_rad: f32,
    /// Easing of the segment starting at this key.
    #[serde(default = "default_easing")]
    pub easing: Easing,
}

/// One translation keyframe (parent space, rig units, y-up).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TranslationKey {
    /// Key time in milliseconds from clip start, within `[0, duration]`.
    pub time_ms: f32,
    /// Bone pivot position in parent-bone space.
    pub translation: RigPoint,
    /// Easing of the segment starting at this key.
    #[serde(default = "default_easing")]
    pub easing: Easing,
}

/// One scale keyframe (per-axis; components must be finite, non-zero).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScaleKey {
    /// Key time in milliseconds from clip start, within `[0, duration]`.
    pub time_ms: f32,
    /// Per-axis scale.
    pub scale: Vec2,
    /// Easing of the segment starting at this key.
    #[serde(default = "default_easing")]
    pub easing: Easing,
}

/// All keys of one bone for one clip: up to one key list per channel.
/// An empty channel list means the channel is not animated (the bone's
/// rest value, or a lower layer's value, survives composition).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoneTrack {
    /// Bone this track animates (C04 [`StableId`]).
    pub bone: StableId,
    /// Rotation keys, strictly increasing in time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rotation: Vec<RotationKey>,
    /// Translation keys, strictly increasing in time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub translation: Vec<TranslationKey>,
    /// Scale keys, strictly increasing in time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scale: Vec<ScaleKey>,
}

impl BoneTrack {
    /// An empty track for `bone` (add keys via the `with_*` builders or
    /// by pushing into the public lists).
    pub fn new(bone: StableId) -> Self {
        Self {
            bone,
            rotation: Vec::new(),
            translation: Vec::new(),
            scale: Vec::new(),
        }
    }

    /// Append a rotation key (builder style).
    pub fn with_rotation_key(mut self, time_ms: f32, rotation_rad: f32, easing: Easing) -> Self {
        self.rotation.push(RotationKey {
            time_ms,
            rotation_rad,
            easing,
        });
        self
    }

    /// Append a translation key (builder style).
    pub fn with_translation_key(
        mut self,
        time_ms: f32,
        translation: RigPoint,
        easing: Easing,
    ) -> Self {
        self.translation.push(TranslationKey {
            time_ms,
            translation,
            easing,
        });
        self
    }

    /// Append a scale key (builder style).
    pub fn with_scale_key(mut self, time_ms: f32, scale: Vec2, easing: Easing) -> Self {
        self.scale.push(ScaleKey {
            time_ms,
            scale,
            easing,
        });
        self
    }

    /// True when no channel carries any key (rejected by validation).
    pub fn is_empty(&self) -> bool {
        self.rotation.is_empty() && self.translation.is_empty() && self.scale.is_empty()
    }

    /// True when `channel` carries at least one key on this track.
    pub fn has_channel(&self, channel: ClipChannel) -> bool {
        match channel {
            ClipChannel::Rotation => !self.rotation.is_empty(),
            ClipChannel::Translation => !self.translation.is_empty(),
            ClipChannel::Scale => !self.scale.is_empty(),
        }
    }
}

/// A named time point inside a clip (no payload). Fires on forward
/// playhead crossings like the raster clip's markers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipMarker {
    /// Marker name (unique within the clip).
    pub name: String,
    /// Time in milliseconds from clip start.
    pub time_ms: f32,
}

/// A named event inside a clip, with an optional simple payload.
/// Fires on forward playhead crossings (see [`BoneClip::events_between`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipEvent {
    /// Event name (unique within the clip).
    pub name: String,
    /// Time in milliseconds from clip start.
    pub time_ms: f32,
    /// Optional simple payload (e.g. a sound/state name); `None` = bare event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<String>,
}

impl ClipEvent {
    /// A bare event without payload.
    pub fn new(name: impl Into<String>, time_ms: f32) -> Self {
        Self {
            name: name.into(),
            time_ms,
            payload: None,
        }
    }

    /// An event carrying a simple string payload.
    pub fn with_payload(name: impl Into<String>, time_ms: f32, payload: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            time_ms,
            payload: Some(payload.into()),
        }
    }
}

/// Which authored list a fired event came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipEventKind {
    /// A [`ClipMarker`].
    Marker,
    /// A [`ClipEvent`].
    Event,
}

/// One marker/event firing produced by a forward playhead crossing.
#[derive(Debug, Clone, PartialEq)]
pub struct FiredClipEvent {
    /// Authored (marker/event) name.
    pub name: String,
    /// Payload for events; always `None` for markers.
    pub payload: Option<String>,
    /// Absolute playback time of the crossing, in milliseconds
    /// (unbounded timeline: loop laps keep counting up).
    pub at_ms: f32,
    /// Whether this firing came from the marker or the event list.
    pub kind: ClipEventKind,
}

/// A typed bone-animation clip: duration, per-bone tracks, markers,
/// events and a loop mode. Pure authored data; sampling produces a
/// C04 [`Pose`] (see [`BoneClip::sample`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoneClip {
    /// Clip name (also the name of every sampled pose).
    pub name: String,
    /// Clip duration in milliseconds; must be finite and `> 0`.
    pub duration_ms: f32,
    /// How times outside `[0, duration_ms]` resolve (default `Once`).
    #[serde(default)]
    pub loop_mode: LoopMode,
    /// Per-bone tracks, at most one per bone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<BoneTrack>,
    /// Timed markers (payload-free crossing points).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<ClipMarker>,
    /// Timed events with optional payload.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<ClipEvent>,
}

fn invalid(msg: impl Into<String>) -> BoneClipError {
    BoneClipError::Invalid(msg.into())
}

fn check_key_times(
    clip: &str,
    bone: &StableId,
    channel: ClipChannel,
    times: &[f32],
    duration_ms: f32,
) -> Result<(), BoneClipError> {
    for (i, t) in times.iter().enumerate() {
        if !t.is_finite() || *t < 0.0 || *t > duration_ms {
            return Err(invalid(format!(
                "clip '{clip}' bone '{bone}' {} key {} time {t} ms is outside [0, {duration_ms}]",
                channel.name(),
                i
            )));
        }
        if i > 0 && *t <= times[i - 1] {
            return Err(invalid(format!(
                "clip '{clip}' bone '{bone}' {} keys must be strictly increasing in time (key {i} at {t} ms)",
                channel.name()
            )));
        }
    }
    Ok(())
}

impl BoneClip {
    /// An empty clip (`Once`, no tracks/markers/events). Zero duration
    /// until set — validation rejects it until fixed.
    pub fn new(name: impl Into<String>, duration_ms: f32) -> Self {
        Self {
            name: name.into(),
            duration_ms,
            loop_mode: LoopMode::Once,
            tracks: Vec::new(),
            markers: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Validate structure and values. Sampling re-validates, so even a
    /// hand-built literal clip fails loud instead of sampling garbage.
    pub fn validate(&self) -> Result<(), BoneClipError> {
        if self.name.trim().is_empty() {
            return Err(invalid("bone clip name must not be empty"));
        }
        if !self.duration_ms.is_finite() || self.duration_ms <= 0.0 {
            return Err(invalid(format!(
                "clip '{}' duration_ms must be finite and > 0 (got {})",
                self.name, self.duration_ms
            )));
        }
        let mut seen_bones: BTreeSet<&StableId> = BTreeSet::new();
        for track in &self.tracks {
            if !seen_bones.insert(&track.bone) {
                return Err(invalid(format!(
                    "clip '{}' has duplicate track for bone '{}'",
                    self.name, track.bone
                )));
            }
            if track.is_empty() {
                return Err(invalid(format!(
                    "clip '{}' track for bone '{}' has no keys on any channel",
                    self.name, track.bone
                )));
            }
            check_key_times(
                &self.name,
                &track.bone,
                ClipChannel::Rotation,
                &track.rotation.iter().map(|k| k.time_ms).collect::<Vec<_>>(),
                self.duration_ms,
            )?;
            for k in &track.rotation {
                if !k.rotation_rad.is_finite() {
                    return Err(invalid(format!(
                        "clip '{}' bone '{}' rotation key at {} ms must be finite",
                        self.name, track.bone, k.time_ms
                    )));
                }
            }
            check_key_times(
                &self.name,
                &track.bone,
                ClipChannel::Translation,
                &track
                    .translation
                    .iter()
                    .map(|k| k.time_ms)
                    .collect::<Vec<_>>(),
                self.duration_ms,
            )?;
            for k in &track.translation {
                if !k.translation.x.is_finite() || !k.translation.y.is_finite() {
                    return Err(invalid(format!(
                        "clip '{}' bone '{}' translation key at {} ms must be finite",
                        self.name, track.bone, k.time_ms
                    )));
                }
            }
            check_key_times(
                &self.name,
                &track.bone,
                ClipChannel::Scale,
                &track.scale.iter().map(|k| k.time_ms).collect::<Vec<_>>(),
                self.duration_ms,
            )?;
            for k in &track.scale {
                if !k.scale.x.is_finite()
                    || !k.scale.y.is_finite()
                    || k.scale.x == 0.0
                    || k.scale.y == 0.0
                {
                    return Err(invalid(format!(
                        "clip '{}' bone '{}' scale key at {} ms must be finite and non-zero per component",
                        self.name, track.bone, k.time_ms
                    )));
                }
            }
        }
        // Marker/event times: [0, duration] for Once (an end-of-clip
        // event is meaningful), [0, duration) for cyclic modes (the
        // end instant is the next cycle's 0, already covered there).
        let cyclic = self.loop_mode != LoopMode::Once;
        let mut seen_names: BTreeSet<&str> = BTreeSet::new();
        for marker in &self.markers {
            if marker.name.trim().is_empty() {
                return Err(invalid(format!(
                    "clip '{}' has a marker with an empty name",
                    self.name
                )));
            }
            if !seen_names.insert(marker.name.as_str()) {
                return Err(invalid(format!(
                    "clip '{}' has duplicate marker/event name '{}'",
                    self.name, marker.name
                )));
            }
            check_event_time(
                &self.name,
                "marker",
                &marker.name,
                marker.time_ms,
                self.duration_ms,
                cyclic,
            )?;
        }
        for event in &self.events {
            if event.name.trim().is_empty() {
                return Err(invalid(format!(
                    "clip '{}' has an event with an empty name",
                    self.name
                )));
            }
            if !seen_names.insert(event.name.as_str()) {
                return Err(invalid(format!(
                    "clip '{}' has duplicate marker/event name '{}'",
                    self.name, event.name
                )));
            }
            check_event_time(
                &self.name,
                "event",
                &event.name,
                event.time_ms,
                self.duration_ms,
                cyclic,
            )?;
        }
        Ok(())
    }

    /// Bones whose track animates `channel` (authoring/query helper).
    pub fn bones_on(&self, channel: ClipChannel) -> Vec<StableId> {
        self.tracks
            .iter()
            .filter(|t| t.has_channel(channel))
            .map(|t| t.bone.clone())
            .collect()
    }

    /// Resolve an absolute playback time (ms) to a position inside
    /// `[0, duration_ms]` per [`LoopMode`](Self::loop_mode). Negative
    /// and non-finite times are always errors; `Once` rejects times
    /// past the duration instead of clamping.
    pub fn resolve_time(&self, t_ms: f32) -> Result<f32, BoneClipError> {
        let out_of_range = |t_ms: f32| BoneClipError::TimeOutOfRange {
            clip: self.name.clone(),
            t_ms,
            duration_ms: self.duration_ms,
            loop_mode: self.loop_mode,
        };
        if !t_ms.is_finite() || t_ms < 0.0 {
            return Err(out_of_range(t_ms));
        }
        match self.loop_mode {
            LoopMode::Once => {
                if t_ms > self.duration_ms {
                    Err(out_of_range(t_ms))
                } else {
                    Ok(t_ms)
                }
            }
            LoopMode::Loop => Ok(t_ms.rem_euclid(self.duration_ms)),
            LoopMode::PingPong => {
                let period = 2.0 * self.duration_ms;
                let c = t_ms.rem_euclid(period);
                Ok(if c <= self.duration_ms { c } else { period - c })
            }
        }
    }

    /// Pure sampling: evaluate every track at `t_ms` (resolved per
    /// loop mode) and return the resulting pose (named after the
    /// clip). Deterministic and stateless — the same `(clip, t)`
    /// always yields a bitwise-identical pose. Channels without keys
    /// stay absent from the override (rest value applies downstream).
    ///
    /// Note on scale: components interpolate linearly, so a segment
    /// whose endpoint scales have opposite signs crosses zero — key
    /// *values* are validated non-zero, but authors must not animate
    /// a sign flip through zero if a usable affine is required.
    pub fn sample(&self, t_ms: f32) -> Result<Pose, BoneClipError> {
        self.validate()?;
        let t = self.resolve_time(t_ms)?;
        let mut pose = Pose::new(self.name.clone());
        for track in &self.tracks {
            let mut ov = BoneOverride::default();
            if !track.rotation.is_empty() {
                ov.rotation_rad = Some(sample_rotation(&track.rotation, t));
            }
            if !track.translation.is_empty() {
                ov.translation = Some(sample_translation(&track.translation, t));
            }
            if !track.scale.is_empty() {
                ov.scale = Some(sample_scale(&track.scale, t));
            }
            pose.set_override(track.bone.clone(), ov);
        }
        Ok(pose)
    }

    /// True when every channel's extreme keys agree (rotation modulo
    /// a full turn), i.e. wrapping in `Loop` mode is continuous. A
    /// non-seamless looping clip still wraps by definition — the jump
    /// at the seam is the authored content, reported here, not hidden.
    pub fn is_seamless(&self) -> bool {
        self.tracks.iter().all(|track| {
            let rot_ok = match (track.rotation.first(), track.rotation.last()) {
                (Some(a), Some(b)) => wrap_angle(b.rotation_rad - a.rotation_rad).abs() <= 1e-6,
                _ => true,
            };
            let tr_ok = match (track.translation.first(), track.translation.last()) {
                (Some(a), Some(b)) => {
                    a.translation.x == b.translation.x && a.translation.y == b.translation.y
                }
                _ => true,
            };
            let sc_ok = match (track.scale.first(), track.scale.last()) {
                (Some(a), Some(b)) => a.scale.x == b.scale.x && a.scale.y == b.scale.y,
                _ => true,
            };
            rot_ok && tr_ok && sc_ok
        })
    }

    /// Marker/event firings for a forward playhead advance from
    /// `prev_ms` to `new_ms` on the absolute playback timeline
    /// (milliseconds since playback start, unbounded for cyclic
    /// modes). Declared semantics:
    ///
    /// - Half-open `(prev, new]`: a firing exactly at `prev` does not
    ///   refire; exactly at `new` it fires. Successive advances
    ///   therefore partition the timeline — no duplication, no gap.
    /// - `Loop`: firings repeat per lap (`k * duration + time_ms`),
    ///   including across the wrap instant.
    /// - `PingPong`: firings occur on both the forward pass
    ///   (`2k·duration + time`) and the returning pass
    ///   (`2k·duration + 2·duration − time`, for `0 < time < duration`).
    /// - `Once`: at most one firing per authored entry.
    /// - Backward motion (`new <= prev`), non-finite bounds and
    ///   invalid clips yield no firings: emits-per-crossing is a
    ///   forward-traversal notion, and seeks must rebase via
    ///   [`ClipEventCursor::seek`] (jumped-over entries never fire).
    pub fn events_between(&self, prev_ms: f32, new_ms: f32) -> Vec<FiredClipEvent> {
        if !prev_ms.is_finite() || !new_ms.is_finite() || new_ms <= prev_ms {
            return Vec::new();
        }
        if self.validate().is_err() {
            return Vec::new();
        }
        let dur = self.duration_ms;
        let mut fired: Vec<FiredClipEvent> = Vec::new();
        let collect = |name: &str,
                           payload: Option<String>,
                           time_ms: f32,
                           kind: ClipEventKind,
                           fired: &mut Vec<FiredClipEvent>| {
            match self.loop_mode {
                LoopMode::Once => {
                    if time_ms > prev_ms && time_ms <= new_ms {
                        fired.push(FiredClipEvent {
                            name: name.to_string(),
                            payload: payload.clone(),
                            at_ms: time_ms,
                            kind,
                        });
                    }
                }
                LoopMode::Loop => {
                    // Smallest lap k >= 0 with k*dur + time > prev.
                    let mut t = if time_ms > prev_ms {
                        time_ms
                    } else {
                        time_ms + ((prev_ms - time_ms) / dur).floor() * dur + dur
                    };
                    // Float dust guard: step back while the previous
                    // lap still lands inside (prev, new].
                    while t - dur > prev_ms {
                        t -= dur;
                    }
                    while t <= new_ms {
                        fired.push(FiredClipEvent {
                            name: name.to_string(),
                            payload: payload.clone(),
                            at_ms: t,
                            kind,
                        });
                        t += dur;
                    }
                }
                LoopMode::PingPong => {
                    let period = 2.0 * dur;
                    // Forward passes: 2k*dur + time (time may be 0).
                    let mut t = first_at_or_after(time_ms, period, prev_ms);
                    while t <= new_ms {
                        fired.push(FiredClipEvent {
                            name: name.to_string(),
                            payload: payload.clone(),
                            at_ms: t,
                            kind,
                        });
                        t += period;
                    }
                    // Returning passes: 2k*dur + (2dur - time), only
                    // for interior times (0 and duration are turns,
                    // already covered by the forward series / folds).
                    if time_ms > 0.0 && time_ms < dur {
                        let mut t = first_at_or_after(period - time_ms, period, prev_ms);
                        while t <= new_ms {
                            fired.push(FiredClipEvent {
                                name: name.to_string(),
                                payload: payload.clone(),
                                at_ms: t,
                                kind,
                            });
                            t += period;
                        }
                    }
                }
            }
        };
        for marker in &self.markers {
            collect(
                &marker.name,
                None,
                marker.time_ms,
                ClipEventKind::Marker,
                &mut fired,
            );
        }
        for event in &self.events {
            collect(
                &event.name,
                event.payload.clone(),
                event.time_ms,
                ClipEventKind::Event,
                &mut fired,
            );
        }
        fired.sort_by(|a, b| {
            a.at_ms
                .partial_cmp(&b.at_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.name.cmp(&b.name))
        });
        fired
    }
}

/// Smallest `base + k * period` (`k >= 0`) strictly greater than
/// `prev_ms` — the first series instant inside `(prev_ms, …]`.
fn first_at_or_after(base: f32, period: f32, prev_ms: f32) -> f32 {
    if base > prev_ms {
        return base;
    }
    let mut t = base + ((prev_ms - base) / period).floor() * period + period;
    while t - period > prev_ms {
        t -= period;
    }
    t
}

fn check_event_time(
    clip: &str,
    kind_name: &str,
    name: &str,
    time_ms: f32,
    duration_ms: f32,
    cyclic: bool,
) -> Result<(), BoneClipError> {
    let inside = time_ms.is_finite()
        && time_ms >= 0.0
        && (if cyclic {
            time_ms < duration_ms
        } else {
            time_ms <= duration_ms
        });
    if !inside {
        return Err(invalid(format!(
            "clip '{clip}' {kind_name} '{name}' time {time_ms} ms is outside the clip (duration {duration_ms} ms{})",
            if cyclic {
                "; cyclic clips require time < duration"
            } else {
                ""
            }
        )));
    }
    Ok(())
}

/// Wrap an angle delta to `[-π, π]` (shortest-arc arithmetic).
fn wrap_angle(delta: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let mut d = delta.rem_euclid(tau);
    if d > std::f32::consts::PI {
        d -= tau;
    }
    d
}

/// Index of the segment containing `t` in a non-empty, validated key
/// list: `None` when `t` is at/before the first key or at/after the
/// last key (edge values hold outside).
fn segment_at(times: &[f32], t: f32) -> Option<usize> {
    if t <= times[0] || t >= *times.last().unwrap() {
        return None;
    }
    // First key strictly greater than t, minus one = segment start.
    let mut lo = 0usize;
    let mut hi = times.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        if times[mid] <= t {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    Some(lo - 1)
}

fn sample_rotation(keys: &[RotationKey], t: f32) -> f32 {
    match segment_at(&keys.iter().map(|k| k.time_ms).collect::<Vec<_>>(), t) {
        None => {
            if t <= keys[0].time_ms {
                keys[0].rotation_rad
            } else {
                keys.last().unwrap().rotation_rad
            }
        }
        Some(i) => {
            let a = &keys[i];
            let b = &keys[i + 1];
            let u = (t - a.time_ms) / (b.time_ms - a.time_ms);
            let e = a.easing.apply(u);
            a.rotation_rad + wrap_angle(b.rotation_rad - a.rotation_rad) * e
        }
    }
}

fn sample_translation(keys: &[TranslationKey], t: f32) -> RigPoint {
    match segment_at(&keys.iter().map(|k| k.time_ms).collect::<Vec<_>>(), t) {
        None => {
            if t <= keys[0].time_ms {
                keys[0].translation
            } else {
                keys.last().unwrap().translation
            }
        }
        Some(i) => {
            let a = &keys[i];
            let b = &keys[i + 1];
            let u = (t - a.time_ms) / (b.time_ms - a.time_ms);
            let e = a.easing.apply(u);
            RigPoint::new(
                a.translation.x + (b.translation.x - a.translation.x) * e,
                a.translation.y + (b.translation.y - a.translation.y) * e,
            )
        }
    }
}

fn sample_scale(keys: &[ScaleKey], t: f32) -> Vec2 {
    match segment_at(&keys.iter().map(|k| k.time_ms).collect::<Vec<_>>(), t) {
        None => {
            if t <= keys[0].time_ms {
                keys[0].scale
            } else {
                keys.last().unwrap().scale
            }
        }
        Some(i) => {
            let a = &keys[i];
            let b = &keys[i + 1];
            let u = (t - a.time_ms) / (b.time_ms - a.time_ms);
            let e = a.easing.apply(u);
            Vec2::new(
                a.scale.x + (b.scale.x - a.scale.x) * e,
                a.scale.y + (b.scale.y - a.scale.y) * e,
            )
        }
    }
}

/// Caller-owned forward-playhead cursor for exactly-once event
/// emission. Sampling stays stateless; this cursor remembers only the
/// last emitted boundary. `advance_to` chains partition the timeline
/// (each crossing fires once); `seek` rebases without firing, so
/// jumped-over markers/events never fire — including on backward
/// seeks, after which a fresh forward crossing fires again exactly
/// once per traversal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipEventCursor {
    last_ms: f32,
}

impl ClipEventCursor {
    /// A cursor starting at playback time 0.
    pub fn new() -> Self {
        Self { last_ms: 0.0 }
    }

    /// A cursor rebased at `t_ms` (as if playback had always been there).
    pub fn at(t_ms: f32) -> Self {
        Self { last_ms: t_ms }
    }

    /// The boundary the next advance starts from.
    pub fn last_ms(&self) -> f32 {
        self.last_ms
    }

    /// Rebase to `t_ms` without emitting (seek/scrub semantics).
    pub fn seek(&mut self, t_ms: f32) {
        self.last_ms = t_ms;
    }

    /// Advance to `new_ms`, emitting crossings in `(last, new]`.
    /// Backward or equal targets emit nothing and rebase to `new_ms`
    /// (a seek, not a traversal).
    pub fn advance_to(&mut self, clip: &BoneClip, new_ms: f32) -> Vec<FiredClipEvent> {
        if !new_ms.is_finite() || new_ms <= self.last_ms {
            self.last_ms = new_ms;
            return Vec::new();
        }
        let fired = clip.events_between(self.last_ms, new_ms);
        self.last_ms = new_ms;
        fired
    }
}

impl Default for ClipEventCursor {
    fn default() -> Self {
        Self::new()
    }
}

/// Blend two poses with weight `w` (`0` = pure `a`, `1` = pure `b`).
///
/// Field-wise over the union of overridden bones: a field a pose does
/// not override participates with its **rest** value, so `w = 0`/`1`
/// reproduce the pure poses' *effective* locals exactly (an override
/// field may appear/disappear vs the input pose, but FK agrees).
/// Rotation blends along the shortest arc; translation/scale/pivot
/// blend component-wise. `w` outside `[0, 1]` or non-finite is an
/// error — callers with overshooting curves must clamp explicitly.
pub fn blend_poses(skeleton: &Skeleton, a: &Pose, b: &Pose, w: f32) -> Result<Pose, BoneClipError> {
    if !w.is_finite() || !(0.0..=1.0).contains(&w) {
        return Err(BoneClipError::InvalidWeight(w));
    }
    a.validate_against(skeleton)?;
    b.validate_against(skeleton)?;
    // Fast paths keep the pure poses override-exact at the extremes.
    if w == 0.0 {
        return Ok(a.clone());
    }
    if w == 1.0 {
        return Ok(b.clone());
    }
    let mut bones: BTreeSet<&StableId> = BTreeSet::new();
    bones.extend(a.overrides.keys());
    bones.extend(b.overrides.keys());
    let mut out = Pose::new({
        let mut n = a.name.clone();
        if n.is_empty() {
            n = b.name.clone();
        }
        n
    });
    for id in bones {
        let rest = skeleton.bone(id).expect("validated above").rest;
        let oa = a.overrides.get(id).copied().unwrap_or_default();
        let ob = b.overrides.get(id).copied().unwrap_or_default();
        let rot_a = oa.rotation_rad.unwrap_or(rest.rotation_rad);
        let rot_b = ob.rotation_rad.unwrap_or(rest.rotation_rad);
        let tr_a = oa.translation.unwrap_or(rest.translation);
        let tr_b = ob.translation.unwrap_or(rest.translation);
        let sc_a = oa.scale.unwrap_or(rest.scale);
        let sc_b = ob.scale.unwrap_or(rest.scale);
        let pi_a = oa.pivot.unwrap_or(rest.pivot);
        let pi_b = ob.pivot.unwrap_or(rest.pivot);
        let mut ov = BoneOverride::default();
        if oa.rotation_rad.is_some() || ob.rotation_rad.is_some() {
            ov.rotation_rad = Some(rot_a + wrap_angle(rot_b - rot_a) * w);
        }
        if oa.translation.is_some() || ob.translation.is_some() {
            ov.translation = Some(RigPoint::new(
                tr_a.x + (tr_b.x - tr_a.x) * w,
                tr_a.y + (tr_b.y - tr_a.y) * w,
            ));
        }
        if oa.scale.is_some() || ob.scale.is_some() {
            ov.scale = Some(Vec2::new(
                sc_a.x + (sc_b.x - sc_a.x) * w,
                sc_a.y + (sc_b.y - sc_a.y) * w,
            ));
        }
        if oa.pivot.is_some() || ob.pivot.is_some() {
            ov.pivot = Some(RigPoint::new(
                pi_a.x + (pi_b.x - pi_a.x) * w,
                pi_a.y + (pi_b.y - pi_a.y) * w,
            ));
        }
        out.set_override(id.clone(), ov);
    }
    Ok(out)
}

/// Sample a transition from clip `a` to clip `b` over the declared
/// window `[window_start_ms, window_end_ms]`: both clips are sampled
/// at `t_ms` (each under its own duration/loop semantics) and blended
/// with `w = smoothstep(clamp((t − start) / (end − start)))`. At or
/// before the window start the result is pure `a`; at or after the
/// end, pure `b`; at the window midpoint `w = 0.5`. An empty or
/// inverted window is an error.
pub fn sample_transition(
    skeleton: &Skeleton,
    a: &BoneClip,
    b: &BoneClip,
    t_ms: f32,
    window_start_ms: f32,
    window_end_ms: f32,
) -> Result<Pose, BoneClipError> {
    if !window_start_ms.is_finite()
        || !window_end_ms.is_finite()
        || window_end_ms <= window_start_ms
    {
        return Err(invalid(format!(
            "transition window [{window_start_ms}, {window_end_ms}] ms must be finite with end > start"
        )));
    }
    let u = ((t_ms - window_start_ms) / (window_end_ms - window_start_ms)).clamp(0.0, 1.0);
    let w = Easing::Smoothstep.apply(u);
    let pose_a = a.sample(t_ms)?;
    let pose_b = b.sample(t_ms)?;
    blend_poses(skeleton, &pose_a, &pose_b, w)
}

/// How a [`ClipLayer`] composes onto the pose below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerMode {
    /// Sampled fields replace the current values (per field).
    Override,
    /// Sampled pose contributes its delta from rest: rotation adds
    /// the shortest-arc delta, translation adds the offset, scale
    /// multiplies by the rest-relative ratio. On an untouched bone
    /// the result equals the sampled pose (current = rest).
    Additive,
}

/// Per-layer bone restriction: only listed bones participate.
/// `None` on the layer means every bone the clip animates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoneMask {
    /// Bones the layer is allowed to affect.
    pub bones: Vec<StableId>,
}

impl BoneMask {
    /// A mask over exactly `bones`.
    pub fn new(bones: impl IntoIterator<Item = StableId>) -> Self {
        Self {
            bones: bones.into_iter().collect(),
        }
    }

    /// True when `bone` passes the mask.
    pub fn contains(&self, bone: &StableId) -> bool {
        self.bones.iter().any(|b| b == bone)
    }
}

/// One clip in a composition stack: the clip, its compose mode and an
/// optional bone mask. Layers apply in slice order (first = bottom).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipLayer {
    /// The clip sampled at the composition time.
    pub clip: BoneClip,
    /// Override or additive composition.
    pub mode: LayerMode,
    /// Optional bone mask; `None` = all bones in the clip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<BoneMask>,
}

impl ClipLayer {
    /// An unmasked layer.
    pub fn new(clip: BoneClip, mode: LayerMode) -> Self {
        Self {
            clip,
            mode,
            mask: None,
        }
    }

    /// Restrict this layer to `bones`.
    pub fn with_mask(mut self, bones: impl IntoIterator<Item = StableId>) -> Self {
        self.mask = Some(BoneMask::new(bones));
        self
    }
}

/// Compose `layers` at time `t_ms` against `skeleton`: start from the
/// empty (rest) pose and apply each layer in slice order — fields the
/// layer's clip samples (and the layer's mask admits) either override
/// the current values or add their rest-relative delta, per
/// [`LayerMode`]. Every layer clip is sampled at `t_ms` under its own
/// duration/loop semantics, so `t_ms` must be sampleable by all of
/// them. The result validates against the skeleton.
pub fn compose_layers(
    skeleton: &Skeleton,
    layers: &[ClipLayer],
    t_ms: f32,
) -> Result<Pose, BoneClipError> {
    let mut pose = Pose::new("composed");
    for layer in layers {
        let sampled = layer.clip.sample(t_ms)?;
        sampled.validate_against(skeleton)?;
        for (id, ov) in &sampled.overrides {
            if let Some(mask) = &layer.mask {
                if !mask.contains(id) {
                    continue;
                }
            }
            let rest = skeleton.bone(id).expect("validated above").rest;
            let entry = pose.overrides.entry(id.clone()).or_default();
            match layer.mode {
                LayerMode::Override => {
                    if let Some(r) = ov.rotation_rad {
                        entry.rotation_rad = Some(r);
                    }
                    if let Some(t) = ov.translation {
                        entry.translation = Some(t);
                    }
                    if let Some(s) = ov.scale {
                        entry.scale = Some(s);
                    }
                    if let Some(p) = ov.pivot {
                        entry.pivot = Some(p);
                    }
                }
                LayerMode::Additive => {
                    if let Some(r) = ov.rotation_rad {
                        let cur = entry.rotation_rad.unwrap_or(rest.rotation_rad);
                        let delta = wrap_angle(r - rest.rotation_rad);
                        entry.rotation_rad = Some(cur + delta);
                    }
                    if let Some(t) = ov.translation {
                        let cur = entry.translation.unwrap_or(rest.translation);
                        entry.translation = Some(RigPoint::new(
                            cur.x + (t.x - rest.translation.x),
                            cur.y + (t.y - rest.translation.y),
                        ));
                    }
                    if let Some(s) = ov.scale {
                        let cur = entry.scale.unwrap_or(rest.scale);
                        entry.scale = Some(Vec2::new(
                            cur.x * (s.x / rest.scale.x),
                            cur.y * (s.y / rest.scale.y),
                        ));
                    }
                    if let Some(p) = ov.pivot {
                        let cur = entry.pivot.unwrap_or(rest.pivot);
                        entry.pivot = Some(RigPoint::new(
                            cur.x + (p.x - rest.pivot.x),
                            cur.y + (p.y - rest.pivot.y),
                        ));
                    }
                }
            }
        }
        // Drop overrides left empty by masking (can happen when a
        // sampled override carried only masked-out fields — none do,
        // sampling is uniform; keep the pose canonical regardless).
        pose.overrides
            .retain(|_, ov| *ov != BoneOverride::default());
    }
    pose.validate_against(skeleton)?;
    Ok(pose)
}

/// One bone a retarget could not resolve on the target skeleton.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetargetMissingBone {
    /// Bone id as authored in the clip/source skeleton.
    pub bone: StableId,
    /// Source bone name, when the id exists in the source skeleton
    /// (what a name-fallback search looked for).
    pub name: Option<String>,
}

/// Aggregated retarget failure: **every** unresolved bone and every
/// hierarchy mismatch, never just the first. Returned instead of a
/// clip; nothing is silently dropped or partially applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetargetError {
    /// Tracked bones with no counterpart on the target skeleton.
    pub missing: Vec<RetargetMissingBone>,
    /// Human-readable hierarchy mismatches (mapped parent differs).
    pub hierarchy_mismatches: Vec<String>,
}

impl fmt::Display for RetargetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "retarget failed:")?;
        for m in &self.missing {
            match &m.name {
                Some(name) => write!(f, " missing bone '{}' ({name});", m.bone)?,
                None => write!(f, " missing bone '{}';", m.bone)?,
            }
        }
        for h in &self.hierarchy_mismatches {
            write!(f, " hierarchy: {h};")?;
        }
        Ok(())
    }
}

impl std::error::Error for RetargetError {}

impl BoneClip {
    /// Retarget this clip onto `target`: identity is the bone
    /// [`StableId`], falling back to the bone **name** (source bone
    /// name → exactly one target bone with that name) when the id is
    /// absent on the target.
    ///
    /// Compatibility contract: for every tracked bone whose source
    /// parent is also resolvable, the mapped parent must equal the
    /// target bone's parent; mismatches are aggregated with missing
    /// bones into one [`RetargetError`] (never a partial clip).
    ///
    /// What is preserved: channel values are **local** TRS (rotation,
    /// parent-space translation, scale) and are copied verbatim, so
    /// rotations and rest-relative motion transfer exactly. What is
    /// NOT preserved with different proportions: world positions —
    /// translations are in the source parent's rig units, so a target
    /// with longer/shorter bones places joints differently (no
    /// rescale is promised or applied). Key times, easings, markers,
    /// events, duration and loop mode carry over unchanged.
    pub fn retarget(
        &self,
        source: &Skeleton,
        target: &Skeleton,
    ) -> Result<BoneClip, RetargetError> {
        // Full source→target id map (by id, then by unique name).
        let mut id_map: BTreeMap<StableId, StableId> = BTreeMap::new();
        let mut missing: Vec<RetargetMissingBone> = Vec::new();
        let resolve = |id: &StableId,
                       missing: &mut Vec<RetargetMissingBone>|
         -> Option<StableId> {
            if target.bone(id).is_some() {
                return Some(id.clone());
            }
            let src_name = source.bone(id).map(|b| b.name.clone());
            if let Some(name) = &src_name {
                let matches: Vec<&Bone> = target.bones.iter().filter(|b| &b.name == name).collect();
                if matches.len() == 1 {
                    return Some(matches[0].id.clone());
                }
            }
            missing.push(RetargetMissingBone {
                bone: id.clone(),
                name: src_name,
            });
            None
        };
        for track in &self.tracks {
            if let Some(dst) = resolve(&track.bone, &mut missing) {
                id_map.insert(track.bone.clone(), dst);
            }
        }
        // Hierarchy check over the full resolvable parent chain.
        let mut mismatches: Vec<String> = Vec::new();
        for track in &self.tracks {
            let Some(dst_id) = id_map.get(&track.bone) else {
                continue;
            };
            let Some(dst_bone) = target.bone(dst_id) else {
                continue;
            };
            // Expected target parent for the source parent, resolved
            // without recording fresh "missing" entries (only tracked
            // bones are reported missing; an untracked missing parent
            // simply makes the check inapplicable for that bone,
            // except identity/name resolution against the target).
            let expected: Option<StableId> = match source.bone(&track.bone) {
                Some(src_bone) => match &src_bone.parent {
                    None => None,
                    Some(pid) => {
                        if let Some(mapped) = id_map.get(pid) {
                            Some(mapped.clone())
                        } else if target.bone(pid).is_some() {
                            Some(pid.clone())
                        } else if let Some(pbone) = source.bone(pid) {
                            let by_name: Vec<&Bone> = target
                                .bones
                                .iter()
                                .filter(|b| b.name == pbone.name)
                                .collect();
                            if by_name.len() == 1 {
                                Some(by_name[0].id.clone())
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    }
                },
                None => dst_bone.parent.clone(),
            };
            let applicable = match source.bone(&track.bone) {
                Some(src_bone) => src_bone.parent.is_none() || expected.is_some(),
                None => false,
            };
            if applicable && dst_bone.parent != expected {
                mismatches.push(format!(
                    "bone '{}' (source parent {:?}) maps under parent {:?} on target, expected {:?}",
                    track.bone, source.bone(&track.bone).and_then(|b| b.parent.clone()),
                    dst_bone.parent, expected
                ));
            }
        }
        if !missing.is_empty() || !mismatches.is_empty() {
            return Err(RetargetError {
                missing,
                hierarchy_mismatches: mismatches,
            });
        }
        let mut tracks: Vec<BoneTrack> = Vec::with_capacity(self.tracks.len());
        for track in &self.tracks {
            let mut t = track.clone();
            t.bone = id_map
                .get(&track.bone)
                .expect("all tracks resolved (missing checked above)")
                .clone();
            tracks.push(t);
        }
        Ok(BoneClip {
            name: self.name.clone(),
            duration_ms: self.duration_ms,
            loop_mode: self.loop_mode,
            tracks,
            markers: self.markers.clone(),
            events: self.events.clone(),
        })
    }

    /// Bake this clip alone at `fps` into a **new** clip of the same
    /// type (one key per baked instant per channel, `Linear` between
    /// keys). The source is never mutated, and the result stays fully
    /// editable (keys can be moved/changed and re-sampled). At baked
    /// instants the baked clip samples exactly like the source; the
    /// declared step is `1000 / fps` ms (the last instant is clamped
    /// to the duration, so short remainders still land on the end).
    /// The source loop mode is preserved: for `Loop`, fidelity at
    /// exactly `t = duration` means the wrapped `t = 0` value, which
    /// matches the source wrap by definition.
    pub fn bake(&self, name: impl Into<String>, fps: f32) -> Result<BoneClip, BoneClipError> {
        self.validate()?;
        bake_from_sampler(name.into(), self.duration_ms, self.loop_mode, fps, &|t| {
            self.sample(t)
        })
    }
}

/// Bake a layer composition ([`compose_layers`]) at `fps` into a new
/// editable [`BoneClip`] spanning `[0, duration_ms]`. Every layer
/// clip is sampled at each baked instant under its own loop
/// semantics, so `duration_ms` must be sampleable by every layer.
/// Sources are never mutated. The baked clip carries no markers or
/// events (composition timing is frozen into keys; re-author events
/// on the baked clip if wanted). Fidelity is exact at baked
/// instants; between instants the baked `Linear` keys approximate
/// the composition with error bounded by the `1000 / fps` ms step.
pub fn bake_composition(
    name: impl Into<String>,
    skeleton: &Skeleton,
    layers: &[ClipLayer],
    duration_ms: f32,
    fps: f32,
    loop_mode: LoopMode,
) -> Result<BoneClip, BoneClipError> {
    if !duration_ms.is_finite() || duration_ms <= 0.0 {
        return Err(invalid(format!(
            "bake duration_ms must be finite and > 0 (got {duration_ms})"
        )));
    }
    bake_from_sampler(name.into(), duration_ms, loop_mode, fps, &|t| {
        compose_layers(skeleton, layers, t)
    })
}

fn bake_from_sampler(
    name: String,
    duration_ms: f32,
    loop_mode: LoopMode,
    fps: f32,
    sampler: &dyn Fn(f32) -> Result<Pose, BoneClipError>,
) -> Result<BoneClip, BoneClipError> {
    if !fps.is_finite() || fps <= 0.0 {
        return Err(invalid(format!(
            "bake fps must be finite and > 0 (got {fps})"
        )));
    }
    let step_ms = 1000.0 / fps;
    // Baked instants: 0, step, 2*step, … < duration, plus the exact
    // end (deduped when the grid lands on it).
    let mut instants: Vec<f32> = Vec::new();
    let mut i = 0u32;
    loop {
        let t = i as f32 * step_ms;
        if t >= duration_ms {
            break;
        }
        instants.push(t);
        i += 1;
    }
    if instants.last().copied() != Some(duration_ms) {
        instants.push(duration_ms);
    }
    let mut poses: Vec<Pose> = Vec::with_capacity(instants.len());
    for &t in &instants {
        poses.push(sampler(t)?);
    }
    // Bone/channel union over all instants (sorted for determinism).
    let mut bones: BTreeSet<StableId> = BTreeSet::new();
    for pose in &poses {
        bones.extend(pose.overrides.keys().cloned());
    }
    let mut tracks: Vec<BoneTrack> = Vec::new();
    for bone in &bones {
        let mut track = BoneTrack::new(bone.clone());
        // Rotation channel (present in any sampled pose).
        if poses
            .iter()
            .any(|p| p.overrides.get(bone).and_then(|o| o.rotation_rad).is_some())
        {
            let mut last: Option<f32> = None;
            for (idx, pose) in poses.iter().enumerate() {
                let v = pose
                    .overrides
                    .get(bone)
                    .and_then(|o| o.rotation_rad)
                    .or(last);
                let v = match v {
                    Some(v) => v,
                    None => continue, // leading poses lack it; first present backfills below via last=None skip + fixup
                };
                last = Some(v);
                track.rotation.push(RotationKey {
                    time_ms: instants[idx],
                    rotation_rad: v,
                    easing: Easing::Linear,
                });
            }
            // Backfill leading instants with the first present value.
            if let Some(first) = track.rotation.first().cloned() {
                let present_from = track.rotation[0].time_ms;
                let mut head: Vec<RotationKey> = instants
                    .iter()
                    .take_while(|&&t| t < present_from)
                    .map(|&t| RotationKey {
                        time_ms: t,
                        rotation_rad: first.rotation_rad,
                        easing: Easing::Linear,
                    })
                    .collect();
                head.extend(track.rotation);
                track.rotation = head;
            }
        }
        if poses
            .iter()
            .any(|p| p.overrides.get(bone).and_then(|o| o.translation).is_some())
        {
            let mut last: Option<RigPoint> = None;
            for (idx, pose) in poses.iter().enumerate() {
                let v = pose
                    .overrides
                    .get(bone)
                    .and_then(|o| o.translation)
                    .or(last);
                let Some(v) = v else { continue };
                last = Some(v);
                track.translation.push(TranslationKey {
                    time_ms: instants[idx],
                    translation: v,
                    easing: Easing::Linear,
                });
            }
            if let Some(first) = track.translation.first().copied() {
                let present_from = track.translation[0].time_ms;
                let mut head: Vec<TranslationKey> = instants
                    .iter()
                    .take_while(|&&t| t < present_from)
                    .map(|&t| TranslationKey {
                        time_ms: t,
                        translation: first.translation,
                        easing: Easing::Linear,
                    })
                    .collect();
                head.extend(track.translation);
                track.translation = head;
            }
        }
        if poses
            .iter()
            .any(|p| p.overrides.get(bone).and_then(|o| o.scale).is_some())
        {
            let mut last: Option<Vec2> = None;
            for (idx, pose) in poses.iter().enumerate() {
                let v = pose.overrides.get(bone).and_then(|o| o.scale).or(last);
                let Some(v) = v else { continue };
                last = Some(v);
                track.scale.push(ScaleKey {
                    time_ms: instants[idx],
                    scale: v,
                    easing: Easing::Linear,
                });
            }
            if let Some(first) = track.scale.first().copied() {
                let present_from = track.scale[0].time_ms;
                let mut head: Vec<ScaleKey> = instants
                    .iter()
                    .take_while(|&&t| t < present_from)
                    .map(|&t| ScaleKey {
                        time_ms: t,
                        scale: first.scale,
                        easing: Easing::Linear,
                    })
                    .collect();
                head.extend(track.scale);
                track.scale = head;
            }
        }
        if !track.is_empty() {
            tracks.push(track);
        }
    }
    let baked = BoneClip {
        name,
        duration_ms,
        loop_mode,
        tracks,
        markers: Vec::new(),
        events: Vec::new(),
    };
    baked.validate()?;
    Ok(baked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::{Bone, BoneLocalTransform, Skeleton};
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    fn sid(s: &str) -> StableId {
        StableId::new(s)
    }

    fn trs(x: f32, y: f32, rot: f32) -> BoneLocalTransform {
        BoneLocalTransform {
            translation: RigPoint::new(x, y),
            rotation_rad: rot,
            scale: Vec2::new(1.0, 1.0),
            pivot: RigPoint::new(0.0, 0.0),
        }
    }

    /// hips(100,0) -> thigh(rest rot 0.1) -> shin.
    fn skeleton() -> Skeleton {
        let mut sk = Skeleton::new("hero");
        sk.add_bone(Bone::root(sid("hips"), "Hips", trs(100.0, 0.0, 0.0)))
            .unwrap();
        sk.add_bone(Bone::new(
            sid("thigh"),
            "Thigh",
            Some(sid("hips")),
            trs(10.0, 0.0, 0.1),
        ))
        .unwrap();
        sk.add_bone(Bone::new(
            sid("shin"),
            "Shin",
            Some(sid("thigh")),
            trs(10.0, 0.0, 0.0),
        ))
        .unwrap();
        sk
    }

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() <= 1e-4
    }

    fn rot_at(clip: &BoneClip, bone: &str, t: f32) -> f32 {
        clip.sample(t).unwrap().overrides[&sid(bone)]
            .rotation_rad
            .unwrap()
    }

    /// Single-bone rotation clip with two keys over `duration`.
    fn rot_clip(
        name: &str,
        bone: &str,
        duration: f32,
        from: f32,
        to: f32,
        easing: Easing,
        mode: LoopMode,
    ) -> BoneClip {
        BoneClip {
            name: name.into(),
            duration_ms: duration,
            loop_mode: mode,
            tracks: vec![
                BoneTrack::new(sid(bone))
                    .with_rotation_key(0.0, from, easing)
                    .with_rotation_key(duration, to, Easing::Linear),
            ],
            markers: Vec::new(),
            events: Vec::new(),
        }
    }

    #[test]
    fn easing_analytic_values_and_names() {
        assert!(approx(Easing::Linear.apply(0.3), 0.3));
        // smoothstep(0.25) = 0.25²·(3−0.5) = 0.15625
        assert!(approx(Easing::Smoothstep.apply(0.25), 0.15625));
        assert!(approx(Easing::Smoothstep.apply(0.5), 0.5));
        assert!(approx(Easing::EaseInQuad.apply(0.5), 0.25));
        assert!(approx(Easing::EaseOutQuad.apply(0.5), 0.75));
        assert!(approx(Easing::EaseInCubic.apply(0.5), 0.125));
        assert!(approx(Easing::EaseOutCubic.apply(0.5), 0.875));
        for e in Easing::ALL {
            assert_eq!(Easing::from_name(e.name()).unwrap(), e);
            assert!(approx(e.apply(0.0), 0.0), "{e:?} at 0");
            assert!(approx(e.apply(1.0), 1.0), "{e:?} at 1");
        }
        let err = Easing::from_name("bounce").unwrap_err();
        assert!(matches!(err, BoneClipError::Invalid(_)), "{err:?}");
        assert!(ClipChannel::from_name("rotation").is_ok());
        assert!(matches!(
            ClipChannel::from_name("shear"),
            Err(BoneClipError::Invalid(_))
        ));
    }

    #[test]
    fn sample_exact_keys_and_linear_midpoint_all_channels() {
        let clip = BoneClip {
            name: "wave".into(),
            duration_ms: 1000.0,
            loop_mode: LoopMode::Once,
            tracks: vec![
                BoneTrack::new(sid("thigh"))
                    .with_rotation_key(0.0, 0.0, Easing::Linear)
                    .with_rotation_key(1000.0, FRAC_PI_2, Easing::Linear)
                    .with_translation_key(0.0, RigPoint::new(0.0, 0.0), Easing::Linear)
                    .with_translation_key(1000.0, RigPoint::new(10.0, -4.0), Easing::Linear)
                    .with_scale_key(0.0, Vec2::new(1.0, 1.0), Easing::Linear)
                    .with_scale_key(1000.0, Vec2::new(2.0, 0.5), Easing::Linear),
            ],
            markers: Vec::new(),
            events: Vec::new(),
        };
        let at0 = clip.sample(0.0).unwrap();
        let ov0 = &at0.overrides[&sid("thigh")];
        assert!(approx(ov0.rotation_rad.unwrap(), 0.0));
        assert!(approx(ov0.translation.unwrap().x, 0.0));
        assert!(approx(ov0.scale.unwrap().x, 1.0));
        let at_end = clip.sample(1000.0).unwrap();
        let ov_end = &at_end.overrides[&sid("thigh")];
        assert!(approx(ov_end.rotation_rad.unwrap(), FRAC_PI_2));
        assert!(approx(ov_end.translation.unwrap().y, -4.0));
        assert!(approx(ov_end.scale.unwrap().y, 0.5));
        let mid = clip.sample(500.0).unwrap();
        let ov = &mid.overrides[&sid("thigh")];
        assert!(approx(ov.rotation_rad.unwrap(), FRAC_PI_4), "mid rotation");
        assert!(approx(ov.translation.unwrap().x, 5.0));
        assert!(approx(ov.translation.unwrap().y, -2.0));
        assert!(approx(ov.scale.unwrap().x, 1.5));
        assert!(approx(ov.scale.unwrap().y, 0.75));
        // Untouched bones stay absent (rest applies downstream).
        assert!(!mid.overrides.contains_key(&sid("shin")));
        assert_eq!(mid.name, "wave");
    }

    #[test]
    fn sample_eased_segments_known_values() {
        // Smoothstep segment starting at key 0: at u=0.25, e=0.15625.
        let smooth = rot_clip(
            "s",
            "thigh",
            1000.0,
            0.0,
            1.0,
            Easing::Smoothstep,
            LoopMode::Once,
        );
        assert!(approx(rot_at(&smooth, "thigh", 250.0), 0.15625));
        let ein = rot_clip(
            "s",
            "thigh",
            1000.0,
            0.0,
            1.0,
            Easing::EaseInQuad,
            LoopMode::Once,
        );
        assert!(approx(rot_at(&ein, "thigh", 500.0), 0.25));
        let eout = rot_clip(
            "s",
            "thigh",
            1000.0,
            0.0,
            1.0,
            Easing::EaseOutCubic,
            LoopMode::Once,
        );
        assert!(approx(rot_at(&eout, "thigh", 500.0), 0.875));
        // Easing lives on the segment-start key: second segment eases
        // with key 1's easing (Linear here → plain midpoint of seg 2).
        let two_seg = BoneClip {
            name: "two".into(),
            duration_ms: 1000.0,
            loop_mode: LoopMode::Once,
            tracks: vec![
                BoneTrack::new(sid("thigh"))
                    .with_rotation_key(0.0, 0.0, Easing::EaseInQuad)
                    .with_rotation_key(500.0, 1.0, Easing::Linear)
                    .with_rotation_key(1000.0, 2.0, Easing::Linear),
            ],
            markers: Vec::new(),
            events: Vec::new(),
        };
        assert!(approx(rot_at(&two_seg, "thigh", 250.0), 0.25)); // seg1 quad mid
        assert!(approx(rot_at(&two_seg, "thigh", 500.0), 1.0)); // exact key
        assert!(approx(rot_at(&two_seg, "thigh", 750.0), 1.5)); // seg2 linear mid
    }

    #[test]
    fn rotation_interpolates_shortest_arc() {
        let deg = PI / 180.0;
        let clip = rot_clip(
            "arc",
            "thigh",
            1000.0,
            170.0 * deg,
            -170.0 * deg,
            Easing::Linear,
            LoopMode::Once,
        );
        let mid = rot_at(&clip, "thigh", 500.0);
        // Shortest arc 170° → 180° → −170°: midpoint is ±180°, not 0°.
        assert!(approx(mid.abs(), PI), "mid {mid} rad");
        let back = rot_clip(
            "arc",
            "thigh",
            1000.0,
            -170.0 * deg,
            170.0 * deg,
            Easing::Linear,
            LoopMode::Once,
        );
        assert!(approx(rot_at(&back, "thigh", 500.0).abs(), PI));
    }

    #[test]
    fn channel_holds_edge_values_outside_keys() {
        let clip = BoneClip {
            name: "hold".into(),
            duration_ms: 1000.0,
            loop_mode: LoopMode::Once,
            tracks: vec![
                BoneTrack::new(sid("thigh"))
                    .with_rotation_key(200.0, 0.5, Easing::Linear)
                    .with_rotation_key(800.0, 1.5, Easing::Linear),
            ],
            markers: Vec::new(),
            events: Vec::new(),
        };
        assert!(approx(rot_at(&clip, "thigh", 0.0), 0.5));
        assert!(approx(rot_at(&clip, "thigh", 1000.0), 1.5));
        assert!(approx(rot_at(&clip, "thigh", 500.0), 1.0));
    }

    #[test]
    fn loop_wraps_and_seamlessness_is_explicit() {
        // Seamless: extreme keys agree → continuous wrap.
        let mut clip = rot_clip(
            "lp",
            "thigh",
            1000.0,
            0.0,
            0.0,
            Easing::Linear,
            LoopMode::Loop,
        );
        clip.tracks[0].rotation = vec![
            RotationKey {
                time_ms: 0.0,
                rotation_rad: 0.0,
                easing: Easing::Linear,
            },
            RotationKey {
                time_ms: 500.0,
                rotation_rad: 1.0,
                easing: Easing::Linear,
            },
            RotationKey {
                time_ms: 1000.0,
                rotation_rad: 0.0,
                easing: Easing::Linear,
            },
        ];
        assert!(clip.is_seamless());
        assert_eq!(clip.sample(1000.0).unwrap(), clip.sample(0.0).unwrap());
        assert_eq!(clip.sample(1250.0).unwrap(), clip.sample(250.0).unwrap());
        assert_eq!(clip.sample(2500.0).unwrap(), clip.sample(500.0).unwrap());

        // Non-seamless: wrap still maps duration→0 by definition, but
        // the left limit (last key) differs — reported, not hidden.
        let jump = rot_clip(
            "jump",
            "thigh",
            1000.0,
            0.0,
            1.0,
            Easing::Linear,
            LoopMode::Loop,
        );
        assert!(!jump.is_seamless());
        assert_eq!(jump.sample(1000.0).unwrap(), jump.sample(0.0).unwrap());
        assert!(approx(
            jump.tracks[0].rotation.last().unwrap().rotation_rad,
            1.0
        ));
        assert!(approx(rot_at(&jump, "thigh", 999.0), 0.999));
    }

    #[test]
    fn pingpong_folds_time() {
        let clip = rot_clip(
            "pp",
            "thigh",
            1000.0,
            0.0,
            1.0,
            Easing::Linear,
            LoopMode::PingPong,
        );
        assert!(approx(rot_at(&clip, "thigh", 1000.0), 1.0), "turn point");
        assert!(approx(rot_at(&clip, "thigh", 1500.0), 0.5), "returning");
        assert_eq!(clip.sample(1500.0).unwrap(), clip.sample(500.0).unwrap());
        assert_eq!(clip.sample(2500.0).unwrap(), clip.sample(500.0).unwrap());
        assert_eq!(clip.sample(2000.0).unwrap(), clip.sample(0.0).unwrap());
    }

    #[test]
    fn sampling_is_deterministic() {
        let clip = rot_clip(
            "det",
            "thigh",
            1000.0,
            0.0,
            1.0,
            Easing::Smoothstep,
            LoopMode::Loop,
        );
        for t in [0.0, 123.4, 500.0, 999.9, 4321.0] {
            assert_eq!(clip.sample(t).unwrap(), clip.sample(t).unwrap(), "t={t}");
        }
    }

    #[test]
    fn validation_and_range_errors_are_loud() {
        // Zero / negative / non-finite duration.
        for dur in [0.0, -5.0, f32::NAN, f32::INFINITY] {
            let c = BoneClip::new("bad", dur);
            assert!(
                matches!(c.validate(), Err(BoneClipError::Invalid(_))),
                "dur {dur}"
            );
            assert!(c.sample(0.0).is_err(), "dur {dur}");
        }
        // Negative and Once-past-end times.
        let once = rot_clip(
            "once",
            "thigh",
            1000.0,
            0.0,
            1.0,
            Easing::Linear,
            LoopMode::Once,
        );
        assert!(matches!(
            once.sample(-1.0),
            Err(BoneClipError::TimeOutOfRange { .. })
        ));
        assert!(matches!(
            once.sample(1000.1),
            Err(BoneClipError::TimeOutOfRange { .. })
        ));
        assert!(once.sample(1000.0).is_ok(), "exact end is in range");
        assert!(once.sample(f32::NAN).is_err());
        // Unsorted / duplicate key times.
        let mut unsorted = once.clone();
        unsorted.tracks[0].rotation[1].time_ms = 0.0; // duplicate of key 0
        assert!(matches!(
            unsorted.validate(),
            Err(BoneClipError::Invalid(_))
        ));
        let mut backwards = once.clone();
        backwards.tracks[0].rotation.reverse();
        assert!(backwards.validate().is_err());
        // Key outside duration.
        let mut outside = once.clone();
        outside.tracks[0].rotation[1].time_ms = 1001.0;
        assert!(outside.validate().is_err());
        // Zero scale key.
        let mut zero_scale = BoneClip {
            name: "zs".into(),
            duration_ms: 100.0,
            loop_mode: LoopMode::Once,
            tracks: vec![BoneTrack::new(sid("thigh")).with_scale_key(
                0.0,
                Vec2::new(0.0, 1.0),
                Easing::Linear,
            )],
            markers: Vec::new(),
            events: Vec::new(),
        };
        assert!(zero_scale.validate().is_err());
        zero_scale.tracks[0].scale[0].scale = Vec2::new(1.0, 1.0);
        assert!(zero_scale.validate().is_ok());
        // Duplicate track per bone; empty track.
        let mut dup = once.clone();
        dup.tracks.push(dup.tracks[0].clone());
        assert!(dup.validate().is_err());
        let mut empty = once.clone();
        empty.tracks.push(BoneTrack::new(sid("shin")));
        assert!(empty.validate().is_err());
        // Marker at duration in a cyclic clip; duplicate event names.
        let mut cyclic = rot_clip(
            "cy",
            "thigh",
            1000.0,
            0.0,
            0.0,
            Easing::Linear,
            LoopMode::Loop,
        );
        cyclic.markers = vec![ClipMarker {
            name: "end".into(),
            time_ms: 1000.0,
        }];
        assert!(cyclic.validate().is_err(), "cyclic marker at == duration");
        cyclic.markers[0].time_ms = 999.0;
        assert!(cyclic.validate().is_ok());
        cyclic.events = vec![
            ClipEvent::new("hit", 100.0),
            ClipEvent::with_payload("hit", 200.0, "x"),
        ];
        assert!(cyclic.validate().is_err(), "duplicate names across lists");
        // Invalid blend weight / transition window / bake fps.
        let sk = skeleton();
        let (pa, pb) = (once.sample(0.0).unwrap(), once.sample(500.0).unwrap());
        assert!(matches!(
            blend_poses(&sk, &pa, &pb, 1.5),
            Err(BoneClipError::InvalidWeight(_))
        ));
        assert!(blend_poses(&sk, &pa, &pb, f32::NAN).is_err());
        assert!(sample_transition(&sk, &once, &once, 500.0, 800.0, 200.0).is_err());
        assert!(once.bake("b", 0.0).is_err());
        assert!(once.bake("b", -30.0).is_err());
    }

    #[test]
    fn transition_extremes_are_pure_and_midpoint_blends() {
        let sk = skeleton();
        let a = rot_clip(
            "a",
            "thigh",
            1000.0,
            0.0,
            0.0,
            Easing::Linear,
            LoopMode::Once,
        );
        let b = rot_clip(
            "b",
            "thigh",
            1000.0,
            FRAC_PI_2,
            FRAC_PI_2,
            Easing::Linear,
            LoopMode::Once,
        );
        // Window [200, 800]: t<=200 pure A (rot 0), t>=800 pure B (π/2).
        let at = |t: f32| {
            sample_transition(&sk, &a, &b, t, 200.0, 800.0)
                .unwrap()
                .overrides[&sid("thigh")]
                .rotation_rad
                .unwrap()
        };
        assert!(approx(at(0.0), 0.0));
        assert!(approx(at(200.0), 0.0));
        assert!(approx(at(800.0), FRAC_PI_2));
        assert!(approx(at(1000.0), FRAC_PI_2));
        // Midpoint: u=0.5 → smoothstep w=0.5 → π/4.
        assert!(
            approx(at(500.0), FRAC_PI_4),
            "midpoint {} vs {}",
            at(500.0),
            FRAC_PI_4
        );
        // Quarter: u=0.25 → w=0.15625 → 0.15625·π/2.
        assert!(approx(at(350.0), 0.15625 * FRAC_PI_2));
    }

    #[test]
    fn blend_poses_extremes_reproduce_effective_locals() {
        let sk = skeleton();
        let mut pa = Pose::new("pa");
        pa.set_rotation(sid("thigh"), 0.4);
        let mut pb = Pose::new("pb");
        pb.set_rotation(sid("thigh"), 1.4);
        pb.set_translation(sid("shin"), RigPoint::new(3.0, 4.0));
        for (w, pure) in [(0.0, &pa), (1.0, &pb)] {
            let blended = blend_poses(&sk, &pa, &pb, w).unwrap();
            for bone in [&sid("hips"), &sid("thigh"), &sid("shin")] {
                let (x, y) = (
                    sk.effective_local(bone, Some(&blended)).unwrap(),
                    sk.effective_local(bone, Some(pure)).unwrap(),
                );
                assert!(approx(x.rotation_rad, y.rotation_rad), "w={w} bone {bone}");
                assert!(approx(x.translation.x, y.translation.x));
                assert!(approx(x.translation.y, y.translation.y));
            }
        }
        // Midpoint: thigh rotation halfway (shortest arc = plain here),
        // shin translation halfway between rest (10,0) and (3,4).
        let mid = blend_poses(&sk, &pa, &pb, 0.5).unwrap();
        assert!(approx(
            mid.overrides[&sid("thigh")].rotation_rad.unwrap(),
            0.9
        ));
        let shin_tr = mid.overrides[&sid("shin")].translation.unwrap();
        assert!(
            approx(shin_tr.x, 6.5) && approx(shin_tr.y, 2.0),
            "{shin_tr:?}"
        );
    }

    #[test]
    fn layers_override_additive_and_masks() {
        let sk = skeleton(); // thigh rest rotation = 0.1
        // Base: thigh absolute rotation 0.5, hips absolute 0.3.
        let base = BoneClip {
            name: "base".into(),
            duration_ms: 1000.0,
            loop_mode: LoopMode::Once,
            tracks: vec![
                BoneTrack::new(sid("thigh")).with_rotation_key(0.0, 0.5, Easing::Linear),
                BoneTrack::new(sid("hips")).with_rotation_key(0.0, 0.3, Easing::Linear),
            ],
            markers: Vec::new(),
            events: Vec::new(),
        };
        // Additive: thigh delta +0.2 over rest (sampled 0.3), hips
        // delta −0.1 over rest (sampled −0.1); masked to hips only in
        // the masked variant.
        let add = rot_clip(
            "add",
            "thigh",
            1000.0,
            0.3,
            0.3,
            Easing::Linear,
            LoopMode::Once,
        );
        let mut add2 = add.clone();
        add2.tracks
            .push(BoneTrack::new(sid("hips")).with_rotation_key(0.0, -0.1, Easing::Linear));
        let rot_of = |pose: &Pose, bone: &str| pose.overrides[&sid(bone)].rotation_rad.unwrap();
        // Override then unmasked additive: thigh 0.5 + (0.3−0.1) = 0.7.
        let composed = compose_layers(
            &sk,
            &[
                ClipLayer::new(base.clone(), LayerMode::Override),
                ClipLayer::new(add.clone(), LayerMode::Additive),
            ],
            0.0,
        )
        .unwrap();
        assert!(approx(rot_of(&composed, "thigh"), 0.7), "thigh additive");
        assert!(
            approx(rot_of(&composed, "hips"), 0.3),
            "hips untouched by add"
        );
        // Masked additive (hips only): thigh stays overridden 0.5,
        // hips gets 0.3 + (−0.1 − 0.0) = 0.2.
        let masked = compose_layers(
            &sk,
            &[
                ClipLayer::new(base.clone(), LayerMode::Override),
                ClipLayer::new(add2.clone(), LayerMode::Additive).with_mask([sid("hips")]),
            ],
            0.0,
        )
        .unwrap();
        assert!(approx(rot_of(&masked, "thigh"), 0.5), "masked out");
        assert!(approx(rot_of(&masked, "hips"), 0.2), "masked in");
        // Additive alone on untouched bone equals the sampled value:
        // current = rest, result = rest + (sampled − rest) = sampled.
        let solo = compose_layers(
            &sk,
            &[ClipLayer::new(add.clone(), LayerMode::Additive)],
            0.0,
        )
        .unwrap();
        assert!(approx(rot_of(&solo, "thigh"), 0.3));
        // Order is declared: reverse order (additive under override)
        // ends at the override value 0.5.
        let reversed = compose_layers(
            &sk,
            &[
                ClipLayer::new(add.clone(), LayerMode::Additive),
                ClipLayer::new(base.clone(), LayerMode::Override),
            ],
            0.0,
        )
        .unwrap();
        assert!(approx(rot_of(&reversed, "thigh"), 0.5));
        // Empty layer list = rest pose.
        assert!(compose_layers(&sk, &[], 0.0).unwrap().overrides.is_empty());
    }

    fn event_clip() -> BoneClip {
        let mut clip = rot_clip(
            "ev",
            "thigh",
            1000.0,
            0.0,
            0.0,
            Easing::Linear,
            LoopMode::Loop,
        );
        clip.markers = vec![ClipMarker {
            name: "mid".into(),
            time_ms: 500.0,
        }];
        clip.events = vec![
            ClipEvent::with_payload("step", 250.0, "left"),
            ClipEvent::new("land", 750.0),
        ];
        clip
    }

    fn names(fired: &[FiredClipEvent]) -> Vec<&str> {
        fired.iter().map(|f| f.name.as_str()).collect()
    }

    #[test]
    fn events_partition_without_duplication() {
        let clip = event_clip();
        // One full lap in two advances: each firing exactly once,
        // boundary event at prev does not refire.
        let first = clip.events_between(0.0, 250.0);
        assert_eq!(names(&first), ["step"]);
        assert_eq!(first[0].payload.as_deref(), Some("left"));
        assert_eq!(first[0].kind, ClipEventKind::Event);
        assert!(approx(first[0].at_ms, 250.0));
        let second = clip.events_between(250.0, 1000.0);
        assert_eq!(names(&second), ["mid", "land"]);
        assert_eq!(second[0].kind, ClipEventKind::Marker);
        assert_eq!(second[0].payload, None);
        // Re-sampling the same span with the pure fn is idempotent
        // (same result), but chained advances never duplicate: the
        // union of the partition has each name once.
        assert_eq!(clip.events_between(0.0, 250.0), first);
        let mut all = names(&first);
        all.extend(names(&second));
        assert_eq!(all, ["step", "mid", "land"]);
    }

    #[test]
    fn events_cross_loop_wrap_and_backward_is_silent() {
        let clip = event_clip();
        // Crossing the wrap: lap-1 step at 1250 ∈ (750, 1250].
        let fired = clip.events_between(750.0, 1250.0);
        assert_eq!(names(&fired), ["step"]);
        assert!(approx(fired[0].at_ms, 1250.0));
        // Multi-lap advance fires once per lap per entry, in order.
        let multi = clip.events_between(0.0, 2250.0);
        assert_eq!(
            names(&multi),
            ["step", "mid", "land", "step", "mid", "land", "step"]
        );
        // Backward / equal / non-finite: nothing.
        assert!(clip.events_between(500.0, 100.0).is_empty());
        assert!(clip.events_between(500.0, 500.0).is_empty());
        assert!(clip.events_between(f32::NAN, 500.0).is_empty());
    }

    #[test]
    fn event_cursor_seek_rebases_without_firing_again() {
        let clip = event_clip();
        let mut cursor = ClipEventCursor::new();
        assert_eq!(names(&cursor.advance_to(&clip, 300.0)), ["step"]);
        assert_eq!(names(&cursor.advance_to(&clip, 600.0)), ["mid"]);
        // Same-time advance: no duplicate.
        assert!(cursor.advance_to(&clip, 600.0).is_empty());
        // Seek back: nothing fires for the jump; the next forward
        // crossing of step fires exactly once again (fresh traversal).
        cursor.seek(0.0);
        assert_eq!(names(&cursor.advance_to(&clip, 300.0)), ["step"]);
        assert!(cursor.advance_to(&clip, 300.0).is_empty());
        // Backward advance behaves as a seek (rebase, silent).
        assert!(cursor.advance_to(&clip, 100.0).is_empty());
        assert_eq!(cursor.last_ms(), 100.0);
        assert_eq!(names(&cursor.advance_to(&clip, 300.0)), ["step"]);
    }

    #[test]
    fn events_once_mode_and_pingpong_passes() {
        let mut once = event_clip();
        once.loop_mode = LoopMode::Once;
        assert_eq!(
            names(&once.events_between(0.0, 1000.0)),
            ["step", "mid", "land"]
        );
        assert!(
            once.events_between(1000.0, 2000.0).is_empty(),
            "past end: at most once"
        );
        // PingPong: step (250) fires forward at 250 and returning at
        // 1750; land (750) forward at 750 and returning at 1250.
        let mut pp = event_clip();
        pp.loop_mode = LoopMode::PingPong;
        let fired = pp.events_between(0.0, 2000.0);
        assert_eq!(
            names(&fired),
            ["step", "mid", "land", "land", "mid", "step"]
        );
        let ats: Vec<f32> = fired.iter().map(|f| f.at_ms).collect();
        assert!(approx(ats[1], 500.0) && approx(ats[2], 750.0));
        assert!(approx(ats[4], 1500.0) && approx(ats[5], 1750.0));
    }

    fn retarget_skeletons() -> (Skeleton, Skeleton) {
        // Source: hips -> thigh -> shin. Target variant A shares ids
        // for hips/thigh but renames shin; built per-test as needed.
        (skeleton(), skeleton())
    }

    #[test]
    fn retarget_by_id_and_by_name_preserves_values() {
        let (src, mut dst) = retarget_skeletons();
        // Rename shin's id on target (same name "Shin", same parent
        // thigh): clip retargets thigh by id, shin by name fallback.
        dst.bones[2].id = sid("shin_v2");
        let mut clip = rot_clip(
            "walk",
            "thigh",
            1000.0,
            0.0,
            1.0,
            Easing::Linear,
            LoopMode::Once,
        );
        clip.tracks
            .push(BoneTrack::new(sid("shin")).with_rotation_key(0.0, 0.2, Easing::Linear));
        clip.events = vec![ClipEvent::with_payload("step", 250.0, "left")];
        let out = clip.retarget(&src, &dst).unwrap();
        let bones: Vec<&StableId> = out.tracks.iter().map(|t| &t.bone).collect();
        assert_eq!(bones, [&sid("thigh"), &sid("shin_v2")]);
        assert!(approx(rot_at(&out, "shin_v2", 0.0), 0.2));
        assert_eq!(out.events, clip.events, "events/time carry over");
        assert_eq!(out.duration_ms, clip.duration_ms);
        // Sampling the retargeted clip against the target skeleton FK
        // works (pose bones exist there).
        let pose = out.sample(500.0).unwrap();
        pose.validate_against(&dst).unwrap();
    }

    #[test]
    fn retarget_aggregates_all_missing_bones() {
        let (src, mut dst) = retarget_skeletons();
        // Target loses shin entirely and rig renames thigh's name so
        // both shin and a foot track are unresolvable.
        dst.bones.retain(|b| b.id != sid("shin"));
        dst.bones[1].name = "Leg".into();
        let mut clip = rot_clip(
            "walk",
            "shin",
            1000.0,
            0.0,
            1.0,
            Easing::Linear,
            LoopMode::Once,
        );
        clip.tracks[0].bone = sid("thigh"); // resolves by id (kept)
        clip.tracks
            .push(BoneTrack::new(sid("shin")).with_rotation_key(0.0, 0.2, Easing::Linear));
        clip.tracks
            .push(BoneTrack::new(sid("foot")).with_rotation_key(0.0, 0.3, Easing::Linear));
        let err = clip.retarget(&src, &dst).unwrap_err();
        assert_eq!(err.missing.len(), 2, "both missing reported: {err}");
        let missing_ids: Vec<&str> = err.missing.iter().map(|m| m.bone.as_str()).collect();
        assert_eq!(missing_ids, ["shin", "foot"]);
        // Source name reported for the bone that exists in source.
        let shin_missing = &err.missing[0];
        assert_eq!(shin_missing.name.as_deref(), Some("Shin"));
        assert_eq!(err.missing[1].name, None, "foot not in source either");
        assert!(err.hierarchy_mismatches.is_empty(), "{err}");
    }

    #[test]
    fn retarget_reports_hierarchy_mismatch() {
        let (src, mut dst) = retarget_skeletons();
        // Target reparents thigh under shin (cycle-free: shin root).
        dst.bones[1].parent = Some(sid("shin"));
        dst.bones[2].parent = None;
        let mut clip = rot_clip(
            "walk",
            "thigh",
            1000.0,
            0.0,
            1.0,
            Easing::Linear,
            LoopMode::Once,
        );
        clip.tracks
            .push(BoneTrack::new(sid("shin")).with_rotation_key(0.0, 0.2, Easing::Linear));
        let err = clip.retarget(&src, &dst).unwrap_err();
        assert!(err.missing.is_empty(), "{err}");
        assert!(!err.hierarchy_mismatches.is_empty(), "{err}");
    }

    #[test]
    fn bake_self_fidelity_nonmutation_and_editable() {
        let src = rot_clip(
            "swing",
            "thigh",
            1000.0,
            0.0,
            1.0,
            Easing::Smoothstep,
            LoopMode::Once,
        );
        let src_before = src.clone();
        let baked = src.bake("swing_baked", 10.0).unwrap(); // step 100 ms
        assert_eq!(src, src_before, "bake must not mutate the source");
        assert_eq!(baked.loop_mode, LoopMode::Once);
        assert_eq!(baked.tracks.len(), 1);
        assert_eq!(baked.tracks[0].rotation.len(), 11, "0..=1000 step 100");
        // Fidelity at baked instants is exact (keys are the samples).
        for i in 0..=10u32 {
            let t = i as f32 * 100.0;
            assert!(
                approx(rot_at(&baked, "thigh", t), rot_at(&src, "thigh", t)),
                "instant {t} ms"
            );
        }
        // Between instants (midpoints), linear keys approximate the
        // smoothstep source closely at this step (declared tolerance:
        // step-bounded, asserted generously at 0.02 rad here).
        for i in 0..10u32 {
            let t = i as f32 * 100.0 + 50.0;
            let diff = (rot_at(&baked, "thigh", t) - rot_at(&src, "thigh", t)).abs();
            assert!(diff <= 0.02, "midpoint {t} diff {diff}");
        }
        // Editable after bake: move a key, sampling follows.
        let mut edited = baked.clone();
        edited.tracks[0].rotation[5].rotation_rad = 9.0;
        assert!(approx(rot_at(&edited, "thigh", 500.0), 9.0));
        assert!(!approx(
            rot_at(&edited, "thigh", 500.0),
            rot_at(&src, "thigh", 500.0)
        ));
    }

    #[test]
    fn bake_composition_fidelity_and_source_immutability() {
        let sk = skeleton();
        let base = rot_clip(
            "base",
            "thigh",
            1000.0,
            0.0,
            1.0,
            Easing::Smoothstep,
            LoopMode::Once,
        );
        let add = rot_clip(
            "add",
            "thigh",
            1000.0,
            0.0,
            0.2,
            Easing::Linear,
            LoopMode::Once,
        );
        let layers = vec![
            ClipLayer::new(base.clone(), LayerMode::Override),
            ClipLayer::new(add.clone(), LayerMode::Additive),
        ];
        let (base_before, add_before) = (base.clone(), add.clone());
        let baked = bake_composition("frozen", &sk, &layers, 1000.0, 10.0, LoopMode::Once).unwrap();
        assert_eq!(base, base_before);
        assert_eq!(add, add_before);
        for i in 0..=10u32 {
            let t = i as f32 * 100.0;
            let composed = compose_layers(&sk, &layers, t).unwrap();
            let expected = composed.overrides[&sid("thigh")].rotation_rad.unwrap();
            assert!(
                approx(rot_at(&baked, "thigh", t), expected),
                "instant {t}: baked {} vs composed {expected}",
                rot_at(&baked, "thigh", t)
            );
        }
        // Baked clip validates and is a plain editable BoneClip.
        assert!(baked.validate().is_ok());
        assert!(baked.markers.is_empty() && baked.events.is_empty());
    }

    #[test]
    fn bake_preserves_loop_mode_and_wraps() {
        let src = rot_clip(
            "lp",
            "thigh",
            1000.0,
            0.0,
            0.0,
            Easing::Linear,
            LoopMode::Loop,
        );
        let mut src = src;
        src.tracks[0].rotation = vec![
            RotationKey {
                time_ms: 0.0,
                rotation_rad: 0.0,
                easing: Easing::Linear,
            },
            RotationKey {
                time_ms: 500.0,
                rotation_rad: 1.0,
                easing: Easing::Linear,
            },
            RotationKey {
                time_ms: 1000.0,
                rotation_rad: 0.0,
                easing: Easing::Linear,
            },
        ];
        let baked = src.bake("lp_baked", 20.0).unwrap(); // step 50 ms
        assert_eq!(baked.loop_mode, LoopMode::Loop);
        for i in 0..20u32 {
            let t = i as f32 * 50.0;
            assert!(
                approx(rot_at(&baked, "thigh", t), rot_at(&src, "thigh", t)),
                "t={t}"
            );
        }
        assert_eq!(baked.sample(1000.0).unwrap(), baked.sample(0.0).unwrap());
    }

    #[test]
    fn serde_roundtrip_and_unknown_easing_rejected() {
        let mut clip = event_clip();
        clip.tracks[0].rotation[0].easing = Easing::EaseOutCubic;
        let json = serde_json::to_string(&clip).unwrap();
        assert!(json.contains("\"loop\"") || json.contains("loop"), "{json}");
        assert!(json.contains("ease_out_cubic"), "{json}");
        let back: BoneClip = serde_json::from_str(&json).unwrap();
        assert_eq!(back, clip);
        // Unknown easing spelling in JSON fails loud at decode.
        let bad = json.replace("ease_out_cubic", "bounce");
        assert!(serde_json::from_str::<BoneClip>(&bad).is_err());
        // Minimal JSON (defaults): easing/loop_mode default.
        let minimal = r#"{"name":"m","duration_ms":100.0,"tracks":[{"bone":"thigh","rotation":[{"time_ms":0.0,"rotation_rad":0.5}]}]}"#;
        let parsed: BoneClip = serde_json::from_str(minimal).unwrap();
        assert_eq!(parsed.loop_mode, LoopMode::Once);
        assert_eq!(parsed.tracks[0].rotation[0].easing, Easing::Linear);
        assert!(parsed.validate().is_ok());
    }
}
