//! TASK-226 (C20) Bevy witness: a generated WAV is consumed by
//! a real Bevy `App` with the `AudioPlugin` — stored as an
//! `AudioSource` asset, spawned through `AudioPlayer`, and
//! decoded by Bevy's own decoder (rodio/hound, via the test-only
//! `audio`+`wav` features): channel count, sample rate, total
//! duration and every decoded sample must match the PCM the
//! model rendered.
//!
//! Audible playback is **NOT_RUN** here (declared): headless
//! runs have no audio output device (`AudioOutput` stays
//! empty and Bevy's playback systems are gated off), so this
//! file proves asset consumption and decode fidelity, not
//! sound reaching speakers.
//!
//! Run: `bld rust cargo test -p editor-bevy --test audio_synth_bevy`

use std::time::Duration;

use bevy::asset::AssetPlugin;
use bevy::audio::{AudioPlayer, AudioPlugin, AudioSource, Decodable, PlaybackSettings, Source};
use bevy::prelude::*;
use bevy::transform::TransformPlugin;
use editor_model::audio_synth::{AudioPreset, AudioSynthParams, render_audio};

#[test]
fn generated_wav_consumed_as_audiosource_asset() {
    let mut params = AudioPreset::Jump.params();
    params.seed = Some(42);
    let sound = render_audio(&params).unwrap();
    let expected_rate = params.sample_rate_hz;
    let expected_frames = sound.samples.len();

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(TransformPlugin);
    app.add_plugins(AssetPlugin::default());
    app.add_plugins(AudioPlugin::default());

    // The generated WAV enters the app as a real asset.
    let handle = app
        .world_mut()
        .resource_mut::<Assets<AudioSource>>()
        .add(AudioSource {
            bytes: sound.wav_bytes.clone().into(),
        });

    // Spawned through the standard playback components.
    let entity = app
        .world_mut()
        .spawn((AudioPlayer::new(handle.clone()), PlaybackSettings::ONCE))
        .id();
    app.update();
    assert!(
        app.world()
            .get::<AudioPlayer<AudioSource>>(entity)
            .is_some(),
        "AudioPlayer component must be attached"
    );

    let asset = app
        .world()
        .resource::<Assets<AudioSource>>()
        .get(&handle)
        .expect("AudioSource asset stored in the App");
    assert_eq!(
        &asset.bytes[..],
        &sound.wav_bytes[..],
        "asset bytes must be the generated WAV, byte for byte"
    );

    // Bevy's decoder: channels, sample rate, duration, samples.
    let mut decoder = asset.decoder();
    assert_eq!(decoder.channels().get(), 1, "mono");
    assert_eq!(decoder.sample_rate().get(), expected_rate, "sample rate");
    let expected_duration =
        Duration::from_secs_f64(expected_frames as f64 / f64::from(expected_rate));
    let total = decoder
        .total_duration()
        .expect("hound decoder reports a duration");
    let drift = total.abs_diff(expected_duration);
    assert!(
        drift <= Duration::from_millis(1),
        "duration {total:?} vs expected {expected_duration:?} (drift {drift:?})"
    );
    // rodio 0.22 yields f32 samples scaled from the PCM16
    // domain by 1/32768 — an exact binary scaling for i16
    // values, so scaling back recovers the rendered PCM
    // frame for frame.
    let decoded: Vec<i32> = (&mut decoder)
        .map(|s| (s * 32768.0).round() as i32)
        .collect();
    assert_eq!(decoded.len(), expected_frames, "decoded frame count");
    let expected: Vec<i32> = sound.samples.iter().map(|s| i32::from(*s)).collect();
    assert_eq!(
        decoded, expected,
        "decoded samples must equal the generated PCM"
    );
}

#[test]
fn loop_preset_wav_also_decodes_in_bevy() {
    let mut params: AudioSynthParams = AudioPreset::LoopTone.params();
    params.seed = Some(3);
    let sound = render_audio(&params).unwrap();
    assert!(sound.metadata.loop_points.is_some());

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(TransformPlugin);
    app.add_plugins(AssetPlugin::default());
    app.add_plugins(AudioPlugin::default());
    let handle = app
        .world_mut()
        .resource_mut::<Assets<AudioSource>>()
        .add(AudioSource {
            bytes: sound.wav_bytes.clone().into(),
        });
    app.update();
    let asset = app
        .world()
        .resource::<Assets<AudioSource>>()
        .get(&handle)
        .expect("loop preset asset");
    let mut decoder = asset.decoder();
    assert_eq!(decoder.sample_rate().get(), 22_050);
    let total = decoder.total_duration().expect("duration");
    assert!(
        total.abs_diff(Duration::from_millis(1000)) <= Duration::from_millis(1),
        "1 s loop preset decoded as {total:?}"
    );
    let decoded: Vec<i32> = (&mut decoder)
        .map(|s| (s * 32768.0).round() as i32)
        .collect();
    let expected: Vec<i32> = sound.samples.iter().map(|s| i32::from(*s)).collect();
    assert_eq!(decoded, expected);
}
