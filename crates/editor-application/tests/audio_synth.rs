//! TASK-226 integration tests for the procedural audio synth
//! (C20) over the C09 generator registry.
//!
//! Always-run: the shipped manifest installs and discovers
//! (`gen.audio.synth`, seed-sensitive, native), execution
//! returns canonical WAV bytes identical to the direct model
//! render, determinism (hash twice), seed sensitivity on the
//! noise preset, schema-layer rejection, C02 publication of
//! the WAV candidate, and the SDK-side metadata render
//! (loop points + markers aligned to the buffer).
//!
//! NOT_RUN (declared in the application module docs): sandbox
//! JS twin (binary WAV exceeds the Code Mode transport cap),
//! GUI/DSL/WebMCP surfaces, audible playback headless.
//!
//! Run: `bld rust cargo test -p editor-application --test audio_synth`

use std::path::{Path, PathBuf};

use editor_application::InMemoryProjectStore;
use editor_application::extension::ExtensionRegistry;
use editor_application::extension::generator::audio_synth::render_audio_sound;
use editor_application::extension::generator::{
    GenerateAndPublishRequest, GeneratorClass, GeneratorError, GeneratorRegistry, PermissionGrants,
    describe_generator, execute_and_publish, execute_candidate, install_generator_from_dir,
    list_generators, parse_generator_manifest,
};
use editor_model::audio_synth::{
    AUDIO_GENERATOR_ID, AUDIO_NATIVE_ENTRY, AudioPreset, import_wav_pcm16_mono, render_audio,
};
use editor_model::recipes::{DerivativeId, RecipeRegistry};
use editor_model::time::Timestamp;
use serde_json::{Value, json};

fn repo_generator_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("kits/generators")
        .join("audio-synth")
}

fn setup() -> (InMemoryProjectStore, ExtensionRegistry, GeneratorRegistry) {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut registry = GeneratorRegistry::with_builtins();
    let summary = install_generator_from_dir(
        &store,
        &mut extensions,
        &mut registry,
        &repo_generator_dir(),
        PermissionGrants::default(),
    )
    .expect("install audio-synth kit");
    assert_eq!(summary.id, AUDIO_GENERATOR_ID);
    assert_eq!(summary.class, GeneratorClass::Native);
    assert_eq!(summary.entry, AUDIO_NATIVE_ENTRY);
    (store, extensions, registry)
}

#[test]
fn shipped_manifest_is_valid_and_matches_model() {
    let bytes = std::fs::read(repo_generator_dir().join("generator.json")).unwrap();
    let manifest = parse_generator_manifest(&bytes).unwrap();
    manifest.validate().unwrap();
    assert_eq!(manifest.id, AUDIO_GENERATOR_ID);
    assert_eq!(manifest.entry, AUDIO_NATIVE_ENTRY);
    assert_eq!(manifest.class, GeneratorClass::Native);
    assert!(manifest.seed_sensitive, "noise rendering is seed-driven");
    let props = &manifest.parameters_schema["properties"];
    // Every preset slug is a declared schema enum value.
    let preset_enum = props["preset"]["enum"].as_array().unwrap();
    for preset in AudioPreset::ALL {
        assert!(
            preset_enum.iter().any(|v| v == preset.slug()),
            "preset {} missing from schema enum",
            preset.slug()
        );
    }
}

#[test]
fn installs_discovers_and_executes_to_canonical_wav() {
    let (store, mut extensions, mut registry) = setup();
    let listed = list_generators(&store, &mut registry, &mut extensions).unwrap();
    assert!(
        listed.iter().any(|g| g.id == AUDIO_GENERATOR_ID),
        "listed {AUDIO_GENERATOR_ID}"
    );
    let described =
        describe_generator(&store, &mut registry, &mut extensions, AUDIO_GENERATOR_ID).unwrap();
    assert!(described.seed_sensitive);
    assert!(described.parameters_schema["properties"]["duration_ms"].is_object());

    // Registry candidate == direct model render, byte for byte.
    let candidate = execute_candidate(
        &registry,
        AUDIO_GENERATOR_ID,
        Some(42),
        &json!({ "preset": "jump" }),
    )
    .unwrap();
    let direct_params = AudioPreset::Jump.params();
    let direct = render_audio(&editor_model::audio_synth::AudioSynthParams {
        seed: Some(42),
        ..direct_params
    })
    .unwrap();
    assert_eq!(candidate.bytes, direct.wav_bytes);
    assert_eq!(&candidate.bytes[0..4], b"RIFF");
    // The candidate is a consumable WAV: our own importer reads
    // back exactly the rendered samples.
    let imported = import_wav_pcm16_mono(&candidate.bytes).unwrap();
    assert_eq!(imported.samples, direct.samples);
    assert_eq!(imported.sample_rate_hz, 22_050);
}

#[test]
fn determinism_hash_twice_and_seed_sensitivity() {
    let (_store, _extensions, registry) = setup();
    let params = json!({ "preset": "explosion" });
    let a = execute_candidate(&registry, AUDIO_GENERATOR_ID, Some(42), &params).unwrap();
    let b = execute_candidate(&registry, AUDIO_GENERATOR_ID, Some(42), &params).unwrap();
    assert_eq!(a.sha256_hex, b.sha256_hex, "hash twice");
    assert_eq!(a.bytes, b.bytes, "bytes twice");
    let other = execute_candidate(&registry, AUDIO_GENERATOR_ID, Some(43), &params).unwrap();
    assert_ne!(a.sha256_hex, other.sha256_hex, "noise must follow the seed");
}

#[test]
fn schema_rejects_out_of_range_and_unknown_params() {
    let (_store, _extensions, registry) = setup();
    let err = execute_candidate(
        &registry,
        AUDIO_GENERATOR_ID,
        Some(1),
        &json!({ "base_frequency_hz": 99_000.0 }),
    )
    .unwrap_err();
    assert!(
        matches!(err, GeneratorError::InvalidParameter { ref field, .. } if field == "base_frequency_hz"),
        "got {err:?}"
    );
    let err = execute_candidate(
        &registry,
        AUDIO_GENERATOR_ID,
        Some(1),
        &json!({ "bogus": 1 }),
    )
    .unwrap_err();
    assert!(
        matches!(err, GeneratorError::InvalidParameter { ref field, .. } if field == "bogus"),
        "got {err:?}"
    );
    // Missing seed never executes (C09 contract).
    let err = execute_candidate(
        &registry,
        AUDIO_GENERATOR_ID,
        None,
        &json!({ "preset": "coin" }),
    )
    .unwrap_err();
    assert!(
        matches!(err, GeneratorError::MissingSeed { .. }),
        "got {err:?}"
    );
}

#[test]
fn publish_via_c02_keeps_wav_bytes() {
    let (_store, _extensions, registry) = setup();
    let mut recipes = RecipeRegistry::new();
    let request = GenerateAndPublishRequest {
        generator_id: AUDIO_GENERATOR_ID.to_string(),
        derivative_id: "sfx-jump".to_string(),
        seed: Some(7),
        parameters: json!({ "preset": "jump" }),
        expected_revision: None,
        published_at: Timestamp(100),
    };
    let outcome = execute_and_publish(&registry, &mut recipes, &request).unwrap();
    let derivative = DerivativeId::new("sfx-jump");
    let effective = recipes.effective(&derivative).expect("published");
    assert_eq!(effective.content.len() % 2, 0);
    assert_eq!(&effective.content[0..4], b"RIFF");
    assert_eq!(outcome.sha256_hex.len(), 64);
}

#[test]
fn sdk_render_exposes_aligned_loop_and_markers() {
    let params: Value = json!({
        "preset": "custom",
        "waveform": "sine",
        "base_frequency_hz": 330,
        "end_frequency_hz": 330,
        "sweep_ms": 0,
        "duration_ms": 1000,
        "attack_ms": 10,
        "decay_ms": 20,
        "sustain_level": 0.9,
        "release_ms": 970,
        "loop_enabled": true,
        "loop_start_ms": 0,
        "loop_end_ms": 1000,
        "loop_snap": true,
        "markers": [
            { "name": "start", "at_ms": 0 },
            { "name": "beat", "at_ms": 500 }
        ]
    });
    let sound = render_audio_sound(11, &params).unwrap();
    let meta = &sound.metadata;
    assert_eq!(meta.duration_samples, 22_050);
    let lp = meta.loop_points.expect("loop points");
    assert_eq!(lp.start_sample, 0);
    assert_eq!(lp.end_sample, 22_050);
    assert!(
        (meta.snapped_frequency_hz.unwrap() - 330.0).abs() < 1e-4,
        "330 Hz over 1 s is already whole cycles"
    );
    assert_eq!(meta.markers.len(), 2);
    assert_eq!(meta.markers[1].name, "beat");
    assert_eq!(meta.markers[1].sample, 11_025);
    assert!(
        meta.markers
            .iter()
            .all(|m| m.sample < meta.duration_samples)
    );
    // Registry execution of the same request yields the same WAV.
    let (_store, _extensions, registry) = setup();
    let candidate = execute_candidate(&registry, AUDIO_GENERATOR_ID, Some(11), &params).unwrap();
    assert_eq!(candidate.bytes, sound.wav_bytes);
}
