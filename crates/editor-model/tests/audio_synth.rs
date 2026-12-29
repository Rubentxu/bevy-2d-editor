//! TASK-226 (C20) focal tests for the procedural audio synth:
//! determinism (SHA-256 of WAV bytes, twice), no clipping at
//! extreme parameters, ADSR at known instants, measured pitch
//! sweep, loop phase continuity, marker/duration alignment,
//! presets, WAV import roundtrip, and typed errors.
//!
//! Run: `bld rust cargo test -p editor-model --test audio_synth`

use editor_model::audio_synth::{
    AudioMarker, AudioOutputStatus, AudioPreset, AudioSynthError, AudioSynthParams,
    DEVICE_ABSENT_LIMIT, LISTENING_STATUS, LoopSpec, PickupOutcome, PreviewState, PreviewStatus,
    SoundRecipe, SoundStudioSession, Waveform, encode_wav_pcm16_mono, import_wav_pcm16_mono,
    render_audio, wav_fingerprint,
};
use sha2::{Digest, Sha256};

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn seeded(params: AudioSynthParams, seed: u64) -> AudioSynthParams {
    AudioSynthParams {
        seed: Some(seed),
        ..params
    }
}

fn peak_of(samples: &[i16]) -> f32 {
    samples
        .iter()
        .map(|s| f32::from(s.unsigned_abs()) / 32768.0)
        .fold(0.0f32, f32::max)
}

fn upward_zero_crossings(samples: &[i16]) -> usize {
    samples.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count()
}

#[test]
fn determinism_hash_twice_and_noise_seed_sensitivity() {
    // Noise preset: same seed ⇒ identical bytes/hash.
    let p = seeded(AudioPreset::Explosion.params(), 42);
    let a = render_audio(&p).unwrap();
    let b = render_audio(&p).unwrap();
    assert_eq!(a.wav_bytes, b.wav_bytes);
    assert_eq!(sha256_hex(&a.wav_bytes), sha256_hex(&b.wav_bytes));
    assert_eq!(a.samples, b.samples);

    // Different seed ⇒ different noise bytes.
    let c = render_audio(&seeded(AudioPreset::Explosion.params(), 43)).unwrap();
    assert_ne!(sha256_hex(&a.wav_bytes), sha256_hex(&c.wav_bytes));
    assert_ne!(a.samples, c.samples);

    // Declared: a pure tone ignores the seed (still mandatory).
    let t1 = render_audio(&seeded(AudioPreset::Jump.params(), 1)).unwrap();
    let t2 = render_audio(&seeded(AudioPreset::Jump.params(), 999)).unwrap();
    assert_eq!(t1.wav_bytes, t2.wav_bytes, "pure tone is seed-independent");

    // Missing seed is a typed error, never a default render.
    let err = render_audio(&AudioPreset::Jump.params()).unwrap_err();
    assert_eq!(err, AudioSynthError::MissingSeed);
}

#[test]
fn no_clipping_at_extreme_parameters() {
    // Square at max volume, full sustain, zero attack/release:
    // the raw peak is maximal; normalization must bound it.
    let mut p = seeded(AudioSynthParams::default(), 7);
    p.waveform = Waveform::Square;
    p.base_frequency_hz = 440.0;
    p.end_frequency_hz = 440.0;
    p.sweep_ms = 0;
    p.attack_ms = 0;
    p.decay_ms = 0;
    p.sustain_level = 1.0;
    p.release_ms = 0;
    p.master_volume = 4.0;
    p.duration_ms = 500;
    let sound = render_audio(&p).unwrap();
    let ceiling = p.peak_ceiling;
    let peak = peak_of(&sound.samples);
    assert!(
        peak <= ceiling + 1.0 / 32768.0,
        "peak {peak} > ceiling {ceiling}"
    );
    // Normalization actually reaches the ceiling (within one LSB).
    assert!(
        (peak - ceiling).abs() <= 2.0 / 32768.0,
        "peak {peak} should hug ceiling {ceiling}"
    );
    // Nothing saturates the i16 range.
    assert!(
        sound.samples.iter().all(|s| s.abs() < i16::MAX),
        "a sample saturated"
    );
    assert!(sound.metadata.peak <= ceiling + 1.0 / 32768.0);
}

#[test]
fn adsr_gain_at_known_instants() {
    let mut p = AudioSynthParams::default();
    p.duration_ms = 1000;
    p.attack_ms = 100;
    p.decay_ms = 200;
    p.sustain_level = 0.4;
    p.release_ms = 300;
    // Sustain is stored f32, so exact-midpoint gains land
    // within ~1e-8 of the decimal expectation.
    let eps = 1e-6;
    // Attack midpoint and end.
    assert!((p.envelope_gain_at(0.0) - 0.0).abs() < eps);
    assert!((p.envelope_gain_at(50.0) - 0.5).abs() < eps);
    assert!((p.envelope_gain_at(100.0) - 1.0).abs() < eps);
    // Decay midpoint: halfway from 1 to 0.4.
    assert!((p.envelope_gain_at(200.0) - 0.7).abs() < eps);
    assert!((p.envelope_gain_at(300.0) - 0.4).abs() < eps);
    // Sustain plateau until release starts at 700.
    assert!((p.envelope_gain_at(500.0) - 0.4).abs() < eps);
    assert!((p.envelope_gain_at(699.0) - 0.4).abs() < 1e-3);
    // Release midpoint and end.
    assert!((p.envelope_gain_at(850.0) - 0.2).abs() < eps);
    assert!((p.envelope_gain_at(1000.0) - 0.0).abs() < eps);
    // Clamped beyond the end.
    assert!((p.envelope_gain_at(5000.0) - 0.0).abs() < eps);

    // Zero-length segments: attack 0 starts at 1, decay 0 lands
    // on sustain immediately, release 0 holds sustain.
    let mut z = AudioSynthParams::default();
    z.duration_ms = 100;
    z.attack_ms = 0;
    z.decay_ms = 0;
    z.release_ms = 0;
    z.sustain_level = 0.25;
    assert!((z.envelope_gain_at(0.0) - 0.25).abs() < eps);
    assert!((z.envelope_gain_at(99.0) - 0.25).abs() < eps);
}

#[test]
fn pitch_sweep_measured_by_zero_crossings() {
    // Linear 200→800 Hz sweep over the full 1000 ms: expected
    // cycles = integral of f dt = mean(500 Hz) * 1 s = 500.
    let mut p = seeded(AudioSynthParams::default(), 3);
    p.waveform = Waveform::Sine;
    p.base_frequency_hz = 200.0;
    p.end_frequency_hz = 800.0;
    p.sweep_ms = 1000;
    p.duration_ms = 1000;
    p.attack_ms = 0;
    p.decay_ms = 0;
    p.sustain_level = 1.0;
    p.release_ms = 0;
    // The envelope helpers agree with the declared sweep.
    assert!((p.frequency_at(0.0) - 200.0).abs() < 1e-6);
    assert!((p.frequency_at(500.0) - 500.0).abs() < 1e-6);
    assert!((p.frequency_at(1000.0) - 800.0).abs() < 1e-6);
    assert!((p.frequency_at(2000.0) - 800.0).abs() < 1e-6);
    let sound = render_audio(&p).unwrap();
    let crossings = upward_zero_crossings(&sound.samples);
    assert!(
        (crossings as i64 - 500).abs() <= 2,
        "upward crossings {crossings} != ~500 mean-frequency cycles"
    );
}

#[test]
fn loop_snap_phase_continuity_and_metadata() {
    // 220.4 Hz over a 1000 ms loop is 220.4 cycles — not
    // loopable as-is. Snapping rounds to 220 whole cycles,
    // i.e. 220 Hz effective.
    let mut p = seeded(AudioPreset::LoopTone.params(), 11);
    p.base_frequency_hz = 220.4;
    p.end_frequency_hz = 220.4;
    let sound = render_audio(&p).unwrap();
    let meta = &sound.metadata;
    let loop_points = meta.loop_points.expect("loop metadata");
    assert_eq!(loop_points.start_ms, 0);
    assert_eq!(loop_points.end_ms, 1000);
    assert_eq!(loop_points.start_sample, 0);
    assert_eq!(loop_points.end_sample, meta.duration_samples);
    let snapped = meta.snapped_frequency_hz.expect("snapped freq");
    assert!((snapped - 220.0).abs() < 1e-4, "snapped {snapped} != 220");
    // Whole cycles inside the loop region: one upward crossing
    // per cycle.
    let region = &sound.samples[loop_points.start_sample as usize..loop_points.end_sample as usize];
    let crossings = upward_zero_crossings(region);
    // One upward crossing per cycle; the boundary crossing at
    // the very first/last sample is not a full window pair.
    assert!(
        (crossings as i64 - 220).abs() <= 1,
        "loop region must hold whole cycles, got {crossings} crossings"
    );
    // Declared continuity at the wrap: first sample sits at
    // phase 0 / zero attack gain, and the last sample is in
    // the completed release (gain → 0), so the wrapped step
    // is tiny relative to full scale.
    assert_eq!(sound.samples[0], 0);
    let last = sound.samples[sound.samples.len() - 1];
    let first = sound.samples[0];
    assert!(
        (last - first).abs() <= 64,
        "wrapped step {} too large for a declared loop",
        (last - first).abs()
    );
    // Duration metadata agrees with the sample count.
    assert_eq!(meta.duration_samples, 22_050);
    assert!((meta.duration_ms - 1000.0).abs() < 0.1);
}

#[test]
fn loop_without_snap_exports_points_only() {
    let mut p = seeded(AudioSynthParams::default(), 5);
    p.duration_ms = 800;
    p.loop_spec = Some(LoopSpec {
        start_ms: 100,
        end_ms: 700,
    });
    let sound = render_audio(&p).unwrap();
    let lp = sound.metadata.loop_points.expect("loop points");
    assert_eq!(lp.start_ms, 100);
    assert_eq!(lp.end_ms, 700);
    assert_eq!(lp.start_sample, (100 * 22_050 + 500) / 1000);
    assert_eq!(lp.end_sample, (700 * 22_050 + 500) / 1000);
    assert_eq!(sound.metadata.snapped_frequency_hz, None);
}

#[test]
fn markers_align_with_duration_and_samples() {
    let mut p = seeded(AudioSynthParams::default(), 9);
    p.duration_ms = 1000;
    p.markers = vec![
        AudioMarker {
            name: "start".into(),
            at_ms: 0,
        },
        AudioMarker {
            name: "beat".into(),
            at_ms: 250,
        },
        AudioMarker {
            name: "end".into(),
            at_ms: 999,
        },
    ];
    let sound = render_audio(&p).unwrap();
    let frames = sound.samples.len() as u64;
    assert_eq!(sound.metadata.duration_samples, frames);
    assert!((sound.duration_ms() - frames as f64 * 1000.0 / 22_050.0).abs() < 1e-9);
    assert_eq!(sound.metadata.markers.len(), 3);
    assert_eq!(sound.metadata.markers[0].sample, 0);
    assert_eq!(
        sound.metadata.markers[1].sample,
        (250 * 22_050 + 500) / 1000
    );
    for marker in &sound.metadata.markers {
        assert!(
            marker.sample < frames,
            "marker {} sample {} outside buffer",
            marker.name,
            marker.sample
        );
    }
    // Marker metadata survives the JSON export form.
    let json = sound.metadata_json();
    assert!(json.contains("\"beat\""), "metadata json: {json}");
}

#[test]
fn presets_render_valid_deterministic_sounds() {
    assert!(AudioPreset::ALL.len() >= 4);
    for preset in AudioPreset::ALL {
        let p = seeded(preset.params(), 42);
        p.validate().unwrap();
        let sound = render_audio(&p).unwrap();
        assert_eq!(sound.metadata.waveform, p.waveform.slug());
        assert_eq!(sound.metadata.seed, 42);
        assert_eq!(sound.metadata.channels, 1);
        assert!(
            peak_of(&sound.samples) <= p.peak_ceiling + 1.0 / 32768.0,
            "preset {} clips",
            preset.slug()
        );
        // Canonical WAV header shape.
        assert_eq!(&sound.wav_bytes[0..4], b"RIFF");
        assert_eq!(&sound.wav_bytes[8..12], b"WAVE");
        assert_eq!(sound.wav_bytes.len(), 44 + sound.samples.len() * 2);
        // Slug roundtrip.
        assert_eq!(AudioPreset::by_slug(preset.slug()), Some(preset));
    }
    assert_eq!(AudioPreset::by_slug("custom"), None);
    assert_eq!(AudioPreset::by_slug("bogus"), None);
}

#[test]
fn wav_header_fields_are_canonical() {
    let p = seeded(AudioSynthParams::default(), 1);
    let sound = render_audio(&p).unwrap();
    let w = &sound.wav_bytes;
    let u32le = |i: usize| u32::from_le_bytes([w[i], w[i + 1], w[i + 2], w[i + 3]]);
    let u16le = |i: usize| u16::from_le_bytes([w[i], w[i + 1]]);
    assert_eq!(u32le(4), (w.len() - 8) as u32);
    assert_eq!(&w[12..16], b"fmt ");
    assert_eq!(u32le(16), 16);
    assert_eq!(u16le(20), 1, "PCM");
    assert_eq!(u16le(22), 1, "mono");
    assert_eq!(u32le(24), 22_050);
    assert_eq!(u32le(28), 44_100, "byte rate");
    assert_eq!(u16le(32), 2, "block align");
    assert_eq!(u16le(34), 16, "bits");
    assert_eq!(&w[36..40], b"data");
    assert_eq!(u32le(40), (w.len() - 44) as u32);
}

#[test]
fn import_roundtrip_reanalysis_and_normalized_reexport() {
    // Render a quiet-ish sound, then hand-scale its samples in
    // the file domain: import must reanalyze the file as-is.
    let mut p = seeded(AudioPreset::Coin.params(), 5);
    p.master_volume = 1.0;
    let sound = render_audio(&p).unwrap();
    // Quiet the file-domain samples to 1/8 peak for the import.
    let quiet: Vec<i16> = sound
        .samples
        .iter()
        .map(|s| (i32::from(*s) / 8) as i16)
        .collect();
    let quiet_wav = encode_wav_pcm16_mono(&quiet, 22_050);

    let imported = import_wav_pcm16_mono(&quiet_wav).unwrap();
    assert_eq!(imported.sample_rate_hz, 22_050);
    assert_eq!(imported.channels(), 1);
    assert_eq!(imported.samples, quiet);
    assert_eq!(imported.duration_samples(), quiet.len() as u64);
    assert!((imported.duration_ms() - sound.duration_ms()).abs() < 0.1);
    assert!(imported.peak() < 0.2, "quiet peak {}", imported.peak());

    // Re-export normalized at 0.5: rate/frames preserved, peak
    // hugs the new ceiling, samples proportional to imported.
    let reexported = imported.render_normalized_wav(0.5).unwrap();
    let again = import_wav_pcm16_mono(&reexported).unwrap();
    assert_eq!(again.sample_rate_hz, 22_050);
    assert_eq!(again.samples.len(), quiet.len());
    assert!(peak_of(&again.samples) <= 0.5 + 1.0 / 32768.0);
    assert!((peak_of(&again.samples) - 0.5).abs() <= 2.0 / 32768.0);
    // Proportionality: a mid-scale sample scales by the same
    // peak ratio (within quantization).
    let idx = quiet
        .iter()
        .position(|s| *s > 1000)
        .expect("a clearly nonzero sample");
    let ratio = f64::from(again.samples[idx]) / f64::from(quiet[idx]);
    let expected = 0.5 / f64::from(imported.peak());
    assert!(
        (ratio - expected).abs() / expected < 0.01,
        "ratio {ratio} vs expected {expected}"
    );
    // And the synth's own WAV imports cleanly too.
    let direct = import_wav_pcm16_mono(&sound.wav_bytes).unwrap();
    assert_eq!(direct.samples, sound.samples);
}

fn hand_wav(format: u16, channels: u16, bits: u16, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data.len()) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&format.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&22_050u32.to_le_bytes());
    out.extend_from_slice(&44_100u32.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    out
}

#[test]
fn import_rejects_out_of_subset_and_malformed() {
    // Garbage / empty.
    assert_eq!(
        import_wav_pcm16_mono(b"not a wav file at all").unwrap_err(),
        AudioSynthError::NotAWav
    );
    assert_eq!(
        import_wav_pcm16_mono(b"").unwrap_err(),
        AudioSynthError::NotAWav
    );
    // Stereo PCM16 → typed subset error.
    let stereo = hand_wav(1, 2, 16, &[0, 0, 0, 0]);
    assert_eq!(
        import_wav_pcm16_mono(&stereo).unwrap_err(),
        AudioSynthError::UnsupportedChannels(2)
    );
    // 8-bit mono → typed subset error.
    let eight = hand_wav(1, 1, 8, &[128, 128]);
    assert_eq!(
        import_wav_pcm16_mono(&eight).unwrap_err(),
        AudioSynthError::UnsupportedBitsPerSample(8)
    );
    // Float format (3) → typed subset error.
    let float = hand_wav(3, 1, 32, &[0; 4]);
    assert_eq!(
        import_wav_pcm16_mono(&float).unwrap_err(),
        AudioSynthError::UnsupportedAudioFormat(3)
    );
    // Truncated data chunk.
    let mut trunc = hand_wav(1, 1, 16, &[0, 0, 0, 0]);
    trunc.truncate(trunc.len() - 2);
    assert!(matches!(
        import_wav_pcm16_mono(&trunc).unwrap_err(),
        AudioSynthError::Truncated(_)
    ));
    // Odd data size for 16-bit samples.
    let odd = hand_wav(1, 1, 16, &[0, 0, 0]);
    assert!(matches!(
        import_wav_pcm16_mono(&odd).unwrap_err(),
        AudioSynthError::Malformed(_)
    ));
    // Re-export ceiling rules match synth rules.
    let imported = import_wav_pcm16_mono(&encode_wav_pcm16_mono(&[100, -100], 8000)).unwrap();
    assert_eq!(
        imported.render_normalized_wav(1.0).unwrap_err(),
        AudioSynthError::InvalidCeiling(1.0)
    );
}

#[test]
fn invalid_parameters_are_typed_errors() {
    let base = seeded(AudioSynthParams::default(), 1);
    let cases: Vec<(AudioSynthParams, &str)> = {
        let mut v = Vec::new();
        let mut p = base.clone();
        p.duration_ms = 5;
        v.push((p, "duration"));
        let mut p = base.clone();
        p.duration_ms = 20_000;
        v.push((p, "duration"));
        let mut p = base.clone();
        p.sample_rate_hz = 4_000;
        v.push((p, "rate"));
        let mut p = base.clone();
        p.base_frequency_hz = 0.0;
        v.push((p, "base freq"));
        let mut p = base.clone();
        p.base_frequency_hz = f32::NAN;
        v.push((p, "NaN freq"));
        let mut p = base.clone();
        p.end_frequency_hz = 20_000.0;
        v.push((p, "end freq over max"));
        let mut p = base.clone();
        p.base_frequency_hz = 11_000.0; // >= Nyquist at 22050? no: 11025 boundary
        p.base_frequency_hz = 11_100.0;
        v.push((p, "freq over Nyquist"));
        let mut p = base.clone();
        p.sweep_ms = p.duration_ms + 1;
        v.push((p, "sweep"));
        let mut p = base.clone();
        p.attack_ms = p.duration_ms; // attack+decay+release > duration
        v.push((p, "envelope"));
        let mut p = base.clone();
        p.sustain_level = 1.5;
        v.push((p, "sustain"));
        let mut p = base.clone();
        p.master_volume = 5.0;
        v.push((p, "volume"));
        let mut p = base.clone();
        p.peak_ceiling = 1.0;
        v.push((p, "ceiling 1.0"));
        let mut p = base.clone();
        p.peak_ceiling = 0.0;
        v.push((p, "ceiling 0"));
        let mut p = base.clone();
        p.square_duty = 0.0;
        v.push((p, "duty"));
        let mut p = base.clone();
        p.noise_mix = -0.1;
        v.push((p, "noise mix"));
        let mut p = base.clone();
        p.lowpass_cutoff_hz = Some(20_000.0);
        v.push((p, "cutoff"));
        let mut p = base.clone();
        p.loop_spec = Some(LoopSpec {
            start_ms: 400,
            end_ms: 400,
        });
        v.push((p, "loop empty"));
        let mut p = base.clone();
        p.loop_spec = Some(LoopSpec {
            start_ms: 0,
            end_ms: p.duration_ms + 1,
        });
        v.push((p, "loop beyond"));
        let mut p = base.clone();
        p.loop_snap = true; // no loop declared
        v.push((p, "snap without loop"));
        let mut p = base.clone();
        p.loop_spec = Some(LoopSpec {
            start_ms: 0,
            end_ms: 100,
        });
        p.loop_snap = true;
        p.waveform = Waveform::Noise;
        v.push((p, "snap with noise"));
        let mut p = base.clone();
        p.markers = vec![AudioMarker {
            name: "late".into(),
            at_ms: p.duration_ms,
        }];
        v.push((p, "marker at end"));
        let mut p = base.clone();
        p.markers = vec![AudioMarker {
            name: String::new(),
            at_ms: 0,
        }];
        v.push((p, "empty marker name"));
        v
    };
    for (params, label) in cases {
        assert!(
            render_audio(&params).is_err(),
            "case {label} must be rejected"
        );
    }
    // Spot-check exact typed variants for the headline rules.
    let mut p = base.clone();
    p.peak_ceiling = 1.0;
    assert_eq!(
        render_audio(&p).unwrap_err(),
        AudioSynthError::InvalidCeiling(1.0)
    );
    let mut p = base.clone();
    p.duration_ms = 0;
    assert_eq!(
        render_audio(&p).unwrap_err(),
        AudioSynthError::InvalidDuration(0)
    );
    let mut p = base.clone();
    p.loop_snap = true;
    assert_eq!(
        render_audio(&p).unwrap_err(),
        AudioSynthError::LoopSnapUnsupported
    );
}

#[test]
fn sound_recipe_renders_deterministic_wav_and_fingerprint_from_exported_bytes() {
    let recipe = SoundRecipe::from_preset("coin", 5692).unwrap();
    let export_a = recipe.export().unwrap();
    let export_b = recipe.export().unwrap();
    assert_eq!(export_a.wav_bytes, export_b.wav_bytes, "same recipe/seed => identical WAV");
    assert_eq!(export_a.summary, export_b.summary);

    // The report is read back from the exported WAV bytes, not invented.
    let parsed = import_wav_pcm16_mono(&export_a.wav_bytes).unwrap();
    assert_eq!(export_a.summary.channels, parsed.channels());
    assert_eq!(export_a.summary.sample_rate_hz, parsed.sample_rate_hz);
    assert_eq!(export_a.summary.sample_count, parsed.duration_samples());
    assert_eq!(export_a.summary.fingerprint.len(), 16);
    assert_eq!(
        export_a.summary,
        wav_fingerprint(&export_a.wav_bytes).unwrap(),
        "fingerprint summary is the helper over the same bytes"
    );

    // Studio recipe export == direct render_audio over the same params.
    let direct = render_audio(&recipe.params().unwrap()).unwrap();
    assert_eq!(export_a.wav_bytes, direct.wav_bytes);

    // Envelope edit changes the rendered PCM and therefore the fingerprint.
    let mut edited = recipe.clone();
    edited.attack_ms = 4;
    edited.decay_ms = 40;
    edited.sustain_level = 0.6;
    edited.release_ms = 90;
    let edited_export = edited.export().unwrap();
    assert_ne!(edited_export.wav_bytes, export_a.wav_bytes);
    assert_ne!(edited_export.summary.fingerprint, export_a.summary.fingerprint);
    assert_eq!(edited_export.summary.sample_rate_hz, 22_050);
    assert_eq!(edited_export.summary.channels, 1);

    // Seed sensitivity: the pickup preset is a pure tone (declared seed
    // independent); the noise preset differs per seed.
    let noise_a = SoundRecipe::from_preset("explosion", 1).unwrap().export().unwrap();
    let noise_b = SoundRecipe::from_preset("explosion", 2).unwrap().export().unwrap();
    assert_ne!(noise_a.wav_bytes, noise_b.wav_bytes);
    assert_ne!(noise_a.summary.fingerprint, noise_b.summary.fingerprint);

    let err = SoundRecipe::from_preset("no-such-preset", 1).unwrap_err();
    assert_eq!(err, AudioSynthError::UnknownPreset("no-such-preset".to_string()));
}

#[test]
fn studio_session_preview_play_stop_and_envelope_validation() {
    let recipe = SoundRecipe::from_preset("coin", 5692).unwrap();
    let mut session = SoundStudioSession::new(recipe);
    assert_eq!(session.output(), AudioOutputStatus::DeviceAbsent);
    assert_eq!(session.preview(), &PreviewState::Stopped);

    // Preset select keeps seed and resets envelope to the preset's values.
    session.set_seed(777);
    session.select_preset("jump").unwrap();
    assert_eq!(session.recipe().preset, "jump");
    assert_eq!(session.recipe().seed, 777);
    assert_eq!(session.recipe().attack_ms, AudioPreset::Jump.params().attack_ms);

    // Invalid envelope (attack+decay+release > duration) is rejected and
    // leaves the recipe untouched.
    let before = session.recipe().clone();
    let err = session.set_envelope(500, 500, 0.5, 500).unwrap_err();
    assert_eq!(
        err,
        AudioSynthError::InvalidEnvelopeTimes {
            attack_ms: 500,
            decay_ms: 500,
            release_ms: 500,
            duration_ms: before.duration_ms,
        }
    );
    assert_eq!(session.recipe(), &before);

    // Valid envelope edit commits.
    session.set_envelope(2, 20, 0.5, 40).unwrap();
    assert_eq!(session.recipe().attack_ms, 2);
    assert_eq!(session.recipe().sustain_level, 0.5);

    // Device absent: play is a typed DeviceAbsent outcome, never success;
    // preview stays stopped and the limit is reported.
    let absent = session.play().unwrap();
    assert_eq!(absent.status, PreviewStatus::DeviceAbsent);
    assert_eq!(absent.output, AudioOutputStatus::DeviceAbsent);
    assert!(!absent.listening_verified);
    assert_eq!(absent.limit.as_deref(), Some(DEVICE_ABSENT_LIMIT));
    assert!(absent.report.is_some());
    assert_eq!(session.preview(), &PreviewState::Stopped);

    // Device available: play enters playing with the rendered fingerprint;
    // stop returns to stopped. Listening is still never claimed.
    session.set_output(AudioOutputStatus::Available);
    session.advance_tick();
    let playing = session.play().unwrap();
    assert_eq!(playing.status, PreviewStatus::Playing);
    assert_eq!(playing.output, AudioOutputStatus::Available);
    assert!(!playing.listening_verified);
    assert_eq!(playing.limit, None);
    let fingerprint = playing.report.as_ref().unwrap().fingerprint.clone();
    assert_eq!(
        session.preview(),
        &PreviewState::Playing {
            tick: 1,
            fingerprint
        }
    );
    assert!(!LISTENING_STATUS.is_empty());
    let stopped = session.stop();
    assert_eq!(stopped.status, PreviewStatus::Stopped);
    assert_eq!(session.preview(), &PreviewState::Stopped);

    // Losing the output device stops an in-flight preview.
    session.play().unwrap();
    session.set_output(AudioOutputStatus::DeviceAbsent);
    assert_eq!(session.preview(), &PreviewState::Stopped);
}

#[test]
fn studio_pickup_registers_tick_single_emission_restart_and_absent_device() {
    let mut session = SoundStudioSession::new(SoundRecipe::default_pickup());
    session.set_output(AudioOutputStatus::Available);
    session.advance_tick();
    assert_eq!(session.advance_tick(), 2);

    let first = session.test_pickup("pickup_test").unwrap();
    let emission = match &first {
        PickupOutcome::Emitted {
            emission,
            emission_count,
        } => {
            assert_eq!(*emission_count, 1);
            emission
        }
        other => panic!("expected emitted, got {other:?}"),
    };
    assert_eq!(emission.event, "pickup_test");
    assert_eq!(emission.tick, 2, "emission records the session tick");
    assert_eq!(emission.epoch, 0);
    assert_eq!(emission.seed, 5692);
    assert_eq!(emission.preset, "coin");
    assert!(emission.audible);
    assert!(!emission.listening_verified, "synthesis is not listening");
    assert_eq!(emission.limit, None);
    let report = session.recipe().export().unwrap().summary;
    assert_eq!(emission.fingerprint, report.fingerprint);
    assert_eq!(emission.channels, report.channels);
    assert_eq!(emission.sample_rate_hz, report.sample_rate_hz);
    assert_eq!(emission.sample_count, report.sample_count);

    // Repeating the same pickup in the same epoch records nothing.
    let duplicate = session.test_pickup("pickup_test").unwrap();
    match duplicate {
        PickupOutcome::DuplicateIgnored {
            event,
            tick,
            epoch,
            first_tick,
            emission_count,
        } => {
            assert_eq!(event, "pickup_test");
            assert_eq!(tick, 2);
            assert_eq!(epoch, 0);
            assert_eq!(first_tick, 2);
            assert_eq!(emission_count, 1);
        }
        other => panic!("expected duplicate ignored, got {other:?}"),
    }
    assert_eq!(session.emissions().len(), 1, "one single emission recorded");

    // Restart opens a new epoch at tick 0 with preview stopped; the same
    // pickup emits once again in the new run.
    session.play().unwrap();
    let restart = session.restart();
    assert_eq!(restart.previous_epoch, 0);
    assert_eq!(restart.epoch, 1);
    assert_eq!(restart.tick, 0);
    assert_eq!(restart.preview, PreviewState::Stopped);
    assert_eq!(session.tick(), 0);
    assert_eq!(session.preview(), &PreviewState::Stopped);
    assert_eq!(session.advance_tick(), 1);
    let after_restart = session.test_pickup("pickup_test").unwrap();
    match after_restart {
        PickupOutcome::Emitted {
            emission,
            emission_count,
        } => {
            assert_eq!(emission_count, 2);
            assert_eq!(emission.epoch, 1);
            assert_eq!(emission.tick, 1);
        }
        other => panic!("expected emitted after restart, got {other:?}"),
    }
    assert!(matches!(
        session.test_pickup("pickup_test").unwrap(),
        PickupOutcome::DuplicateIgnored { .. }
    ));
    assert_eq!(session.emissions().len(), 2);
    for epoch in 0..=1 {
        assert_eq!(
            session.emissions().iter().filter(|e| e.epoch == epoch).count(),
            1,
            "one emission per epoch"
        );
    }

    // Device absent: the pickup is still recorded with the typed limit and
    // never counted as audible/listening.
    session.set_output(AudioOutputStatus::DeviceAbsent);
    session.advance_tick();
    let silent = session.test_pickup("pickup_absent").unwrap();
    let absent_emission = match silent {
        PickupOutcome::Emitted { emission, .. } => emission,
        other => panic!("expected emitted, got {other:?}"),
    };
    assert!(!absent_emission.audible);
    assert!(!absent_emission.listening_verified);
    assert_eq!(
        absent_emission.output,
        AudioOutputStatus::DeviceAbsent
    );
    assert_eq!(absent_emission.limit.as_deref(), Some(DEVICE_ABSENT_LIMIT));
}

#[test]
fn invalid_pickup_event_id_is_loud_and_records_nothing() {
    let mut session = SoundStudioSession::new(SoundRecipe::default_pickup());
    assert!(session.test_pickup("").is_err());
    assert!(session.test_pickup(&"x".repeat(65)).is_err());
    assert!(session.emissions().is_empty());
}
