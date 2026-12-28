//! TASK-594 (AF-01 R22): discover whether a piece is
//! available, prepared and tested — one intention query over
//! the current inventory, deriving every axis from its real
//! source (TASK-593 node table, derived passports, resolved
//! gallery entries + previews), never from a second table.
//!
//! - AC1: `gallery.preview` before/after installing in a
//!   staged copy: the operation answers `ok` both times;
//!   `ready` (prepared) is what changes, with the missing
//!   kit named before the install.
//! - AC2: game/sensor/actuator pieces per destination
//!   (593 holes report not-prepared with cause); appearing
//!   in the inventory attributes no permission.
//! - AC3: parameters, example and short test for one entry
//!   revision agree across the agent lane (SDK core + CLI)
//!   and the bytes lane the GUI bridge resolves through.
//! - AC4: `runtime.inspect` is announced only on its true
//!   SDK surface; `session.inspect` is never invented.
//!
//! Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-application --test piece_discovery`

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use editor_application::discovery::{PieceKind, PieceQuery, discover_piece};
use editor_application::gallery::{
    GalleryInstantiateRequest, GalleryPreviewRequest, resolve_entry_from_source_bytes,
};
use editor_application::scene_cli::{ExecResult, execute};
use editor_application::scene_service::SceneService;
use editor_bevy::operation_log::ProcessorApply;
use editor_protocol::CapabilitySurface;
use serde_json::{Value, json};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-piece594-{tag}-{}-{n}-{nanos}",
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

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn copy_tree(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let target = dst.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// Stage a mini gallery root *inside* the project (the CLI
/// within-project rule): manifests, the shipped packages
/// they present, and the test files they cite — the AC1
/// "copy" this test installs into.
fn stage_gallery(project: &Path) {
    let repo = repo_root();
    copy_tree(&repo.join("gallery"), &project.join("gallery"));
    copy_tree(
        &repo.join("kits/platformer"),
        &project.join("kits/platformer"),
    );
    copy_tree(
        &repo.join("kits/generators"),
        &project.join("kits/generators"),
    );
    copy_tree(
        &repo.join("examples/composition-lab"),
        &project.join("examples/composition-lab"),
    );
    let tests_dst = project.join("crates/editor-application/tests");
    std::fs::create_dir_all(&tests_dst).unwrap();
    for file in [
        "design_lens.rs",
        "composition_lab.rs",
        "generators.rs",
        "gallery.rs",
    ] {
        std::fs::copy(
            repo.join("crates/editor-application/tests").join(file),
            tests_dst.join(file),
        )
        .unwrap();
    }
}

fn run(args: &[&str]) -> ExecResult {
    execute(args.iter().map(|s| s.to_string()).collect(), ProcessorApply)
}

fn ok(args: &[&str]) -> Value {
    let out = run(args);
    assert_eq!(
        out.exit_code, 0,
        "expected success for {args:?}, stdout: {} stderr: {}",
        out.stdout, out.stderr
    );
    serde_json::from_str(&out.stdout).expect("stdout is JSON")
}

const KIT_ENTRY: &str = "gallery.platformer-kit";
const CREATURE_ENTRY: &str = "gallery.character-creature";
const FRAGMENT_ENTRY: &str = "gallery.platformer-fragment";

fn node_query(piece: &str, destination: &str) -> PieceQuery {
    PieceQuery {
        piece: piece.to_string(),
        kind: PieceKind::LogicNode,
        destination: Some(destination.to_string()),
        surface: None,
    }
}

fn capability_query(piece: &str, surface: CapabilitySurface) -> PieceQuery {
    PieceQuery {
        piece: piece.to_string(),
        kind: PieceKind::Capability,
        destination: None,
        surface: Some(surface),
    }
}

/// AC2: sensor/actuator (and controller) pieces per
/// destination, derived from the TASK-593 executor table —
/// the inherited holes (health output unapplied outside
/// headless, positional sensors inert outside preview)
/// report not-prepared/not-tested with cause.
#[test]
fn nodes_report_per_destination_preparation_from_executor_table() {
    let passports = editor_protocol::passports();
    let cases: &[(&str, &str, bool)] = &[
        ("sensor.always", "export", true),
        ("sensor.key_pressed", "window", true),
        ("sensor.collision", "preview", true),
        ("sensor.collision", "window", false),
        ("sensor.proximity", "export", false),
        ("sensor.animation_marker", "headless", false),
        ("controller.compare", "export", true),
        ("actuator.set_velocity", "export", true),
        ("actuator.apply_impulse", "window", true),
        ("actuator.translate", "preview", true),
        ("actuator.translate", "export", false),
        ("actuator.set_animation", "window", false),
        ("actuator.modify_health", "preview", false),
        ("actuator.modify_health", "headless", true),
        ("actuator.modify_health", "export", false),
        ("actuator.emit_signal", "preview", false),
    ];
    for (piece, destination, prepared) in cases {
        let status = discover_piece(&node_query(piece, destination), &passports, &[], None);
        assert!(status.available, "{piece}@{destination}: {status:?}");
        assert_eq!(
            status.prepared, *prepared,
            "{piece}@{destination}: {status:?}"
        );
        assert_eq!(
            status.tested, *prepared,
            "{piece}@{destination}: {status:?}"
        );
        if !prepared {
            assert!(
                !status.blockers.is_empty(),
                "{piece}@{destination} must name its cause"
            );
        }
    }

    let unknown = discover_piece(
        &node_query("actuator.bogus_xyz", "preview"),
        &passports,
        &[],
        None,
    );
    assert!(!unknown.available && !unknown.prepared && !unknown.tested);
}

/// AC2 (permission half) + AC4: inventory presence reports
/// the required permission without granting it, and the
/// SDK-only runtime session is announced only as such.
#[test]
fn capabilities_report_permission_without_grant_and_true_surface() {
    let passports = editor_protocol::passports();

    let read = discover_piece(
        &capability_query("gallery.preview", CapabilitySurface::Cli),
        &passports,
        &[],
        None,
    );
    assert!(read.available && read.prepared && read.tested, "{read:?}");
    assert_eq!(read.required_permission.as_deref(), Some("project.read"));

    let write = discover_piece(
        &capability_query("gallery.instantiate", CapabilitySurface::Mcp),
        &passports,
        &[],
        None,
    );
    assert!(
        write.available && write.prepared && write.tested,
        "{write:?}"
    );
    assert_eq!(write.required_permission.as_deref(), Some("project.write"));
    assert!(
        write.notes.iter().any(|n| n.contains("does not grant")),
        "appearance in inventory must not attribute permission: {:?}",
        write.notes
    );

    // TASK-271 surface truth: selection.resolve is CLI/SDK
    // only — announcing it on MCP would attribute exposure
    // the passport exception explicitly denies.
    let selection_mcp = discover_piece(
        &capability_query("selection.resolve", CapabilitySurface::Mcp),
        &passports,
        &[],
        None,
    );
    assert!(
        !selection_mcp.prepared && !selection_mcp.tested,
        "{selection_mcp:?}"
    );
    assert!(
        selection_mcp.blockers[0].contains("not prepared on surface"),
        "{:?}",
        selection_mcp.blockers
    );

    // AC4: runtime.inspect exists only as the SDK transport
    // method; its passport is SDK-only with the MCP exception.
    let sdk = discover_piece(
        &capability_query("runtime.inspect", CapabilitySurface::Sdk),
        &passports,
        &[],
        None,
    );
    assert_eq!(sdk.resolved_id, "editor-sdk.runtime-session");
    assert!(sdk.available && sdk.prepared && sdk.tested, "{sdk:?}");
    for surface in [CapabilitySurface::Mcp, CapabilitySurface::Gui] {
        let status = discover_piece(
            &capability_query("runtime.inspect", surface),
            &passports,
            &[],
            None,
        );
        assert!(
            status.available && !status.prepared && !status.tested,
            "{surface:?}: {status:?}"
        );
    }
    let invented = discover_piece(
        &capability_query("session.inspect", CapabilitySurface::Sdk),
        &passports,
        &[],
        None,
    );
    assert!(!invented.available && !invented.prepared && !invented.tested);
}

/// AC1: gallery.preview in a staged copy, before and after
/// installing the kit the fragment depends on. The CLI
/// envelope answers `ok: true` both times; `ready` — and
/// with it the piece's prepared/tested axes — is what
/// changes, and the pre-install blocker names the kit.
#[test]
fn gallery_preview_ok_stays_true_while_ready_flips_after_install_in_copy() {
    let dir = TempDir::new("ac1");
    stage_gallery(dir.path());
    let root = dir.path().to_path_buf();
    let project = dir.path().to_str().unwrap().to_string();
    let service = SceneService::open_project(dir.path()).expect("open project");
    let passports = editor_protocol::passports();
    let request = GalleryPreviewRequest {
        seed: Some(42),
        ..GalleryPreviewRequest::default()
    };

    // Before: fragment generator without kit.platformer.
    let entry_before = service
        .gallery_describe(&root, FRAGMENT_ENTRY)
        .expect("describe fragment");
    assert!(entry_before.resolves, "notes: {:?}", entry_before.notes);
    let preview_before = service
        .gallery_preview(&root, FRAGMENT_ENTRY, &request)
        .expect("preview fragment before install");
    assert!(!preview_before.ready);
    let cli_before = ok(&[
        "gallery-preview",
        "--project-dir",
        &project,
        "--id",
        FRAGMENT_ENTRY,
        "--seed",
        "42",
    ]);
    assert_eq!(
        cli_before["ok"],
        json!(true),
        "operation executed: {cli_before}"
    );
    assert_eq!(cli_before["preview"]["ready"], json!(false));

    let status_before = discover_piece(
        &PieceQuery {
            piece: FRAGMENT_ENTRY.to_string(),
            kind: PieceKind::GalleryEntry,
            destination: None,
            surface: None,
        },
        &passports,
        std::slice::from_ref(&entry_before),
        Some(&preview_before),
    );
    assert_eq!(
        status_before.operation_ok,
        Some(true),
        "ok ≠ ready: {status_before:?}"
    );
    assert!(!status_before.prepared && !status_before.tested);
    assert!(
        status_before
            .blockers
            .iter()
            .any(|b| b.contains("kit.platformer")),
        "blocker must name the missing kit: {:?}",
        status_before.blockers
    );

    // Install the kit into the copy, then preview again.
    service
        .gallery_instantiate(
            &root,
            &GalleryInstantiateRequest {
                entry_id: KIT_ENTRY.to_string(),
                preview: GalleryPreviewRequest::default(),
            },
        )
        .expect("instantiate kit");
    let entry_after = service
        .gallery_describe(&root, FRAGMENT_ENTRY)
        .expect("describe fragment after");
    let preview_after = service
        .gallery_preview(&root, FRAGMENT_ENTRY, &request)
        .expect("preview fragment after install");
    assert!(
        preview_after.ready,
        "blockers: {:?}",
        preview_after.blockers
    );
    let cli_after = ok(&[
        "gallery-preview",
        "--project-dir",
        &project,
        "--id",
        FRAGMENT_ENTRY,
        "--seed",
        "42",
    ]);
    assert_eq!(cli_after["ok"], json!(true));
    assert_eq!(cli_after["preview"]["ready"], json!(true));

    let status_after = discover_piece(
        &PieceQuery {
            piece: FRAGMENT_ENTRY.to_string(),
            kind: PieceKind::GalleryEntry,
            destination: None,
            surface: None,
        },
        &passports,
        std::slice::from_ref(&entry_after),
        Some(&preview_after),
    );
    assert_eq!(status_after.operation_ok, Some(true));
    assert!(
        status_after.available && status_after.prepared && status_after.tested,
        "{status_after:?}"
    );
    assert!(status_after.blockers.is_empty());
}

/// AC3: for the same entry revision (same manifest bytes),
/// parameters, example and short test are identical on the
/// agent lane (SDK describe + CLI describe) and on the
/// bytes lane `editor-wasm`'s gallery bridge resolves
/// through for the GUI — one manifest, one answer.
#[test]
fn same_revision_parameters_example_and_test_across_agent_and_gui_lanes() {
    let dir = TempDir::new("ac3");
    stage_gallery(dir.path());
    let root = dir.path().to_path_buf();
    let project = dir.path().to_str().unwrap().to_string();
    let service = SceneService::open_project(dir.path()).expect("open project");
    let passports = editor_protocol::passports();

    // Agent lane, SDK core (the core the CLI/MCP dispatch wraps).
    let native = service
        .gallery_describe(&root, CREATURE_ENTRY)
        .expect("describe creature");
    assert!(native.resolves, "notes: {:?}", native.notes);
    let native_status = discover_piece(
        &PieceQuery {
            piece: CREATURE_ENTRY.to_string(),
            kind: PieceKind::GalleryEntry,
            destination: None,
            surface: Some(CapabilitySurface::Gui),
        },
        &passports,
        std::slice::from_ref(&native),
        None,
    );
    // GUI surface still *obtains* the three fields (AC3),
    // while installation preparation stays native (declared).
    assert!(native_status.available && !native_status.prepared);
    assert!(
        native_status.parameters_schema.is_some()
            && native_status.example.is_some()
            && native_status.short_test.is_some(),
        "{native_status:?}"
    );

    // Agent lane, CLI describe envelope carries the same fields.
    let cli = ok(&[
        "gallery-describe",
        "--project-dir",
        &project,
        "--id",
        CREATURE_ENTRY,
    ]);
    assert_eq!(cli["ok"], json!(true));
    assert_eq!(
        cli["entry"]["manifest"]["example"],
        json!(native.manifest.example)
    );
    // TASK-629: the historical key must NOT be emitted any more (it
    // still parses on input via serde alias; output uses `example`).
    assert!(cli["entry"]["manifest"].get("sdk_example").is_none());
    assert_eq!(
        cli["entry"]["manifest"]["test_ref"]["command"],
        json!(native.manifest.test_ref.command)
    );

    // GUI lane: the wasm bridge resolves the same manifest
    // bytes against the same source bytes
    // (`resolve_entry_from_source_bytes`, gallery_bridge.rs).
    let source_path = root
        .join(&native.manifest.source.path)
        .join("generator.json");
    let source_bytes = std::fs::read(&source_path).expect("creature generator.json");
    let bytes_entry =
        resolve_entry_from_source_bytes(&native.manifest, Some(&source_bytes), Some(true));
    let bytes_status = discover_piece(
        &PieceQuery {
            piece: CREATURE_ENTRY.to_string(),
            kind: PieceKind::GalleryEntry,
            destination: None,
            surface: Some(CapabilitySurface::Gui),
        },
        &passports,
        std::slice::from_ref(&bytes_entry),
        None,
    );
    assert_eq!(
        bytes_status.parameters_schema, native_status.parameters_schema,
        "same revision must give the same parameters on both lanes"
    );
    assert_eq!(bytes_status.example, native_status.example);
    assert_eq!(bytes_status.short_test, native_status.short_test);
    assert_eq!(bytes_status.resolved_id, native_status.resolved_id);
}
