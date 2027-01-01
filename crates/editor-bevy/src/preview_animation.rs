//! Animation playback, clip poster/seek and visual update for
//! Preview (TASK-738, R26-b26).
//!
//! Extracted from `preview_runtime` (R26-b26): the animation zone
//! mixed three concerns in one unit —
//!
//! - reproduction: the per-world `AnimationPlayback` resource
//!   (queued `AnimRequest`s, live `AnimPlaybackState`s, TASK-730
//!   marker crossings), its bridge staging/drain and the
//!   logic-driven `queue_logic_set_clip` port;
//! - poster/seek: the spawn-time `AnimationBinding` capture
//!   (`build_animation_binding`), the TASK-169 poster gate
//!   (`should_show_clip_poster` / `apply_clip_poster_frame`) and
//!   the seek/start/stop/pause/resume/set-clip intent application;
//! - visual update: restoring the authored sprite, swapping the
//!   atlas image/frame rect per advance and publishing the
//!   resulting diagnostics/playback snapshot.
//!
//! This private submodule — registered by `preview_runtime` via
//! `#[path]` so the crate root stays untouched — owns all three;
//! `preview_runtime` keeps the spawn/rebuild projection (which
//! captures the binding and applies the spawn poster through the
//! helpers below), registers `advance_animation_clips` in the
//! same schedule positions and re-exports the public names, so
//! `preview_runtime::` paths, WASM contracts and system order are
//! unchanged. Sprite-image resolution is reused from
//! `preview_texture_resolution` (TASK-657) and diagnostic
//! recording/publication from `preview_diagnostics` /
//! `SpriteDiagnostics` (TASK-656) — this module records no
//! diagnostics of its own.
//!
//! Visual invalidation stays split by owner on purpose:
//! forgetting playback state (`AnimationPlayback::forget_states`,
//! clip deletion / binding change) never touches a `Sprite`; the
//! visual-update owner then decides poster-vs-authored from the
//! binding alone on the next advance. Rebuilds respawn entities
//! and re-capture bindings through the spawn projection above.

use std::collections::HashMap;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

use crate::PlayMode;
use crate::logic_evaluator::PortValue;
use crate::state::mark_dirty;

use super::SpriteDiagnostics;
use super::preview_texture_resolution::{SpriteImageCache, resolve_sprite_image};

// ─────────────────────────────────────────────────────────────────────────────
// Animation clips over a regular atlas (TASK-59, B20-04) — zone: atlas/playback
// ─────────────────────────────────────────────────────────────────────────────
//
// Editorial model (see `editor_model::animation_clip`): clips are named
// scene-level definitions (atlas ref, frame rects, per-frame duration, loop)
// persisted in the scene's optional `animation_clips` key. An entity binds a
// clip through its `editor.Sprite2D` values: `"clip": "<name>"` plus optional
// `"clip_auto_play": bool` (default true). Playback state is ephemeral preview
// state keyed by stable entity id and is never written to the document.
//
// Semantics:
// - Authoring (no playback state): an unbound sprite — or a bound sprite
//   with `clip_auto_play: false` — renders exactly as authored (full image
//   or color quad, `rect: None`). A bound auto-play sprite instead renders
//   its clip's first frame as a static poster (TASK-150/F-17, extended by
//   TASK-169): spawn applies it before the sprite enters the world, so the
//   first Edit frame after a load never flashes the whole sheet.
// - Playing: `advance_animation_clips` swaps in the clip's atlas image and
//   the current frame rect, advancing by `frame_duration_ms` per frame.
//   Looping clips wrap; non-looping clips hold the last frame and finish.
// - Stop (explicit `stop_animation_clip`, or Play→Edit transition): the
//   playback state is dropped. An auto-play binding then falls back to
//   the frame-0 poster (TASK-169) — never the whole sheet; only a
//   `clip_auto_play=false` binding gets its authored sprite restored.
//   Pause is different: it keeps the live state frozen on the current
//   frame until Resume/Seek/Start/SetClip.
// - Each entity owns an independent playback state, so two entities sharing
//   one clip definition advance independently.
// - `AnimRequest::SetClip` is the consumer port for TASK-60's logic
//   `SetAnimation` intent (`actuator.set_animation`, bus field `"animation"`):
//   the logic evaluator submits it, the actuator consumers queue it here,
//   and this playback system drains it. Timed clip markers crossed during
//   natural playback emit `SensorEvent`s that re-dirty the entity's logic
//   binding, so graphs consume them via `sensor.animation_marker`.
//
// Merge note (TASK-58 + TASK-59 rebase): this zone sits after the TASK-58
// sprite-material zone above; spawn wires both the material preset and the
// clip binding from the same Sprite2D values. Playback swaps image/rect and
// leaves any attached SpriteMaterial component untouched.

use editor_model::animation_clip::{
    AnimClipPublicError, AnimationClip, AnimationMarker, AtlasRect,
};

/// Stable-id key of a preview entity that carries an animation binding
/// (authored entities: the entity id; instance children: `stable/local`).
#[derive(Component, Clone)]
pub struct SceneStableId(pub String);

/// Per-entity animation binding captured at spawn: the bound clip name, the
/// scene clip definitions snapshot to resolve playback through, and the
/// authored sprite appearance restored on the no-poster paths
/// (`clip_auto_play=false`, or the bound clip definition has vanished).
#[derive(Component, Clone)]
pub struct AnimationBinding {
    pub clip_name: String,
    pub auto_play: bool,
    pub authored_asset: String,
    pub authored_image: Handle<Image>,
    pub authored_color: Color,
    pub authored_custom_size: Option<Vec2>,
    pub clips: Vec<AnimationClip>,
}

/// Ephemeral playback state for one entity (never persisted).
#[derive(Debug, Clone)]
pub struct AnimPlaybackState {
    pub clip_name: String,
    pub elapsed_ms: f64,
    pub playing: bool,
    pub finished: bool,
    pub frame_index: Option<usize>,
    /// Total marker crossings emitted since this playback started (TASK-60).
    pub marker_fires: u64,
    /// Most recently crossed marker name, if any (TASK-60 probe surface).
    pub last_marker: Option<String>,
    /// True when this state's clip was chosen by an explicit SetClip
    /// intent (logic SetAnimation), not derived from the entity
    /// binding. Binding rebinds (TASK-120) must never override it.
    pub intent_clip: bool,
}

/// Playback control intent queued from JS/WASM or future logic dispatch and
/// drained by `advance_animation_clips` on the preview thread.
///
/// Serialized across the JS bridge staging slot (see
/// [`AnimationPlayback::drain_bridge_requests`]); the variants below are
/// the wire shape, so renaming one is a WASM contract change.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AnimRequest {
    /// (Re)start the entity's bound clip from frame 0.
    Start { entity: String },
    /// Stop playback. In Edit an auto-play binding then shows its clip's
    /// first frame as a static poster (TASK-169); a `clip_auto_play=false`
    /// binding shows its authored sprite.
    Stop { entity: String },
    /// Set the playback clock to `elapsed_ms` and resume playing.
    Seek { entity: String, elapsed_ms: f64 },
    /// Freeze the playback clock in place, keeping frame and elapsed time
    /// (TASK-60 marker semantics: nothing emits while paused).
    Pause { entity: String },
    /// Continue a paused playback from its frozen clock (TASK-60).
    Resume { entity: String },
    /// Switch the entity to another defined clip from frame 0 (TASK-60 port).
    SetClip { entity: String, clip_name: String },
    /// Drop the live playback states of the named entities, whatever is
    /// spawned (TASK-423): clip deletion and sprite-binding changes
    /// invalidate live playback immediately at bridge-call time; queued
    /// here because the bridge cannot reach the world's resource, and
    /// applied before any per-entity request of the same drain (the
    /// same relative order the old synchronous removal had).
    ForgetStates { entities: Vec<String> },
    /// Rename the clip of the named entities' live playback states
    /// (TASK-423, bridge `rename_animation_clip`): states keep playing
    /// under the new name.
    RenameStates {
        entities: Vec<String>,
        new_name: String,
    },
}

impl AnimRequest {
    /// Owning entity key for the per-entity drain, or `None` for the
    /// global state ops (`ForgetStates`/`RenameStates`, applied to the
    /// whole batch before the per-entity pass).
    fn entity(&self) -> Option<&str> {
        match self {
            AnimRequest::Start { entity }
            | AnimRequest::Stop { entity }
            | AnimRequest::Seek { entity, .. }
            | AnimRequest::Pause { entity }
            | AnimRequest::Resume { entity }
            | AnimRequest::SetClip { entity, .. } => Some(entity),
            AnimRequest::ForgetStates { .. } | AnimRequest::RenameStates { .. } => None,
        }
    }
}

/// TASK-423: per-world owner of animation playback requests and live
/// playback states.
///
/// Before: two `thread_local!` cells (`ANIMATION_REQUESTS`,
/// `ANIMATION_PLAYBACK_STATES`) shared by every Bevy world on the
/// thread, so two worlds in one thread drained each other's intents
/// and mixed playback states. Now each world owns one
/// `AnimationPlayback` resource (installed beside `SpriteDiagnostics`
/// in `start_engine`, TASK-411 pattern); the playback system and the
/// logic actuator consumers receive it as a system parameter.
///
/// The JS bridge cannot reach a world's resource from a free
/// `#[wasm_bindgen]` control, so bridge controls stage requests in
/// the installed `EditorSession` (`pending_animation_requests`, same
/// stance as the hot-reload request queue) and the owning world
/// drains that staging into its resource every frame
/// ([`AnimationPlayback::drain_bridge_requests`]); symmetrically the
/// world publishes its states snapshot into the session for the
/// `get_animation_state` probe (`publish_to_session`, same stance as
/// `SpriteDiagnostics::publish_to_session`). There is no second
/// global registry: the resource is canonical inside the world, the
/// session holds only transient bridge staging/views of the single
/// production preview instance.
///
/// TASK-738: this type now lives in `preview_animation` (see that
/// module's owner map); the seam that did not exist at TASK-423
/// is `preview_texture_resolution::resolve_sprite_image` plus
/// `SpriteDiagnostics` publication, both reused unchanged.
#[derive(Resource, Default)]
pub struct AnimationPlayback {
    /// Queued playback intents drained by `advance_animation_clips`.
    pub(super) requests: Vec<AnimRequest>,
    /// Live playback states by stable entity key.
    pub(super) states: HashMap<String, AnimPlaybackState>,
    /// TASK-730: unconsumed marker crossings of this world, in
    /// queue order. Canonical owner of the crossings (previously a
    /// thread-global name list): each entry is identified by actor,
    /// clip, marker and per-world sequence, and only the owning
    /// actor's dispatch takes its entries.
    pending_markers: Vec<crate::logic_evaluator::PendingAnimationMarker>,
    /// Next crossing sequence for `pending_markers` (FIFO/tick
    /// identity within this world; restarts with the resource).
    next_marker_sequence: u64,
}

impl AnimationPlayback {
    /// Queue one playback intent for this world's next advance.
    pub(crate) fn queue(&mut self, request: AnimRequest) {
        self.requests.push(request);
    }

    /// Drop every queued-but-undrained intent (TASK-626): on Play exit
    /// / attempt teardown, intents produced by the ending attempt must
    /// not be consumed by the next one.
    pub(crate) fn clear_pending_requests(&mut self) {
        self.requests.clear();
    }

    fn take_requests(&mut self) -> Vec<AnimRequest> {
        std::mem::take(&mut self.requests)
    }

    /// Drop the live states of the named entities (clip deletion /
    /// binding change invalidation; see `AnimRequest::ForgetStates`).
    /// Their unconsumed marker crossings are dropped with them:
    /// a crossing of a forgotten playback must not fire later
    /// against a fresh state.
    pub(crate) fn forget_states(&mut self, entities: &[String]) {
        for entity in entities {
            self.states.remove(entity);
        }
        self.pending_markers
            .retain(|crossing| !entities.contains(&crossing.entity_key));
    }

    /// TASK-730: queue one natural marker crossing of `entity_key`
    /// (called by `advance_animation_clips` per crossing, beside
    /// the `SensorEvent` that re-dirties the owning binding).
    pub(crate) fn queue_marker_crossing(
        &mut self,
        entity_key: &str,
        clip_name: &str,
        marker_name: &str,
    ) {
        let sequence = self.next_marker_sequence;
        self.next_marker_sequence += 1;
        self.pending_markers
            .push(crate::logic_evaluator::PendingAnimationMarker {
                entity_key: entity_key.to_string(),
                clip_name: clip_name.to_string(),
                marker_name: marker_name.to_string(),
                sequence,
            });
    }

    /// TASK-730: take this actor's unconsumed crossings (in queue
    /// order) for one evaluation; other actors' crossings stay.
    pub(crate) fn take_pending_markers_for(
        &mut self,
        entity_key: &str,
    ) -> Vec<crate::logic_evaluator::PendingAnimationMarker> {
        let mut taken = Vec::new();
        let mut remaining = Vec::with_capacity(self.pending_markers.len());
        for crossing in std::mem::take(&mut self.pending_markers) {
            if crossing.entity_key == entity_key {
                taken.push(crossing);
            } else {
                remaining.push(crossing);
            }
        }
        self.pending_markers = remaining;
        taken
    }

    /// TASK-730: return the crossings an evaluation did not consume
    /// to this world's queue, restoring sequence (FIFO) order.
    pub(crate) fn return_pending_markers(
        &mut self,
        markers: Vec<crate::logic_evaluator::PendingAnimationMarker>,
    ) {
        self.pending_markers.extend(markers);
        self.pending_markers
            .sort_by_key(|crossing| crossing.sequence);
    }

    /// TASK-730: drop every unconsumed crossing of this world (Play
    /// exit beside `clear_states`): a restart must not deliver the
    /// ending attempt's pending events.
    pub(crate) fn clear_pending_markers(&mut self) {
        self.pending_markers.clear();
    }

    /// TASK-730: unconsumed crossings of one actor (probe/tests).
    pub(crate) fn pending_markers_for(
        &self,
        entity_key: &str,
    ) -> Vec<crate::logic_evaluator::PendingAnimationMarker> {
        self.pending_markers
            .iter()
            .filter(|crossing| crossing.entity_key == entity_key)
            .cloned()
            .collect()
    }

    /// Rename the clip of the named entities' live states, preserving
    /// clock and play intent (`AnimRequest::RenameStates`).
    pub(crate) fn rename_states(&mut self, entities: &[String], new_name: &str) {
        for entity in entities {
            if let Some(state) = self.states.get_mut(entity) {
                state.clip_name = new_name.to_string();
            }
        }
    }

    fn clear_states(&mut self) {
        self.states.clear();
    }

    /// Drain the JS-bridge staging slot into this world's request
    /// queue (appended after any already-queued intents, preserving
    /// FIFO across bridge and logic producers). Malformed staged
    /// values are diagnosed and dropped. No session installed (native
    /// test worlds) is a no-op: bridge controls already warned when
    /// they staged.
    fn drain_bridge_requests(&mut self) {
        let staged = crate::ports_bridge::with_runtime_mut(|sess| {
            std::mem::take(&mut sess.preview_inspector_mut().pending_animation_requests)
        })
        .unwrap_or_default();
        for value in staged {
            match serde_json::from_value::<AnimRequest>(value) {
                Ok(request) => self.requests.push(request),
                Err(error) => warn_animation_clip(&format!(
                    "[editor-bevy] malformed staged animation request dropped: {error}"
                )),
            }
        }
    }

    /// Publish this world's playback-state snapshot into the installed
    /// `EditorSession` for the `get_animation_state` probe (same
    /// shape the probe has always returned). No-op when no session is
    /// installed. Called by `advance_animation_clips` every run.
    pub fn publish_to_session(&self) {
        let mut entities: Vec<&String> = self.states.keys().collect();
        entities.sort();
        let snapshot: Vec<serde_json::Value> = entities
            .into_iter()
            .map(|entity| {
                let state = &self.states[entity];
                serde_json::json!({
                    "entity": entity,
                    "clip": state.clip_name,
                    "playing": state.playing,
                    "finished": state.finished,
                    "frame_index": state.frame_index,
                    "elapsed_ms": state.elapsed_ms,
                    "marker_fires": state.marker_fires,
                    "last_marker": state.last_marker,
                })
            })
            .collect();
        let _ = crate::ports_bridge::with_runtime_mut(|sess| {
            sess.preview_inspector_mut().animation_playback_states = snapshot;
        });
    }
}

/// TASK-169 poster gate: an auto-play binding ALWAYS shows its clip's
/// first frame whenever no playback state renders it (spawn, explicit
/// Stop, and Play exit included — no stopped registry turns the poster
/// off any more).
/// `clip_auto_play: false` bindings keep the authored sprite, matching
/// their Play still. Undefined/empty clips leave the sprite untouched
/// inside `apply_clip_poster_frame`.
pub(super) fn should_show_clip_poster(binding: &AnimationBinding) -> bool {
    binding.auto_play
}

/// Stage one playback intent from a free JS/WASM bridge control into
/// the installed `EditorSession` (see [`AnimationPlayback`]); the
/// owning world's playback system drains the staging into its
/// resource. Without a session there is no preview world to receive
/// the intent, so it is diagnosed and dropped instead of queued into
/// shared thread state.
fn queue_bridge_animation_request(request: AnimRequest) {
    let value = serde_json::to_value(&request).expect("AnimRequest serializes (round-trip tested)");
    let staged = crate::ports_bridge::with_runtime_mut(|sess| {
        sess.preview_inspector_mut()
            .pending_animation_requests
            .push(value);
    });
    if staged.is_none() {
        warn_animation_clip(
            "[editor-bevy] animation request dropped: no editor session installed \
             (no preview world to receive it)",
        );
    }
}

/// Queue a logic-driven clip switch (`actuator.set_animation` consumer side,
/// TASK-60) into the owning world's playback resource. Shared by the
/// play-mode and edit-preview actuator consumers so both resolve the
/// intent through the same drained queue.
pub(crate) fn queue_logic_set_clip(
    playback: &mut AnimationPlayback,
    entity_key: &str,
    clip_name: &str,
) {
    playback.queue(AnimRequest::SetClip {
        entity: entity_key.to_string(),
        clip_name: clip_name.to_string(),
    });
}

/// Parse the clip binding from `editor.Sprite2D` values:
/// `{ "clip": "<name>", "clip_auto_play": bool }` (auto-play defaults true).
pub(super) fn parse_sprite_clip_binding(values: &serde_json::Value) -> Option<(String, bool)> {
    let name = values.get("clip")?.as_str()?.trim();
    if name.is_empty() {
        return None;
    }
    let auto_play = values
        .get("clip_auto_play")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    Some((name.to_string(), auto_play))
}

/// Convert an authored atlas rect (top-left origin, pixels) to a Bevy sprite
/// rect. Bevy UV origin is the image's top-left texel, so no Y flip applies.
pub(super) fn atlas_rect_to_bevy(rect: AtlasRect) -> Rect {
    Rect::new(
        rect.x as f32,
        rect.y as f32,
        (rect.x + rect.w) as f32,
        (rect.y + rect.h) as f32,
    )
}

pub(crate) fn warn_animation_clip(message: &str) {
    #[cfg(target_arch = "wasm32")]
    web_sys::console::warn_1(&JsValue::from_str(message));
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{}", message);
}

/// Build the playback binding for a freshly spawned sprite, if its Sprite2D
/// values name a clip the scene defines. The authored appearance is captured
/// for the no-poster paths (`clip_auto_play=false`; vanished clip definition).
pub(super) fn build_animation_binding(
    values: &serde_json::Value,
    authored: &Sprite,
    clips: &[AnimationClip],
    entity_label: &str,
) -> Option<AnimationBinding> {
    let (clip_name, auto_play) = parse_sprite_clip_binding(values)?;
    if !clips.iter().any(|c| c.name == clip_name) {
        warn_animation_clip(&format!(
            "[editor-bevy] Sprite2D clip '{}' on {} is not defined in the scene; showing authored sprite",
            clip_name, entity_label
        ));
        return None;
    }
    Some(AnimationBinding {
        clip_name,
        auto_play,
        authored_asset: values
            .get("asset")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string(),
        authored_image: authored.image.clone(),
        authored_color: authored.color,
        authored_custom_size: authored.custom_size,
        clips: clips.to_vec(),
    })
}

pub(super) fn restore_authored_sprite(sprite: &mut Sprite, binding: &AnimationBinding) {
    sprite.image = binding.authored_image.clone();
    sprite.color = binding.authored_color;
    sprite.custom_size = binding.authored_custom_size;
    sprite.rect = None;
}

/// TASK-150 (F-17): apply the bound clip's FIRST frame to `sprite` as a
/// static poster — the same atlas-image/rect swap playback performs for
/// frame 0, without creating any playback state. Spawn calls this before
/// inserting the sprite so the very first rendered frame after a scene
/// load already shows one frame, never the whole sheet; the Edit
/// no-state path in `advance_animation_clips` re-applies it so the poster
/// stays stable. An undefined/empty bound clip leaves the authored
/// sprite untouched.
pub(super) fn apply_clip_poster_frame(
    sprite: &mut Sprite,
    binding: &AnimationBinding,
    images: &mut Assets<Image>,
    cache: &mut SpriteImageCache,
    diagnostics: &mut SpriteDiagnostics,
    entity_label: &str,
) {
    let Some(clip) = binding.clips.iter().find(|c| c.name == binding.clip_name) else {
        return;
    };
    let Some(frame) = clip.frames.first().copied() else {
        return;
    };
    let atlas_asset = if clip.atlas.is_empty() {
        binding.authored_asset.clone()
    } else {
        clip.atlas.clone()
    };
    if !atlas_asset.is_empty() {
        if let Some(handle) =
            resolve_sprite_image(&atlas_asset, entity_label, images, cache, diagnostics)
        {
            sprite.image = handle;
            sprite.custom_size = None;
        }
    }
    sprite.rect = Some(atlas_rect_to_bevy(frame));
}

/// Queue: (re)start an entity's bound clip. Drained by the playback system.
#[wasm_bindgen]
pub fn start_animation_clip(entity_id: &str) {
    queue_bridge_animation_request(AnimRequest::Start {
        entity: entity_id.to_string(),
    });
}

/// Queue: stop an entity's playback. In Edit an auto-play binding then
/// shows its clip's first frame as a static poster (TASK-169); a
/// `clip_auto_play=false` binding restores its authored sprite.
#[wasm_bindgen]
pub fn stop_animation_clip(entity_id: &str) {
    queue_bridge_animation_request(AnimRequest::Stop {
        entity: entity_id.to_string(),
    });
}

/// Queue: seek an entity's playback clock to `elapsed_ms` and resume.
#[wasm_bindgen]
pub fn seek_animation_clip(entity_id: &str, elapsed_ms: f64) {
    queue_bridge_animation_request(AnimRequest::Seek {
        entity: entity_id.to_string(),
        elapsed_ms: elapsed_ms.max(0.0),
    });
}

/// Queue: pause an entity's playback clock in place (TASK-60 marker
/// semantics: nothing emits while paused; resume continues from here).
#[wasm_bindgen]
pub fn pause_animation_clip(entity_id: &str) {
    queue_bridge_animation_request(AnimRequest::Pause {
        entity: entity_id.to_string(),
    });
}

/// Queue: resume a paused entity's playback from its frozen clock.
#[wasm_bindgen]
pub fn resume_animation_clip(entity_id: &str) {
    queue_bridge_animation_request(AnimRequest::Resume {
        entity: entity_id.to_string(),
    });
}

/// Queue: switch an entity to another scene-defined clip from frame 0.
/// This is the TASK-60 `SetAnimation` port: the intent queue drains
/// through the playback system; logic emits it through
/// `actuator.set_animation` (see `queue_logic_set_clip`).
#[wasm_bindgen]
pub fn set_animation_clip(entity_id: &str, clip_name: &str) {
    queue_bridge_animation_request(AnimRequest::SetClip {
        entity: entity_id.to_string(),
        clip_name: clip_name.to_string(),
    });
}

/// JS probe: live playback state for one entity key as a JSON object string.
///
/// Reads the snapshot the owning preview world publishes into the
/// installed session every frame it advances (TASK-423, same stance
/// as the sprite diagnostics probes); an entity with no live state —
/// or no session/world yet — reads as the null state below.
#[wasm_bindgen]
pub fn get_animation_state(entity_id: &str) -> String {
    let published = crate::ports_bridge::with_runtime_mut(|sess| {
        sess.preview_inspector_mut()
            .animation_playback_states
            .clone()
    })
    .unwrap_or_default();
    let state = published
        .iter()
        .find(|entry| entry.get("entity").and_then(|e| e.as_str()) == Some(entity_id));
    match state {
        Some(state) => state.to_string(),
        None => serde_json::json!({
            "entity": entity_id,
            "clip": null,
            "playing": false,
            "finished": false,
            "frame_index": null,
            "elapsed_ms": 0.0,
            "marker_fires": 0,
            "last_marker": null,
        })
        .to_string(),
    }
}

/// Create or replace a scene animation clip from its JSON definition
/// (`AnimationClip` shape). Returns a JSON result object string.
#[wasm_bindgen]
pub fn upsert_animation_clip(clip_json: &str) -> String {
    let clip: AnimationClip = match serde_json::from_str(clip_json) {
        Ok(clip) => clip,
        Err(e) => {
            return serde_json::json!({ "ok": false, "error": format!("invalid clip JSON: {e}") })
                .to_string();
        }
    };
    if let Err(error) = clip.validate() {
        return serde_json::json!({ "ok": false, "error": error }).to_string();
    }
    let stored = crate::scene_session::with_active_doc_mut(|doc| {
        doc.upsert_animation_clip(clip.clone());
        doc.animation_clip(&clip.name)
    });
    match stored {
        Some(Some(clip)) => {
            mark_dirty();
            serde_json::json!({ "ok": true, "clip": clip }).to_string()
        }
        _ => serde_json::json!({ "ok": false, "error": "no active scene loaded" }).to_string(),
    }
}

/// JS probe: the active scene's animation clip definitions as a JSON array.
#[wasm_bindgen]
pub fn get_animation_clips() -> String {
    let clips = crate::scene_session::snapshot_active_doc()
        .map(|doc| doc.animation_clips())
        .unwrap_or_default();
    serde_json::to_string(&clips).unwrap_or_else(|_| "[]".to_string())
}

/// Delete a scene animation clip definition by name (TASK-82). The
/// document mutation (definition removal + unbinding every by-name
/// Sprite2D/instance binding) is the model's shared cascade
/// (TASK-419), the same operation the native SceneService runs for
/// SDK/CLI/MCP; this adapter only adds session state: the dirty flag
/// and dropping live playback for `linked_entities`. Returns a JSON
/// result object string.
#[wasm_bindgen]
pub fn delete_animation_clip(clip_name: &str) -> String {
    let result = crate::scene_session::with_active_doc_mut(
        |doc| -> Result<(Vec<String>, Vec<String>), String> {
            let report = doc
                .remove_animation_clip_cascade(clip_name)
                .map_err(|error| error.to_string())?;
            Ok((report.linked_entities, report.linked_instances))
        },
    );
    match result {
        Some(Ok((linked_entities, linked_instances))) => {
            mark_dirty();
            // TASK-423: live-state invalidation rides the bridge queue;
            // the owning world forgets these states before its next
            // per-entity drain (same relative order as the old
            // synchronous removal, since rebuild marks the world dirty
            // either way).
            queue_bridge_animation_request(AnimRequest::ForgetStates {
                entities: linked_entities.clone(),
            });
            serde_json::json!({
                "ok": true,
                "clip": clip_name,
                "linked_entities": linked_entities,
                "linked_instances": linked_instances,
            })
            .to_string()
        }
        Some(Err(error)) => serde_json::json!({ "ok": false, "error": error }).to_string(),
        None => serde_json::json!({ "ok": false, "error": "no active scene loaded" }).to_string(),
    }
}

/// Rename a scene animation clip definition by name (TASK-94), preserving
/// the definition (frames, markers, settings) — only the name changes.
/// Every by-name binding inside the active scene document is updated in
/// the same mutation: entity Sprite2D `clip` values (`linked_entities`)
/// and Scene Instance `editor.Sprite2D.clip` overrides / instance
/// components (`linked_instances`), so no binding dangles. Logic graphs
/// are separate assets and are NOT rewritten; the result counts the
/// `actuator.set_animation` nodes in the currently loaded logic graph
/// still naming the old clip (`logic_references`) so the UI can warn
/// honestly instead of pretending they followed. Live playback states of
/// linked entities keep playing under the new name. Returns a JSON
/// result object string.
#[wasm_bindgen]
pub fn rename_animation_clip(old_name: &str, new_name: &str) -> String {
    // TASK-412: the document mutation (definition + entity/instance
    // binding propagation + validation) is the model's shared cascade,
    // the same operation the native SceneService runs for SDK/CLI/MCP.
    // This adapter only adds session state: dirty flag, live playback
    // renaming and the logic-reference count below.
    let result = crate::scene_session::with_active_doc_mut(
        |doc| -> Result<(String, Vec<String>, Vec<String>), String> {
            let report = doc
                .rename_animation_clip_cascade(old_name, new_name)
                .map_err(|error| error.to_string())?;
            if !report.renamed {
                return Err(format!(
                    "animation clip '{old_name}' already has the name '{new_name}'"
                ));
            }
            Ok((
                report.new_name,
                report.linked_entities,
                report.linked_instances,
            ))
        },
    );
    match result {
        Some(Ok((new_name, linked_entities, linked_instances))) => {
            mark_dirty();
            // TASK-423: live states keep playing under the new name via
            // the bridge queue (applied before the next per-entity
            // drain, like the old synchronous rename).
            queue_bridge_animation_request(AnimRequest::RenameStates {
                entities: linked_entities.clone(),
                new_name: new_name.clone(),
            });
            // Honest logic warning source: count (never rewrite) the
            // set_animation nodes of the loaded logic graph that still
            // name the old clip. Logic graphs are separate assets; the
            // rename must not silently claim they followed.
            let logic_references = crate::state::with_logic_graph(|graph| {
                graph.as_ref().map_or(0, |asset| {
                    asset
                        .nodes
                        .iter()
                        .filter(|node| {
                            node.node_type_id.as_str() == "actuator.set_animation"
                                && node.field_values.get("clip").and_then(|v| v.as_str())
                                    == Some(old_name)
                        })
                        .count()
                })
            });
            serde_json::json!({
                "ok": true,
                "clip": new_name.trim(),
                "old_clip": old_name,
                "linked_entities": linked_entities,
                "linked_instances": linked_instances,
                "logic_references": logic_references,
            })
            .to_string()
        }
        Some(Err(error)) => serde_json::json!({ "ok": false, "error": error }).to_string(),
        None => serde_json::json!({ "ok": false, "error": "no active scene loaded" }).to_string(),
    }
}

/// Bind (or unbind, with an empty name) a clip on an authored entity's
/// Sprite2D values. The document mutation (defined-clip validation,
/// `clip` + `clip_auto_play` write, both-keys removal on clear) is
/// the model's shared assign (TASK-419), the same operation the
/// native SceneService runs for SDK/CLI/MCP; this adapter only adds
/// session state: the dirty flag and dropping the entity's live
/// playback (below). Returns a JSON result object string.
#[wasm_bindgen]
pub fn set_sprite_animation_clip(entity_id: &str, clip_name: &str, auto_play: bool) -> String {
    let result = crate::scene_session::with_active_doc_mut(|doc| -> Result<(), String> {
        // The WASM signature carries the clip as a string: empty
        // means clear (`None`); the model trims and revalidates.
        let target = if clip_name.trim().is_empty() {
            None
        } else {
            Some(clip_name)
        };
        doc.assign_animation_clip(entity_id, target, auto_play)
            .map_err(|error| error.to_string())?;
        Ok(())
    });
    match result {
        Some(Ok(())) => {
            mark_dirty();
            // A binding change invalidates any live playback for this entity
            // so the next Play/Start rebinds against the new definition
            // (TASK-423: applied by the owning world from the bridge queue).
            queue_bridge_animation_request(AnimRequest::ForgetStates {
                entities: vec![entity_id.to_string()],
            });
            serde_json::json!({ "ok": true }).to_string()
        }
        Some(Err(error)) => serde_json::json!({ "ok": false, "error": error }).to_string(),
        None => serde_json::json!({ "ok": false, "error": "no active scene loaded" }).to_string(),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// TASK-795: guarded graphic-session animation lane (WebMCP
// `anim.clip_list` / `anim.clip_upsert` / `anim.marker_add` /
// `anim.assign`)
//
// The four animation tools derived from the clip passports execute
// on the open graphic session (the focused `SceneDocument`) through
// this JSON envelope API. The domain is the same one the Inspector
// Animation section and the CLI/MCP dispatch run: the model's own
// clip operations (`upsert_animation_clip`, the marker
// push + `AnimationClip::validate` rule from
// `SceneService::add_animation_marker`, and `assign_animation_clip`
// TASK-419) over the active document, with the shared
// `AnimClipPublicError` projection for the typed `{code, message}`
// error objects — no per-surface reimplementation.
//
// Unlike the historical GUI bridge above (string errors, kept
// unchanged), every mutation is guarded by the session identity
// (the caller's `expected_scene_id` must name the focused scene,
// else typed `session_changed` and nothing mutates) and by the
// focused document revision (`expected_revision` CAS over the
// TASK-285 canonical JSON digest, else typed `revision_conflict`);
// it applies on a clone so a rejected operation leaves the focused
// document untouched. Success returns `{ok, scene_id, revision,
// delta{before_revision, after_revision, changed}, response_mode,
// ...effect}` plus, when requested, the full post-command document
// as `state`. Commit marks the document dirty and, for `anim.assign`,
// queues the same live-playback invalidation the GUI bridge queues.
// ─────────────────────────────────────────────────────────────────────────

/// TASK-795: typed error envelope (never `ok`).
fn anim_error_json(error: serde_json::Value) -> String {
    serde_json::json!({ "ok": false, "error": error }).to_string()
}

/// TASK-795: shared public error object (code/message), the exact
/// shape CLI/MCP return for the same domain rejection.
fn anim_public_error_json(error: &AnimClipPublicError) -> String {
    anim_error_json(error.error_object())
}

fn anim_store_error(message: String) -> String {
    anim_error_json(serde_json::json!({ "code": "store_error", "message": message }))
}

/// TASK-795: the focused document's revision under the single
/// revision rule (TASK-285 canonical JSON digest).
fn anim_revision(doc: &crate::document::SceneDocument) -> Result<String, String> {
    editor_model::revision::try_revision_of_json(doc)
        .map_err(|e| format!("scene document revision failed: {e}"))
}

/// TASK-795: session-identity refusal (nothing mutated).
fn anim_session_changed_error(
    expected: Option<&str>,
    actual: Option<&crate::document::SceneDocument>,
) -> String {
    match actual {
        Some(doc) => anim_error_json(serde_json::json!({
            "code": "session_changed",
            "message": format!(
                "graphic session changed: expected scene {}, actual {}; nothing was mutated",
                expected.unwrap_or("<any>"),
                doc.scene_id
            ),
            "expected_scene_id": expected,
            "actual_scene_id": doc.scene_id,
        })),
        None => anim_error_json(serde_json::json!({
            "code": "session_changed",
            "message": format!(
                "no scene is open in the graphic session; expected scene {}; nothing was mutated",
                expected.unwrap_or("<any>")
            ),
            "expected_scene_id": expected,
            "actual_scene_id": null,
        })),
    }
}

/// TASK-795: revision CAS refusal carrying expected/actual tokens.
fn anim_revision_conflict_error(expected: &str, actual: &str) -> String {
    anim_error_json(serde_json::json!({
        "code": "revision_conflict",
        "message": format!(
            "animation studio revision conflict: expected {expected}, actual {actual}; refusing to overwrite"
        ),
        "expected_revision": expected,
        "actual_revision": actual,
    }))
}

/// TASK-795 native core of `get_anim_studio`: the focused scene
/// identity plus its revision and full clip definitions, or explicit
/// nulls / empty clips when no scene is open.
pub fn get_anim_studio_inner() -> String {
    match crate::scene_session::snapshot_active_doc() {
        None => serde_json::json!({
            "ok": true, "scene_id": null, "revision": null, "clips": []
        })
        .to_string(),
        Some(doc) => match anim_revision(&doc) {
            Ok(revision) => serde_json::json!({
                "ok": true,
                "scene_id": doc.scene_id,
                "revision": revision,
                "clips": doc.animation_clips(),
            })
            .to_string(),
            Err(message) => anim_store_error(message),
        },
    }
}

/// TASK-795: shared guarded mutation flow for the animation tools.
fn run_anim_mutation(
    tool: &'static str,
    expected_scene_id: Option<&str>,
    expected_revision: Option<&str>,
    include_snapshot: bool,
    changed: &[&str],
    forget_entity: Option<String>,
    apply: impl FnOnce(
        &mut crate::document::SceneDocument,
    ) -> Result<serde_json::Value, AnimClipPublicError>,
) -> String {
    let Some(mut next) = crate::scene_session::snapshot_active_doc() else {
        return anim_session_changed_error(expected_scene_id, None);
    };
    if let Some(expected) = expected_scene_id
        && expected != next.scene_id
    {
        return anim_session_changed_error(expected_scene_id, Some(&next));
    }
    let before_revision = match anim_revision(&next) {
        Ok(revision) => revision,
        Err(message) => return anim_store_error(message),
    };
    if let Some(expected) = expected_revision
        && expected != before_revision
    {
        return anim_revision_conflict_error(expected, &before_revision);
    }
    let effect = match apply(&mut next) {
        Ok(effect) => effect,
        Err(error) => return anim_public_error_json(&error),
    };
    let after_revision = match anim_revision(&next) {
        Ok(revision) => revision,
        Err(message) => return anim_store_error(message),
    };
    if after_revision == before_revision {
        return anim_error_json(serde_json::json!({
            "code": "effect_no_op",
            "message": format!(
                "{tool} made no change: the document is unchanged; nothing was committed"
            ),
        }));
    }
    let snapshot = if include_snapshot {
        match serde_json::to_value(&next) {
            Ok(state) => Some(state),
            Err(error) => {
                return anim_store_error(format!("animation state snapshot failed: {error}"));
            }
        }
    } else {
        None
    };
    let scene_id = next.scene_id.clone();
    let committed = crate::scene_session::with_active_doc_mut(|doc| {
        *doc = next.clone();
    });
    if committed.is_none() {
        return anim_session_changed_error(expected_scene_id, None);
    }
    mark_dirty();
    if let Some(entity) = forget_entity {
        queue_bridge_animation_request(AnimRequest::ForgetStates {
            entities: vec![entity],
        });
    }
    let response_mode = if include_snapshot {
        "snapshot"
    } else {
        "delta"
    };
    let mut payload = serde_json::json!({
        "ok": true,
        "revision": after_revision,
        "scene_id": scene_id,
        "delta": {
            "before_revision": before_revision,
            "after_revision": after_revision,
            "changed": changed,
        },
        "response_mode": response_mode,
    });
    if let (Some(map), Some(extra)) = (payload.as_object_mut(), effect.as_object()) {
        for (key, value) in extra {
            map.insert(key.clone(), value.clone());
        }
    }
    if let Some(state) = snapshot {
        payload["state"] = state;
    }
    payload.to_string()
}

/// TASK-795 native core of `anim_studio_upsert_clip`: the public
/// `anim.clip_upsert` contract on the focused scene with the
/// session + revision guards. Validation matches the service
/// (`AnimationClip::validate` first, nothing written on failure);
/// the effect echoes the stored clip and the clip it replaced.
pub fn anim_studio_upsert_clip_inner(
    clip_json: &str,
    expected_scene_id: Option<&str>,
    expected_revision: Option<&str>,
    include_snapshot: bool,
) -> String {
    let clip: AnimationClip = match serde_json::from_str(clip_json) {
        Ok(clip) => clip,
        Err(error) => {
            return anim_public_error_json(&AnimClipPublicError::invalid_input(format!(
                "--clip is not an AnimationClip: {error}"
            )));
        }
    };
    if let Err(message) = clip.validate() {
        return anim_public_error_json(&AnimClipPublicError::invalid_input(message));
    }
    let name = clip.name.clone();
    run_anim_mutation(
        "anim.clip_upsert",
        expected_scene_id,
        expected_revision,
        include_snapshot,
        &["animation_clips"],
        None,
        move |doc| {
            let previous = doc.animation_clip(&name);
            doc.upsert_animation_clip(clip.clone());
            let stored = doc
                .animation_clip(&name)
                .expect("upserted clip is stored under its name");
            Ok(serde_json::json!({
                "clip": stored,
                "previous_clip": previous,
            }))
        },
    )
}

/// TASK-795 native core of `anim_studio_marker_add`: the public
/// `anim.marker_add` contract on the focused scene with the
/// session + revision guards; the effect is the updated clip and
/// the added marker.
pub fn anim_studio_marker_add_inner(
    clip_name: &str,
    marker_name: &str,
    elapsed_ms: u32,
    expected_scene_id: Option<&str>,
    expected_revision: Option<&str>,
    include_snapshot: bool,
) -> String {
    let clip_name_owned = clip_name.to_string();
    let marker_name_owned = marker_name.to_string();
    run_anim_mutation(
        "anim.marker_add",
        expected_scene_id,
        expected_revision,
        include_snapshot,
        &["animation_clips"],
        None,
        move |doc| {
            let mut clips = doc.animation_clips();
            let clip = clips
                .iter_mut()
                .find(|candidate| candidate.name == clip_name_owned)
                .ok_or_else(|| AnimClipPublicError::not_found(clip_name_owned.clone()))?;
            clip.markers.push(AnimationMarker {
                name: marker_name_owned.clone(),
                elapsed_ms,
            });
            clip.validate().map_err(AnimClipPublicError::invalid_input)?;
            let updated = clip.clone();
            doc.set_animation_clips(clips);
            Ok(serde_json::json!({
                "clip": updated,
                "marker": { "name": marker_name_owned, "elapsed_ms": elapsed_ms },
            }))
        },
    )
}

/// TASK-795 native core of `anim_studio_assign`: the public
/// `anim.assign` contract on the focused scene with the session +
/// revision guards; an empty `clip_name` clears the binding. The
/// effect echoes the written binding and the previous one.
pub fn anim_studio_assign_inner(
    entity_id: &str,
    clip_name: &str,
    auto_play: bool,
    expected_scene_id: Option<&str>,
    expected_revision: Option<&str>,
    include_snapshot: bool,
) -> String {
    let entity_id_owned = entity_id.to_string();
    let target = if clip_name.trim().is_empty() {
        None
    } else {
        Some(clip_name.to_string())
    };
    run_anim_mutation(
        "anim.assign",
        expected_scene_id,
        expected_revision,
        include_snapshot,
        &["entities"],
        Some(entity_id_owned.clone()),
        move |doc| {
            let report = doc
                .assign_animation_clip(&entity_id_owned, target.as_deref(), auto_play)
                .map_err(|error| AnimClipPublicError::from_clip_assign_error(&error))?;
            Ok(serde_json::json!({
                "entity_id": entity_id_owned,
                "clip": report.clip,
                "clip_auto_play": report.auto_play,
                "previous_clip": report.previous_clip,
                "previous_clip_auto_play": report.previous_auto_play,
            }))
        },
    )
}

/// TASK-795: read the focused graphic-session scene identity,
/// revision and clip definitions.
#[wasm_bindgen]
pub fn get_anim_studio() -> String {
    get_anim_studio_inner()
}

/// TASK-795: guarded `anim.clip_upsert` on the focused scene.
#[wasm_bindgen]
pub fn anim_studio_upsert_clip(
    clip_json: &str,
    expected_scene_id: Option<String>,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    anim_studio_upsert_clip_inner(
        clip_json,
        expected_scene_id.as_deref(),
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// TASK-795: guarded `anim.marker_add` on the focused scene.
#[wasm_bindgen]
pub fn anim_studio_marker_add(
    clip_name: &str,
    marker_name: &str,
    elapsed_ms: u32,
    expected_scene_id: Option<String>,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    anim_studio_marker_add_inner(
        clip_name,
        marker_name,
        elapsed_ms,
        expected_scene_id.as_deref(),
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// TASK-795: guarded `anim.assign` on the focused scene (empty
/// `clip_name` clears the binding).
#[wasm_bindgen]
pub fn anim_studio_assign(
    entity_id: &str,
    clip_name: &str,
    auto_play: bool,
    expected_scene_id: Option<String>,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    anim_studio_assign_inner(
        entity_id,
        clip_name,
        auto_play,
        expected_scene_id.as_deref(),
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Reproduction owner (TASK-738): drain this entity's queued
/// per-entity intents from the shared `pending` batch (TASK-60
/// SetAnimation lands here), applying Start / Stop / Seek / Pause /
/// Resume / SetClip to the live playback state. Global ops
/// (Forget/Rename) never reach this drain — the system applied
/// them to the whole batch first (TASK-423). The visual effect of
/// Stop (poster vs authored) is NOT decided here: dropping the
/// state is all a stop does; the visual owner below decides from
/// the binding alone (TASK-169).
fn apply_entity_intents(
    playback: &mut AnimationPlayback,
    pending: &mut Vec<AnimRequest>,
    entity_key: &str,
    binding: &AnimationBinding,
) {
    let mut idx = 0;
    while idx < pending.len() {
        // Global ops were applied by the system, so every pending
        // request left here owns an entity key.
        if pending[idx].entity() != Some(entity_key) {
            idx += 1;
            continue;
        }
        match pending.remove(idx) {
            AnimRequest::Start { .. } => {
                playback.states.insert(
                    entity_key.to_string(),
                    AnimPlaybackState {
                        clip_name: binding.clip_name.clone(),
                        elapsed_ms: 0.0,
                        playing: true,
                        finished: false,
                        frame_index: None,
                        marker_fires: 0,
                        last_marker: None,
                        intent_clip: false,
                    },
                );
            }
            AnimRequest::Stop { .. } => {
                // TASK-169: dropping the state is all a stop does; the
                // no-state visual path decides poster vs authored from
                // the binding alone (auto-play ⇒ frame-0 poster).
                playback.states.remove(entity_key);
            }
            AnimRequest::Seek { elapsed_ms, .. } => {
                let state = playback
                    .states
                    .entry(entity_key.to_string())
                    .or_insert_with(|| AnimPlaybackState {
                        clip_name: binding.clip_name.clone(),
                        elapsed_ms: 0.0,
                        playing: true,
                        finished: false,
                        frame_index: None,
                        marker_fires: 0,
                        last_marker: None,
                        intent_clip: false,
                    });
                // TASK-60 seek semantics: teleporting the clock is
                // not playback. The advance rebases `prev` to this
                // target, so markers jumped over never fire; only
                // the next natural crossing does.
                state.elapsed_ms = elapsed_ms;
                state.playing = true;
                state.finished = false;
            }
            AnimRequest::Pause { .. } => {
                let existed = match playback.states.get_mut(entity_key) {
                    Some(state) => {
                        state.playing = false;
                        true
                    }
                    None => false,
                };
                if !existed {
                    warn_animation_clip(&format!(
                        "[editor-bevy] Pause requested for entity {} with no live playback; ignored",
                        entity_key
                    ));
                }
            }
            AnimRequest::Resume { .. } => {
                let existed = match playback.states.get_mut(entity_key) {
                    Some(state) => {
                        if !state.finished {
                            state.playing = true;
                        }
                        true
                    }
                    None => false,
                };
                if !existed {
                    warn_animation_clip(&format!(
                        "[editor-bevy] Resume requested for entity {} with no live playback; ignored",
                        entity_key
                    ));
                }
            }
            AnimRequest::SetClip { clip_name, .. } => {
                if binding.clips.iter().any(|c| c.name == clip_name) {
                    playback.states.insert(
                        entity_key.to_string(),
                        AnimPlaybackState {
                            clip_name,
                            elapsed_ms: 0.0,
                            playing: true,
                            finished: false,
                            frame_index: None,
                            marker_fires: 0,
                            last_marker: None,
                            intent_clip: true,
                        },
                    );
                } else {
                    warn_animation_clip(&format!(
                        "[editor-bevy] SetAnimation clip '{}' is not defined for entity {}; ignored",
                        clip_name, entity_key
                    ));
                }
            }
            // Defensive: global ops are drained before this loop
            // (TASK-423) and `entity()` never matches them here.
            AnimRequest::ForgetStates { .. } | AnimRequest::RenameStates { .. } => {
                warn_animation_clip(
                    "[editor-bevy] global animation state op reached the per-entity drain; ignored",
                );
            }
        }
    }
}

/// Reproduction owner (TASK-738): TASK-120 stale-binding rebind. A
/// state (re)created from a stale binding (e.g. a Seek draining
/// before the respawn refreshed `AnimationBinding` after a
/// document clip change) must not stay trapped on the old clip
/// forever: rebind it to the current binding clip, preserving
/// clock and play intent. States switched by an explicit SetClip
/// intent (logic SetAnimation) are exempt: their clip
/// legitimately differs from the binding. The clip lookup in the
/// system drops the state if the new clip is undefined.
fn rebind_stale_state(
    playback: &mut AnimationPlayback,
    entity_key: &str,
    binding: &AnimationBinding,
) {
    if !binding.clip_name.is_empty() {
        if let Some(state) = playback.states.get_mut(entity_key) {
            if !state.intent_clip && state.clip_name != binding.clip_name {
                state.clip_name = binding.clip_name.clone();
                state.finished = false;
            }
        }
    }
}

/// Visual-update owner (TASK-738): no live playback (never
/// started, explicitly stopped, or Play exited). An auto-play
/// binding always keeps its first-frame poster — never the whole
/// sheet (TASK-169); only auto-play-off bindings restore the
/// authored sprite. Forgetting state (reproduction owner) never
/// touches the sprite directly; this is the only place the
/// poster/authored decision is made.
fn apply_no_state_visual(
    sprite: &mut Sprite,
    binding: &AnimationBinding,
    images: &mut Assets<Image>,
    cache: &mut SpriteImageCache,
    diagnostics: &mut SpriteDiagnostics,
    entity_key: &str,
) {
    if should_show_clip_poster(binding) {
        apply_clip_poster_frame(
            sprite,
            binding,
            images,
            cache,
            diagnostics,
            &format!("entity {}", entity_key),
        );
    } else {
        restore_authored_sprite(sprite, binding);
    }
}

/// Visual-update owner (TASK-738): apply one playback frame to
/// the sprite — resolve the clip's atlas image through
/// `preview_texture_resolution` (TASK-657; failures record on
/// `SpriteDiagnostics`, preview_diagnostics TASK-656) and swap in
/// the frame rect. Leaves any attached sprite-material component
/// untouched, exactly as the inline code did.
fn apply_playback_frame(
    sprite: &mut Sprite,
    binding: &AnimationBinding,
    clip: &AnimationClip,
    frame_index: Option<usize>,
    images: &mut Assets<Image>,
    cache: &mut SpriteImageCache,
    diagnostics: &mut SpriteDiagnostics,
    entity_key: &str,
) {
    let atlas_asset = if clip.atlas.is_empty() {
        binding.authored_asset.clone()
    } else {
        clip.atlas.clone()
    };
    if !atlas_asset.is_empty() {
        if let Some(handle) = resolve_sprite_image(
            &atlas_asset,
            &format!("entity {}", entity_key),
            images,
            cache,
            diagnostics,
        ) {
            sprite.image = handle;
            sprite.custom_size = None;
        }
    }
    sprite.rect = frame_index
        .and_then(|i| clip.frames.get(i))
        .copied()
        .map(atlas_rect_to_bevy);
}

/// Playback system (TASK-59 zone). Runs in both modes: time only advances for
/// entities whose playback state is `playing`. Play-enter auto-starts bound
/// clips with `clip_auto_play`; Play-exit clears every state. TASK-169:
/// with no live state (spawn, explicit Stop, or Play exit alike), an
/// auto-play binding keeps its clip's first frame as a static poster (see
/// `should_show_clip_poster`) — never the whole authored sheet — while a
/// `clip_auto_play=false` binding restores its authored sprite. Pause
/// keeps its live state with the clock frozen, so it never reaches the
/// no-state poster branch.
/// TASK-738: this system composes the owners above — reproduction
/// (`apply_entity_intents` / `rebind_stale_state`), clock+markers
/// inline, and visual update (`apply_no_state_visual` /
/// `apply_playback_frame`) — in the same order as before.
pub(super) fn advance_animation_clips(
    mut commands: Commands,
    time: Res<Time>,
    play_mode: Res<PlayMode>,
    mut images: ResMut<Assets<Image>>,
    mut cache: ResMut<SpriteImageCache>,
    mut diagnostics: ResMut<SpriteDiagnostics>,
    // TASK-423: this world's playback requests + live states.
    mut playback: ResMut<AnimationPlayback>,
    mut prev_mode: Local<Option<PlayMode>>,
    mut query: Query<(
        bevy::prelude::Entity,
        &SceneStableId,
        &AnimationBinding,
        &mut Sprite,
    )>,
) {
    let mode = *play_mode;
    let entered_play =
        (*prev_mode != Some(PlayMode::Playing) || playback.is_added()) && mode == PlayMode::Playing;
    let exited_play = *prev_mode == Some(PlayMode::Playing) && mode == PlayMode::Edit;
    *prev_mode = Some(mode);

    if exited_play {
        // TASK-169: Play-exit drops every live state; the no-state path
        // below posters auto-play bindings (frame 0) and restores the
        // authored sprite only for `clip_auto_play=false` bindings.
        // TASK-730: unconsumed crossings of the ending attempt are
        // dropped with the states — a restart starts empty.
        playback.clear_states();
        playback.clear_pending_markers();
    }

    // TASK-423: fold in anything the JS bridge staged since the last
    // advance (appended after already-queued intents), then take this
    // world's queue. Global state ops (Forget/Rename from clip
    // delete/rename/binding-change bridge calls) apply before any
    // per-entity intent of this drain, matching their old synchronous
    // bridge-time effect relative to queued per-entity requests.
    playback.drain_bridge_requests();
    let mut pending: Vec<AnimRequest> = Vec::new();
    for request in playback.take_requests() {
        match &request {
            AnimRequest::ForgetStates { entities } => playback.forget_states(entities),
            AnimRequest::RenameStates { entities, new_name } => {
                playback.rename_states(entities, new_name)
            }
            _ => pending.push(request),
        }
    }
    let delta_ms = time.delta_secs_f64() * 1000.0;

    for (entity, key, binding, mut sprite) in query.iter_mut() {
        let entity_key = key.0.clone();

        // Drain this entity's queued intents (TASK-60 SetAnimation lands here).
        apply_entity_intents(&mut playback, &mut pending, &entity_key, binding);

        if entered_play && binding.auto_play {
            playback
                .states
                .entry(entity_key.clone())
                .or_insert_with(|| AnimPlaybackState {
                    clip_name: binding.clip_name.clone(),
                    elapsed_ms: 0.0,
                    playing: true,
                    finished: false,
                    frame_index: None,
                    marker_fires: 0,
                    last_marker: None,
                    intent_clip: false,
                });
        }

        rebind_stale_state(&mut playback, &entity_key, binding);

        let mut state = playback.states.get(&entity_key).cloned();
        let Some(state) = state.as_mut() else {
            // TASK-169: no live playback (never started, explicitly
            // stopped, or Play exited). The visual owner decides
            // poster vs authored from the binding alone.
            apply_no_state_visual(
                &mut sprite,
                binding,
                &mut images,
                &mut cache,
                &mut diagnostics,
                &entity_key,
            );
            continue;
        };
        let clip = binding
            .clips
            .iter()
            .find(|c| c.name == state.clip_name)
            .cloned();
        let Some(clip) = clip else {
            // Definition vanished from the spawn snapshot: drop playback.
            playback.states.remove(&entity_key);
            restore_authored_sprite(&mut sprite, binding);
            continue;
        };

        if state.playing && !state.finished {
            let prev_ms = state.elapsed_ms as u64;
            state.elapsed_ms += delta_ms;
            let new_ms = state.elapsed_ms as u64;
            if clip.is_finished(new_ms) {
                state.finished = true;
                state.playing = false;
            }
            // TASK-60 marker crossings: natural forward advances only.
            // Paused playback never reaches here (clock frozen); a seek
            // rebased `prev` above, so jumped-over markers stay silent.
            // Each crossing queues a consumable pending event and fires
            // the existing SensorEvent that re-dirties the entity's logic
            // binding for the next dispatch (play and edit-preview alike).
            for marker_name in clip.marker_crossings(prev_ms, new_ms) {
                state.marker_fires += 1;
                state.last_marker = Some(marker_name.clone());
                // TASK-730: queue the crossing in this world's
                // playback resource, identified by actor/clip/
                // marker/sequence — never in thread-global state.
                playback.queue_marker_crossing(&entity_key, &state.clip_name, &marker_name);
                commands.trigger(crate::sensor_event::SensorEvent {
                    entity_bits: entity.to_bits(),
                    node_id: editor_model::logic_graph::NodeId::new(format!(
                        "animation_marker:{}",
                        marker_name
                    )),
                    payload: Some(PortValue::Action(marker_name)),
                });
            }
        }
        let frame_index = clip.frame_index_at(state.elapsed_ms as u64);
        state.frame_index = frame_index;

        apply_playback_frame(
            &mut sprite,
            binding,
            &clip,
            frame_index,
            &mut images,
            &mut cache,
            &mut diagnostics,
            &entity_key,
        );

        if let Some(stored) = playback.states.get_mut(&entity_key) {
            *stored = state.clone();
        }
    }

    // TASK-411: poster/playback resolution above may have recorded
    // diagnostics in this world's resource; refresh the bridge view.
    // TASK-423: likewise publish this world's playback states for the
    // `get_animation_state` probe.
    diagnostics.publish_to_session();
    playback.publish_to_session();
}

// TASK-738 AC3: characterization of the separated owners — clip
// change, seek and rebuild/poster semantics before/after the
// extraction, with the sprite diagnostic snapshot compared
// across the change. The pre-extraction behaviour is the oracle:
// these assertions encode exactly what the inline zone did
// (and what `preview_runtime`'s existing suite still asserts
// through the re-exported paths).
#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Hash, PartialEq, Eq, Clone)]
    struct AnimChain;

    impl bevy::ecs::schedule::ScheduleLabel for AnimChain {
        fn dyn_clone(&self) -> Box<dyn bevy::ecs::schedule::ScheduleLabel + 'static> {
            Box::new(self.clone())
        }
    }

    fn walk_clip(atlas: &str) -> AnimationClip {
        let mut clip = AnimationClip::regular_grid("walk", atlas, 16, 16, 2, 0, 2, 100, true);
        clip.markers
            .push(editor_model::animation_clip::AnimationMarker {
                name: "step".to_string(),
                elapsed_ms: 120,
            });
        clip
    }

    fn run_clip(atlas: &str) -> AnimationClip {
        AnimationClip {
            name: "run".to_string(),
            atlas: atlas.to_string(),
            frames: vec![
                AtlasRect {
                    x: 32,
                    y: 16,
                    w: 16,
                    h: 16,
                },
                AtlasRect {
                    x: 48,
                    y: 16,
                    w: 16,
                    h: 16,
                },
            ],
            frame_duration_ms: 100,
            loop_: true,
            markers: Vec::new(),
            frame_durations_ms: Vec::new(),
        }
    }

    fn test_app(atlas: &str) -> (App, bevy::prelude::Entity) {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>();
        app.init_resource::<SpriteImageCache>();
        app.init_resource::<SpriteDiagnostics>();
        app.init_resource::<AnimationPlayback>();
        app.init_resource::<PlayMode>();
        app.world_mut().insert_resource(Time::<Virtual>::default());
        app.world_mut().insert_resource(Time::<()>::default());
        app.edit_schedule(AnimChain, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        app.add_systems(AnimChain, advance_animation_clips);
        let binding = AnimationBinding {
            clip_name: "walk".to_string(),
            auto_play: true,
            authored_asset: String::new(),
            authored_image: Handle::default(),
            authored_color: Color::WHITE,
            authored_custom_size: None,
            clips: vec![walk_clip(atlas), run_clip(atlas)],
        };
        let entity = app
            .world_mut()
            .spawn((
                SceneStableId("hero".to_string()),
                binding,
                Sprite::default(),
            ))
            .id();
        (app, entity)
    }

    fn frame(app: &mut App, millis: u64) {
        use std::time::Duration;
        app.world_mut()
            .get_resource_mut::<Time<Virtual>>()
            .unwrap()
            .advance_by(Duration::from_millis(millis));
        app.world_mut()
            .get_resource_mut::<Time<()>>()
            .unwrap()
            .advance_by(Duration::from_millis(millis));
        app.world_mut().run_schedule(AnimChain);
    }

    fn state(app: &App, key: &str) -> Option<AnimPlaybackState> {
        app.world()
            .resource::<AnimationPlayback>()
            .states
            .get(key)
            .cloned()
    }

    fn rect(app: &App, entity: bevy::prelude::Entity) -> Option<Rect> {
        app.world().get::<Sprite>(entity).unwrap().rect
    }

    fn queue(app: &mut App, request: AnimRequest) {
        app.world_mut()
            .resource_mut::<AnimationPlayback>()
            .queue(request);
    }

    // AC3/seek: teleporting the clock rebases the marker window —
    // the jumped-over `step` marker (120 ms) never fires, and the
    // visible frame is the seeked frame, exactly as pre-extraction.
    #[test]
    fn seek_rebases_clock_without_firing_jumped_markers() {
        let (mut app, entity) = test_app("");
        queue(
            &mut app,
            AnimRequest::Start {
                entity: "hero".to_string(),
            },
        );
        frame(&mut app, 100);
        let started = state(&app, "hero").expect("playing after start");
        assert_eq!(started.marker_fires, 0, "marker at 120ms not reached yet");

        queue(
            &mut app,
            AnimRequest::Seek {
                entity: "hero".to_string(),
                elapsed_ms: 150.0,
            },
        );
        frame(&mut app, 10);
        let seeked = state(&app, "hero").expect("seek keeps live state");
        assert_eq!(seeked.marker_fires, 0, "seek jump must not fire markers");
        assert_eq!(seeked.last_marker, None);
        assert_eq!(seeked.frame_index, Some(1), "160ms lands on frame 1");
        assert_eq!(
            rect(&app, entity),
            Some(Rect::new(16.0, 0.0, 32.0, 16.0)),
            "visible frame is walk frame 1 after seek"
        );
    }

    // AC3/clip change + diagnostic comparison: SetClip switches
    // the visible frame to the new clip from frame 0, and the
    // sprite diagnostic snapshot is byte-identical before/after
    // (the shared missing atlas still resolves once, through
    // preview_texture_resolution, under both clips).
    #[test]
    fn set_clip_switches_frame_without_changing_diagnostics() {
        let (mut app, entity) = test_app("missing.png");
        queue(
            &mut app,
            AnimRequest::Start {
                entity: "hero".to_string(),
            },
        );
        frame(&mut app, 10);
        assert_eq!(
            rect(&app, entity),
            Some(Rect::new(0.0, 0.0, 16.0, 16.0)),
            "walk frame 0 visible"
        );
        let before = app
            .world()
            .resource::<SpriteDiagnostics>()
            .image_diagnostics();
        assert_eq!(before.len(), 1, "one missing-atlas diagnostic: {before:?}");
        assert_eq!(before[0].asset, "missing.png");

        queue(
            &mut app,
            AnimRequest::SetClip {
                entity: "hero".to_string(),
                clip_name: "run".to_string(),
            },
        );
        frame(&mut app, 10);
        let switched = state(&app, "hero").expect("set-clip state");
        assert_eq!(switched.clip_name, "run");
        assert!(switched.intent_clip, "SetClip marks intent ownership");
        assert_eq!(
            rect(&app, entity),
            Some(Rect::new(32.0, 16.0, 48.0, 32.0)),
            "run frame 0 visible after clip change"
        );
        let after = app
            .world()
            .resource::<SpriteDiagnostics>()
            .image_diagnostics();
        assert_eq!(
            after, before,
            "diagnostic snapshot unchanged by clip change"
        );
    }

    // AC3/poster & rebuild-facing path: reproduction drops the
    // state on Stop; the visual owner then posters frame 0 for an
    // auto-play binding (never the whole sheet, never frame 1).
    #[test]
    fn stop_returns_auto_play_binding_to_poster_frame() {
        let (mut app, entity) = test_app("");
        queue(
            &mut app,
            AnimRequest::Start {
                entity: "hero".to_string(),
            },
        );
        frame(&mut app, 150);
        assert_eq!(
            rect(&app, entity),
            Some(Rect::new(16.0, 0.0, 32.0, 16.0)),
            "walk frame 1 while playing"
        );

        queue(
            &mut app,
            AnimRequest::Stop {
                entity: "hero".to_string(),
            },
        );
        frame(&mut app, 10);
        assert!(state(&app, "hero").is_none(), "stop drops live state");
        assert_eq!(
            rect(&app, entity),
            Some(Rect::new(0.0, 0.0, 16.0, 16.0)),
            "auto-play binding falls back to the frame-0 poster"
        );
    }

    // AC1 owner unit: the stale-binding rebind (reproduction)
    // rewrites a binding-derived state but never an intent-clip
    // state, and preserves the clock either way.
    #[test]
    fn stale_rebind_skips_intent_clip_states() {
        let binding = AnimationBinding {
            clip_name: "walk".to_string(),
            auto_play: true,
            authored_asset: String::new(),
            authored_image: Handle::default(),
            authored_color: Color::WHITE,
            authored_custom_size: None,
            clips: vec![walk_clip(""), run_clip("")],
        };
        let mut playback = AnimationPlayback::default();
        let mut pending = vec![
            AnimRequest::SetClip {
                entity: "hero".to_string(),
                clip_name: "run".to_string(),
            },
            AnimRequest::Start {
                entity: "other".to_string(),
            },
        ];
        apply_entity_intents(&mut playback, &mut pending, "hero", &binding);
        apply_entity_intents(&mut playback, &mut pending, "other", &binding);
        assert!(pending.is_empty(), "both intents drained by their owners");

        rebind_stale_state(&mut playback, "hero", &binding);
        let intent = playback.states.get("hero").expect("intent state");
        assert_eq!(intent.clip_name, "run", "intent clip is rebind-exempt");

        let mut rebound = binding.clone();
        rebound.clip_name = "run".to_string();
        rebind_stale_state(&mut playback, "other", &rebound);
        let plain = playback.states.get("other").expect("binding state");
        assert_eq!(plain.clip_name, "run", "stale binding state rebinds");
        assert!(!plain.intent_clip);
        assert_eq!(plain.elapsed_ms, 0.0, "clock preserved across rebind");
    }
}
