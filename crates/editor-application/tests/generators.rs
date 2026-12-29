//! TASK-215 integration tests for procedural generators (C09).
//!
//! Always-run: install/discovery (with the serialized parameter
//! schema), native execution published through C02
//! (`RecipeRegistry`), determinism (hash twice + seed
//! sensitivity), schema/seed rejection without execution, budget
//! cancellation preserving the published candidate (timeout via
//! the cooperative token, and output-size), permission-denied
//! installs, the fixed uninstall policy, sandbox fail-closed
//! behaviour through the real `editor-code-mode` binary, and
//! discovery through the MCP stdio server + the persistent SDK
//! server (CLI-parity transport).
//!
//! Provider tests (`#[ignore]`): real OpenSandbox execution —
//! deterministic TS/JS sandbox candidate byte-equal to the
//! native one, and a sandbox timeout budget. They need the
//! local server from `docs/code-mode-opensandbox.md`:
//!   `bld rust cargo test -p editor-application --test generators -- --ignored`
//! with `TASK189_TEST_OPENSANDBOX_URL` /
//! `TASK189_TEST_OPENSANDBOX_API_KEY` pointing at that server.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use editor_application::extension::ExtensionRegistry;
use editor_application::extension::generator::{
    CancellationToken, GenerateAndPublishRequest, GeneratorClass, GeneratorError, GeneratorInput,
    GeneratorRegistry, NativeGenerator, PermissionGrants, describe_generator, execute_and_publish,
    execute_candidate, install_generator, install_generator_from_dir, list_generators,
    parse_generator_manifest, uninstall_generator,
};
use editor_application::extension::kit::install_kit;
use editor_application::{InMemoryProjectStore, ProjectStore};
use editor_model::extension::Capability;
use editor_model::ports::ExtensionRegistryPort;
use editor_model::recipes::{DerivativeId, RecipeRegistry};
use editor_model::time::Timestamp;
use serde_json::{Value, json};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn repo_kit_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("kits/platformer")
}

fn repo_generator_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("kits/generators")
        .join(name)
}

/// Test native implementor: loops `steps` times (sleeping briefly,
/// checking the cooperative token each iteration) then returns
/// `size` bytes. Counts executions so rejection tests can prove
/// the generator never ran.
struct LoopGenerator {
    calls: Arc<AtomicU64>,
}

impl NativeGenerator for LoopGenerator {
    fn generate(
        &self,
        input: &GeneratorInput,
        token: &CancellationToken,
    ) -> Result<Vec<u8>, GeneratorError> {
        self.calls.fetch_add(1, AtomicOrdering::SeqCst);
        let steps = input
            .parameters
            .get("steps")
            .and_then(Value::as_u64)
            .unwrap_or(1);
        let size = input
            .parameters
            .get("size")
            .and_then(Value::as_u64)
            .unwrap_or(16) as usize;
        for _ in 0..steps {
            token.check(&input.generator_id)?;
            std::thread::sleep(Duration::from_millis(2));
        }
        token.check(&input.generator_id)?;
        Ok(vec![7u8; size])
    }
}

fn test_manifest_json(
    id: &str,
    entry: &str,
    timeout_ms: u64,
    max_output_bytes: usize,
    network: bool,
) -> Vec<u8> {
    json!({
        "format_version": 1,
        "id": id,
        "version": "1.0.0",
        "algorithm_version": 1,
        "required_domain_version": "0.1",
        "class": "native",
        "entry": entry,
        "dependencies": [],
        "parameters_schema": {
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "steps": { "type": "integer", "minimum": 0, "maximum": 100000, "default": 1 },
                "size": { "type": "integer", "minimum": 0, "maximum": 100000, "default": 16 }
            },
            "required": []
        },
        "seed_sensitive": true,
        "budget": { "timeout_ms": timeout_ms, "max_output_bytes": max_output_bytes },
        "permissions": { "network": network, "write_assets": false }
    })
    .to_string()
    .into_bytes()
}

/// Fresh in-memory project with the platformer kit and the native
/// platformer generator installed (the shipped example packages).
fn setup_native_platformer() -> (InMemoryProjectStore, ExtensionRegistry, GeneratorRegistry) {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    install_kit(
        &store,
        &mut extensions,
        &std::fs::read(repo_kit_dir().join("kit.json")).unwrap(),
    )
    .unwrap();
    let mut registry = GeneratorRegistry::with_builtins();
    let summary = install_generator_from_dir(
        &store,
        &mut extensions,
        &mut registry,
        &repo_generator_dir("platformer-native"),
        PermissionGrants::default(),
    )
    .unwrap();
    assert_eq!(summary.id, "gen.platformer.fragment");
    (store, extensions, registry)
}

fn publish_request(
    generator_id: &str,
    derivative_id: &str,
    seed: Option<u64>,
    parameters: Value,
) -> GenerateAndPublishRequest {
    GenerateAndPublishRequest {
        generator_id: generator_id.to_string(),
        derivative_id: derivative_id.to_string(),
        seed,
        parameters,
        expected_revision: None,
        published_at: Timestamp(100),
    }
}

#[test]
fn shipped_example_manifests_are_valid() {
    for name in ["platformer-native", "platformer-sandbox"] {
        let bytes = std::fs::read(repo_generator_dir(name).join("generator.json")).unwrap();
        let manifest = parse_generator_manifest(&bytes).unwrap();
        manifest.validate().unwrap();
        assert_eq!(manifest.required_domain_version, "0.1");
    }
    let native = parse_generator_manifest(
        &std::fs::read(repo_generator_dir("platformer-native").join("generator.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(native.class, GeneratorClass::Native);
    assert_eq!(native.entry, "platformer_fragment");
    let sandbox = parse_generator_manifest(
        &std::fs::read(repo_generator_dir("platformer-sandbox").join("generator.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(sandbox.class, GeneratorClass::Sandbox);
    assert!(
        repo_generator_dir("platformer-sandbox")
            .join(&sandbox.entry)
            .is_file()
    );
    assert!(
        repo_generator_dir("platformer-sandbox")
            .join("generator.ts")
            .is_file()
    );
}

#[test]
fn install_and_discover_with_serialized_schema() {
    let (store, mut extensions, mut registry) = setup_native_platformer();

    let listed = list_generators(&store, &mut registry, &mut extensions).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, "gen.platformer.fragment");
    assert_eq!(listed[0].version, "1.0.0");
    assert_eq!(listed[0].class, GeneratorClass::Native);
    assert_eq!(listed[0].budget.timeout_ms, 2000);
    assert!(!listed[0].permissions.network);

    // Discovery through the shared extension registry (reused,
    // not parallel): the generator is an ordinary extension.
    let ext = extensions.get("gen.platformer.fragment").unwrap();
    assert!(ext.has_capability(&Capability::Recipes));

    let described = describe_generator(
        &store,
        &mut registry,
        &mut extensions,
        "gen.platformer.fragment",
    )
    .unwrap();
    assert_eq!(
        described.parameters_schema["properties"]["platform_count"]["default"],
        json!(2)
    );
    assert_eq!(
        described.parameters_schema["properties"]["enemy_speed"]["type"],
        json!("integer")
    );
    // The whole discovery payload serializes for SDK/MCP clients.
    let wire = serde_json::to_value(&described).unwrap();
    assert_eq!(wire["id"], "gen.platformer.fragment");
    assert_eq!(wire["class"], "native");
    assert!(wire["parameters_schema"]["properties"].is_object());
    assert_eq!(wire["grants"]["network"], false);

    // Absent ids are typed, never panics or phantom entries.
    let err = describe_generator(&store, &mut registry, &mut extensions, "gen.absent").unwrap_err();
    assert!(matches!(err, GeneratorError::NotFound(_)), "got {err:?}");
}

#[test]
fn native_execute_publishes_candidate_via_c02() {
    let (_store, _extensions, registry) = setup_native_platformer();
    let mut recipes = RecipeRegistry::new();

    let outcome = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request(
            "gen.platformer.fragment",
            "level-fragment-1",
            Some(42),
            json!({}),
        ),
    )
    .unwrap();

    let candidate =
        execute_candidate(&registry, "gen.platformer.fragment", Some(42), &json!({})).unwrap();
    assert_eq!(outcome.sha256_hex, candidate.sha256_hex);
    assert_eq!(outcome.publish.fingerprint.len(), 64);

    let derivative = DerivativeId::new("level-fragment-1");
    let effective = recipes.effective(&derivative).expect("published candidate");
    assert_eq!(effective.content, candidate.bytes.as_slice());
    match recipes.provenance(&derivative) {
        Some(editor_model::recipes::Provenance::Generated { fingerprint, .. }) => {
            assert_eq!(fingerprint, outcome.publish.fingerprint);
        }
        other => panic!("expected Generated provenance, got {other:?}"),
    }

    // The candidate is a kit-shaped fragment: ground platform,
    // patrolling enemy with the schema-default speed.
    let fragment: Value = serde_json::from_slice(effective.content).unwrap();
    let entities = fragment["entities"].as_array().unwrap();
    assert_eq!(entities[0]["id"], "ground");
    let enemy = entities.iter().find(|e| e["id"] == "enemy").unwrap();
    let patrol = enemy["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type_id"] == "game.EnemyPatrol")
        .unwrap();
    assert_eq!(patrol["values"]["speed"], 60);
    assert_eq!(patrol["values"]["patrol_range"], 150);
}

#[test]
fn determinism_native_hash_twice_and_seed_differs() {
    let (_store, _extensions, registry) = setup_native_platformer();
    let a = execute_candidate(&registry, "gen.platformer.fragment", Some(42), &json!({})).unwrap();
    let b = execute_candidate(&registry, "gen.platformer.fragment", Some(42), &json!({})).unwrap();
    assert_eq!(a.sha256_hex, b.sha256_hex);
    assert_eq!(a.bytes, b.bytes);

    let other_seed =
        execute_candidate(&registry, "gen.platformer.fragment", Some(43), &json!({})).unwrap();
    assert_ne!(
        a.sha256_hex, other_seed.sha256_hex,
        "seed must affect output"
    );

    let other_params = execute_candidate(
        &registry,
        "gen.platformer.fragment",
        Some(42),
        &json!({ "platform_count": 3 }),
    )
    .unwrap();
    assert_ne!(a.sha256_hex, other_params.sha256_hex);

    // Explicit defaults coincide with omitted ones (effective
    // parameters are what gets fingerprinted).
    let explicit = execute_candidate(
        &registry,
        "gen.platformer.fragment",
        Some(42),
        &json!({ "platform_count": 2, "pickup_count": 1, "level_width": 800, "enemy_speed": 60 }),
    )
    .unwrap();
    assert_eq!(a.sha256_hex, explicit.sha256_hex);
}

fn setup_loop_generator(
    timeout_ms: u64,
    max_output_bytes: usize,
) -> (
    InMemoryProjectStore,
    ExtensionRegistry,
    GeneratorRegistry,
    Arc<AtomicU64>,
) {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let calls = Arc::new(AtomicU64::new(0));
    let mut registry = GeneratorRegistry::empty();
    registry.register_native(
        "test.loop",
        Arc::new(LoopGenerator {
            calls: Arc::clone(&calls),
        }),
    );
    install_generator(
        &store,
        &mut extensions,
        &mut registry,
        &test_manifest_json(
            "gen.test.loop",
            "test.loop",
            timeout_ms,
            max_output_bytes,
            false,
        ),
        None,
        PermissionGrants::default(),
    )
    .unwrap();
    (store, extensions, registry, calls)
}

#[test]
fn invalid_params_and_missing_seed_do_not_execute() {
    let (_store, _extensions, registry, calls) = setup_loop_generator(5000, 65536);
    let mut recipes = RecipeRegistry::new();

    let err = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request("gen.test.loop", "d1", Some(1), json!({ "bogus": 1 })),
    )
    .unwrap_err();
    assert!(
        matches!(err, GeneratorError::InvalidParameter { ref field, .. } if field == "bogus"),
        "got {err:?}"
    );

    let err = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request("gen.test.loop", "d1", Some(1), json!({ "steps": 999999 })),
    )
    .unwrap_err();
    assert!(
        matches!(err, GeneratorError::InvalidParameter { ref field, .. } if field == "steps"),
        "got {err:?}"
    );

    let err = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request("gen.test.loop", "d1", None, json!({})),
    )
    .unwrap_err();
    assert!(
        matches!(err, GeneratorError::MissingSeed { .. }),
        "got {err:?}"
    );

    assert_eq!(
        calls.load(AtomicOrdering::SeqCst),
        0,
        "generator must not have run"
    );
    assert!(recipes.derivative(&DerivativeId::new("d1")).is_none());
    assert_eq!(recipes.revision(), 0);

    // And a valid call does execute and publish.
    execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request(
            "gen.test.loop",
            "d1",
            Some(1),
            json!({ "steps": 1, "size": 4 }),
        ),
    )
    .unwrap();
    assert_eq!(calls.load(AtomicOrdering::SeqCst), 1);
    assert!(recipes.effective(&DerivativeId::new("d1")).is_some());
}

#[test]
fn budget_timeout_cancels_and_preserves_published() {
    let (_store, _extensions, registry, _calls) = setup_loop_generator(80, 65536);
    let mut recipes = RecipeRegistry::new();
    let derivative = DerivativeId::new("d1");

    let first = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request(
            "gen.test.loop",
            "d1",
            Some(1),
            json!({ "steps": 1, "size": 4 }),
        ),
    )
    .unwrap();
    let published_before = recipes
        .derivative(&derivative)
        .unwrap()
        .published
        .clone()
        .unwrap();

    // Same derivative, inputs that would take ~200s at 2ms/step:
    // the cooperative token (80ms budget) cancels between steps.
    let started = Instant::now();
    let err = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request(
            "gen.test.loop",
            "d1",
            Some(1),
            json!({ "steps": 100000, "size": 4 }),
        ),
    )
    .unwrap_err();
    assert!(
        matches!(err, GeneratorError::BudgetExceeded { .. }),
        "got {err:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "budget cancellation took too long: {:?}",
        started.elapsed()
    );

    // Published candidate is byte-for-byte intact; only
    // last_error moved (C02 semantics).
    let after = recipes.derivative(&derivative).unwrap();
    assert_eq!(after.published.as_ref().unwrap(), &published_before);
    assert_eq!(
        after.published.as_ref().unwrap().fingerprint,
        first.publish.fingerprint
    );
    assert!(
        after.last_error.is_some(),
        "failure must be recorded as last_error"
    );
    assert_eq!(
        recipes.effective(&derivative).unwrap().content,
        &[7u8; 4][..]
    );
}

#[test]
fn budget_output_size_cancels_and_preserves_published() {
    let (_store, _extensions, registry, _calls) = setup_loop_generator(5000, 1024);
    let mut recipes = RecipeRegistry::new();
    let derivative = DerivativeId::new("d1");

    execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request(
            "gen.test.loop",
            "d1",
            Some(1),
            json!({ "steps": 1, "size": 16 }),
        ),
    )
    .unwrap();

    let err = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request(
            "gen.test.loop",
            "d1",
            Some(1),
            json!({ "steps": 1, "size": 4096 }),
        ),
    )
    .unwrap_err();
    match &err {
        GeneratorError::BudgetExceeded { message, .. } => {
            assert!(
                message.contains("4096"),
                "diagnostic must name the size: {message}"
            );
            assert!(
                message.contains("1024"),
                "diagnostic must name the budget: {message}"
            );
        }
        other => panic!("expected BudgetExceeded, got {other:?}"),
    }
    let effective = recipes.effective(&derivative).unwrap();
    assert_eq!(
        effective.content.len(),
        16,
        "previous candidate must be intact"
    );
}

#[test]
fn install_without_required_grants_is_denied() {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut registry = GeneratorRegistry::with_builtins();

    let err = install_generator(
        &store,
        &mut extensions,
        &mut registry,
        &test_manifest_json("gen.test.network", "platformer_fragment", 2000, 65536, true),
        None,
        PermissionGrants::default(),
    )
    .unwrap_err();
    assert!(
        matches!(err, GeneratorError::PermissionDenied(_)),
        "got {err:?}"
    );
    assert!(extensions.get("gen.test.network").is_none());
    assert!(registry.get("gen.test.network").is_none());
    assert!(
        !store
            .exists(
                &editor_application::extension::generator::installed_generator_path(
                    "gen.test.network"
                )
            )
            .unwrap()
    );

    // Granting the declared permission installs and records it.
    install_generator(
        &store,
        &mut extensions,
        &mut registry,
        &test_manifest_json("gen.test.network", "platformer_fragment", 2000, 65536, true),
        None,
        PermissionGrants {
            network: true,
            write_assets: false,
        },
    )
    .unwrap();
    let described =
        describe_generator(&store, &mut registry, &mut extensions, "gen.test.network").unwrap();
    assert!(described.grants.network);
    assert!(described.permissions.network);
}

#[test]
fn uninstall_policy_published_intact_then_typed_not_found() {
    let (store, mut extensions, mut registry) = setup_native_platformer();
    let mut recipes = RecipeRegistry::new();
    let outcome = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request(
            "gen.platformer.fragment",
            "level-fragment-1",
            Some(7),
            json!({}),
        ),
    )
    .unwrap();
    let published_bytes = recipes
        .effective(&DerivativeId::new("level-fragment-1"))
        .unwrap()
        .content
        .to_vec();

    let removed = uninstall_generator(
        &store,
        &mut extensions,
        &mut registry,
        &recipes,
        "gen.platformer.fragment",
    )
    .unwrap();
    assert_eq!(removed.id, "gen.platformer.fragment");
    assert_eq!(
        removed.affected_derivative_ids,
        vec![DerivativeId::new("level-fragment-1")]
    );

    // No dangling references: the published candidate is still
    // readable bytes, and resolving the generator is a typed
    // NotFound (never a panic, never a phantom entry).
    let effective = recipes
        .effective(&DerivativeId::new("level-fragment-1"))
        .unwrap();
    assert_eq!(effective.content, published_bytes.as_slice());
    assert_eq!(outcome.publish.fingerprint.len(), 64);
    assert!(extensions.get("gen.platformer.fragment").is_none());
    assert!(
        list_generators(&store, &mut registry, &mut extensions)
            .unwrap()
            .is_empty()
    );

    let err =
        execute_candidate(&registry, "gen.platformer.fragment", Some(7), &json!({})).unwrap_err();
    assert!(matches!(err, GeneratorError::NotFound(_)), "got {err:?}");
    let err = describe_generator(
        &store,
        &mut registry,
        &mut extensions,
        "gen.platformer.fragment",
    )
    .unwrap_err();
    assert!(matches!(err, GeneratorError::NotFound(_)), "got {err:?}");
    let err = uninstall_generator(
        &store,
        &mut extensions,
        &mut registry,
        &recipes,
        "gen.platformer.fragment",
    )
    .unwrap_err();
    assert!(matches!(err, GeneratorError::NotFound(_)), "got {err:?}");
}

// ─────────────────────────────────────────────────────────────────────
// Binary helpers + filesystem project fixture (MCP/SDK surfaces)
// ─────────────────────────────────────────────────────────────────────

struct OuterChildGuard(Child);
impl Drop for OuterChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, AtomicOrdering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-generators-{tag}-{}-{n}-{nanos}",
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

fn sibling_binary(env_name: &str, name: &str) -> PathBuf {
    // CARGO_BIN_EXE_<name-with-dashes> is set by cargo for bins of
    // this package; the env var name keeps the dashes (see the
    // code_mode test). option_env needs a literal, so callers pass
    // through the typed wrappers below instead.
    let _ = env_name;
    let exe = std::env::current_exe().expect("test exe path");
    let candidate = exe
        .parent()
        .and_then(|deps| deps.parent())
        .map(|profile| profile.join(name))
        .expect("binary sibling of the test target dir");
    assert!(
        candidate.exists(),
        "{name} binary at {}",
        candidate.display()
    );
    candidate
}

fn mcp_binary() -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-mcp-server") {
        return PathBuf::from(p);
    }
    sibling_binary("editor-mcp-server", "editor-mcp-server")
}

fn sdk_server_binary() -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-sdk-server") {
        return PathBuf::from(p);
    }
    sibling_binary("editor-sdk-server", "editor-sdk-server")
}

fn code_mode_binary() -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-code-mode") {
        return PathBuf::from(p);
    }
    sibling_binary("editor-code-mode", "editor-code-mode")
}

fn closed_loopback_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    let port = listener.local_addr().expect("local addr").port();
    drop(listener);
    format!("http://127.0.0.1:{port}")
}

/// Filesystem project with the platformer kit + native generator
/// installed through the library (same store the servers read).
fn make_fs_project() -> (TempDir, PathBuf) {
    use editor_application::adapters::filesystem::FilesystemProjectStore;
    let tmp = TempDir::new("fsproj");
    let project = tmp.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let store = FilesystemProjectStore::new(&project).unwrap();
    let mut extensions = ExtensionRegistry::with_builtins();
    install_kit(
        &store,
        &mut extensions,
        &std::fs::read(repo_kit_dir().join("kit.json")).unwrap(),
    )
    .unwrap();
    let mut registry = GeneratorRegistry::with_builtins();
    install_generator_from_dir(
        &store,
        &mut extensions,
        &mut registry,
        &repo_generator_dir("platformer-native"),
        PermissionGrants::default(),
    )
    .unwrap();
    drop(store);
    (tmp, project)
}

/// Minimal MCP stdio client (pattern of the code_mode test).
struct McpClient {
    _child: OuterChildGuard,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
}

impl McpClient {
    fn spawn(project_dir: &Path) -> Self {
        let mut child = Command::new(mcp_binary())
            .arg("--project-dir")
            .arg(project_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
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
        Self {
            _child: OuterChildGuard(child),
            stdin: Some(stdin),
            lines: rx,
            next_id: 0,
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        let line = serde_json::to_string(
            &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
        )
        .unwrap();
        let stdin = self.stdin.as_mut().expect("stdin open");
        stdin.write_all(line.as_bytes()).expect("write");
        stdin.write_all(b"\n").expect("write newline");
        stdin.flush().expect("flush");
        loop {
            let line = match self.lines.recv_timeout(Duration::from_secs(30)) {
                Ok(l) => l,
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

    fn handshake(&mut self) {
        self.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "task215-generators", "version": "0.1.0" }
            }),
        );
        let stdin = self.stdin.as_mut().expect("stdin open");
        stdin
            .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
            .expect("write initialized");
        stdin.flush().expect("flush");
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
}

#[test]
fn mcp_discovery_lists_and_describes_generators() {
    let (_tmp, project) = make_fs_project();
    let mut client = McpClient::spawn(&project);
    client.handshake();

    let tools = client.request("tools/list", json!({}));
    let names: Vec<&str> = tools["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(names.contains(&"generator.list"), "tools: {names:?}");
    assert!(names.contains(&"generator.describe"), "tools: {names:?}");

    let listed = client.call("generator.list", json!({}));
    let generators = listed["generators"].as_array().expect("generators array");
    assert_eq!(listed["count"], 1);
    assert_eq!(generators[0]["id"], "gen.platformer.fragment");
    assert_eq!(generators[0]["class"], "native");

    let described = client.call(
        "generator.describe",
        json!({ "id": "gen.platformer.fragment" }),
    );
    assert_eq!(
        described["generator"]["parameters_schema"]["properties"]["platform_count"]["default"],
        json!(2)
    );

    let missing = client.request(
        "tools/call",
        json!({ "name": "generator.describe", "arguments": { "id": "gen.absent" } }),
    );
    assert_eq!(
        missing["isError"],
        Value::Bool(true),
        "absent id must be a tool error: {missing}"
    );
}

#[test]
fn sdk_persistent_server_discovers_generators_via_cli_parity() {
    let (_tmp, project) = make_fs_project();
    let mut child = Command::new(sdk_server_binary())
        .arg("--project-dir")
        .arg(&project)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn editor-sdk-server");
    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);
    let _guard = OuterChildGuard(child);

    let call = |stdin: &mut ChildStdin,
                reader: &mut BufReader<std::process::ChildStdout>,
                args: Vec<String>|
     -> Value {
        let line = json!({ "id": 1, "args": args }).to_string();
        stdin.write_all(line.as_bytes()).unwrap();
        stdin.write_all(b"\n").unwrap();
        stdin.flush().unwrap();
        let mut response = String::new();
        reader.read_line(&mut response).expect("read sdk response");
        serde_json::from_str(&response).expect("response is JSON")
    };

    let listed = call(
        &mut stdin,
        &mut reader,
        vec![
            "generator-list".to_string(),
            "--project-dir".to_string(),
            project.to_string_lossy().into_owned(),
        ],
    );
    assert_eq!(listed["ok"], true, "response: {listed}");
    let payload: Value = serde_json::from_str(listed["stdout"].as_str().unwrap()).unwrap();
    assert_eq!(payload["generators"][0]["id"], "gen.platformer.fragment");

    let described = call(
        &mut stdin,
        &mut reader,
        vec![
            "generator-describe".to_string(),
            "--project-dir".to_string(),
            project.to_string_lossy().into_owned(),
            "--id".to_string(),
            "gen.platformer.fragment".to_string(),
        ],
    );
    let payload: Value = serde_json::from_str(described["stdout"].as_str().unwrap()).unwrap();
    assert!(payload["generator"]["parameters_schema"]["properties"].is_object());
}

// ─────────────────────────────────────────────────────────────────────
// Sandbox class: fail-closed (always) + real provider (ignored)
// ─────────────────────────────────────────────────────────────────────

use editor_application::extension::generator::sandbox::SandboxConfig;

fn test_provider_config() -> SandboxConfig {
    SandboxConfig {
        code_mode_binary: Some(code_mode_binary()),
        provider_url: Some(
            std::env::var("TASK189_TEST_OPENSANDBOX_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:18089".to_string()),
        ),
        provider_key: Some(
            std::env::var("TASK189_TEST_OPENSANDBOX_API_KEY")
                .unwrap_or_else(|_| "task189-local-probe-key".to_string()),
        ),
    }
}

fn setup_sandbox_platformer(config: SandboxConfig) -> GeneratorRegistry {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    install_kit(
        &store,
        &mut extensions,
        &std::fs::read(repo_kit_dir().join("kit.json")).unwrap(),
    )
    .unwrap();
    let mut registry = GeneratorRegistry::empty();
    registry.set_sandbox_config(config);
    install_generator_from_dir(
        &store,
        &mut extensions,
        &mut registry,
        &repo_generator_dir("platformer-sandbox"),
        PermissionGrants::default(),
    )
    .unwrap();
    registry
}

#[test]
fn sandbox_fail_closed_when_provider_unreachable() {
    let config = SandboxConfig {
        code_mode_binary: Some(code_mode_binary()),
        provider_url: Some(closed_loopback_url()),
        provider_key: None,
    };
    let registry = setup_sandbox_platformer(config);
    let mut recipes = RecipeRegistry::new();

    let err = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request("gen.platformer.fragment-sandbox", "d1", Some(1), json!({})),
    )
    .unwrap_err();
    assert!(
        matches!(err, GeneratorError::SandboxUnavailable(_)),
        "got {err:?}"
    );
    assert!(
        recipes.effective(&DerivativeId::new("d1")).is_none(),
        "fail-closed run must publish nothing"
    );
}

/// Real OpenSandbox run (server per docs/code-mode-opensandbox.md;
/// override with TASK189_TEST_OPENSANDBOX_URL/_API_KEY). Asserts:
/// same seed twice => same hash; different seed => different;
/// sandbox candidate byte-equals the native candidate for the
/// same effective parameters; publication through C02 works.
#[test]
#[ignore = "needs a local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn sandbox_deterministic_and_matches_native() {
    let registry = setup_sandbox_platformer(test_provider_config());

    let a = execute_candidate(
        &registry,
        "gen.platformer.fragment-sandbox",
        Some(42),
        &json!({}),
    )
    .unwrap();
    let b = execute_candidate(
        &registry,
        "gen.platformer.fragment-sandbox",
        Some(42),
        &json!({}),
    )
    .unwrap();
    assert_eq!(
        a.sha256_hex, b.sha256_hex,
        "sandbox determinism: same seed twice"
    );
    assert_eq!(a.bytes, b.bytes);
    println!(
        "SANDBOX_MEASURE seed=42 sha256={} bytes={}",
        a.sha256_hex,
        a.bytes.len()
    );

    let other = execute_candidate(
        &registry,
        "gen.platformer.fragment-sandbox",
        Some(43),
        &json!({}),
    )
    .unwrap();
    assert_ne!(a.sha256_hex, other.sha256_hex, "different seed must differ");

    let (_store, _extensions, native_registry) = setup_native_platformer();
    let native = execute_candidate(
        &native_registry,
        "gen.platformer.fragment",
        Some(42),
        &json!({}),
    )
    .unwrap();
    assert_eq!(
        a.bytes, native.bytes,
        "sandbox and native candidates must be byte-identical for seed 42"
    );
    assert_eq!(a.sha256_hex, native.sha256_hex);

    let mut recipes = RecipeRegistry::new();
    let outcome = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request(
            "gen.platformer.fragment-sandbox",
            "level-fragment-sandbox",
            Some(42),
            json!({}),
        ),
    )
    .unwrap();
    assert_eq!(outcome.sha256_hex, a.sha256_hex);
    assert_eq!(
        recipes
            .effective(&DerivativeId::new("level-fragment-sandbox"))
            .unwrap()
            .content,
        a.bytes.as_slice()
    );
}

/// Real OpenSandbox timeout: a generator that sleeps past its
/// 700ms budget is interrupted by the harness; the typed error
/// is BudgetExceeded and nothing is published.
#[test]
#[ignore = "needs a local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn sandbox_timeout_budget_interrupts() {
    let tmp = TempDir::new("slowpkg");
    let pkg = tmp.path().join("slow");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::write(
        pkg.join("slow.js"),
        "export async function generate() { await new Promise((r) => setTimeout(r, 60000)); return {}; }\n",
    )
    .unwrap();
    std::fs::write(
        pkg.join("generator.json"),
        json!({
            "format_version": 1,
            "id": "gen.test.slow",
            "version": "1.0.0",
            "algorithm_version": 1,
            "required_domain_version": "0.1",
            "class": "sandbox",
            "entry": "slow.js",
            "dependencies": [],
            "parameters_schema": { "type": "object", "additionalProperties": false, "properties": {}, "required": [] },
            "seed_sensitive": true,
            "budget": { "timeout_ms": 700, "max_output_bytes": 1900 },
            "permissions": { "network": false, "write_assets": false }
        })
        .to_string(),
    )
    .unwrap();

    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut registry = GeneratorRegistry::empty();
    registry.set_sandbox_config(test_provider_config());
    install_generator_from_dir(
        &store,
        &mut extensions,
        &mut registry,
        &pkg,
        PermissionGrants::default(),
    )
    .unwrap();

    let mut recipes = RecipeRegistry::new();
    let started = Instant::now();
    let err = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request("gen.test.slow", "slow-d1", Some(1), json!({})),
    )
    .unwrap_err();
    let elapsed = started.elapsed();
    println!(
        "SANDBOX_MEASURE timeout_budget elapsed_ms={} err={err}",
        elapsed.as_millis()
    );
    assert!(
        matches!(err, GeneratorError::BudgetExceeded { .. }),
        "expected BudgetExceeded, got {err:?}"
    );
    assert!(
        elapsed < Duration::from_secs(30),
        "timeout took too long: {elapsed:?}"
    );
    let record = recipes.derivative(&DerivativeId::new("slow-d1")).unwrap();
    assert!(
        record.published.is_none(),
        "timed-out run must publish nothing"
    );
    assert!(record.last_error.is_some());
}

// ─── TASK-239: separate artifact channel ────────────────────────

/// Always-run: the sandbox install cap is the artifact file
/// channel ceiling (1 MiB), not the retired 1900-byte envelope
/// tail; an over-ceiling budget and a malformed artifact kind
/// are rejected at manifest validation.
#[test]
fn sandbox_manifest_cap_is_the_artifact_channel() {
    let base = |budget: usize, kind: Option<&str>| {
        let mut m = json!({
            "format_version": 1,
            "id": "gen.test.cap",
            "version": "1.0.0",
            "algorithm_version": 1,
            "required_domain_version": "0.1",
            "class": "sandbox",
            "entry": "gen.js",
            "dependencies": [],
            "parameters_schema": { "type": "object", "properties": {}, "required": [] },
            "seed_sensitive": true,
            "budget": { "timeout_ms": 5000, "max_output_bytes": budget },
            "permissions": { "network": false, "write_assets": false }
        });
        if let Some(kind) = kind {
            m["artifact_kind"] = json!(kind);
        }
        serde_json::to_vec(&m).unwrap()
    };
    // The shipped sandbox kit now declares 65536 bytes.
    let kit = parse_generator_manifest(
        &std::fs::read(repo_generator_dir("platformer-sandbox").join("generator.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(kit.budget.max_output_bytes, 65536);
    kit.validate().unwrap();

    parse_generator_manifest(&base(65536, None))
        .unwrap()
        .validate()
        .unwrap();
    parse_generator_manifest(&base(1024 * 1024, None))
        .unwrap()
        .validate()
        .unwrap();
    let err = parse_generator_manifest(&base(1024 * 1024 + 1, None))
        .unwrap()
        .validate()
        .unwrap_err();
    assert!(
        matches!(err, GeneratorError::InvalidManifest(_)),
        "got {err:?}"
    );
    let err = parse_generator_manifest(&base(4096, Some("has space")))
        .unwrap()
        .validate()
        .unwrap_err();
    assert!(
        matches!(err, GeneratorError::InvalidManifest(_)),
        "got {err:?}"
    );
    parse_generator_manifest(&base(4096, Some("level-fragment")))
        .unwrap()
        .validate()
        .unwrap();
}

/// Real OpenSandbox (TASK-239 AC1): the platformer sandbox
/// generator at maximum size produces an artifact well over the
/// retired 1900-byte stdout-tail cap; it is published intact,
/// hash-checked, byte-equal to the native twin, and its receipt
/// is persisted with the candidate.
#[test]
#[ignore = "needs a local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn sandbox_large_artifact_over_old_cap_published_intact() {
    let params = json!({
        "platform_count": 8,
        "pickup_count": 8,
        "level_width": 2000,
        "enemy_speed": 500
    });
    let registry = setup_sandbox_platformer(test_provider_config());
    let candidate = execute_candidate(
        &registry,
        "gen.platformer.fragment-sandbox",
        Some(42),
        &params,
    )
    .unwrap();
    println!(
        "SANDBOX_MEASURE large_artifact bytes={} sha256={}",
        candidate.bytes.len(),
        candidate.sha256_hex
    );
    assert!(
        candidate.bytes.len() > 1900,
        "artifact must exceed the retired stdout-tail cap, got {} bytes",
        candidate.bytes.len()
    );
    let receipt = candidate
        .artifact_receipt
        .clone()
        .expect("sandbox candidate carries a validated receipt");
    assert_eq!(receipt.size_bytes as usize, candidate.bytes.len());
    assert_eq!(receipt.sha256_hex, candidate.sha256_hex);
    assert_eq!(receipt.kind, "generator-candidate");
    assert_eq!(receipt.generator_id, "gen.platformer.fragment-sandbox");
    assert_eq!(receipt.seed, 42);

    let (_store, _extensions, native_registry) = setup_native_platformer();
    let native = execute_candidate(
        &native_registry,
        "gen.platformer.fragment",
        Some(42),
        &params,
    )
    .unwrap();
    assert_eq!(
        candidate.bytes, native.bytes,
        "big sandbox artifact must byte-equal native twin"
    );
    assert!(
        native.artifact_receipt.is_none(),
        "native class has no transport receipt"
    );

    let mut recipes = RecipeRegistry::new();
    let outcome = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request(
            "gen.platformer.fragment-sandbox",
            "level-big",
            Some(42),
            params.clone(),
        ),
    )
    .unwrap();
    assert_eq!(outcome.sha256_hex, candidate.sha256_hex);
    assert_eq!(
        recipes
            .effective(&DerivativeId::new("level-big"))
            .unwrap()
            .content,
        candidate.bytes.as_slice()
    );
    // Receipt persisted with the published candidate (provenance).
    let receipt_asset = editor_model::ids::AssetId::new(
        "generators/gen.platformer.fragment-sandbox/receipts/level-big",
    );
    let persisted = recipes
        .source(&receipt_asset)
        .expect("receipt persisted next to derivative")
        .to_vec();
    let persisted_receipt: serde_json::Value = serde_json::from_slice(&persisted).unwrap();
    assert_eq!(persisted_receipt["sha256_hex"], candidate.sha256_hex);
    assert_eq!(
        persisted_receipt["size_bytes"],
        candidate.bytes.len() as u64
    );
    assert_eq!(
        persisted_receipt["generator_id"],
        "gen.platformer.fragment-sandbox"
    );
}

/// Real OpenSandbox (TASK-239): garbage on stdout — including a
/// forged legacy `GENERATOR_CANDIDATE:` line — never contaminates
/// the artifact channel; the published bytes are exactly the
/// returned candidate and the receipt hash covers only them.
#[test]
#[ignore = "needs a local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn sandbox_noisy_stdout_does_not_contaminate_artifact() {
    let tmp = TempDir::new("noisypkg");
    let pkg = tmp.path().join("noisy");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::write(
        pkg.join("noisy.js"),
        "export async function generate(input) {\n\
         \x20 console.log(\"noise \".repeat(200));\n\
         \x20 console.log('GENERATOR_CANDIDATE:{\"evil\":true}');\n\
         \x20 console.error(\"stderr noise\");\n\
         \x20 return { clean: true, seed: input.seed };\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        pkg.join("generator.json"),
        json!({
            "format_version": 1,
            "id": "gen.test.noisy",
            "version": "1.0.0",
            "algorithm_version": 1,
            "required_domain_version": "0.1",
            "class": "sandbox",
            "entry": "noisy.js",
            "dependencies": [],
            "parameters_schema": { "type": "object", "properties": {}, "required": [] },
            "seed_sensitive": true,
            "budget": { "timeout_ms": 10000, "max_output_bytes": 65536 },
            "permissions": { "network": false, "write_assets": false }
        })
        .to_string(),
    )
    .unwrap();

    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut registry = GeneratorRegistry::empty();
    registry.set_sandbox_config(test_provider_config());
    install_generator_from_dir(
        &store,
        &mut extensions,
        &mut registry,
        &pkg,
        PermissionGrants::default(),
    )
    .unwrap();

    let candidate = execute_candidate(&registry, "gen.test.noisy", Some(7), &json!({})).unwrap();
    assert_eq!(candidate.bytes, br#"{"clean":true,"seed":7}"#.to_vec());
    let receipt = candidate.artifact_receipt.expect("receipt present");
    assert_eq!(receipt.sha256_hex, candidate.sha256_hex);
    assert!(!String::from_utf8_lossy(&candidate.bytes).contains("evil"));
}

/// Real OpenSandbox (TASK-239 AC1/AC2): an artifact over the
/// declared budget aborts the transfer as a typed budget
/// rejection; nothing is published and the previously published
/// candidate (and its receipt) stay intact.
#[test]
#[ignore = "needs a local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn sandbox_oversized_artifact_rejected_without_publishing() {
    let tmp = TempDir::new("bigpkg");
    let pkg = tmp.path().join("big");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::write(
        pkg.join("big.js"),
        "export async function generate(input) {\n\
         \x20 if (input.parameters.small) return { ok: true };\n\
         \x20 return { blob: \"x\".repeat(5000) };\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        pkg.join("generator.json"),
        json!({
            "format_version": 1,
            "id": "gen.test.big",
            "version": "1.0.0",
            "algorithm_version": 1,
            "required_domain_version": "0.1",
            "class": "sandbox",
            "entry": "big.js",
            "dependencies": [],
            "parameters_schema": { "type": "object", "additionalProperties": false, "properties": { "small": { "type": "boolean", "default": false } }, "required": [] },
            "seed_sensitive": true,
            "budget": { "timeout_ms": 10000, "max_output_bytes": 1024 },
            "permissions": { "network": false, "write_assets": false }
        })
        .to_string(),
    )
    .unwrap();

    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut registry = GeneratorRegistry::empty();
    registry.set_sandbox_config(test_provider_config());
    install_generator_from_dir(
        &store,
        &mut extensions,
        &mut registry,
        &pkg,
        PermissionGrants::default(),
    )
    .unwrap();

    let mut recipes = RecipeRegistry::new();
    let first = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request("gen.test.big", "big-d1", Some(1), json!({"small": true})),
    )
    .unwrap();
    let first_bytes = recipes
        .effective(&DerivativeId::new("big-d1"))
        .unwrap()
        .content
        .to_vec();

    let err = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request("gen.test.big", "big-d1", Some(1), json!({})),
    )
    .unwrap_err();
    println!("SANDBOX_MEASURE oversized_artifact err={err}");
    assert!(
        matches!(err, GeneratorError::BudgetExceeded { .. }),
        "got {err:?}"
    );
    assert_eq!(
        recipes
            .effective(&DerivativeId::new("big-d1"))
            .unwrap()
            .content,
        first_bytes.as_slice(),
        "oversized run must leave the published candidate intact"
    );
    assert_eq!(
        first.artifact_receipt.expect("first receipt").sha256_hex,
        first.sha256_hex
    );
}

/// TASK-240: a derivative's persisted sandbox receipt (TASK-239) is
/// its typed reference — retrievable and validatable against the
/// published candidate (hash, size, algorithm version, seed and
/// parameters attribution), with tampering rejected typed-ly.
#[test]
fn derivative_receipt_validates_against_published_candidate() {
    use editor_application::extension::generator::sandbox::{
        ArtifactReceipt, parameters_sha256_hex,
    };
    use editor_application::extension::generator::{
        derivative_receipt, derivative_receipt_asset_id, validate_derivative_receipt,
    };
    use editor_model::ids::AssetId;

    let (_store, _extensions, registry) = setup_native_platformer();
    let mut recipes = RecipeRegistry::new();
    let outcome = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request(
            "gen.platformer.fragment",
            "level-receipt-1",
            Some(42),
            json!({}),
        ),
    )
    .unwrap();
    let derivative = DerivativeId::new("level-receipt-1");

    // Native publication persists no transport receipt: lookup is
    // absent and validation is a typed rejection, never a guess.
    assert!(derivative_receipt(&recipes, &derivative).is_none());
    let err = validate_derivative_receipt(&recipes, &derivative).unwrap_err();
    assert!(
        matches!(err, GeneratorError::ArtifactValidation(_)),
        "got {err:?}"
    );

    // Persist the receipt a sandbox publish would have recorded
    // (after TASK-239 host validation) over this candidate.
    let candidate =
        execute_candidate(&registry, "gen.platformer.fragment", Some(42), &json!({})).unwrap();
    let synthetic = recipes
        .source(&AssetId::new("generators/gen.platformer.fragment/input"))
        .expect("synthetic input asset")
        .to_vec();
    let parsed: Value = serde_json::from_slice(&synthetic).unwrap();
    let input = GeneratorInput {
        generator_id: "gen.platformer.fragment".to_string(),
        version: candidate.version.clone(),
        seed: 42,
        parameters: parsed["parameters"].clone(),
        inputs: Vec::new(),
    };
    let receipt = ArtifactReceipt {
        kind: "generator-candidate".to_string(),
        sha256_hex: outcome.sha256_hex.clone(),
        size_bytes: candidate.bytes.len() as u64,
        generator_id: "gen.platformer.fragment".to_string(),
        version: candidate.version.clone(),
        algorithm_version: outcome.publish.algorithm_version,
        seed: 42,
        parameters_sha256_hex: parameters_sha256_hex(&input),
    };
    let receipt_asset = derivative_receipt_asset_id("gen.platformer.fragment", "level-receipt-1");
    recipes.set_source(receipt_asset.clone(), serde_json::to_vec(&receipt).unwrap());

    assert_eq!(
        derivative_receipt(&recipes, &derivative),
        Some(receipt.clone())
    );
    assert_eq!(
        validate_derivative_receipt(&recipes, &derivative).unwrap(),
        receipt,
        "well-formed receipt validates against the published candidate"
    );

    // A tampered receipt hash is rejected and the published
    // candidate stays untouched.
    let published_before = recipes.effective(&derivative).unwrap().content.to_vec();
    let mut tampered = receipt;
    tampered.sha256_hex = "0".repeat(64);
    recipes.set_source(receipt_asset, serde_json::to_vec(&tampered).unwrap());
    let err = validate_derivative_receipt(&recipes, &derivative).unwrap_err();
    assert!(
        matches!(err, GeneratorError::ArtifactValidation(_)),
        "got {err:?}"
    );
    assert_eq!(
        recipes.effective(&derivative).unwrap().content,
        published_before.as_slice()
    );
}
