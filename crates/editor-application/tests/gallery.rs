//! TASK-255 (PG09) focal tests: local composition gallery
//! over existing kits/generators/examples.
//!
//! - SDK: discover, preview, instantiate and remix two
//!   distinct compositions (the platformer kit and the
//!   Composition Lab scene), plus a generator entry; every
//!   shipped entry resolves against its live source.
//! - A dependency conflict (platformer-fragment generator
//!   without `kit.platformer`) blocks preview/instantiate
//!   by name and leaves the project byte-identical.
//! - CLI and MCP (`gallery.*` tools through the shared
//!   scene-CLI dispatch) answer identically to the SDK core;
//!   the CLI enforces the within-project gallery root.
//! - A broken source (missing `kit.json`) resolves false and
//!   blocks preview — drift is declared, never hidden.
//! - Passports declare `[Cli, Sdk, Mcp, CodeMode]`; GUI and
//!   WebMCP surfaces are NOT_RUN (no browser bridge handler
//!   is wired for the gallery — declared, like TASK-249).
//!
//! Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-application --test gallery`

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use editor_application::ProjectStore;
use editor_application::extension::kit::read_installed_kits;
use editor_application::gallery::{
    GalleryInstantiateRequest, GalleryPreviewRequest, GalleryQuery, GalleryRemixRequest,
};
use editor_application::scene_cli::{ExecResult, execute};
use editor_application::scene_service::SceneService;
use editor_bevy::operation_log::ProcessorApply;
use editor_model::remix::{REMIX_PROVENANCE_KEY, fingerprint_json};
use editor_protocol::CapabilitySurface;
use serde_json::{Value, json};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-gallery-{tag}-{}-{n}-{nanos}",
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
/// within-project rule, TASK-182): manifests, the shipped
/// packages they present, and the test files they cite.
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
    copy_tree(
        &repo.join("examples/rust-consumer"),
        &project.join("examples/rust-consumer"),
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

/// Relative-path → bytes snapshot of every visible file in
/// the project (dotfiles are store internals — locks/shadows
/// — and excluded, like `store.list`).
fn project_snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap())
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let rel = path
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                out.insert(rel, std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

const KIT_ENTRY: &str = "gallery.platformer-kit";
const LAB_ENTRY: &str = "gallery.composition-lab";
const CREATURE_ENTRY: &str = "gallery.character-creature";
const BIPED_ENTRY: &str = "gallery.character-biped";
const FRAGMENT_ENTRY: &str = "gallery.platformer-fragment";
const NIVEL_ENTRY: &str = "gallery.nivel-editable";

#[test]
fn sdk_discovers_previews_instantiates_and_remixes_two_compositions() {
    let dir = TempDir::new("sdk");
    let root = repo_root();
    let service = SceneService::open_project(dir.path()).expect("open project");

    // Discover: every shipped entry resolves against its
    // live source package.
    let listed = service
        .gallery_list(&root, &GalleryQuery::default())
        .expect("gallery list");
    assert_eq!(listed.total, 6, "entries: {:?}", listed.entries);
    assert!(listed.entries.iter().all(|e| e.resolves), "{listed:?}");
    for expected in [
        KIT_ENTRY,
        LAB_ENTRY,
        CREATURE_ENTRY,
        BIPED_ENTRY,
        FRAGMENT_ENTRY,
        NIVEL_ENTRY,
    ] {
        assert!(
            listed.entries.iter().any(|e| e.id == expected),
            "missing {expected}: {:?}",
            listed.entries
        );
    }

    // Describe the kit: license, recipe and derived facts
    // come from the real package; the test file exists.
    let kit = service
        .gallery_describe(&root, KIT_ENTRY)
        .expect("describe kit");
    assert!(kit.resolves, "notes: {:?}", kit.notes);
    assert_eq!(kit.manifest.license.as_deref(), Some("MIT OR Apache-2.0"));
    assert_eq!(
        kit.manifest.recipe.ids,
        ["platformer_jump", "proximity_trigger"]
    );
    assert_eq!(kit.source_version.as_deref(), Some("1.0.0"));
    assert!(
        kit.derived_facts
            .iter()
            .any(|f| f.contains("kit.platformer")),
        "{:?}",
        kit.derived_facts
    );
    assert!(root.join(&kit.manifest.test_ref.file).is_file());

    // Describe the Lab scene: derived facts are computed
    // from the document (9 entities incl. Player + 2 Enemy).
    let lab = service
        .gallery_describe(&root, LAB_ENTRY)
        .expect("describe lab");
    assert!(lab.resolves, "notes: {:?}", lab.notes);
    assert_eq!(lab.manifest.recipe.kind, "lab_scenario");
    let fact = lab
        .derived_facts
        .iter()
        .find(|f| f.contains("9 entities"))
        .expect("scene fact");
    assert!(fact.contains("Player") && fact.contains("Enemy"), "{fact}");

    // Preview + instantiate the kit through the SDK core.
    let preview = service
        .gallery_preview(&root, KIT_ENTRY, &GalleryPreviewRequest::default())
        .expect("preview kit");
    assert!(preview.ready, "blockers: {:?}", preview.blockers);
    assert!(
        preview
            .planned_effects
            .iter()
            .any(|e| e.contains("kit.platformer")),
        "{:?}",
        preview.planned_effects
    );
    let outcome = service
        .gallery_instantiate(
            &root,
            &GalleryInstantiateRequest {
                entry_id: KIT_ENTRY.to_string(),
                preview: GalleryPreviewRequest::default(),
            },
        )
        .expect("instantiate kit");
    assert_eq!(outcome.installed_id, "kit.platformer");
    let store: &dyn ProjectStore = service.store().as_ref();
    let kits = read_installed_kits(store).expect("installed kits");
    assert!(kits.iter().any(|k| k.id == "kit.platformer"), "{kits:?}");
    // Second instantiate is now blocked by name (duplicate).
    let again = service
        .gallery_preview(&root, KIT_ENTRY, &GalleryPreviewRequest::default())
        .unwrap();
    assert!(!again.ready);
    assert!(
        again
            .blockers
            .iter()
            .any(|b| b.contains("already installed"))
    );

    // Preview + instantiate the Lab scene; the copy is the
    // editable composition (same entities, same scene id).
    let outcome = service
        .gallery_instantiate(
            &root,
            &GalleryInstantiateRequest {
                entry_id: LAB_ENTRY.to_string(),
                preview: GalleryPreviewRequest::default(),
            },
        )
        .expect("instantiate lab");
    assert_eq!(
        outcome.target_path.as_deref(),
        Some("scenes/composition-lab.scene.json")
    );
    let (_, doc) = service
        .open("scenes/composition-lab.scene.json")
        .expect("open lab");
    assert_eq!(doc.scene_id, "composition-lab");
    assert_eq!(doc.entities.len(), 9);
    assert_eq!(doc.entities.iter().filter(|e| e.name == "Enemy").count(), 2);

    // Remix the Lab scene: independent copy with TASK-251
    // provenance. The Lab declares no license, so the
    // provenance license is None (copied, never invented);
    // the fingerprint is over the source as loaded.
    let source_bytes =
        std::fs::read(root.join("examples/composition-lab/scenes/composition-lab.scene.json"))
            .unwrap();
    let source_doc: editor_model::SceneDocument =
        serde_json::from_slice(&source_bytes).expect("source parses");
    let remix = service
        .gallery_remix(
            &root,
            &GalleryRemixRequest {
                entry_id: LAB_ENTRY.to_string(),
                target_path: "scenes/composition-lab-remix.scene.json".to_string(),
                new_scene_id: "composition-lab-remix".to_string(),
                author: "agent:gallery-test".to_string(),
                at_ms: 1_700_000_000_000,
                reason: "TASK-255 focal test".to_string(),
            },
        )
        .expect("remix lab");
    assert_eq!(remix.provenance.source_asset_id, "composition-lab");
    assert_eq!(remix.provenance.license, None);
    assert_eq!(
        remix.provenance.source_fingerprint,
        fingerprint_json(&source_doc)
    );
    let (_, remixed) = service
        .open("scenes/composition-lab-remix.scene.json")
        .expect("open remix");
    assert_eq!(remixed.scene_id, "composition-lab-remix");
    assert_eq!(remixed.entities.len(), 9);
    let stamped = remixed
        .extension_data
        .get(REMIX_PROVENANCE_KEY)
        .expect("provenance stamped on the copy");
    assert_eq!(stamped["source_asset_id"], json!("composition-lab"));
    assert_eq!(stamped["kind"], json!("independent_copy"));
    // The instantiated source is untouched by the remix.
    let (_, after) = service
        .open("scenes/composition-lab.scene.json")
        .expect("reopen lab");
    assert_eq!(after.scene_id, "composition-lab");
    assert!(!after.extension_data.contains_key(REMIX_PROVENANCE_KEY));

    // Generator entry: seed mandatory at preview, defaults
    // applied, then instantiate installs the real generator.
    let no_seed = service
        .gallery_preview(&root, CREATURE_ENTRY, &GalleryPreviewRequest::default())
        .unwrap();
    assert!(!no_seed.ready);
    assert!(no_seed.blockers.iter().any(|b| b.contains("seed")));
    let outcome = service
        .gallery_instantiate(
            &root,
            &GalleryInstantiateRequest {
                entry_id: CREATURE_ENTRY.to_string(),
                preview: GalleryPreviewRequest {
                    seed: Some(42),
                    ..GalleryPreviewRequest::default()
                },
            },
        )
        .expect("instantiate creature generator");
    assert_eq!(outcome.installed_id, "gen.character.creature");
    assert_eq!(outcome.effective_parameters["size"], json!(120));
    assert_eq!(outcome.effective_parameters["segments"], json!(3));
}

#[test]
fn dependency_conflict_blocks_and_leaves_project_byte_identical() {
    let dir = TempDir::new("conflict");
    let root = repo_root();
    let service = SceneService::open_project(dir.path()).expect("open project");
    let before = project_snapshot(dir.path());

    // The fragment generator depends on kit.platformer,
    // which this fresh project does not have: preview names
    // it, instantiate refuses, and nothing changes.
    let request = GalleryPreviewRequest {
        seed: Some(42),
        ..GalleryPreviewRequest::default()
    };
    let preview = service
        .gallery_preview(&root, FRAGMENT_ENTRY, &request)
        .expect("preview fragment");
    assert!(!preview.ready);
    assert!(
        preview
            .blockers
            .iter()
            .any(|b| b.contains("kit.platformer")),
        "blocker must name the missing dependency: {:?}",
        preview.blockers
    );
    let err = service
        .gallery_instantiate(
            &root,
            &GalleryInstantiateRequest {
                entry_id: FRAGMENT_ENTRY.to_string(),
                preview: request,
            },
        )
        .expect_err("instantiate must refuse on dependency conflict");
    let message = err.to_string();
    assert!(message.contains("kit.platformer"), "{message}");
    assert_eq!(
        project_snapshot(dir.path()),
        before,
        "a refused instantiate must leave the project byte-identical"
    );

    // Installing the kit first unblocks the same request.
    service
        .gallery_instantiate(
            &root,
            &GalleryInstantiateRequest {
                entry_id: KIT_ENTRY.to_string(),
                preview: GalleryPreviewRequest::default(),
            },
        )
        .expect("instantiate kit");
    let outcome = service
        .gallery_instantiate(
            &root,
            &GalleryInstantiateRequest {
                entry_id: FRAGMENT_ENTRY.to_string(),
                preview: GalleryPreviewRequest {
                    seed: Some(42),
                    ..GalleryPreviewRequest::default()
                },
            },
        )
        .expect("instantiate fragment after kit");
    assert_eq!(outcome.installed_id, "gen.platformer.fragment");
}

#[test]
fn broken_source_does_not_resolve_and_blocks_preview() {
    let dir = TempDir::new("broken");
    let root = repo_root();
    // Minimal staged root: only the kit entry, its (missing)
    // source position and its cited test file.
    let stage = dir.path().join("stage");
    std::fs::create_dir_all(stage.join("gallery")).unwrap();
    std::fs::copy(
        root.join("gallery/platformer-kit.gallery.json"),
        stage.join("gallery/platformer-kit.gallery.json"),
    )
    .unwrap();
    let tests_dst = stage.join("crates/editor-application/tests");
    std::fs::create_dir_all(&tests_dst).unwrap();
    std::fs::copy(
        root.join("crates/editor-application/tests/design_lens.rs"),
        tests_dst.join("design_lens.rs"),
    )
    .unwrap();
    let service = SceneService::open_project(dir.path()).expect("open project");
    let entry = service
        .gallery_describe(&stage, KIT_ENTRY)
        .expect("describe broken");
    assert!(!entry.resolves);
    assert!(
        entry.notes.iter().any(|n| n.contains("kit.json")),
        "{:?}",
        entry.notes
    );
    let preview = service
        .gallery_preview(&stage, KIT_ENTRY, &GalleryPreviewRequest::default())
        .unwrap();
    assert!(!preview.ready);
    assert!(
        preview
            .blockers
            .iter()
            .any(|b| b.contains("does not resolve"))
    );
}

#[test]
fn gallery_passports_declare_no_gui_surface_not_run() {
    let passports = editor_protocol::passports();
    for id in [
        "gallery.list",
        "gallery.describe",
        "gallery.preview",
        "gallery.instantiate",
        "gallery.remix",
    ] {
        let passport = passports
            .iter()
            .find(|p| p.id == id)
            .unwrap_or_else(|| panic!("passport {id} must exist"));
        for surface in [
            CapabilitySurface::Cli,
            CapabilitySurface::Sdk,
            CapabilitySurface::Mcp,
            CapabilitySurface::CodeMode,
        ] {
            assert!(
                passport.surfaces.contains(&surface),
                "{id} must declare {surface:?}: {:?}",
                passport.surfaces
            );
        }
        // GUI/WebMCP are NOT_RUN for the gallery (no browser
        // bridge handler wired) — declared, not silently absent.
        assert!(!passport.surfaces.contains(&CapabilitySurface::Gui), "{id}");
        assert!(
            !passport.surfaces.contains(&CapabilitySurface::WebMcp),
            "{id}"
        );
    }
}

// ── Minimal MCP stdio client (pattern from `discovery.rs`) ──

fn server_binary() -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-mcp-server") {
        return PathBuf::from(p);
    }
    let exe = std::env::current_exe().expect("test exe path");
    let candidate = exe
        .parent()
        .and_then(|deps| deps.parent())
        .map(|profile| profile.join("editor-mcp-server"))
        .expect("binary sibling of the test target dir");
    assert!(
        candidate.exists(),
        "MCP server binary at {}",
        candidate.display()
    );
    candidate
}

struct ServerChild(Child);

impl Drop for ServerChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct McpClient {
    _child: ServerChild,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
}

impl McpClient {
    fn spawn(project_dir: &Path) -> Self {
        let mut child = Command::new(server_binary())
            .arg("--project-dir")
            .arg(project_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn editor-mcp-server");
        let stdin = child.stdin.take().expect("child stdin");
        let stdout = child.stdout.take().expect("child stdout");
        let (tx, rx) = channel::<String>();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut client = Self {
            _child: ServerChild(child),
            stdin: Some(stdin),
            lines: rx,
            next_id: 0,
        };
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "task255-test", "version": "0.1.0" }
            }),
        );
        client.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        client
    }

    fn send(&mut self, value: &Value) {
        let mut line = serde_json::to_string(value).unwrap();
        line.push('\n');
        let stdin = self.stdin.as_mut().expect("stdin open");
        stdin.write_all(line.as_bytes()).expect("write to server");
        stdin.flush().expect("flush server stdin");
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let deadline = Duration::from_secs(30);
        loop {
            let line = match self.lines.recv_timeout(deadline) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => panic!("timeout waiting for {method}"),
                Err(RecvTimeoutError::Disconnected) => panic!("server closed during {method}"),
            };
            let msg: Value = serde_json::from_str(&line).expect("server line is JSON");
            if msg.get("id").and_then(Value::as_u64) == Some(id) {
                assert!(msg.get("error").is_none(), "wire error for {method}: {msg}");
                return msg.get("result").cloned().expect("result present");
            }
        }
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let result = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        assert_eq!(
            result["isError"],
            Value::Bool(false),
            "{name} failed: {result}"
        );
        result["structuredContent"].clone()
    }

    fn shutdown(mut self) {
        drop(self.stdin.take());
        let _ = self._child.0.wait();
    }
}

#[test]
fn cli_and_mcp_match_sdk_for_gallery_operations() {
    let dir = TempDir::new("cli-mcp");
    stage_gallery(dir.path());
    let project = dir.path().to_str().unwrap().to_string();

    // CLI list/describe/preview over the staged root (the
    // default root is the project dir itself).
    let cli_list = ok(&["gallery-list", "--project-dir", &project]);
    assert_eq!(cli_list["result"]["total"], json!(6));
    let ids: Vec<&str> = cli_list["result"]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    for expected in [
        KIT_ENTRY,
        LAB_ENTRY,
        CREATURE_ENTRY,
        BIPED_ENTRY,
        FRAGMENT_ENTRY,
        NIVEL_ENTRY,
    ] {
        assert!(ids.contains(&expected), "{ids:?}");
    }
    let cli_describe = ok(&[
        "gallery-describe",
        "--project-dir",
        &project,
        "--id",
        LAB_ENTRY,
    ]);
    assert_eq!(cli_describe["entry"]["manifest"]["id"], json!(LAB_ENTRY));
    assert!(cli_describe["entry"]["resolves"].as_bool().unwrap());
    let cli_preview = ok(&[
        "gallery-preview",
        "--project-dir",
        &project,
        "--id",
        FRAGMENT_ENTRY,
        "--seed",
        "42",
    ]);
    assert_eq!(cli_preview["preview"]["ready"], json!(false));
    let blockers = cli_preview["preview"]["blockers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b.as_str().unwrap().to_string())
        .collect::<Vec<_>>()
        .join("; ");
    assert!(blockers.contains("kit.platformer"), "{blockers}");

    // MCP over the same dispatch: list tools, then list +
    // preview must match the CLI envelopes.
    let mut client = McpClient::spawn(dir.path());
    let listed = client.request("tools/list", json!({}));
    let names: Vec<&str> = listed["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for expected in [
        "gallery.list",
        "gallery.describe",
        "gallery.preview",
        "gallery.instantiate",
        "gallery.remix",
    ] {
        assert!(
            names.contains(&expected),
            "tools/list missing {expected}: {names:?}"
        );
    }
    let mcp_list = client.call("gallery.list", json!({}));
    assert_eq!(mcp_list["tool"], json!("gallery.list"));
    assert_eq!(
        mcp_list["result"], cli_list["result"],
        "MCP and CLI gallery listings must be equivalent"
    );
    let mcp_preview = client.call(
        "gallery.preview",
        json!({ "id": FRAGMENT_ENTRY, "seed": 42 }),
    );
    assert_eq!(mcp_preview["tool"], json!("gallery.preview"));
    assert_eq!(
        mcp_preview["preview"], cli_preview["preview"],
        "MCP and CLI previews must be equivalent"
    );
    client.shutdown();

    // CLI instantiate: the fragment refuses while the kit is
    // missing (exit non-zero, blocker named, nothing written
    // beyond the staged sources + store created by list? —
    // assert the kit manifest was NOT installed).
    let refused = run(&[
        "gallery-instantiate",
        "--project-dir",
        &project,
        "--id",
        FRAGMENT_ENTRY,
        "--seed",
        "42",
    ]);
    assert_ne!(
        refused.exit_code, 0,
        "refused instantiate must fail: stdout={} stderr={}",
        refused.stdout, refused.stderr
    );
    let combined = format!("{}{}", refused.stdout, refused.stderr);
    assert!(combined.contains("kit.platformer"), "{combined}");
    assert!(
        !dir.path().join("kits/kit.platformer.kit.json").exists()
            && !dir
                .path()
                .join("generators/gen.platformer.fragment.generator.json")
                .exists(),
        "refused instantiate must not install anything"
    );

    // Install the kit, then the fragment succeeds; the Lab
    // scene instantiates and remixes through the CLI too.
    let installed = ok(&[
        "gallery-instantiate",
        "--project-dir",
        &project,
        "--id",
        KIT_ENTRY,
    ]);
    assert_eq!(
        installed["outcome"]["installed_id"],
        json!("kit.platformer")
    );
    let installed = ok(&[
        "gallery-instantiate",
        "--project-dir",
        &project,
        "--id",
        FRAGMENT_ENTRY,
        "--seed",
        "42",
    ]);
    assert_eq!(
        installed["outcome"]["installed_id"],
        json!("gen.platformer.fragment")
    );
    let labbed = ok(&[
        "gallery-instantiate",
        "--project-dir",
        &project,
        "--id",
        LAB_ENTRY,
    ]);
    assert_eq!(
        labbed["outcome"]["target_path"],
        json!("scenes/composition-lab.scene.json")
    );
    let remixed = ok(&[
        "gallery-remix",
        "--project-dir",
        &project,
        "--id",
        LAB_ENTRY,
        "--target-path",
        "scenes/lab-remix.scene.json",
        "--new-scene-id",
        "composition-lab-remix",
        "--author",
        "agent:gallery-test",
        "--at-ms",
        "1700000000000",
        "--reason",
        "TASK-255 CLI/MCP parity",
    ]);
    assert_eq!(
        remixed["remix"]["provenance"]["source_asset_id"],
        json!("composition-lab")
    );
    assert_eq!(
        remixed["remix"]["provenance"]["kind"],
        json!("independent_copy")
    );
}

/// TASK-370 browser lane: the shipped manifests and their
/// source packages, supplied as bytes (what the WASM bridge
/// receives from the frontend), resolve with the same source
/// verdicts as native resolution, and preview runs against
/// the bytes-resolved entries without any filesystem root.
#[test]
fn wasm_bytes_lane_resolves_every_shipped_entry() {
    use editor_application::gallery::{
        GalleryManifest, list_gallery, parse_gallery_manifest, preview_gallery_entry,
        resolve_gallery_entries_from_bytes,
    };

    let root = repo_root();
    let mut files: Vec<PathBuf> = std::fs::read_dir(root.join("gallery"))
        .expect("gallery dir")
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".gallery.json"))
        })
        .collect();
    files.sort();
    assert_eq!(files.len(), 6, "shipped gallery corpus: {files:?}");

    let mut manifests: Vec<GalleryManifest> = Vec::new();
    let mut sources: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for file in &files {
        let bytes = std::fs::read(file).expect("manifest bytes");
        let manifest = parse_gallery_manifest(&bytes).expect("manifest parses");
        let source_path = match manifest.kind {
            editor_application::gallery::GalleryKind::Kit => {
                root.join(&manifest.source.path).join("kit.json")
            }
            editor_application::gallery::GalleryKind::Generator => {
                root.join(&manifest.source.path).join("generator.json")
            }
            editor_application::gallery::GalleryKind::ExampleScene => {
                root.join(&manifest.source.path)
            }
        };
        let source_bytes = std::fs::read(&source_path).expect("source package bytes exist");
        sources.insert(manifest.id.clone(), source_bytes);
        manifests.push(manifest);
    }

    let entries = resolve_gallery_entries_from_bytes(&manifests, &sources);
    assert!(
        entries.iter().all(|entry| entry.resolves),
        "every shipped entry must resolve on the bytes lane: {:?}",
        entries
            .iter()
            .map(|e| (e.manifest.id.clone(), e.resolves, e.notes.clone()))
            .collect::<Vec<_>>()
    );
    // The lane differences are declared in every entry's notes
    // (test-file probe NOT_RUN), never hidden.
    assert!(
        entries
            .iter()
            .all(|e| e.notes.iter().any(|n| n.contains("(NOT_RUN)"))),
        "unprobed checks must be declared: {:?}",
        entries.iter().map(|e| &e.notes).collect::<Vec<_>>()
    );
    let page = list_gallery(&entries, &GalleryQuery::default());
    assert_eq!(page.total, 6);

    let creature = entries
        .iter()
        .find(|e| e.manifest.id == "gallery.character-creature")
        .expect("creature entry");
    let preview = preview_gallery_entry(
        creature,
        &GalleryPreviewRequest {
            seed: Some(42),
            ..GalleryPreviewRequest::default()
        },
        &[],
        &[],
        None,
        &BTreeMap::new(),
        false,
    );
    assert!(preview.ready, "blockers: {:?}", preview.blockers);
    assert_eq!(preview.effective_parameters["size"], json!(120));

    let fragment = entries
        .iter()
        .find(|e| e.manifest.id == "gallery.platformer-fragment")
        .expect("fragment entry");
    let blocked = preview_gallery_entry(
        fragment,
        &GalleryPreviewRequest {
            seed: Some(42),
            ..GalleryPreviewRequest::default()
        },
        &[],
        &[],
        None,
        &BTreeMap::new(),
        false,
    );
    assert!(!blocked.ready);
    assert!(
        blocked
            .blockers
            .iter()
            .any(|b| b.contains("kit.platformer")),
        "missing dependency must be named: {:?}",
        blocked.blockers
    );
}
