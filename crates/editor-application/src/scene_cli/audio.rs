//! Procedural audio commands (TASK-776). The agent lane renders the same
//! Sound Studio recipe (`editor_model::audio_synth::SoundRecipe`) the GUI and
//! the `gen.audio.synth` generator use, exports the canonical PCM16 mono WAV
//! and reports channels, sample rate, sample count and fingerprint read back
//! from the exported bytes.

use clap::Subcommand;
use editor_model::audio_synth::SoundRecipe;
use serde_json::json;
use std::path::PathBuf;

use super::{CliError, Outcome, invalid_input};

#[derive(Debug, Subcommand)]
pub(super) enum AudioCommand {
    /// Render a procedural sound recipe to canonical PCM16 mono WAV
    /// (TASK-776): same recipe/seed/envelope contract as the Sound Studio
    /// and `gen.audio.synth`. With `--out` the WAV is written to that path;
    /// the envelope reports channels, sample rate, sample count and the
    /// FNV-1a fingerprint of the exported WAV bytes.
    AudioRender {
        /// Built-in preset slug (jump, coin, hit, explosion, loop_tone).
        #[arg(long)]
        preset: String,
        /// Mandatory generation seed.
        #[arg(long)]
        seed: u64,
        /// Envelope attack override in ms (default: preset value).
        #[arg(long)]
        attack_ms: Option<u32>,
        /// Envelope decay override in ms (default: preset value).
        #[arg(long)]
        decay_ms: Option<u32>,
        /// Envelope sustain-level override, 0.0..=1.0 (default: preset value).
        #[arg(long)]
        sustain_level: Option<f32>,
        /// Envelope release override in ms (default: preset value).
        #[arg(long)]
        release_ms: Option<u32>,
        /// Write the canonical WAV to this path.
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

impl AudioCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            AudioCommand::AudioRender { .. } => "audio-render",
        }
    }
}

#[allow(clippy::result_large_err)] // shared CliError: same dispatch signature as every scene_cli command
pub(super) fn run_audio_command(command: AudioCommand) -> Result<Outcome, CliError> {
    match command {
        AudioCommand::AudioRender {
            preset,
            seed,
            attack_ms,
            decay_ms,
            sustain_level,
            release_ms,
            out,
        } => {
            let mut recipe = SoundRecipe::from_preset(&preset, seed)
                .map_err(|error| invalid_input(error.to_string()))?;
            if let Some(attack_ms) = attack_ms {
                recipe.attack_ms = attack_ms;
            }
            if let Some(decay_ms) = decay_ms {
                recipe.decay_ms = decay_ms;
            }
            if let Some(sustain_level) = sustain_level {
                recipe.sustain_level = sustain_level;
            }
            if let Some(release_ms) = release_ms {
                recipe.release_ms = release_ms;
            }
            if attack_ms.is_some()
                || decay_ms.is_some()
                || sustain_level.is_some()
                || release_ms.is_some()
            {
                recipe
                    .params()
                    .and_then(|params| params.validate())
                    .map_err(|error| invalid_input(error.to_string()))?;
            }
            let export = recipe
                .export()
                .map_err(|error| invalid_input(error.to_string()))?;
            let wav_path = if let Some(path) = out {
                std::fs::write(&path, &export.wav_bytes)
                    .map_err(|error| invalid_input(format!("--out write failed: {error}")))?;
                Some(path.display().to_string())
            } else {
                None
            };
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "audio-render",
                "recipe": export.recipe,
                "channels": export.summary.channels,
                "sample_rate_hz": export.summary.sample_rate_hz,
                "samples": export.summary.sample_count,
                "fingerprint": export.summary.fingerprint,
                "duration_ms": export.duration_ms,
                "peak": export.peak,
                "wav_path": wav_path,
            })))
        }
    }
}
