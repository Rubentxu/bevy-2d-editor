//! TASK-798 — the composed sprite case as ONE verifiable Rust
//! operation: one atomic batch transform over two frames plus the
//! flattened export of the second frame, without driving the GUI.
//!
//! The Rust-service and scene-CLI channels are exercised here
//! against identical seeded projects; the SDK-server, MCP and
//! Code Mode channels run the same case in their own harness
//! files (`sdk_persistent_server`, `mcp_stdio`, `code_mode`).
//! WebMCP is declared NOT_RUN for this operation (native project
//! files; host delivery) and pinned by the discovery test below.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::scene_cli::execute;
use editor_application::sprite_cli::{
    SpriteComposeExportError, SpriteComposeExportRequest, apply_batch_op,
    compose_export_sprite_frame, load_sprite_sidecar, save_sprite_sidecar,
};
use editor_bevy::operation_log::ProcessorApply;
use editor_model::revision::revision_of_bytes;
use editor_model::sprite::{
    BatchTransform, SpriteDocument, SpriteFrame, SpriteLayer, batch_transform_op, sprite_revision,
};
use editor_protocol::{
    CapabilityEffect, CapabilitySurface, CheckedOutcome, SessionAvailability, channel_view,
    derived_codemode_tools, derived_mcp_tools, derived_webmcp_tools, passport_by_id, passports,
};

/// Unique temp directory, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "sprite-compose798-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Two frames with distinct durations and pixels: frame 0 carries
/// two marker pixels; frame 1 stacks a translucent top layer over
/// a bottom layer, so the flattened export proves composition
/// (source-over), not a raw layer copy.
fn fixture_doc() -> SpriteDocument {
    let mut doc = SpriteDocument::new(4, 2, 10);
    doc.frames[0].duration_ms = 100;
    doc.frames[0].layers[0].pixels[0] = [255, 0, 0, 255]; // (0,0)
    doc.frames[0].layers[0].pixels[7] = [0, 0, 255, 255]; // (3,1)
    let mut frame1 = SpriteFrame::new(250, 4, 2);
    frame1.layers[0].pixels[0] = [0, 255, 0, 255]; // (0,0)
    frame1.layers[0].pixels[1] = [0, 0, 255, 255]; // (1,0) bottom blue
    let mut fx = SpriteLayer::new("fx", 4, 2);
    fx.pixels[1] = [255, 0, 0, 128]; // (1,0) translucent red top
    fx.pixels[6] = [255, 255, 255, 255]; // (2,1)
    frame1.layers.push(fx);
    doc.frames.push(frame1);
    doc
}

/// Independent oracle: apply the same batch by hand through the
/// pure sprite core and flatten frame 1. Returns the expected
/// document, the flattened RGBA bytes, and their content hash.
fn expected_after_flip_h(doc: &SpriteDocument) -> (SpriteDocument, Vec<u8>, String) {
    let mut expected = doc.clone();
    apply_batch_op(
        &mut expected,
        &batch_transform_op(&[0, 1], BatchTransform::FlipH),
    )
    .expect("oracle batch applies");
    let flat = expected.flatten_frame(1).expect("oracle flatten");
    let mut bytes = Vec::new();
    for px in &flat {
        bytes.extend_from_slice(px);
    }
    let hash = revision_of_bytes(&bytes);
    (expected, bytes, hash)
}

const SPRITE_REL: &str = "sprites/hero.sprite.json";
const PNG_REL: &str = "sprites/hero-frame1.png";

struct Seeded {
    _root: TempDir,
    project: PathBuf,
    sidecar: PathBuf,
    sidecar_bytes: Vec<u8>,
    revision: String,
}

fn seed(tag: &str) -> Seeded {
    let root = TempDir::new(tag);
    let project = root.path().join("project");
    let sidecar = project.join(SPRITE_REL);
    std::fs::create_dir_all(sidecar.parent().unwrap()).unwrap();
    let doc = fixture_doc();
    save_sprite_sidecar(&doc, &sidecar).expect("seed sidecar");
    let sidecar_bytes = std::fs::read(&sidecar).unwrap();
    let revision = sprite_revision(&doc);
    Seeded {
        _root: root,
        project,
        sidecar,
        sidecar_bytes,
        revision,
    }
}

fn service_request<'a>(
    seeded: &'a Seeded,
    expected_revision: Option<&'a str>,
    export_frame: usize,
) -> SpriteComposeExportRequest<'a> {
    SpriteComposeExportRequest {
        project_dir: &seeded.project,
        sprite: Path::new(SPRITE_REL),
        transform: BatchTransform::FlipH,
        frames: None,
        tag: None,
        all: true,
        export_frame,
        expected_revision,
        png_out: Path::new(PNG_REL),
    }
}

/// AC1 (Rust service axis): one batch request composes both
/// frames and exports the second flattened; one independent
/// re-read verifies pixels, durations and revision.
#[test]
fn rust_service_composes_two_frames_and_exports_second() {
    let seeded = seed("svc-happy");
    let doc = fixture_doc();
    let (expected_doc, expected_bytes, expected_hash) = expected_after_flip_h(&doc);

    let outcome = compose_export_sprite_frame(&service_request(&seeded, Some(&seeded.revision), 1))
        .expect("compose+export succeeds");
    assert_eq!(outcome.reference, SPRITE_REL);
    assert_eq!(outcome.revision_before, seeded.revision);
    assert_eq!(outcome.frames_transformed, 2);
    assert_eq!(outcome.export_frame, 1);
    assert_eq!((outcome.width, outcome.height), (4, 2));
    assert_eq!(outcome.durations_ms, vec![100, 250]);
    assert_eq!(outcome.pixels_hash, expected_hash);
    assert_ne!(outcome.revision_after, seeded.revision);
    assert_eq!(outcome.revision_after, sprite_revision(&expected_doc));

    // Exported PNG decodes to the flattened second frame exactly.
    let png = seeded.project.join(PNG_REL);
    assert_eq!(outcome.png_path, png);
    let decoded = image::open(&png).expect("png opens").to_rgba8();
    assert_eq!(decoded.dimensions(), (4, 2));
    assert_eq!(decoded.as_raw().as_slice(), expected_bytes.as_slice());

    // Independent read: the sidecar on disk is the oracle document.
    let stored = load_sprite_sidecar(&seeded.sidecar).expect("sidecar re-reads");
    assert_eq!(stored, expected_doc);
    let stored_flat = stored.flatten_frame(1).unwrap();
    let mut stored_bytes = Vec::new();
    for px in &stored_flat {
        stored_bytes.extend_from_slice(px);
    }
    assert_eq!(stored_bytes, expected_bytes);
}

fn cli_args(seeded: &Seeded, expected_revision: &str, extra: &[&str]) -> Vec<String> {
    let mut args = vec![
        "sprite-compose-export".to_string(),
        "--project-dir".to_string(),
        seeded.project.display().to_string(),
        "--sprite".to_string(),
        SPRITE_REL.to_string(),
        "--op".to_string(),
        "flip-h".to_string(),
        "--all".to_string(),
        "--export-frame".to_string(),
        "1".to_string(),
        "--expected-revision".to_string(),
        expected_revision.to_string(),
        "--png-out".to_string(),
        PNG_REL.to_string(),
    ];
    args.extend(extra.iter().map(|s| s.to_string()));
    args
}

/// AC1+AC2 (CLI axis): the same case through the scene-CLI
/// dispatch yields the same pixels hash, durations and revisions
/// as the Rust service oracle.
#[test]
fn cli_composes_two_frames_and_exports_second() {
    let seeded = seed("cli-happy");
    let doc = fixture_doc();
    let (expected_doc, expected_bytes, expected_hash) = expected_after_flip_h(&doc);

    let result = execute(cli_args(&seeded, &seeded.revision, &[]), ProcessorApply);
    assert_eq!(result.exit_code, 0, "stderr: {}", result.stderr);
    let env: serde_json::Value = serde_json::from_str(&result.stdout).expect("envelope");
    assert_eq!(env["ok"], true);
    assert_eq!(env["command"], "sprite-compose-export");
    assert_eq!(env["reference"], SPRITE_REL);
    assert_eq!(env["revision_before"], seeded.revision);
    assert_eq!(env["frames_transformed"], 2);
    assert_eq!(env["export_frame"], 1);
    assert_eq!(env["width"], 4);
    assert_eq!(env["height"], 2);
    assert_eq!(env["durations_ms"], serde_json::json!([100, 250]));
    assert_eq!(env["pixels_hash"], expected_hash);
    assert_eq!(env["revision_after"], sprite_revision(&expected_doc));

    let png = seeded.project.join(PNG_REL);
    let decoded = image::open(&png).expect("png opens").to_rgba8();
    assert_eq!(decoded.as_raw().as_slice(), expected_bytes.as_slice());
    let stored = load_sprite_sidecar(&seeded.sidecar).expect("sidecar re-reads");
    assert_eq!(stored, expected_doc);
}

fn assert_untouched(seeded: &Seeded) {
    assert_eq!(
        std::fs::read(&seeded.sidecar).unwrap(),
        seeded.sidecar_bytes,
        "rejection must not rewrite the sidecar"
    );
    let stored = load_sprite_sidecar(&seeded.sidecar).expect("independent re-read");
    assert_eq!(stored, fixture_doc(), "document unchanged after rejection");
    assert!(
        !seeded.project.join(PNG_REL).exists(),
        "rejection must not write the export PNG"
    );
}

/// AC3 (Rust service + CLI axes): invalid input, stale revision
/// and escape attempts reject equivalently on both channels with
/// zero writes and an independent read proving the document is
/// untouched.
#[test]
fn rejections_write_nothing_on_service_and_cli() {
    // Stale expected revision.
    let seeded = seed("rej-stale");
    let stale = "0".repeat(64);
    let err = compose_export_sprite_frame(&service_request(&seeded, Some(&stale), 1)).unwrap_err();
    assert!(
        matches!(err, SpriteComposeExportError::RevisionConflict { .. }),
        "service stale digest: {err:?}"
    );
    let cli = execute(cli_args(&seeded, &stale, &[]), ProcessorApply);
    assert_eq!(cli.exit_code, 4, "stderr: {}", cli.stderr);
    let cli_err: serde_json::Value = serde_json::from_str(&cli.stderr).unwrap();
    assert_eq!(cli_err["error"]["code"], "revision_conflict");
    assert_untouched(&seeded);

    // Export frame out of range (document has frames 0..=1).
    let seeded = seed("rej-export-frame");
    let err = compose_export_sprite_frame(&service_request(&seeded, Some(&seeded.revision), 2))
        .unwrap_err();
    assert!(
        matches!(err, SpriteComposeExportError::InvalidInput(_)),
        "service export-frame digest: {err:?}"
    );
    assert_untouched(&seeded);

    // Selector frame out of range rejects through the batch too.
    let seeded = seed("rej-selector");
    let mut request = service_request(&seeded, Some(&seeded.revision), 1);
    request.frames = Some("7");
    request.all = false;
    let err = compose_export_sprite_frame(&request).unwrap_err();
    assert!(
        matches!(err, SpriteComposeExportError::InvalidInput(_)),
        "service selector digest: {err:?}"
    );
    request.frames = None;
    let err = compose_export_sprite_frame(&request).unwrap_err();
    assert!(
        matches!(
            err,
            SpriteComposeExportError::InvalidInput(ref m) if m.contains("exactly one")
        ),
        "service missing-selector digest: {err:?}"
    );
    assert_untouched(&seeded);

    // CLI invalid transform slug + export-frame escape via argv.
    let seeded = seed("rej-cli");
    let mut bad_slug = cli_args(&seeded, &seeded.revision, &[]);
    let op_at = bad_slug.iter().position(|a| a == "--op").unwrap();
    bad_slug[op_at + 1] = "spin".to_string();
    let cli = execute(bad_slug, ProcessorApply);
    assert_eq!(cli.exit_code, 5, "stderr: {}", cli.stderr);
    let cli_err: serde_json::Value = serde_json::from_str(&cli.stderr).unwrap();
    assert_eq!(cli_err["error"]["code"], "invalid_input");
    let mut bad_frame = cli_args(&seeded, &seeded.revision, &[]);
    let frame_at = bad_frame.iter().position(|a| a == "--export-frame").unwrap();
    bad_frame[frame_at + 1] = "9".to_string();
    let cli = execute(bad_frame, ProcessorApply);
    assert_eq!(cli.exit_code, 5, "stderr: {}", cli.stderr);
    assert_untouched(&seeded);

    // PNG output escaping the project is refused before writes.
    let seeded = seed("rej-escape");
    let mut request = service_request(&seeded, Some(&seeded.revision), 1);
    request.png_out = Path::new("../escape798.png");
    let err = compose_export_sprite_frame(&request).unwrap_err();
    assert!(
        matches!(err, SpriteComposeExportError::OutsideProject(_)),
        "service escape digest: {err:?}"
    );
    assert!(
        !seeded.project.parent().unwrap().join("escape798.png").exists(),
        "escape must never land outside the project"
    );
    assert_untouched(&seeded);

    // Removed origin sidecar.
    let seeded = seed("rej-missing");
    let mut request = service_request(&seeded, None, 1);
    request.sprite = Path::new("sprites/nope.sprite.json");
    let err = compose_export_sprite_frame(&request).unwrap_err();
    assert!(
        matches!(err, SpriteComposeExportError::OriginMissing { .. }),
        "service missing digest: {err:?}"
    );
    let mut args = cli_args(&seeded, &seeded.revision, &[]);
    let sprite_at = args.iter().position(|a| a == "--sprite").unwrap();
    args[sprite_at + 1] = "sprites/nope.sprite.json".to_string();
    let cli = execute(args, ProcessorApply);
    assert_eq!(cli.exit_code, 3, "stderr: {}", cli.stderr);
    let cli_err: serde_json::Value = serde_json::from_str(&cli.stderr).unwrap();
    assert_eq!(cli_err["error"]["code"], "not_found");
    assert_untouched(&seeded);
}

/// AC1 (discovery) + AC2 (WebMCP NOT_RUN): the passport describes
/// input contract, effect, permission and surfaces; the derived
/// MCP/Code Mode tool lists carry the operation, the WebMCP list
/// does not (native files are delivered to the host — no browser
/// filesystem capability is minted), and the channel view reads
/// not-run on WebMCP without upgrading static evidence.
#[test]
fn discovery_describes_operation_and_webmcp_is_not_run() {
    let all = passports();
    let passport = passport_by_id(&all, "sprite.compose_export").expect("passport exists");
    assert_eq!(passport.contract, "editor-scene-cli sprite-compose-export");
    assert_eq!(passport.effect, CapabilityEffect::ExternalWrite);
    assert_eq!(passport.required_permission, "project.external-write");
    assert!(passport.implemented && passport.authorized);
    assert_eq!(
        passport.surfaces,
        &[
            CapabilitySurface::Cli,
            CapabilitySurface::Sdk,
            CapabilitySurface::Mcp,
            CapabilitySurface::CodeMode,
        ]
    );

    let mcp_names: Vec<String> = derived_mcp_tools().into_iter().map(|(n, _)| n).collect();
    assert!(
        mcp_names.iter().any(|n| n == "sprite.compose_export"),
        "MCP derivation must carry the operation"
    );
    let codemode_names: Vec<String> = derived_codemode_tools()
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert!(
        codemode_names.iter().any(|n| n == "sprite.compose_export"),
        "Code Mode derivation must carry the operation"
    );
    let webmcp_names: Vec<String> = derived_webmcp_tools()
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert!(
        !webmcp_names.iter().any(|n| n == "sprite.compose_export"),
        "WebMCP derivation must NOT carry a native-files operation"
    );

    let view = channel_view(passport, Some(CapabilitySurface::WebMcp), false, None);
    assert_eq!(view.session_availability, SessionAvailability::NotOnSurface);
    assert_eq!(view.last_effect_outcome(), CheckedOutcome::NotRun);
    assert!(view.session_cause.contains("sprite.compose_export"));
}
