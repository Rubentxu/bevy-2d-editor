//! TASK-640: real-device listening check for the campaign cue WAVs.
//!
//! TASK-584 proved event -> WAV asset -> `AudioPlayer` consumer but
//! declared audible playback NOT_RUN (no output device in headless
//! runs; `AUDIO_LISTENING_STATUS` in `player_presentation`). This
//! ignored probe closes that gap on a host WITH a real output
//! device: it builds the same `AudioPlugin` stack `play-window`
//! windowed mode gets from `DefaultPlugins` (bevy `audio` feature ->
//! rodio `DeviceSinkBuilder::open_default_sink` -> cpal default
//! output -> ALSA `default` -> PipeWire/Pulse), spawns one
//! `AudioPlayer` per cue-bank WAV (the exact bytes `play-window`
//! spawns in `observe_match_for_audio`), and requires each cue to
//! be *consumed in real time*. Completion signal, exactly as
//! `bevy_audio` 0.20 defines it for `PlaybackSettings::ONCE` (the
//! mode `play-window` spawns): `play_queued_audio_system` inserts
//! an `AudioSink` only when the output stream exists (the whole
//! `AudioPlaybackSystems` set is gated on
//! `audio_output_available`), and the rodio sink reports
//! `empty()` only after the device callback has pulled every
//! sample. A null/synthetic backend cannot pass: with no device
//! no `AudioSink` is ever inserted, and a stalled stream never
//! empties; both fail here with a NOT_RUN message instead of
//! fabricating a pass. Emptying must also take at least 80% of
//! the cue duration (a real device consumes samples in real
//! time; instant discard would mean the samples never reached
//! hardware).
//!
//! Synthesis without a device is never listening: this probe
//! never runs in the default suite (`#[ignore]`), prints its
//! measured sink timings for the run log, and the companion
//! `scripts/task640-listen-check.sh` additionally records the
//! live PipeWire sink-inputs observed while it runs.
//!
//! Run on the host (exact command from the repo root):
//!   bld rust cargo test -p editor-bevy --test task640_real_listening -- --ignored --nocapture
//! (or the wrapper, which also inventories the host audio stack
//! and plays the committed package WAVs through ALSA):
//!   bash scripts/task640-listen-check.sh

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bevy::asset::AssetPlugin;
use bevy::audio::{AudioPlayer, AudioPlugin, AudioSink, AudioSinkPlayback, AudioSource, PlaybackSettings};
use bevy::prelude::*;
use bevy::transform::TransformPlugin;
use editor_bevy::player_presentation::{AudioCue, default_cue_bank};

fn campana_audio() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/lumi/campana/audio")
}

/// One ignored real-device run: every cue must be consumed in
/// real time by the default output device or the test fails
/// naming the missing audible path.
#[test]
#[ignore = "TASK-640 real-device listening: needs a host output device; run explicitly with --ignored --nocapture"]
fn cue_wavs_are_consumed_in_real_time_by_the_default_device() {
    let bank = default_cue_bank();
    // The bank play-window spawns must be the committed package
    // WAVs (byte equality; TASK-584's suite proves the same).
    for cue in AudioCue::ALL {
        let entry = bank_entry(&bank, cue);
        let on_disk = std::fs::read(campana_audio().join(format!("{}.wav", cue.slug())))
            .unwrap_or_else(|e| panic!("package WAV for {} must read: {e}", cue.slug()));
        assert_eq!(
            entry.wav_bytes, on_disk,
            "cue bank bytes for {} must match the package WAV verbatim",
            cue.slug()
        );
    }

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(TransformPlugin);
    app.add_plugins(AssetPlugin::default());
    app.add_plugins(AudioPlugin::default());
    // Diagnostic for play-window's device proxy: it treats
    // `Assets<AudioSource>` presence after `add_plugins` as
    // "device available". Print what that check sees here; the
    // sink timing below is the authoritative audible proof.
    let assets_present = app
        .world()
        .get_resource::<Assets<AudioSource>>()
        .is_some();
    println!("TASK640 audio_assets_present_after_add_plugins={assets_present}");

    for cue in AudioCue::ALL {
        let entry = bank_entry(&bank, cue);
        let handle = app
            .world_mut()
            .resource_mut::<Assets<AudioSource>>()
            .add(AudioSource {
                bytes: entry.wav_bytes.clone().into(),
            });
        let entity = app
            .world_mut()
            .spawn((AudioPlayer::new(handle), PlaybackSettings::ONCE))
            .id();
        let started = Instant::now();
        let cap = Duration::from_millis((entry.duration_ms * 4.0) as u64 + 3_000);
        // Phase A: `AudioSink` appears only when the playback
        // systems run, which requires an opened output stream.
        // Phase B: the sink empties only after the device
        // callback pulled every sample (ONCE keeps the entity,
        // so emptiness — not despawn — is the completion signal).
        let mut sink_seen_after: Option<Duration> = None;
        let mut max_position = Duration::ZERO;
        let empty_after = loop {
            app.update();
            if let Some(sink) = app.world().get::<AudioSink>(entity) {
                if sink_seen_after.is_none() {
                    sink_seen_after = Some(started.elapsed());
                }
                max_position = max_position.max(sink.position());
                if sink.empty() {
                    break Some(started.elapsed());
                }
            }
            if started.elapsed() > cap {
                break None;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let Some(elapsed) = empty_after else {
            panic!(
                "TASK640 cue {} NOT consumed within {cap:?} \
                 (sink_seen_after={sink_seen_after:?}): no audible path \
                 (no output device opened by AudioPlugin, or backend \
                 silent/stalled). Synthesis without a device is NOT \
                 listening; declare NOT_RUN audible for this host. \
                 duration_ms={}",
                cue.slug(),
                entry.duration_ms
            );
        };
        println!(
            "TASK640 cue={} duration_ms={:.0} sink_seen_after_ms={} \
             empty_after_ms={} max_position_ms={} sample_rate_hz={}",
            cue.slug(),
            entry.duration_ms,
            sink_seen_after.expect("sink seen before empty").as_millis(),
            elapsed.as_millis(),
            max_position.as_millis(),
            entry.sample_rate_hz
        );
        assert!(
            elapsed.as_millis() as f64 >= entry.duration_ms * 0.8,
            "cue {} sink emptied after {:?} (<80% of {:.0} ms): samples were \
             discarded, not consumed in real time by a device",
            cue.slug(),
            elapsed,
            entry.duration_ms
        );
    }
}

fn bank_entry<'a>(
    bank: &'a [editor_bevy::player_presentation::CueBankEntry; 3],
    cue: AudioCue,
) -> &'a editor_bevy::player_presentation::CueBankEntry {
    &bank[AudioCue::ALL.iter().position(|c| *c == cue).expect("cue in ALL")]
}
