//! TASK-272 (CC10) focal tests: the composition gallery as an
//! executable corpus inside PipelineK.
//!
//! Every shipped entry in `<repo>/gallery/*.gallery.json` is
//! executed here as a fixture over the TASK-255 core (no parallel
//! registry — discovery derives from the manifests on disk):
//!
//! - **resolution**: the manifest resolves against its live
//!   source package (identity, version, derived facts, cited
//!   test file);
//! - **preview**: against a fresh temp project the preview is
//!   ready (or blocks by name where the entry declares a
//!   dependency) and writes nothing — the visible project files
//!   are byte-identical before and after;
//! - **instantiation**: on a fresh temp project, with the
//!   installed state asserted through the store (kit/generator
//!   registries, scene document contents);
//! - **roundtrip**: state re-read through a reopened service
//!   (persistence), a second preview blocks as already
//!   installed, and the Lab scene instantiated twice produces
//!   byte-identical canonical bytes.
//!
//! Drift is part of the corpus: a staged copy whose live kit
//! version moved away from the manifest stops resolving and the
//! corpus failure names the entry (AC2), exactly as in the
//! gallery itself.
//!
//! Screenshot capture is **NOT_RUN** here by design: this corpus
//! is the L1 headless SDK level; offscreen rendering belongs to
//! the L2 harness (`examples-bevy-harness`), not to a gallery
//! fixture. Wired as the `gallery-corpus` stage of
//! `pipelines/gates/contracts.pipeline.kts` (and covered in the
//! full gate by the workspace all-targets step).
//!
//! Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-application --test gallery_corpus`

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::ProjectStore;
use editor_application::extension::generator::read_installed_generators;
use editor_application::extension::kit::read_installed_kits;
use editor_application::gallery::{
    GalleryInstantiateRequest, GalleryPreview, GalleryPreviewRequest, load_gallery_manifests,
    resolve_entry,
};
use editor_application::scene_service::SceneService;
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
            "bevy2d-gallery-corpus-{tag}-{}-{n}-{nanos}",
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

/// Relative-path → bytes snapshot of every visible file in the
/// project (dotfiles are store internals — locks/shadows — and
/// excluded, like `store.list`; same convention as `gallery.rs`).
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
const FRAGMENT_ENTRY: &str = "gallery.platformer-fragment";
const SEEDED: u64 = 42;

fn open_temp(tag: &str) -> (TempDir, SceneService) {
    let dir = TempDir::new(tag);
    let service = SceneService::open_project(dir.path()).expect("open temp project");
    (dir, service)
}

/// Preview must write nothing: the visible project files are
/// byte-identical around the call. Returns the preview so the
/// caller asserts readiness/blockers.
fn preview_writes_nothing(
    service: &SceneService,
    project_dir: &Path,
    root: &Path,
    id: &str,
    request: &GalleryPreviewRequest,
) -> GalleryPreview {
    let before = project_snapshot(project_dir);
    let preview = service
        .gallery_preview(root, id, request)
        .expect("gallery preview");
    assert_eq!(
        project_snapshot(project_dir),
        before,
        "preview of {id} must write nothing"
    );
    preview
}

fn instantiate(
    service: &SceneService,
    root: &Path,
    id: &str,
    request: &GalleryPreviewRequest,
) -> Value {
    let outcome = service
        .gallery_instantiate(
            root,
            &GalleryInstantiateRequest {
                entry_id: id.to_string(),
                preview: request.clone(),
            },
        )
        .expect("gallery instantiate");
    assert!(
        outcome.preview.ready,
        "blockers: {:?}",
        outcome.preview.blockers
    );
    serde_json::to_value(&outcome).expect("outcome serializes")
}

#[test]
fn corpus_discovers_and_resolves_every_shipped_entry() {
    let root = repo_root();
    let manifests = load_gallery_manifests(&root).expect("load gallery manifests");
    let ids: Vec<&str> = manifests.iter().map(|m| m.id.as_str()).collect();
    for expected in [KIT_ENTRY, LAB_ENTRY, CREATURE_ENTRY, FRAGMENT_ENTRY] {
        assert!(
            ids.contains(&expected),
            "corpus entry {expected} missing from gallery/: {ids:?}"
        );
    }
    for manifest in &manifests {
        let entry = resolve_entry(&root, manifest);
        assert!(
            entry.resolves,
            "entry {} must resolve against its live source; notes: {:?}",
            manifest.id, entry.notes
        );
        assert!(
            !entry.derived_facts.is_empty(),
            "entry {} must carry derived facts from its live source",
            manifest.id
        );
        assert!(
            root.join(&manifest.test_ref.file).is_file(),
            "entry {} cites missing test file {}",
            manifest.id,
            manifest.test_ref.file
        );
    }
}

#[test]
fn corpus_platformer_kit_entry() {
    let root = repo_root();
    let (dir, service) = open_temp("kit");
    let request = GalleryPreviewRequest::default();

    let preview = preview_writes_nothing(&service, dir.path(), &root, KIT_ENTRY, &request);
    assert!(preview.ready, "blockers: {:?}", preview.blockers);

    let outcome = instantiate(&service, &root, KIT_ENTRY, &request);
    assert_eq!(outcome["installed_id"], json!("kit.platformer"));
    assert_eq!(outcome["kind"], json!("kit"));

    // State: the real C09 kit is installed with its recipes.
    let store: &dyn ProjectStore = service.store().as_ref();
    let kits = read_installed_kits(store).expect("installed kits");
    let kit = kits
        .iter()
        .find(|k| k.id == "kit.platformer")
        .expect("kit.platformer installed");
    assert_eq!(kit.version, "1.0.0");
    for recipe in ["platformer_jump", "proximity_trigger"] {
        assert!(kit.content.recipes.contains(&recipe.to_string()), "{kit:?}");
    }

    // Roundtrip: a reopened service re-reads the persisted kit,
    // and a second preview blocks by name as already installed.
    let reopened = SceneService::open_project(dir.path()).expect("reopen project");
    let store2: &dyn ProjectStore = reopened.store().as_ref();
    assert!(
        read_installed_kits(store2)
            .expect("re-read kits")
            .iter()
            .any(|k| k.id == "kit.platformer")
    );
    let again = preview_writes_nothing(&reopened, dir.path(), &root, KIT_ENTRY, &request);
    assert!(!again.ready);
    assert!(
        again
            .blockers
            .iter()
            .any(|b| b.contains("already installed")),
        "{:?}",
        again.blockers
    );
}

#[test]
fn corpus_composition_lab_entry() {
    let root = repo_root();
    let (dir_a, service_a) = open_temp("lab-a");
    let request = GalleryPreviewRequest::default();

    let preview = preview_writes_nothing(&service_a, dir_a.path(), &root, LAB_ENTRY, &request);
    assert!(preview.ready, "blockers: {:?}", preview.blockers);
    assert_eq!(
        preview.target_path.as_deref(),
        Some("scenes/composition-lab.scene.json")
    );

    let outcome = instantiate(&service_a, &root, LAB_ENTRY, &request);
    assert_eq!(outcome["installed_id"], json!("composition-lab"));
    assert_eq!(
        outcome["target_path"],
        json!("scenes/composition-lab.scene.json")
    );

    // State: the editable copy carries the Lab composition.
    let (_, doc) = service_a
        .open("scenes/composition-lab.scene.json")
        .expect("open instantiated lab");
    assert_eq!(doc.scene_id, "composition-lab");
    assert_eq!(doc.entities.len(), 9);
    assert_eq!(doc.entities.iter().filter(|e| e.name == "Enemy").count(), 2);
    assert!(doc.entities.iter().any(|e| e.name == "Player"));

    // Roundtrip: instantiating into a second fresh project
    // writes byte-identical canonical scene bytes.
    let (dir_b, service_b) = open_temp("lab-b");
    instantiate(&service_b, &root, LAB_ENTRY, &request);
    let bytes_a = std::fs::read(dir_a.path().join("scenes/composition-lab.scene.json")).unwrap();
    let bytes_b = std::fs::read(dir_b.path().join("scenes/composition-lab.scene.json")).unwrap();
    assert_eq!(bytes_a, bytes_b, "lab instantiation must be byte-stable");

    // Reopened service re-reads the same document.
    let reopened = SceneService::open_project(dir_a.path()).expect("reopen project");
    let (_, again) = reopened
        .open("scenes/composition-lab.scene.json")
        .expect("reopen lab scene");
    assert_eq!(again.scene_id, "composition-lab");
    assert_eq!(again.entities.len(), 9);
}

#[test]
fn corpus_character_creature_entry() {
    let root = repo_root();
    let (dir, service) = open_temp("creature");

    // Seed discipline: no seed blocks by name, writes nothing.
    let no_seed = preview_writes_nothing(
        &service,
        dir.path(),
        &root,
        CREATURE_ENTRY,
        &GalleryPreviewRequest::default(),
    );
    assert!(!no_seed.ready);
    assert!(
        no_seed.blockers.iter().any(|b| b.contains("seed")),
        "{no_seed:?}"
    );

    let seeded = GalleryPreviewRequest {
        seed: Some(SEEDED),
        ..GalleryPreviewRequest::default()
    };
    let preview = preview_writes_nothing(&service, dir.path(), &root, CREATURE_ENTRY, &seeded);
    assert!(preview.ready, "blockers: {:?}", preview.blockers);
    assert_eq!(preview.effective_parameters["size"], json!(120));
    assert_eq!(preview.effective_parameters["segments"], json!(3));

    let outcome = instantiate(&service, &root, CREATURE_ENTRY, &seeded);
    assert_eq!(outcome["installed_id"], json!("gen.character.creature"));
    assert_eq!(outcome["effective_parameters"]["size"], json!(120));
    assert_eq!(outcome["effective_parameters"]["segments"], json!(3));

    // State + roundtrip through a reopened service.
    let reopened = SceneService::open_project(dir.path()).expect("reopen project");
    let store: &dyn ProjectStore = reopened.store().as_ref();
    let generators = read_installed_generators(store).expect("installed generators");
    let record = generators
        .iter()
        .find(|r| r.manifest.id == "gen.character.creature")
        .expect("gen.character.creature installed");
    assert_eq!(record.manifest.version, "1.0.0");

    let again = preview_writes_nothing(&reopened, dir.path(), &root, CREATURE_ENTRY, &seeded);
    assert!(!again.ready);
    assert!(
        again
            .blockers
            .iter()
            .any(|b| b.contains("already installed")),
        "{:?}",
        again.blockers
    );
}

#[test]
fn corpus_platformer_fragment_entry() {
    let root = repo_root();
    let (dir, service) = open_temp("fragment");
    let seeded = GalleryPreviewRequest {
        seed: Some(SEEDED),
        ..GalleryPreviewRequest::default()
    };

    // Declared dependency: without kit.platformer the preview
    // blocks naming it, and the refused instantiate writes
    // nothing.
    let blocked = preview_writes_nothing(&service, dir.path(), &root, FRAGMENT_ENTRY, &seeded);
    assert!(!blocked.ready);
    assert!(
        blocked
            .blockers
            .iter()
            .any(|b| b.contains("kit.platformer")),
        "{:?}",
        blocked.blockers
    );
    let before = project_snapshot(dir.path());
    let refused = service
        .gallery_instantiate(
            &root,
            &GalleryInstantiateRequest {
                entry_id: FRAGMENT_ENTRY.to_string(),
                preview: seeded.clone(),
            },
        )
        .expect_err("instantiate must refuse without kit.platformer");
    assert!(refused.to_string().contains("kit.platformer"), "{refused}");
    assert_eq!(project_snapshot(dir.path()), before);

    // Satisfy the prerequisite through the gallery itself, then
    // the same seeded preview is ready (still writing nothing).
    instantiate(
        &service,
        &root,
        KIT_ENTRY,
        &GalleryPreviewRequest::default(),
    );
    let preview = preview_writes_nothing(&service, dir.path(), &root, FRAGMENT_ENTRY, &seeded);
    assert!(preview.ready, "blockers: {:?}", preview.blockers);

    let outcome = instantiate(&service, &root, FRAGMENT_ENTRY, &seeded);
    assert_eq!(outcome["installed_id"], json!("gen.platformer.fragment"));

    // State + roundtrip through a reopened service: both the
    // prerequisite kit and the fragment generator persisted.
    let reopened = SceneService::open_project(dir.path()).expect("reopen project");
    let store: &dyn ProjectStore = reopened.store().as_ref();
    assert!(
        read_installed_kits(store)
            .expect("installed kits")
            .iter()
            .any(|k| k.id == "kit.platformer")
    );
    assert!(
        read_installed_generators(store)
            .expect("installed generators")
            .iter()
            .any(|r| r.manifest.id == "gen.platformer.fragment")
    );
}

/// AC2 drift probe: stage a gallery root whose live kit version
/// moved away from the manifest (`1.0.0` → `9.9.9`). The entry
/// must stop resolving in the corpus, naming the drift, and its
/// preview must block naming the entry — the same verdict the
/// gallery gives, now enforced as a pipeline corpus failure.
/// The cited test file is staged so version drift is the sole
/// cause of non-resolution.
#[test]
fn corpus_drifted_package_fails_naming_the_entry() {
    let root = repo_root();
    let stage_dir = TempDir::new("drift-stage");
    let stage = stage_dir.path().join("stage");

    std::fs::create_dir_all(stage.join("gallery")).unwrap();
    std::fs::copy(
        root.join("gallery/platformer-kit.gallery.json"),
        stage.join("gallery/platformer-kit.gallery.json"),
    )
    .unwrap();
    copy_tree(
        &root.join("kits/platformer"),
        &stage.join("kits/platformer"),
    );
    let kit_path = stage.join("kits/platformer/kit.json");
    let mut kit: Value = serde_json::from_slice(&std::fs::read(&kit_path).unwrap()).unwrap();
    kit["version"] = json!("9.9.9");
    std::fs::write(&kit_path, serde_json::to_vec_pretty(&kit).unwrap()).unwrap();
    let tests_dst = stage.join("crates/editor-application/tests");
    std::fs::create_dir_all(&tests_dst).unwrap();
    std::fs::copy(
        root.join("crates/editor-application/tests/design_lens.rs"),
        tests_dst.join("design_lens.rs"),
    )
    .unwrap();

    let manifests = load_gallery_manifests(&stage).expect("load staged manifests");
    let entry = resolve_entry(&stage, &manifests[0]);
    assert_eq!(entry.manifest.id, KIT_ENTRY);
    assert!(
        !entry.resolves,
        "drifted kit 9.9.9 must not resolve against gallery version 1.0.0"
    );
    assert!(
        entry
            .notes
            .iter()
            .any(|n| n.contains("9.9.9") && n.contains("does not match")),
        "drift must be named in notes: {:?}",
        entry.notes
    );

    let (dir, service) = open_temp("drift-project");
    let preview = preview_writes_nothing(
        &service,
        dir.path(),
        &stage,
        KIT_ENTRY,
        &GalleryPreviewRequest::default(),
    );
    assert!(!preview.ready);
    assert!(
        preview
            .blockers
            .iter()
            .any(|b| b.contains(KIT_ENTRY) && b.contains("does not resolve")),
        "blocker must name the drifted entry: {:?}",
        preview.blockers
    );
}
