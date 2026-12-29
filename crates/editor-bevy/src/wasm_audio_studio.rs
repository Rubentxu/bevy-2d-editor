//! WASM bridge for the Sound Studio (TASK-776).
//!
//! Thin adapter over the pure `editor_model::audio_synth` Sound Studio
//! session: every render, WAV fingerprint, preview transport transition and
//! test-pickup event decision lives in the model. React only captures intent
//! (preset/seed/envelope fields, play/stop/tick/restart clicks) and, when the
//! host reports an output device, dispatches the rendered WAV through the
//! browser audio adapter. Nothing in this bridge claims that synthesis is
//! audible: `listening_verified` is always false and an absent output device
//! is the typed `device_absent` limit from the model.
//!
//! The session is process-local WASM state (one studio session per editor
//! instance). `audio_studio_restart` opens a new epoch without discarding the
//! recipe or the emission trace.

use std::sync::{Mutex, MutexGuard, OnceLock};

use base64::Engine as _;
use editor_model::audio_synth::{
    AudioPreset, AudioOutputStatus, LISTENING_STATUS, SoundRecipe, SoundStudioSession,
};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

static AUDIO_STUDIO_SESSION: OnceLock<Mutex<SoundStudioSession>> = OnceLock::new();

fn session() -> MutexGuard<'static, SoundStudioSession> {
    AUDIO_STUDIO_SESSION
        .get_or_init(|| {
            Mutex::new(SoundStudioSession::new(SoundRecipe::default_pickup()))
        })
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn encode_wav_b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn err_response(error: impl std::fmt::Display, session: &SoundStudioSession) -> String {
    json!({
        "ok": false,
        "error": { "code": "invalid_input", "message": error.to_string() },
        "state": state_json(session),
    })
    .to_string()
}

fn state_json(session: &SoundStudioSession) -> Value {
    let output = session.output();
    let report = session
        .export()
        .ok()
        .map(|export| serde_json::to_value(&export.summary).unwrap_or(Value::Null));
    json!({
        "recipe": session.recipe(),
        "presets": AudioPreset::ALL.iter().map(AudioPreset::slug).collect::<Vec<_>>(),
        "output": output,
        "output_limit": output.limit(),
        "tick": session.tick(),
        "epoch": session.epoch(),
        "preview": session.preview(),
        "emissions": session.emissions(),
        "emission_count": session.emissions().len(),
        "report": report,
        "listening": {
            "verified": false,
            "status": LISTENING_STATUS,
        },
    })
}

fn ok_state(session: &SoundStudioSession) -> String {
    json!({ "ok": true, "state": state_json(session) }).to_string()
}

/// Current Sound Studio state (recipe, presets, tick/epoch, preview,
/// emissions, WAV report and listening limit).
#[wasm_bindgen]
pub fn audio_studio_get() -> String {
    let guard = session();
    ok_state(&guard)
}

/// Select a preset (keeps the seed, resets envelope to the preset's
/// envelope, stops preview). Unknown presets are a loud error leaving the
/// recipe untouched.
#[wasm_bindgen]
pub fn audio_studio_set_preset(preset: &str) -> String {
    let mut guard = session();
    match guard.select_preset(preset) {
        Ok(()) => ok_state(&guard),
        Err(error) => err_response(error, &guard),
    }
}

/// Change the recipe seed.
#[wasm_bindgen]
pub fn audio_studio_set_seed(seed: u64) -> String {
    let mut guard = session();
    guard.set_seed(seed);
    ok_state(&guard)
}

/// Edit the ADSR envelope; invalid envelope/duration combinations are a
/// loud typed error and leave the session untouched.
#[wasm_bindgen]
pub fn audio_studio_set_envelope(
    attack_ms: u32,
    decay_ms: u32,
    sustain_level: f32,
    release_ms: u32,
) -> String {
    let mut guard = session();
    match guard.set_envelope(attack_ms, decay_ms, sustain_level, release_ms) {
        Ok(()) => ok_state(&guard),
        Err(error) => err_response(error, &guard),
    }
}

/// Report whether the host has an output device (probe owned by the host
/// adapter). Absent stops any in-flight preview and surfaces the limit.
#[wasm_bindgen]
pub fn audio_studio_set_output(device_available: bool) -> String {
    let mut guard = session();
    guard.set_output(AudioOutputStatus::from_host(device_available));
    ok_state(&guard)
}

/// Play (or attempt to play) the current recipe. With a host device the
/// session enters `playing` and the response carries the canonical WAV bytes
/// (`wav_base64`) for the host adapter to dispatch; with no device the
/// outcome is the typed `device_absent` limit and preview stays stopped.
#[wasm_bindgen]
pub fn audio_studio_play(device_available: bool) -> String {
    let mut guard = session();
    guard.set_output(AudioOutputStatus::from_host(device_available));
    match guard.play() {
        Ok(outcome) => {
            let mut payload = json!({
                "ok": true,
                "outcome": outcome,
                "state": state_json(&guard),
            });
            if outcome.status == editor_model::audio_synth::PreviewStatus::Playing {
                match guard.export() {
                    Ok(export) => {
                        payload["wav_base64"] = json!(encode_wav_b64(&export.wav_bytes));
                    }
                    Err(error) => {
                        payload["ok"] = json!(false);
                        payload["error"] = json!({
                            "code": "invalid_input",
                            "message": error.to_string(),
                        });
                    }
                }
            }
            payload.to_string()
        }
        Err(error) => err_response(error, &guard),
    }
}

/// Stop the preview sample.
#[wasm_bindgen]
pub fn audio_studio_stop() -> String {
    let mut guard = session();
    let outcome = guard.stop();
    json!({
        "ok": true,
        "outcome": outcome,
        "state": state_json(&guard),
    })
    .to_string()
}

/// Advance the session tick by one (event timeline).
#[wasm_bindgen]
pub fn audio_studio_tick() -> String {
    let mut guard = session();
    let tick = guard.advance_tick();
    let mut payload = json!({ "ok": true, "state": state_json(&guard) });
    payload["tick"] = json!(tick);
    payload.to_string()
}

/// Fire the test-pickup event at the current tick. One emission per event id
/// and epoch: repeats are reported as `duplicate_ignored` and record nothing.
/// The host's output availability decides `audible` (never a listening claim).
#[wasm_bindgen]
pub fn audio_studio_test_pickup(device_available: bool, event_id: &str) -> String {
    let mut guard = session();
    guard.set_output(AudioOutputStatus::from_host(device_available));
    match guard.test_pickup(event_id) {
        Ok(outcome) => json!({
            "ok": true,
            "outcome": outcome,
            "state": state_json(&guard),
        })
        .to_string(),
        Err(error) => err_response(error, &guard),
    }
}

/// Restart the session run: new epoch, tick zero, preview stopped. The
/// recipe and emission trace are preserved; the test pickup emits once again
/// in the new epoch.
#[wasm_bindgen]
pub fn audio_studio_restart() -> String {
    let mut guard = session();
    let outcome = guard.restart();
    json!({
        "ok": true,
        "outcome": outcome,
        "state": state_json(&guard),
    })
    .to_string()
}

/// Export the current recipe as canonical WAV bytes (base64) plus the parsed
/// channels/rate/sample-count/fingerprint summary.
#[wasm_bindgen]
pub fn audio_studio_export() -> String {
    let guard = session();
    match guard.export() {
        Ok(export) => json!({
            "ok": true,
            "summary": export.summary,
            "wav_base64": encode_wav_b64(&export.wav_bytes),
            "state": state_json(&guard),
        })
        .to_string(),
        Err(error) => err_response(error, &guard),
    }
}
