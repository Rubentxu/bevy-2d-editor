//! Procedural audio synthesis (TASK-226, composable-studio C20):
//! a Bfxr-style, seed-deterministic sound-effect synthesizer as a
//! pure function — typed parameters + mandatory seed ⇒ canonical
//! PCM16 mono WAV bytes, byte-identical across runs.
//!
//! An independent functional reimplementation in the Bfxr spirit
//! (oscillators, ADSR volume envelope, pitch sweep, one-pole
//! lowpass filter, seeded noise, presets): no third-party code,
//! parameters and presets are this crate's own. No parallel
//! tracker/runtime/player is created — playback stays Bevy
//! Audio's job ([`AudioSource`](https://docs.rs/bevy_audio)
//! consumes the exported WAV); this module only renders bytes
//! and metadata.
//!
//! Rendering pipeline (declared, fixed order):
//! oscillator (sine/square/triangle/sawtooth) phase-accumulated
//! from the pitch envelope, optionally mixed with seeded white
//! noise ([`SplitMix64`]-style PRNG, same family as C09/C13),
//! one-pole lowpass when a cutoff is set, ADSR volume envelope,
//! master volume, then **peak normalization to the declared
//! ceiling** (`< 1.0`, default [`DEFAULT_PEAK_CEILING`]) and
//! PCM16 quantization. Normalization bounds every sample by
//! the ceiling, so no sample can saturate even at extreme
//! parameters (volume maximum, square peaks).
//!
//! Determinism: all math is IEEE `f64`/`f32` `+ - * /` plus a
//! fixed polynomial sine (no transcendentals, whose last-ulp
//! results vary by libm), so identical seed + parameters yield
//! identical WAV bytes. The seed drives the noise stream only:
//! a pure tone renders identically for every seed (declared),
//! noise/mixed renders differ per seed.
//!
//! Loops and event markers share the audio's own sample
//! timeline: loop points and markers are declared in
//! milliseconds and exported converted to sample indexes of
//! the rendered buffer (see [`AudioMetadata`]). With
//! `loop_snap`, a constant-pitch, noise-free loop is rendered
//! at the frequency snapped to a whole number of cycles over
//! the loop region, so the waveform phase at the loop end
//! coincides with the loop start (declared continuity; the
//! snapped frequency is exported in the metadata).
//!
//! Import subset (declared): canonical RIFF/WAVE, PCM format
//! 1, 16-bit, mono. Anything outside that subset (stereo,
//! 8-bit, float, non-WAV, truncated) is a typed
//! [`AudioSynthError`], never a partial import. Imported
//! sounds expose duration/channels/peak reanalysis and can be
//! re-exported normalized at any ceiling.
//!
//! Registration as the C09 native generator `gen.audio.synth`
//! lives in `editor-application`; GUI panel and DSL/WebMCP
//! surfaces are NOT_RUN (declared, see the application module).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// C09 native generator id for the procedural audio synth.
pub const AUDIO_GENERATOR_ID: &str = "gen.audio.synth";
/// C09 native dispatch key for the procedural audio synth.
pub const AUDIO_NATIVE_ENTRY: &str = "audio_synth";

/// Default peak ceiling for normalization (declared `< 1.0`).
pub const DEFAULT_PEAK_CEILING: f32 = 0.89;
/// Minimum synth duration in milliseconds.
pub const MIN_DURATION_MS: u32 = 10;
/// Maximum synth duration in milliseconds. Together with
/// [`MAX_SAMPLE_RATE_HZ`] this keeps the mono PCM16 WAV under
/// the C09 native candidate cap of 1 MiB.
pub const MAX_DURATION_MS: u32 = 10_000;
/// Minimum supported sample rate in Hz.
pub const MIN_SAMPLE_RATE_HZ: u32 = 8_000;
/// Maximum supported sample rate in Hz.
pub const MAX_SAMPLE_RATE_HZ: u32 = 44_100;
/// Minimum oscillator frequency in Hz.
pub const MIN_FREQUENCY_HZ: f32 = 10.0;
/// Maximum oscillator frequency in Hz (Nyquist also applies).
pub const MAX_FREQUENCY_HZ: f32 = 12_000.0;
/// Maximum master volume multiplier.
pub const MAX_MASTER_VOLUME: f32 = 4.0;
/// Maximum number of event markers per sound.
pub const MAX_MARKERS: usize = 64;
/// Maximum marker name length in characters.
pub const MAX_MARKER_NAME_CHARS: usize = 64;
/// Default preset of the Sound Studio session (the pickup chime).
pub const DEFAULT_STUDIO_PRESET: &str = "coin";
/// Default seed of the Sound Studio session (TASK-569 campaign pickup seed).
pub const DEFAULT_STUDIO_SEED: u64 = 5692;
/// Fixed event id of the studio's test pickup.
pub const TEST_PICKUP_EVENT_ID: &str = "pickup_test";
/// Declared listening status: synthesis to WAV is never hearing it.
pub const LISTENING_STATUS: &str = "NOT_RUN audible: synthesis to WAV is not physical playback";
/// Typed limit when no physical output device backs the preview.
pub const DEVICE_ABSENT_LIMIT: &str =
    "device_absent: no physical output device; listening NOT_RUN";

/// Errors from audio parameter validation, rendering and WAV
/// import. Every variant is loud: rejected input renders and
/// imports nothing.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum AudioSynthError {
    /// The seed is mandatory (C09 seed contract): `None` never
    /// falls back to a clock or a fixed default.
    #[error("audio synth seed is required")]
    MissingSeed,
    /// Preset slug is not one of [AudioPreset::ALL].
    #[error("unknown audio preset '{0}'")]
    UnknownPreset(String),
    /// Duration outside [`MIN_DURATION_MS`]..=[`MAX_DURATION_MS`].
    #[error("invalid audio duration {0} ms (must be {MIN_DURATION_MS}..={MAX_DURATION_MS})")]
    InvalidDuration(u32),
    /// Sample rate outside [`MIN_SAMPLE_RATE_HZ`]..=[`MAX_SAMPLE_RATE_HZ`].
    #[error(
        "invalid audio sample rate {0} Hz (must be {MIN_SAMPLE_RATE_HZ}..={MAX_SAMPLE_RATE_HZ})"
    )]
    InvalidSampleRate(u32),
    /// A frequency is non-finite, outside the declared range,
    /// or at/above Nyquist for the sample rate.
    #[error("invalid audio frequency for {field}: {value} Hz")]
    InvalidFrequency {
        /// Which frequency (`base_frequency_hz`,
        /// `end_frequency_hz`, `lowpass_cutoff_hz`).
        field: &'static str,
        /// Offending value.
        value: f32,
    },
    /// The pitch sweep is longer than the sound itself.
    #[error("invalid audio sweep {sweep_ms} ms (must be <= duration {duration_ms} ms)")]
    InvalidSweep {
        /// Declared sweep duration.
        sweep_ms: u32,
        /// Sound duration.
        duration_ms: u32,
    },
    /// attack + decay + release exceeds the duration, so the
    /// release could never complete inside the sound.
    #[error(
        "invalid audio envelope: attack {attack_ms} + decay {decay_ms} + release {release_ms} ms exceeds duration {duration_ms} ms"
    )]
    InvalidEnvelopeTimes {
        /// Attack time.
        attack_ms: u32,
        /// Decay time.
        decay_ms: u32,
        /// Release time.
        release_ms: u32,
        /// Sound duration.
        duration_ms: u32,
    },
    /// Sustain level outside `0.0..=1.0` (or non-finite).
    #[error("invalid audio sustain level {0} (must be finite, 0.0..=1.0)")]
    InvalidSustain(f32),
    /// Master volume outside `0.0..=MAX_MASTER_VOLUME`.
    #[error("invalid audio master volume {0} (must be finite, 0.0..={MAX_MASTER_VOLUME})")]
    InvalidVolume(f32),
    /// Peak ceiling not finite or not strictly inside `(0, 1)`:
    /// a ceiling of 1.0 could saturate the PCM16 range.
    #[error("invalid audio peak ceiling {0} (must be finite, strictly inside (0, 1))")]
    InvalidCeiling(f32),
    /// Square duty cycle outside `(0, 1)` (or non-finite).
    #[error("invalid audio square duty {0} (must be finite, strictly inside (0, 1))")]
    InvalidDuty(f32),
    /// Noise mix outside `0.0..=1.0` (or non-finite).
    #[error("invalid audio noise mix {0} (must be finite, 0.0..=1.0)")]
    InvalidNoiseMix(f32),
    /// Loop points invalid: end not after start, or beyond
    /// the sound duration.
    #[error("invalid audio loop {start_ms}..{end_ms} ms for duration {duration_ms} ms")]
    InvalidLoop {
        /// Loop start in milliseconds.
        start_ms: u32,
        /// Loop end in milliseconds.
        end_ms: u32,
        /// Sound duration.
        duration_ms: u32,
    },
    /// `loop_snap` was requested but the sound cannot be
    /// phase-snapped: snapping requires a declared loop,
    /// constant pitch (no sweep), no noise waveform and a
    /// zero noise mix.
    #[error("audio loop_snap requires a declared loop with constant pitch and no noise")]
    LoopSnapUnsupported,
    /// A marker is malformed (empty/over-long name, at or
    /// beyond the duration, or too many markers).
    #[error("invalid audio marker: {0}")]
    InvalidMarker(String),
    /// Import bytes are not a RIFF/WAVE file.
    #[error("imported audio is not a WAV file")]
    NotAWav,
    /// Import bytes end before a declared chunk/sample.
    #[error("imported WAV is truncated: {0}")]
    Truncated(&'static str),
    /// Imported WAV uses a non-PCM audio format tag.
    #[error("unsupported WAV audio format {0} (only PCM format 1 is accepted)")]
    UnsupportedAudioFormat(u16),
    /// Imported WAV is not 16-bit per sample.
    #[error("unsupported WAV bits per sample {0} (only 16-bit PCM is accepted)")]
    UnsupportedBitsPerSample(u16),
    /// Imported WAV is not mono.
    #[error("unsupported WAV channels {0} (only mono is accepted)")]
    UnsupportedChannels(u16),
    /// Imported WAV has no usable `fmt `/`data` chunk, or a
    /// data size that is not a whole number of samples.
    #[error("malformed WAV: {0}")]
    Malformed(&'static str),
}

/// Oscillator waveform of [`AudioSynthParams`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Waveform {
    /// `sin(phase)` via the crate polynomial sine.
    Sine,
    /// `+1` below the duty fraction of each cycle, `-1` above.
    Square,
    /// Piecewise-linear triangle starting at `-1` on phase 0.
    Triangle,
    /// Rising sawtooth from `-1` on phase 0 to `+1` at the wrap.
    Sawtooth,
    /// Seeded white noise only (frequency fields are still
    /// validated; the seed drives every sample).
    Noise,
}

impl Waveform {
    /// Stable lowercase slug (serde name / preset contracts).
    pub fn slug(&self) -> &'static str {
        match self {
            Self::Sine => "sine",
            Self::Square => "square",
            Self::Triangle => "triangle",
            Self::Sawtooth => "sawtooth",
            Self::Noise => "noise",
        }
    }

    /// Oscillator value at `phase` cycles (fractional part is
    /// the position inside the current cycle). `duty` only
    /// applies to [`Waveform::Square`]. Noise has no oscillator
    /// value and yields `0.0` here (the noise stream is mixed
    /// in rendering, where the seed lives).
    pub fn sample_at(&self, phase_cycles: f64, duty: f32) -> f64 {
        let p = phase_cycles.fract();
        let p = if p < 0.0 { p + 1.0 } else { p };
        match self {
            Self::Sine => synth_sin(p * std::f64::consts::TAU),
            Self::Square => {
                if (p as f32) < duty {
                    1.0
                } else {
                    -1.0
                }
            }
            Self::Triangle => {
                if p < 0.5 {
                    4.0 * p - 1.0
                } else {
                    3.0 - 4.0 * p
                }
            }
            Self::Sawtooth => 2.0 * p - 1.0,
            Self::Noise => 0.0,
        }
    }
}

/// Deterministic sine: quadrant reduction + Taylor series in
/// pure `f64` arithmetic (no libm transcendentals), accurate
/// to ~1e-9 over the reduced range.
fn synth_sin(x: f64) -> f64 {
    let half_pi = std::f64::consts::FRAC_PI_2;
    let k = (x / half_pi).round();
    let r = x - k * half_pi;
    let r2 = r * r;
    // sin(r) = r - r^3/3! + r^5/5! - ... (to r^11)
    let mut s = r;
    let mut term = r;
    let mut n = 1.0f64;
    for _ in 0..5 {
        term *= -r2 / ((n + 1.0) * (n + 2.0));
        s += term;
        n += 2.0;
    }
    // cos(r) = 1 - r^2/2! + r^4/4! - ... (to r^10)
    let mut c = 1.0f64;
    let mut cterm = 1.0f64;
    let mut m = 0.0f64;
    for _ in 0..5 {
        cterm *= -r2 / ((m + 1.0) * (m + 2.0));
        c += cterm;
        m += 2.0;
    }
    match (k as i64).rem_euclid(4) {
        0 => s,
        1 => c,
        2 => -s,
        _ => -c,
    }
}

/// SplitMix64 stream for the noise draws (same mixer family
/// as C09/C13). Draw order is declared: exactly one draw per
/// rendered sample, in sample order, whenever noise is used
/// (noise waveform or a nonzero noise mix).
struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed ^ 0xA0D1_0C0Du64.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Next noise sample in `[-1, 1)`.
    fn next_sample(&mut self) -> f64 {
        let v = (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
        v * 2.0 - 1.0
    }
}

/// Loop region declared in milliseconds (the sound's own
/// timeline; exported converted to sample indexes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoopSpec {
    /// Loop start in milliseconds (`< end_ms`, `< duration`).
    pub start_ms: u32,
    /// Loop end in milliseconds (`<= duration`).
    pub end_ms: u32,
}

/// A named event marker on the sound's timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioMarker {
    /// Marker name (non-empty, <= [`MAX_MARKER_NAME_CHARS`]).
    pub name: String,
    /// Marker position in milliseconds (`< duration`).
    pub at_ms: u32,
}

/// Typed synthesis parameters: `seed + params ⇒ WAV bytes`.
///
/// The seed is explicit (`Option` so a missing seed is a typed
/// error, never a silent default — the C09 contract). Ranges
/// are enforced by [`AudioSynthParams::validate`], called by
/// [`render_audio`]: durations, frequencies (including the
/// Nyquist bound for the declared rate), envelope times,
/// levels, ceiling, duty, noise mix, loop points and markers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioSynthParams {
    /// Mandatory generation seed, driving the noise stream.
    pub seed: Option<u64>,
    /// Oscillator waveform.
    pub waveform: Waveform,
    /// Pitch at `t = 0` in Hz.
    pub base_frequency_hz: f32,
    /// Pitch reached at the end of the sweep in Hz. With
    /// `sweep_ms == 0` the pitch is constantly
    /// `base_frequency_hz` and this field is only validated.
    pub end_frequency_hz: f32,
    /// Pitch-sweep duration in ms (`0` = constant pitch);
    /// the sweep is **linear in Hz** (declared), then the
    /// pitch holds at `end_frequency_hz`.
    pub sweep_ms: u32,
    /// Total duration in milliseconds.
    pub duration_ms: u32,
    /// Sample rate in Hz.
    pub sample_rate_hz: u32,
    /// ADSR attack time in ms (gain ramps `0 → 1`).
    pub attack_ms: u32,
    /// ADSR decay time in ms (gain falls `1 → sustain`).
    pub decay_ms: u32,
    /// ADSR sustain level (`0.0..=1.0`).
    pub sustain_level: f32,
    /// ADSR release time in ms (final segment of the sound,
    /// gain falls `sustain → 0`). attack+decay+release must
    /// fit inside `duration_ms`.
    pub release_ms: u32,
    /// Master volume multiplier, applied before peak
    /// normalization (`0.0..=MAX_MASTER_VOLUME`).
    pub master_volume: f32,
    /// Peak-normalization ceiling, strictly inside `(0, 1)`.
    pub peak_ceiling: f32,
    /// Square-wave duty fraction, strictly inside `(0, 1)`.
    pub square_duty: f32,
    /// White-noise mix (`0.0..=1.0`): `0` is a pure tone,
    /// `1` is pure seeded noise mixed over a silent
    /// oscillator contribution. Ignored for
    /// [`Waveform::Noise`] (already pure noise).
    pub noise_mix: f32,
    /// One-pole lowpass cutoff in Hz; `None` disables the
    /// filter. Declared coefficient:
    /// `alpha = wc / (wc + fs)` with `wc = 2π·cutoff`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lowpass_cutoff_hz: Option<f32>,
    /// Declared loop region, if any (exported in metadata).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_spec: Option<LoopSpec>,
    /// When true (requires a loop, constant pitch and no
    /// noise), render at the frequency snapped to a whole
    /// number of cycles over the loop region.
    #[serde(default)]
    pub loop_snap: bool,
    /// Event markers on the sound's timeline.
    #[serde(default)]
    pub markers: Vec<AudioMarker>,
}

impl Default for AudioSynthParams {
    fn default() -> Self {
        Self {
            seed: None,
            waveform: Waveform::Sine,
            base_frequency_hz: 440.0,
            end_frequency_hz: 440.0,
            sweep_ms: 0,
            duration_ms: 500,
            sample_rate_hz: 22_050,
            attack_ms: 5,
            decay_ms: 20,
            sustain_level: 0.8,
            release_ms: 50,
            master_volume: 1.0,
            peak_ceiling: DEFAULT_PEAK_CEILING,
            square_duty: 0.5,
            noise_mix: 0.0,
            lowpass_cutoff_hz: None,
            loop_spec: None,
            loop_snap: false,
            markers: Vec::new(),
        }
    }
}

fn frequency_ok(value: f32, sample_rate_hz: u32) -> bool {
    value.is_finite()
        && (MIN_FREQUENCY_HZ..=MAX_FREQUENCY_HZ).contains(&value)
        && value * 2.0 < sample_rate_hz as f32
}

impl AudioSynthParams {
    /// Baseline tone params carrying `seed` (the model default
    /// with the mandatory seed filled).
    pub fn with_seed(seed: u64) -> Self {
        Self {
            seed: Some(seed),
            ..Self::default()
        }
    }

    /// Validate every field and cross-field rule. Loud and
    /// total: the first violated rule is the typed error.
    pub fn validate(&self) -> Result<(), AudioSynthError> {
        if !(MIN_DURATION_MS..=MAX_DURATION_MS).contains(&self.duration_ms) {
            return Err(AudioSynthError::InvalidDuration(self.duration_ms));
        }
        if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&self.sample_rate_hz) {
            return Err(AudioSynthError::InvalidSampleRate(self.sample_rate_hz));
        }
        if !frequency_ok(self.base_frequency_hz, self.sample_rate_hz) {
            return Err(AudioSynthError::InvalidFrequency {
                field: "base_frequency_hz",
                value: self.base_frequency_hz,
            });
        }
        if !frequency_ok(self.end_frequency_hz, self.sample_rate_hz) {
            return Err(AudioSynthError::InvalidFrequency {
                field: "end_frequency_hz",
                value: self.end_frequency_hz,
            });
        }
        if self.sweep_ms > self.duration_ms {
            return Err(AudioSynthError::InvalidSweep {
                sweep_ms: self.sweep_ms,
                duration_ms: self.duration_ms,
            });
        }
        let env_total = self
            .attack_ms
            .saturating_add(self.decay_ms)
            .saturating_add(self.release_ms);
        if env_total > self.duration_ms {
            return Err(AudioSynthError::InvalidEnvelopeTimes {
                attack_ms: self.attack_ms,
                decay_ms: self.decay_ms,
                release_ms: self.release_ms,
                duration_ms: self.duration_ms,
            });
        }
        if !self.sustain_level.is_finite() || !(0.0..=1.0).contains(&self.sustain_level) {
            return Err(AudioSynthError::InvalidSustain(self.sustain_level));
        }
        if !self.master_volume.is_finite()
            || !(0.0..=MAX_MASTER_VOLUME).contains(&self.master_volume)
        {
            return Err(AudioSynthError::InvalidVolume(self.master_volume));
        }
        if !self.peak_ceiling.is_finite() || self.peak_ceiling <= 0.0 || self.peak_ceiling >= 1.0 {
            return Err(AudioSynthError::InvalidCeiling(self.peak_ceiling));
        }
        if !self.square_duty.is_finite() || self.square_duty <= 0.0 || self.square_duty >= 1.0 {
            return Err(AudioSynthError::InvalidDuty(self.square_duty));
        }
        if !self.noise_mix.is_finite() || !(0.0..=1.0).contains(&self.noise_mix) {
            return Err(AudioSynthError::InvalidNoiseMix(self.noise_mix));
        }
        if let Some(cutoff) = self.lowpass_cutoff_hz {
            if !cutoff.is_finite()
                || cutoff < MIN_FREQUENCY_HZ
                || cutoff > MAX_FREQUENCY_HZ
                || cutoff * 2.0 >= self.sample_rate_hz as f32
            {
                return Err(AudioSynthError::InvalidFrequency {
                    field: "lowpass_cutoff_hz",
                    value: cutoff,
                });
            }
        }
        if let Some(loop_spec) = &self.loop_spec {
            if loop_spec.start_ms >= loop_spec.end_ms || loop_spec.end_ms > self.duration_ms {
                return Err(AudioSynthError::InvalidLoop {
                    start_ms: loop_spec.start_ms,
                    end_ms: loop_spec.end_ms,
                    duration_ms: self.duration_ms,
                });
            }
        }
        if self.loop_snap {
            let snappable = self.loop_spec.is_some()
                && (self.sweep_ms == 0 || self.base_frequency_hz == self.end_frequency_hz)
                && self.waveform != Waveform::Noise
                && self.noise_mix == 0.0;
            if !snappable {
                return Err(AudioSynthError::LoopSnapUnsupported);
            }
        }
        if self.markers.len() > MAX_MARKERS {
            return Err(AudioSynthError::InvalidMarker(format!(
                "{} markers exceed the cap of {MAX_MARKERS}",
                self.markers.len()
            )));
        }
        for marker in &self.markers {
            if marker.name.is_empty() || marker.name.chars().count() > MAX_MARKER_NAME_CHARS {
                return Err(AudioSynthError::InvalidMarker(format!(
                    "marker name '{}' is empty or longer than {MAX_MARKER_NAME_CHARS} chars",
                    marker.name
                )));
            }
            if marker.at_ms >= self.duration_ms {
                return Err(AudioSynthError::InvalidMarker(format!(
                    "marker '{}' at {} ms is not inside duration {} ms",
                    marker.name, marker.at_ms, self.duration_ms
                )));
            }
        }
        Ok(())
    }

    /// ADSR gain at `t_ms` on this parameter set's own
    /// timeline (declared segment semantics; `t_ms` is clamped
    /// to `[0, duration]`). Zero-length segments are skipped:
    /// attack 0 starts at gain 1, decay 0 lands on sustain,
    /// release 0 holds sustain to the end.
    pub fn envelope_gain_at(&self, t_ms: f64) -> f64 {
        envelope_gain(
            f64::from(self.attack_ms),
            f64::from(self.decay_ms),
            f64::from(self.sustain_level),
            f64::from(self.release_ms),
            f64::from(self.duration_ms),
            t_ms,
        )
    }

    /// Instantaneous pitch in Hz at `t_ms` (linear sweep,
    /// then hold). `sweep_ms == 0` is constant base pitch.
    pub fn frequency_at(&self, t_ms: f64) -> f64 {
        frequency_at(
            f64::from(self.base_frequency_hz),
            f64::from(self.end_frequency_hz),
            self.sweep_ms,
            t_ms,
        )
    }
}

/// ADSR gain with the semantics declared on
/// [`AudioSynthParams::envelope_gain_at`].
fn envelope_gain(
    attack: f64,
    decay: f64,
    sustain: f64,
    release: f64,
    duration: f64,
    t_ms: f64,
) -> f64 {
    let t = t_ms.clamp(0.0, duration);
    if attack > 0.0 && t < attack {
        return t / attack;
    }
    let after_attack = attack;
    if decay > 0.0 && t < after_attack + decay {
        let frac = (t - after_attack) / decay;
        return 1.0 - (1.0 - sustain) * frac;
    }
    let release_start = duration - release;
    if release > 0.0 && t >= release_start {
        let frac = (t - release_start) / release;
        return sustain * (1.0 - frac);
    }
    sustain
}

/// Linear-in-Hz pitch sweep with hold (declared).
fn frequency_at(base: f64, end: f64, sweep_ms: u32, t_ms: f64) -> f64 {
    if sweep_ms == 0 {
        return base;
    }
    let t = t_ms.max(0.0);
    let frac = (t / f64::from(sweep_ms)).min(1.0);
    base + (end - base) * frac
}

/// Milliseconds → sample index (rounded, declared).
fn ms_to_sample(ms: u32, sample_rate_hz: u32) -> u64 {
    (u64::from(ms) * u64::from(sample_rate_hz) + 500) / 1000
}

/// Built-in preset sounds (own parameter values, Bfxr-spirit).
/// Every preset is seed-reproducible: noise-bearing presets
/// differ per seed, pure-tone presets render identically for
/// every seed (the seed is still mandatory, per C09).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioPreset {
    /// Rising square blip for jumping.
    Jump,
    /// Bright two-sweep triangle pickup chime.
    Coin,
    /// Falling saw thud for impacts.
    Hit,
    /// Long filtered-noise burst for explosions.
    Explosion,
    /// Sustained 220 Hz sine, cycle-snapped full-buffer loop.
    LoopTone,
}

impl AudioPreset {
    /// All presets, in declaration order.
    pub const ALL: [Self; 5] = [
        Self::Jump,
        Self::Coin,
        Self::Hit,
        Self::Explosion,
        Self::LoopTone,
    ];

    /// Stable slug (generator `preset` parameter values).
    pub fn slug(&self) -> &'static str {
        match self {
            Self::Jump => "jump",
            Self::Coin => "coin",
            Self::Hit => "hit",
            Self::Explosion => "explosion",
            Self::LoopTone => "loop_tone",
        }
    }

    /// Preset by slug; `None` for unknown slugs (including
    /// `"custom"`, which means the caller's own parameters).
    pub fn by_slug(slug: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|p| p.slug() == slug)
    }

    /// The preset's own parameters (`seed: None`; the caller
    /// supplies the mandatory seed, e.g. [`AudioSynthParams::with_seed`]
    /// on the returned value or the C09 generator input).
    pub fn params(&self) -> AudioSynthParams {
        let base = AudioSynthParams::default();
        match self {
            Self::Jump => AudioSynthParams {
                waveform: Waveform::Square,
                base_frequency_hz: 280.0,
                end_frequency_hz: 640.0,
                sweep_ms: 150,
                duration_ms: 280,
                attack_ms: 2,
                decay_ms: 60,
                sustain_level: 0.55,
                release_ms: 100,
                ..base
            },
            Self::Coin => AudioSynthParams {
                waveform: Waveform::Triangle,
                base_frequency_hz: 988.0,
                end_frequency_hz: 1976.0,
                sweep_ms: 180,
                duration_ms: 320,
                attack_ms: 1,
                decay_ms: 30,
                sustain_level: 0.7,
                release_ms: 120,
                master_volume: 0.9,
                ..base
            },
            Self::Hit => AudioSynthParams {
                waveform: Waveform::Sawtooth,
                base_frequency_hz: 220.0,
                end_frequency_hz: 55.0,
                sweep_ms: 90,
                duration_ms: 180,
                attack_ms: 1,
                decay_ms: 40,
                sustain_level: 0.4,
                release_ms: 80,
                master_volume: 1.2,
                lowpass_cutoff_hz: Some(1800.0),
                ..base
            },
            Self::Explosion => AudioSynthParams {
                waveform: Waveform::Noise,
                base_frequency_hz: 110.0,
                end_frequency_hz: 110.0,
                sweep_ms: 0,
                duration_ms: 800,
                attack_ms: 3,
                decay_ms: 200,
                sustain_level: 0.35,
                release_ms: 450,
                master_volume: 1.5,
                lowpass_cutoff_hz: Some(600.0),
                ..base
            },
            Self::LoopTone => AudioSynthParams {
                waveform: Waveform::Sine,
                base_frequency_hz: 220.0,
                end_frequency_hz: 220.0,
                sweep_ms: 0,
                duration_ms: 1000,
                attack_ms: 10,
                decay_ms: 20,
                sustain_level: 0.9,
                release_ms: 970,
                loop_spec: Some(LoopSpec {
                    start_ms: 0,
                    end_ms: 1000,
                }),
                loop_snap: true,
                ..base
            },
        }
    }
}

/// Loop points exported in [`AudioMetadata`]: the declared
/// region converted to the rendered buffer's sample indexes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoopPoints {
    /// Loop start in milliseconds (as declared).
    pub start_ms: u32,
    /// Loop end in milliseconds (as declared).
    pub end_ms: u32,
    /// Loop start sample index (rounded conversion).
    pub start_sample: u64,
    /// Loop end sample index (exclusive; rounded conversion,
    /// clamped to the buffer length).
    pub end_sample: u64,
}

/// A marker exported in [`AudioMetadata`] with its sample
/// index on the rendered buffer's timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioMarkerPoint {
    /// Marker name.
    pub name: String,
    /// Marker position in milliseconds (as declared).
    pub at_ms: u32,
    /// Marker sample index (rounded conversion).
    pub sample: u64,
}

/// Serializable description of a rendered sound: the metadata
/// that travels alongside the WAV bytes (the WAV itself stays
/// canonical PCM16 so external consumers — Bevy Audio above
/// all — read it with no private chunks). `metadata_json` is
/// the export form for SDK consumers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioMetadata {
    /// Metadata format version (1).
    pub format_version: u32,
    /// Sample rate in Hz.
    pub sample_rate_hz: u32,
    /// Channel count (always 1: mono).
    pub channels: u16,
    /// Number of PCM frames.
    pub duration_samples: u64,
    /// Duration in milliseconds (`samples * 1000 / rate`).
    pub duration_ms: f64,
    /// Seed that rendered the sound.
    pub seed: u64,
    /// Waveform slug.
    pub waveform: String,
    /// Post-normalization peak (never above the ceiling;
    /// `0.0` for silence).
    pub peak: f32,
    /// Peak-normalization ceiling that was applied.
    pub peak_ceiling: f32,
    /// Declared loop region in samples, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_points: Option<LoopPoints>,
    /// Frequency the render actually used when `loop_snap`
    /// snapped the pitch to whole cycles over the loop
    /// region; `None` otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapped_frequency_hz: Option<f32>,
    /// Event markers with sample indexes.
    #[serde(default)]
    pub markers: Vec<AudioMarkerPoint>,
}

/// One rendered sound: effective parameters (seed filled),
/// mono PCM16 samples, canonical WAV bytes, and metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedSound {
    /// Effective parameters that produced this sound.
    pub params: AudioSynthParams,
    /// Mono PCM16 samples (post-normalization).
    pub samples: Vec<i16>,
    /// Canonical 44-byte-header PCM16 mono WAV bytes.
    pub wav_bytes: Vec<u8>,
    /// Exportable metadata (loop points, markers, peak…).
    pub metadata: AudioMetadata,
}

impl GeneratedSound {
    /// Duration in milliseconds (`samples * 1000 / rate`).
    pub fn duration_ms(&self) -> f64 {
        self.metadata.duration_ms
    }

    /// Compact JSON form of [`GeneratedSound::metadata`].
    pub fn metadata_json(&self) -> String {
        serde_json::to_string(&self.metadata).unwrap_or_else(|_| "{}".to_string())
    }
}

/// Render `params` to a mono PCM16 sound + canonical WAV.
///
/// Pipeline (declared): oscillator/noise mix → one-pole
/// lowpass (when set) → ADSR envelope → master volume → peak
/// normalization to `peak_ceiling` → PCM16 quantization.
/// `loop_snap` renders at the whole-cycles-snapped frequency
/// (exported as `snapped_frequency_hz`).
pub fn render_audio(params: &AudioSynthParams) -> Result<GeneratedSound, AudioSynthError> {
    let seed = params.seed.ok_or(AudioSynthError::MissingSeed)?;
    params.validate()?;
    let rate = params.sample_rate_hz;
    let frames = ms_to_sample(params.duration_ms, rate) as usize;

    // Effective constant frequency when loop-snapping.
    let mut snapped: Option<f64> = None;
    let mut base = f64::from(params.base_frequency_hz);
    let mut end = f64::from(params.end_frequency_hz);
    if params.loop_snap {
        let spec = params.loop_spec.expect("validated loop_snap needs a loop");
        let loop_seconds = f64::from(spec.end_ms - spec.start_ms) / 1000.0;
        let cycles = (base * loop_seconds).round().max(1.0);
        let snapped_hz = cycles / loop_seconds;
        snapped = Some(snapped_hz);
        base = snapped_hz;
        end = snapped_hz;
    }

    let use_noise = params.waveform == Waveform::Noise || params.noise_mix > 0.0;
    let mut rng = SplitMix64::new(seed);
    let alpha = params.lowpass_cutoff_hz.map(|cutoff| {
        let wc = 2.0 * std::f64::consts::PI * f64::from(cutoff);
        wc / (wc + f64::from(rate))
    });
    let mut filter_state = 0.0f64;
    let mut phase = 0.0f64;
    let mut raw: Vec<f64> = Vec::with_capacity(frames);
    for i in 0..frames {
        let t_ms = i as f64 * 1000.0 / f64::from(rate);
        let freq = frequency_at(base, end, params.sweep_ms, t_ms);
        let tone = params.waveform.sample_at(phase, params.square_duty);
        phase += freq / f64::from(rate);
        let mut value = if params.waveform == Waveform::Noise {
            0.0
        } else if use_noise {
            let mix = f64::from(params.noise_mix);
            tone * (1.0 - mix)
        } else {
            tone
        };
        if use_noise {
            let noise = rng.next_sample();
            value += if params.waveform == Waveform::Noise {
                noise
            } else {
                noise * f64::from(params.noise_mix)
            };
        }
        if let Some(alpha) = alpha {
            filter_state += alpha * (value - filter_state);
            value = filter_state;
        }
        let gain = params.envelope_gain_at(t_ms);
        raw.push(value * gain * f64::from(params.master_volume));
    }

    let ceiling = f64::from(params.peak_ceiling);
    let samples = normalize_and_quantize(&raw, ceiling);
    let peak = samples
        .iter()
        .map(|s| f32::from(s.unsigned_abs()) / 32768.0)
        .fold(0.0f32, f32::max);
    let wav_bytes = encode_wav_pcm16_mono(&samples, rate);

    let loop_points = params.loop_spec.map(|spec| LoopPoints {
        start_ms: spec.start_ms,
        end_ms: spec.end_ms,
        start_sample: ms_to_sample(spec.start_ms, rate),
        end_sample: ms_to_sample(spec.end_ms, rate).min(frames as u64),
    });
    let markers = params
        .markers
        .iter()
        .map(|m| AudioMarkerPoint {
            name: m.name.clone(),
            at_ms: m.at_ms,
            sample: ms_to_sample(m.at_ms, rate),
        })
        .collect();
    let metadata = AudioMetadata {
        format_version: 1,
        sample_rate_hz: rate,
        channels: 1,
        duration_samples: frames as u64,
        duration_ms: frames as f64 * 1000.0 / f64::from(rate),
        seed,
        waveform: params.waveform.slug().to_string(),
        peak,
        peak_ceiling: params.peak_ceiling,
        loop_points,
        snapped_frequency_hz: snapped.map(|v| v as f32),
        markers,
    };
    Ok(GeneratedSound {
        params: params.clone(),
        samples,
        wav_bytes,
        metadata,
    })
}

/// Peak-normalize float samples to `ceiling` and quantize to
/// PCM16. Silence stays silence. The ceiling is `< 1.0`
/// (validated by callers), so quantized samples stay strictly
/// inside the i16 range — nothing saturates.
fn normalize_and_quantize(raw: &[f64], ceiling: f64) -> Vec<i16> {
    let peak = raw.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
    let scale = if peak > 0.0 { ceiling / peak } else { 0.0 };
    raw.iter()
        .map(|v| {
            let q = (v * scale * 32767.0).round();
            q.clamp(-32768.0, 32767.0) as i16
        })
        .collect()
}

/// Canonical WAV encoding: 44-byte PCM16 mono RIFF header +
/// little-endian samples. No new dependency — written by hand
/// (the workspace carries no WAV crate; `hound` exists only
/// transitively through Bevy Audio's test-side feature, and
/// the model crate stays dependency-free here).
pub fn encode_wav_pcm16_mono(samples: &[i16], sample_rate_hz: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate_hz.to_le_bytes());
    out.extend_from_slice(&(sample_rate_hz * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// An imported mono PCM16 sound: the editable model obtained
/// from[`import_wav_pcm16_mono`]. `samples` is the editable
/// buffer (edit in place, then re-export with
/// [`ImportedSound::render_normalized_wav`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedSound {
    /// Sample rate in Hz (from the source file).
    pub sample_rate_hz: u32,
    /// Mono PCM16 samples, as imported (unnormalized).
    pub samples: Vec<i16>,
}

impl ImportedSound {
    /// Channel count (always 1 in the accepted subset).
    pub fn channels(&self) -> u16 {
        1
    }

    /// Number of PCM frames.
    pub fn duration_samples(&self) -> u64 {
        self.samples.len() as u64
    }

    /// Duration in milliseconds (`samples * 1000 / rate`).
    pub fn duration_ms(&self) -> f64 {
        self.samples.len() as f64 * 1000.0 / f64::from(self.sample_rate_hz)
    }

    /// Peak absolute sample as a fraction of full scale
    /// (`|i16| / 32768`); `0.0` for silence/empty.
    pub fn peak(&self) -> f32 {
        self.samples
            .iter()
            .map(|s| f32::from(s.unsigned_abs()) / 32768.0)
            .fold(0.0f32, f32::max)
    }

    /// Re-export as canonical WAV with the samples
    /// peak-normalized to `ceiling` (strictly inside `(0, 1)`,
    /// the same rule as synth rendering). The sample rate and
    /// frame count are preserved.
    pub fn render_normalized_wav(&self, ceiling: f32) -> Result<Vec<u8>, AudioSynthError> {
        if !ceiling.is_finite() || ceiling <= 0.0 || ceiling >= 1.0 {
            return Err(AudioSynthError::InvalidCeiling(ceiling));
        }
        let raw: Vec<f64> = self
            .samples
            .iter()
            .map(|s| f64::from(*s) / 32768.0)
            .collect();
        let samples = normalize_and_quantize(&raw, f64::from(ceiling));
        Ok(encode_wav_pcm16_mono(&samples, self.sample_rate_hz))
    }
}

/// Import a WAV file under the declared subset: RIFF/WAVE,
/// PCM format 1, 16-bit, mono, any sample rate present in the
/// `fmt ` chunk. Chunks are walked properly (unknown chunks
/// skipped, odd sizes padded to even); `fmt ` must precede
/// `data`. Everything outside the subset is a typed error.
pub fn import_wav_pcm16_mono(bytes: &[u8]) -> Result<ImportedSound, AudioSynthError> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(AudioSynthError::NotAWav);
    }
    let mut fmt: Option<(u16, u16, u32, u16)> = None; // (format, channels, rate, bits)
    let mut data: Option<&[u8]> = None;
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let start = pos + 8;
        if start + size > bytes.len() {
            return Err(AudioSynthError::Truncated("chunk extends past end of file"));
        }
        let chunk = &bytes[start..start + size];
        match id {
            b"fmt " => {
                if chunk.len() < 16 {
                    return Err(AudioSynthError::Malformed(
                        "fmt chunk shorter than 16 bytes",
                    ));
                }
                let format = u16::from_le_bytes([chunk[0], chunk[1]]);
                let channels = u16::from_le_bytes([chunk[2], chunk[3]]);
                let rate = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
                let bits = u16::from_le_bytes([chunk[14], chunk[15]]);
                fmt = Some((format, channels, rate, bits));
            }
            b"data" => {
                if fmt.is_none() {
                    return Err(AudioSynthError::Malformed("data chunk before fmt chunk"));
                }
                data = Some(chunk);
                break;
            }
            _ => {}
        }
        pos = start + size + (size % 2);
    }
    let (format, channels, rate, bits) =
        fmt.ok_or(AudioSynthError::Malformed("missing fmt chunk"))?;
    if format != 1 {
        return Err(AudioSynthError::UnsupportedAudioFormat(format));
    }
    if channels != 1 {
        return Err(AudioSynthError::UnsupportedChannels(channels));
    }
    if bits != 16 {
        return Err(AudioSynthError::UnsupportedBitsPerSample(bits));
    }
    if rate == 0 {
        return Err(AudioSynthError::Malformed("sample rate is zero"));
    }
    let data = data.ok_or(AudioSynthError::Malformed("missing data chunk"))?;
    if data.len() % 2 != 0 {
        return Err(AudioSynthError::Malformed(
            "data size is not a whole number of 16-bit samples",
        ));
    }
    let samples = data
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect();
    Ok(ImportedSound {
        sample_rate_hz: rate,
        samples,
    })
}

// ---------------------------------------------------------------------------
// Sound Studio (TASK-776): editable recipe, WAV report/fingerprint, preview
// state and the deterministic test-pickup event programmer.
//
// Three concerns stay explicitly distinct:
// - generation: `SoundRecipe::export` renders deterministic PCM16 WAV through
//   the existing `render_audio` pipeline (no parallel synth);
// - event programming: `SoundStudioSession::test_pickup` fires the recipe as
//   one pickup event at the session tick (duplicate ids per epoch ignored)
//   and `restart` opens a new epoch;
// - listening: an absent output device is the typed
//   `AudioOutputStatus::DeviceAbsent` limit; synthesis never claims audible
//   verification (`listening_verified` is always false, `LISTENING_STATUS`
//   declared).
// ---------------------------------------------------------------------------

/// Editable Sound Studio recipe: a preset selection, its seed and the
/// ADSR envelope fields the studio edits. Every other preset field is
/// inherited unchanged; rendering goes through [`render_audio`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoundRecipe {
    /// Preset slug (`AudioPreset::slug`).
    pub preset: String,
    /// Mandatory generation seed.
    pub seed: u64,
    /// Sound duration in milliseconds (from the preset).
    pub duration_ms: u32,
    /// ADSR attack time in milliseconds.
    pub attack_ms: u32,
    /// ADSR decay time in milliseconds.
    pub decay_ms: u32,
    /// ADSR sustain level (`0.0..=1.0`).
    pub sustain_level: f32,
    /// ADSR release time in milliseconds.
    pub release_ms: u32,
}

impl SoundRecipe {
    /// Start from a built-in preset and the caller's seed.
    pub fn from_preset(slug: &str, seed: u64) -> Result<Self, AudioSynthError> {
        let preset = AudioPreset::by_slug(slug)
            .ok_or_else(|| AudioSynthError::UnknownPreset(slug.to_string()))?;
        let params = preset.params();
        Ok(Self {
            preset: preset.slug().to_string(),
            seed,
            duration_ms: params.duration_ms,
            attack_ms: params.attack_ms,
            decay_ms: params.decay_ms,
            sustain_level: params.sustain_level,
            release_ms: params.release_ms,
        })
    }

    /// Default test-pickup recipe (the campaign coin preset and seed).
    pub fn default_pickup() -> Self {
        Self::from_preset(DEFAULT_STUDIO_PRESET, DEFAULT_STUDIO_SEED)
            .expect("coin preset is built in")
    }

    /// Effective synth parameters: preset fields with the seed and
    /// edited envelope/duration overlaid.
    pub fn params(&self) -> Result<AudioSynthParams, AudioSynthError> {
        let preset = AudioPreset::by_slug(&self.preset)
            .ok_or_else(|| AudioSynthError::UnknownPreset(self.preset.clone()))?;
        let mut params = preset.params();
        params.seed = Some(self.seed);
        params.duration_ms = self.duration_ms;
        params.attack_ms = self.attack_ms;
        params.decay_ms = self.decay_ms;
        params.sustain_level = self.sustain_level;
        params.release_ms = self.release_ms;
        Ok(params)
    }

    /// Render through the shared procedural synth.
    pub fn render(&self) -> Result<GeneratedSound, AudioSynthError> {
        render_audio(&self.params()?)
    }

    /// Render and inspect the exported WAV artifact.
    pub fn export(&self) -> Result<SoundExport, AudioSynthError> {
        let sound = self.render()?;
        let summary = wav_fingerprint(&sound.wav_bytes)?;
        Ok(SoundExport {
            recipe: self.clone(),
            summary,
            duration_ms: sound.duration_ms(),
            peak: sound.metadata.peak,
            wav_bytes: sound.wav_bytes,
        })
    }
}

/// Channels, sample rate, sample count and fingerprint of an exported
/// WAV, parsed from the artifact's own header and PCM payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcmSummary {
    /// Channel count (mono = 1).
    pub channels: u16,
    /// Sample rate in Hz.
    pub sample_rate_hz: u32,
    /// Number of PCM frames.
    pub sample_count: u64,
    /// Stable 16-hex-digit FNV-1a 64 fingerprint of the WAV bytes.
    pub fingerprint: String,
}

/// Inspect an exported canonical PCM16 mono WAV: parse it with the shared
/// importer (channels/rate/samples) and fingerprint its exact bytes with
/// FNV-1a 64. Two producers of the same recipe cross this same function.
pub fn wav_fingerprint(wav_bytes: &[u8]) -> Result<PcmSummary, AudioSynthError> {
    let imported = import_wav_pcm16_mono(wav_bytes)?;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in wav_bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    Ok(PcmSummary {
        channels: imported.channels(),
        sample_rate_hz: imported.sample_rate_hz,
        sample_count: imported.duration_samples(),
        fingerprint: format!("{hash:016x}"),
    })
}

/// One rendered Sound Studio export: recipe + canonical WAV bytes +
/// the WAV summary read back from those bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundExport {
    /// Effective recipe.
    pub recipe: SoundRecipe,
    /// Parsed summary and fingerprint of `wav_bytes`.
    pub summary: PcmSummary,
    /// Rendered duration in milliseconds.
    pub duration_ms: f64,
    /// Post-normalization peak.
    pub peak: f32,
    /// Canonical PCM16 mono WAV bytes.
    pub wav_bytes: Vec<u8>,
}

/// Whether a physical output device backs the host's preview dispatch.
/// Absence is a typed limit, never a silent success or a listening claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioOutputStatus {
    /// Host reported an output device; the preview may dispatch to it.
    Available,
    /// No output device: preview stays stopped and listening is NOT_RUN.
    DeviceAbsent,
}

impl AudioOutputStatus {
    /// Map the host's availability probe to the typed status.
    pub fn from_host(device_available: bool) -> Self {
        if device_available {
            Self::Available
        } else {
            Self::DeviceAbsent
        }
    }

    /// True only for [`Self::Available`].
    pub fn is_available(self) -> bool {
        matches!(self, Self::Available)
    }

    /// Stable lowercase wire slug.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::DeviceAbsent => "device_absent",
        }
    }

    /// Typed limit for the absent case; `None` when a host device exists.
    pub fn limit(self) -> Option<&'static str> {
        match self {
            Self::Available => None,
            Self::DeviceAbsent => Some(DEVICE_ABSENT_LIMIT),
        }
    }
}

/// Preview transport status returned by play/stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewStatus {
    /// Sample dispatched to the host's output device.
    Playing,
    /// Preview explicitly stopped.
    Stopped,
    /// Playback refused: no output device (typed limit, not success).
    DeviceAbsent,
}

/// Persisted preview transport state of the studio session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PreviewState {
    /// No sample playing.
    Stopped,
    /// Sample started at `tick`, with the fingerprint of the WAV it plays.
    Playing {
        /// Session tick at which playback started.
        tick: u64,
        /// Fingerprint of the playing WAV.
        fingerprint: String,
    },
}

/// Result of one play/stop request. Audibility is never claimed: the
/// synthesis result is reported, `listening_verified` is always false.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreviewOutcome {
    /// Transport status after the request.
    pub status: PreviewStatus,
    /// Host output status used for the request.
    pub output: AudioOutputStatus,
    /// Session tick of the request.
    pub tick: u64,
    /// Summary of the rendered sample when the request rendered one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<PcmSummary>,
    /// Always false: no physical output proof exists in this lane.
    pub listening_verified: bool,
    /// Typed limit (device_absent) when applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<String>,
}

/// One recorded emission of the studio's test-pickup event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoundEventEmission {
    /// Event id (`TEST_PICKUP_EVENT_ID` in the studio).
    pub event: String,
    /// Session tick at which the pickup emitted.
    pub tick: u64,
    /// Session epoch (increments on restart).
    pub epoch: u32,
    /// Recipe preset slug.
    pub preset: String,
    /// Recipe seed.
    pub seed: u64,
    /// Fingerprint of the emitted WAV (links the emission to the result).
    pub fingerprint: String,
    /// Mono channel count.
    pub channels: u16,
    /// Sample rate in Hz.
    pub sample_rate_hz: u32,
    /// PCM frame count.
    pub sample_count: u64,
    /// Host output status when emitted.
    pub output: AudioOutputStatus,
    /// True when the host reported an output device; never a listening proof.
    pub audible: bool,
    /// Always false: synthesis/event emission is not listening.
    pub listening_verified: bool,
    /// Typed device-absent limit when applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<String>,
}

/// Outcome of one test-pickup request: one emission per event id and epoch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PickupOutcome {
    /// First emission of this event in the current epoch.
    Emitted {
        /// Recorded emission.
        emission: SoundEventEmission,
        /// Total emissions recorded across epochs.
        emission_count: usize,
    },
    /// Same event id already emitted in this epoch: nothing recorded.
    DuplicateIgnored {
        /// Event id.
        event: String,
        /// Tick of the ignored duplicate request.
        tick: u64,
        /// Current epoch.
        epoch: u32,
        /// Tick of the one real emission.
        first_tick: u64,
        /// Total emissions recorded across epochs.
        emission_count: usize,
    },
}

/// Outcome of restarting the studio session (a fresh run/epoch).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestartOutcome {
    /// Epoch before the restart.
    pub previous_epoch: u32,
    /// New epoch.
    pub epoch: u32,
    /// Tick reset to zero.
    pub tick: u64,
    /// Preview transport stopped.
    pub preview: PreviewState,
}

/// Sound Studio session: recipe + preview transport + test-pickup event
/// programmer. Pure state (no audio device, no threads); the host reports
/// output availability and dispatches the rendered WAV when available.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundStudioSession {
    recipe: SoundRecipe,
    output: AudioOutputStatus,
    tick: u64,
    epoch: u32,
    preview: PreviewState,
    emissions: Vec<SoundEventEmission>,
    fired: BTreeMap<(u32, String), u64>,
}

impl SoundStudioSession {
    /// New session at tick 0, epoch 0, preview stopped. The host must
    /// report output availability before playing (default: absent).
    pub fn new(recipe: SoundRecipe) -> Self {
        Self {
            recipe,
            output: AudioOutputStatus::DeviceAbsent,
            tick: 0,
            epoch: 0,
            preview: PreviewState::Stopped,
            emissions: Vec::new(),
            fired: BTreeMap::new(),
        }
    }

    /// Current recipe.
    pub fn recipe(&self) -> &SoundRecipe {
        &self.recipe
    }

    /// Current host output status.
    pub fn output(&self) -> AudioOutputStatus {
        self.output
    }

    /// Current session tick.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Current session epoch (increments on restart).
    pub fn epoch(&self) -> u32 {
        self.epoch
    }

    /// Current preview state.
    pub fn preview(&self) -> &PreviewState {
        &self.preview
    }

    /// Recorded emissions (one per test-pickup event per epoch).
    pub fn emissions(&self) -> &[SoundEventEmission] {
        &self.emissions
    }

    /// Report output availability from the host; an absent device stops
    /// any in-flight preview so the session never claims playback.
    pub fn set_output(&mut self, output: AudioOutputStatus) {
        self.output = output;
        if !output.is_available() {
            self.preview = PreviewState::Stopped;
        }
    }

    /// Select a preset, keeping the seed and resetting the envelope to
    /// that preset's values; stops the preview.
    pub fn select_preset(&mut self, slug: &str) -> Result<(), AudioSynthError> {
        let fresh = SoundRecipe::from_preset(slug, self.recipe.seed)?;
        self.recipe = fresh;
        self.preview = PreviewState::Stopped;
        Ok(())
    }

    /// Change the seed; stops the preview.
    pub fn set_seed(&mut self, seed: u64) {
        self.recipe.seed = seed;
        self.preview = PreviewState::Stopped;
    }

    /// Edit the ADSR envelope. The candidate is validated against the
    /// recipe's duration before committing; an invalid request returns
    /// the typed error and leaves the recipe/preview untouched.
    pub fn set_envelope(
        &mut self,
        attack_ms: u32,
        decay_ms: u32,
        sustain_level: f32,
        release_ms: u32,
    ) -> Result<(), AudioSynthError> {
        let mut candidate = self.recipe.clone();
        candidate.attack_ms = attack_ms;
        candidate.decay_ms = decay_ms;
        candidate.sustain_level = sustain_level;
        candidate.release_ms = release_ms;
        candidate.params()?.validate()?;
        self.recipe = candidate;
        self.preview = PreviewState::Stopped;
        Ok(())
    }

    /// Advance the session tick by one and return the new value.
    pub fn advance_tick(&mut self) -> u64 {
        self.tick = self.tick.saturating_add(1);
        self.tick
    }

    /// Play the current recipe. With an absent device the request is a
    /// typed `DeviceAbsent` outcome (limit reported, preview stays
    /// stopped) — an absent operation is never counted as success.
    pub fn play(&mut self) -> Result<PreviewOutcome, AudioSynthError> {
        let sound = self.recipe.render()?;
        let summary = wav_fingerprint(&sound.wav_bytes)?;
        match self.output {
            AudioOutputStatus::Available => {
                self.preview = PreviewState::Playing {
                    tick: self.tick,
                    fingerprint: summary.fingerprint.clone(),
                };
                Ok(PreviewOutcome {
                    status: PreviewStatus::Playing,
                    output: self.output,
                    tick: self.tick,
                    report: Some(summary),
                    listening_verified: false,
                    limit: None,
                })
            }
            AudioOutputStatus::DeviceAbsent => {
                self.preview = PreviewState::Stopped;
                Ok(PreviewOutcome {
                    status: PreviewStatus::DeviceAbsent,
                    output: self.output,
                    tick: self.tick,
                    report: Some(summary),
                    listening_verified: false,
                    limit: self.output.limit().map(str::to_string),
                })
            }
        }
    }

    /// Stop the preview (explicit stop always succeeds).
    pub fn stop(&mut self) -> PreviewOutcome {
        self.preview = PreviewState::Stopped;
        PreviewOutcome {
            status: PreviewStatus::Stopped,
            output: self.output,
            tick: self.tick,
            report: None,
            listening_verified: false,
            limit: self.output.limit().map(str::to_string),
        }
    }

    /// Fire the test pickup at the current tick. The same event id emits
    /// once per epoch; repeats return `DuplicateIgnored` and record
    /// nothing. The emission carries the recipe WAV fingerprint so the
    /// result is linked to the pickup.
    pub fn test_pickup(&mut self, event_id: &str) -> Result<PickupOutcome, AudioSynthError> {
        if event_id.is_empty() || event_id.chars().count() > MAX_MARKER_NAME_CHARS {
            return Err(AudioSynthError::InvalidMarker(format!(
                "pickup event id '{event_id}' is empty or longer than {MAX_MARKER_NAME_CHARS} chars"
            )));
        }
        let key = (self.epoch, event_id.to_string());
        if let Some(first_tick) = self.fired.get(&key).copied() {
            return Ok(PickupOutcome::DuplicateIgnored {
                event: event_id.to_string(),
                tick: self.tick,
                epoch: self.epoch,
                first_tick,
                emission_count: self.emissions.len(),
            });
        }
        let export = self.recipe.export()?;
        let audible = self.output.is_available();
        let emission = SoundEventEmission {
            event: event_id.to_string(),
            tick: self.tick,
            epoch: self.epoch,
            preset: self.recipe.preset.clone(),
            seed: self.recipe.seed,
            fingerprint: export.summary.fingerprint.clone(),
            channels: export.summary.channels,
            sample_rate_hz: export.summary.sample_rate_hz,
            sample_count: export.summary.sample_count,
            output: self.output,
            audible,
            listening_verified: false,
            limit: self.output.limit().map(str::to_string),
        };
        self.fired.insert(key, self.tick);
        self.emissions.push(emission.clone());
        Ok(PickupOutcome::Emitted {
            emission,
            emission_count: self.emissions.len(),
        })
    }

    /// Restart the run: new epoch (so the test pickup emits once again),
    /// tick reset to zero and preview stopped. The recipe and the
    /// emission trace are preserved.
    pub fn restart(&mut self) -> RestartOutcome {
        let previous_epoch = self.epoch;
        self.epoch = self.epoch.wrapping_add(1);
        self.tick = 0;
        self.preview = PreviewState::Stopped;
        RestartOutcome {
            previous_epoch,
            epoch: self.epoch,
            tick: self.tick,
            preview: self.preview.clone(),
        }
    }

    /// Export the current recipe's WAV + summary.
    pub fn export(&self) -> Result<SoundExport, AudioSynthError> {
        self.recipe.export()
    }
}
