//! Native procedural-audio generator (TASK-226, C20) over the
//! C09 generator registry.
//!
//! The shipped `kits/generators/audio-synth/` manifest
//! (`gen.audio.synth`, dispatch key `audio_synth`) runs the pure
//! model synthesizer ([`editor_model::audio_synth`]) and returns
//! the canonical PCM16 mono WAV as the candidate bytes — the
//! exact bytes Bevy Audio consumes as an `AudioSource`, so the
//! exported format is reproducible *and* consumable with no
//! conversion. Publication is C02's atomic path via
//! `execute_and_publish` (unchanged from C09) — this module adds
//! no registry, tracker or runtime, and generation writes
//! nothing. Loop points and event markers travel in the
//! model's [`AudioMetadata`](editor_model::audio_synth::AudioMetadata)
//! (SDK-side via [`render_audio_sound`]); the WAV stays
//! canonical (no private chunks) for external consumers.
//!
//! Parameter flow: the manifest schema bounds every present
//! field (`InvalidParameter` before execution); the model
//! re-validates cross-field rules (envelope fit, Nyquist,
//! loop/marker bounds, ceiling `< 1`), surfaced here as
//! [`GeneratorError::GeneratorFailed`]. Schema defaults are
//! deliberately declared only for `preset`: absent fields mean
//! "the preset's (or the model default's) value", applied by
//! the overlay parse below — so omitted and explicit-equal
//! fields render identical bytes on both the registry path and
//! direct SDK calls. The mandatory C09 seed drives the noise
//! stream; the manifest declares `seed_sensitive: true` (the
//! noise explosion preset differs per seed; pure tones do not).
//!
//! Class choice (declared): **native only**. The WAV is binary
//! and no JS sandbox twin is shipped for it in this slice, so no
//! JS twin can carry the candidate; the sandbox class is also
//! the wrong channel for an opaque binary artifact. Discovery
//! parity (SDK/MCP/CLI `generator-list`/`generator-describe`,
//! Code Mode allowlist) is inherited from C09; GUI/DSL/WebMCP
//! are NOT_RUN (declared — no audio panel in this slice; the
//! preview-consumption witness is the `editor-bevy` focal test,
//! and audible playback in headless runs is NOT_RUN).

use std::sync::Arc;

use editor_model::audio_synth::{
    AUDIO_NATIVE_ENTRY, AudioMarker, AudioPreset, AudioSynthParams, GeneratedSound, LoopSpec,
    Waveform, render_audio,
};
use serde_json::Value;

use super::{
    CancellationToken, GeneratorError, GeneratorInput, GeneratorRegistry, NativeGenerator,
};

fn param_f64_or(params: &Value, key: &str, fallback: f32) -> f32 {
    params
        .get(key)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .map(|v| v as f32)
        .unwrap_or(fallback)
}

fn param_u32_or(params: &Value, key: &str, fallback: u32) -> u32 {
    match params.get(key).and_then(Value::as_i64) {
        Some(v) if v >= 0 => v as u32,
        _ => fallback,
    }
}

fn param_bool_or(params: &Value, key: &str, fallback: bool) -> bool {
    params.get(key).and_then(Value::as_bool).unwrap_or(fallback)
}

fn waveform_by_slug(slug: &str, fallback: Waveform) -> Waveform {
    match slug {
        "sine" => Waveform::Sine,
        "square" => Waveform::Square,
        "triangle" => Waveform::Triangle,
        "sawtooth" => Waveform::Sawtooth,
        "noise" => Waveform::Noise,
        _ => fallback,
    }
}

/// Effective synth parameters for a generator parameter object:
/// the `preset` selection (`"custom"`/absent = model default)
/// overlaid with every present field. Cross-field validation
/// is the model's ([`AudioSynthParams::validate`]); `seed` is
/// the mandatory C09 input seed.
pub fn parse_audio_synth_params(seed: u64, parameters: &Value) -> AudioSynthParams {
    let preset_slug = parameters
        .get("preset")
        .and_then(Value::as_str)
        .unwrap_or("custom");
    let mut params = match AudioPreset::by_slug(preset_slug) {
        Some(preset) => preset.params(),
        None => AudioSynthParams::default(),
    };
    params.seed = Some(seed);
    if let Some(w) = parameters.get("waveform").and_then(Value::as_str) {
        params.waveform = waveform_by_slug(w, params.waveform);
    }
    params.base_frequency_hz =
        param_f64_or(parameters, "base_frequency_hz", params.base_frequency_hz);
    params.end_frequency_hz = param_f64_or(parameters, "end_frequency_hz", params.end_frequency_hz);
    params.sweep_ms = param_u32_or(parameters, "sweep_ms", params.sweep_ms);
    params.duration_ms = param_u32_or(parameters, "duration_ms", params.duration_ms);
    params.sample_rate_hz = param_u32_or(parameters, "sample_rate_hz", params.sample_rate_hz);
    params.attack_ms = param_u32_or(parameters, "attack_ms", params.attack_ms);
    params.decay_ms = param_u32_or(parameters, "decay_ms", params.decay_ms);
    params.sustain_level = param_f64_or(parameters, "sustain_level", params.sustain_level);
    params.release_ms = param_u32_or(parameters, "release_ms", params.release_ms);
    params.master_volume = param_f64_or(parameters, "master_volume", params.master_volume);
    params.peak_ceiling = param_f64_or(parameters, "peak_ceiling", params.peak_ceiling);
    params.square_duty = param_f64_or(parameters, "square_duty", params.square_duty);
    params.noise_mix = param_f64_or(parameters, "noise_mix", params.noise_mix);
    if parameters.get("lowpass_cutoff_hz").is_some() {
        let cutoff = param_f64_or(parameters, "lowpass_cutoff_hz", 0.0);
        params.lowpass_cutoff_hz = if cutoff == 0.0 { None } else { Some(cutoff) };
    }
    if param_bool_or(parameters, "loop_enabled", params.loop_spec.is_some()) {
        params.loop_spec = Some(LoopSpec {
            start_ms: param_u32_or(
                parameters,
                "loop_start_ms",
                params.loop_spec.map_or(0, |l| l.start_ms),
            ),
            end_ms: param_u32_or(
                parameters,
                "loop_end_ms",
                params.loop_spec.map_or(0, |l| l.end_ms),
            ),
        });
    } else {
        params.loop_spec = None;
    }
    params.loop_snap = param_bool_or(parameters, "loop_snap", params.loop_snap);
    if let Some(markers) = parameters.get("markers").and_then(Value::as_array) {
        params.markers = markers
            .iter()
            .map(|m| AudioMarker {
                name: m
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                at_ms: m.get("at_ms").and_then(Value::as_u64).unwrap_or(0) as u32,
            })
            .collect();
    }
    params
}

/// SDK-side full render (WAV bytes + metadata) for a generator
/// parameter object — the form loop/marker consumers need.
/// Execution through the registry returns only the WAV bytes
/// (see module docs); this helper runs the same parse + model
/// render without the registry.
pub fn render_audio_sound(seed: u64, parameters: &Value) -> Result<GeneratedSound, GeneratorError> {
    let params = parse_audio_synth_params(seed, parameters);
    render_audio(&params).map_err(|e| GeneratorError::GeneratorFailed(format!("audio synth: {e}")))
}

/// The native implementor behind the `audio_synth` key.
#[derive(Debug, Clone, Copy, Default)]
pub struct AudioSynthGenerator;

impl NativeGenerator for AudioSynthGenerator {
    fn generate(
        &self,
        input: &GeneratorInput,
        token: &CancellationToken,
    ) -> Result<Vec<u8>, GeneratorError> {
        token.check(&input.generator_id)?;
        let params = parse_audio_synth_params(input.seed, &input.parameters);
        let sound = render_audio(&params)
            .map_err(|e| GeneratorError::GeneratorFailed(format!("audio synth: {e}")))?;
        token.check(&input.generator_id)?;
        Ok(sound.wav_bytes)
    }
}

/// Register the audio-synth implementor by dispatch key.
/// Called by [`GeneratorRegistry::with_builtins`]; installing a
/// `gen.audio.synth` manifest without this registration is
/// rejected at install time by the C09 native-entry gate.
pub fn register_audio_synth_generator(registry: &mut GeneratorRegistry) {
    registry.register_native(AUDIO_NATIVE_ENTRY, Arc::new(AudioSynthGenerator));
}
