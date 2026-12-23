//! TASK-228 integration tests for the Asset Factory (C22).
//!
//! Always-run (no network beyond loopback mock servers):
//! - fake provider determinism (hash twice + seed/profile sensitivity)
//! - candidate NOT published until explicit approval; rejection
//!   recorded and terminal; failed approval (revision conflict)
//!   preserves the previously published artifact
//! - full provenance on the approved candidate
//!   (provider/profile/license/seed/prompt/author)
//! - real HTTP provider against a loopback mock server, with the
//!   configured secret proven present on the wire and absent from
//!   every serialized payload / error string
//! - missing credential ⇒ typed error, transport never called
//! - budgets: period call limit, output-size limit, cooperative
//!   cancellation mid-run (published artifact intact)
//! - offline policy: fail-closed typed errors vs declared
//!   procedural fallback (provenance-flagged)
//! - batch import: dedup alias + summary report + per-entry errors
//! - typed errors: unknown provider/profile, kind mismatch,
//!   invalid profile, unreachable endpoint, unapproved-state misuse
//! - store persistence round-trip (candidates, ledger, profiles,
//!   C02 registry)

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use editor_application::extension::asset_factory::{
    ArtProfile, AssetCandidate, AssetFactory, AssetFactoryError, AssetKind, BatchEntryOutcome,
    CandidateState, CredentialRef, FakeProvider, GenerateRequest, HttpProvider, HttpProviderConfig,
    ImportEntry, OfflinePolicy, ProviderBudget, ProviderOutput, ProviderRequest,
    load_recipe_registry, save_recipe_registry,
};
use editor_application::extension::generator::CancellationToken;
use editor_application::{InMemoryProjectStore, ProjectStore};
use editor_model::principal::Principal;
use editor_model::recipes::{DerivativeId, RecipeRegistry};
use editor_model::time::Timestamp;
use serde_json::{Value, json};

fn gen_request(
    provider: &str,
    kind: AssetKind,
    derivative: &str,
    seed: u64,
    prompt: Option<&str>,
    parameters: Value,
    profile: Option<&str>,
) -> GenerateRequest {
    GenerateRequest {
        provider_id: provider.to_string(),
        kind,
        derivative_id: derivative.to_string(),
        prompt: prompt.map(str::to_string),
        seed: Some(seed),
        parameters,
        profile: profile.map(str::to_string),
        author: Principal::User,
        created_at: Timestamp(1000),
    }
}

/// Loopback HTTP server answering exactly one request with a
/// canned body; returns (port, receiver of the raw request head).
fn serve_once(status: u16, body: &[u8]) -> (u16, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = channel::<String>();
    let body = body.to_vec();
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        // Read until headers complete and Content-Length body arrived.
        loop {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    buf.extend(&chunk[..n]);
                    if let Some(hend) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..hend]).to_string();
                        let clen: usize = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if buf.len() >= hend + 4 + clen {
                            break;
                        }
                    }
                }
            }
        }
        let head = String::from_utf8_lossy(&buf).to_string();
        let _ = tx.send(head);
        let response = format!(
            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.write_all(&body);
        let _ = stream.flush();
    });
    (port, rx)
}

/// Provider that loops cooperatively until the token fires.
struct SlowProvider {
    calls: Arc<AtomicU64>,
}

impl editor_application::extension::asset_factory::AssetProvider for SlowProvider {
    fn id(&self) -> &str {
        "slow.image"
    }
    fn capabilities(&self) -> editor_application::extension::asset_factory::ProviderCapabilities {
        use editor_application::extension::asset_factory::{ProviderCapabilities, ProviderClass};
        ProviderCapabilities {
            kinds: vec![AssetKind::Image],
            class: ProviderClass::Fake,
            requires_network: false,
            requires_credential: false,
        }
    }
    fn budget(&self) -> ProviderBudget {
        ProviderBudget {
            timeout_ms: 80,
            max_output_bytes: 1024 * 1024,
            max_calls_per_period: None,
            max_bytes_per_period: None,
        }
    }
    fn generate(
        &self,
        _request: &ProviderRequest,
        token: &CancellationToken,
    ) -> Result<ProviderOutput, AssetFactoryError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        loop {
            if token.is_cancelled() {
                return Err(AssetFactoryError::Cancelled {
                    message: "slow provider cancelled between steps".to_string(),
                });
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[test]
fn fake_provider_deterministic_hash_twice_and_sensitivity() {
    let mut factory = AssetFactory::with_builtins();
    let req = |seed: u64, params: Value| {
        gen_request(
            "fake.image",
            AssetKind::Image,
            "hero",
            seed,
            Some("a knight"),
            params,
            None,
        )
    };
    let a = factory.generate(req(42, json!({}))).unwrap();
    let b = factory.generate(req(42, json!({}))).unwrap();
    assert_eq!(
        a.sha256_hex, b.sha256_hex,
        "same inputs must hash identically"
    );
    assert_eq!(a.bytes, b.bytes);
    assert_eq!(a.state, CandidateState::Pending);

    let other_seed = factory.generate(req(43, json!({}))).unwrap();
    assert_ne!(
        a.sha256_hex, other_seed.sha256_hex,
        "seed must affect bytes"
    );

    let other_params = factory
        .generate(req(42, json!({ "size_bytes": 2048 })))
        .unwrap();
    assert_ne!(a.sha256_hex, other_params.sha256_hex);

    // Audio fake delegates to the shipped synth: deterministic WAV.
    let audio = |f: &mut AssetFactory| {
        f.generate(gen_request(
            "fake.audio",
            AssetKind::Audio,
            "jump-sfx",
            7,
            None,
            json!({ "preset": "jump" }),
            None,
        ))
        .unwrap()
    };
    let w1 = audio(&mut factory);
    let w2 = audio(&mut factory);
    assert_eq!(w1.sha256_hex, w2.sha256_hex);
    assert_eq!(
        &w1.bytes[..4],
        b"RIFF",
        "audio candidate must be a real WAV"
    );
}

#[test]
fn candidate_not_published_until_approved_then_provenance_complete() {
    let mut factory = AssetFactory::with_builtins();
    let mut recipes = RecipeRegistry::new();
    let candidate = factory
        .generate(gen_request(
            "fake.image",
            AssetKind::Image,
            "hero-portrait",
            99,
            Some("knight portrait"),
            json!({ "size_bytes": 256 }),
            Some("pixel-art"),
        ))
        .unwrap();

    // Generation alone publishes nothing.
    let derivative = DerivativeId::new("hero-portrait");
    assert!(recipes.derivative(&derivative).is_none());
    assert!(recipes.effective(&derivative).is_none());
    assert_eq!(recipes.revision(), 0);

    let outcome = factory
        .approve(
            &candidate.id,
            &mut recipes,
            Principal::User,
            Timestamp(2000),
            None,
        )
        .unwrap();
    assert_eq!(outcome.fingerprint.len(), 64);
    let effective = recipes
        .effective(&derivative)
        .expect("published after approval");
    assert_eq!(effective.content, candidate.bytes.as_slice());

    // Full provenance on the approved candidate.
    let approved = factory.candidate(&candidate.id).unwrap();
    assert_eq!(approved.provenance.provider_id, "fake.image");
    assert_eq!(
        approved.provenance.profile_name.as_deref(),
        Some("pixel-art")
    );
    assert_eq!(
        approved.provenance.profile_version.as_deref(),
        Some("1.0.0")
    );
    assert_eq!(approved.provenance.license, "CC0-1.0-declared");
    assert_eq!(approved.provenance.seed, 99);
    assert_eq!(
        approved.provenance.prompt.as_deref(),
        Some("knight portrait")
    );
    assert_eq!(approved.provenance.author, Principal::User);
    assert_eq!(approved.provenance.created_at, Timestamp(1000));
    assert!(!approved.provenance.fallback_used);
    match &approved.state {
        CandidateState::Approved {
            reviewer,
            fingerprint,
            ..
        } => {
            assert_eq!(*reviewer, Principal::User);
            assert_eq!(fingerprint, &outcome.fingerprint);
        }
        other => panic!("expected Approved, got {other:?}"),
    }

    // Approving again is a typed invalid-state error.
    let err = factory
        .approve(
            &candidate.id,
            &mut recipes,
            Principal::User,
            Timestamp(3000),
            None,
        )
        .unwrap_err();
    assert!(
        matches!(err, AssetFactoryError::InvalidState(_)),
        "got {err:?}"
    );
}

#[test]
fn rejection_is_recorded_terminal_and_never_publishes() {
    let mut factory = AssetFactory::with_builtins();
    let mut recipes = RecipeRegistry::new();
    let candidate = factory
        .generate(gen_request(
            "fake.image",
            AssetKind::Image,
            "villain",
            5,
            None,
            json!({}),
            None,
        ))
        .unwrap();

    // Empty reason is refused.
    let err = factory
        .reject(&candidate.id, Principal::User, Timestamp(1), "  ")
        .unwrap_err();
    assert!(
        matches!(err, AssetFactoryError::InvalidRequest(_)),
        "got {err:?}"
    );

    let rejected = factory
        .reject(
            &candidate.id,
            Principal::User,
            Timestamp(2000),
            "off-profile colors",
        )
        .unwrap();
    match &rejected.state {
        CandidateState::Rejected {
            reason, reviewer, ..
        } => {
            assert_eq!(reason, "off-profile colors");
            assert_eq!(*reviewer, Principal::User);
        }
        other => panic!("expected Rejected, got {other:?}"),
    }
    assert!(recipes.effective(&DerivativeId::new("villain")).is_none());

    // Terminal: approval after rejection is typed-invalid, and a
    // second rejection too. Nothing was ever published.
    let err = factory
        .approve(
            &candidate.id,
            &mut recipes,
            Principal::User,
            Timestamp(3000),
            None,
        )
        .unwrap_err();
    assert!(
        matches!(err, AssetFactoryError::InvalidState(_)),
        "got {err:?}"
    );
    let err = factory
        .reject(&candidate.id, Principal::User, Timestamp(3000), "again")
        .unwrap_err();
    assert!(
        matches!(err, AssetFactoryError::InvalidState(_)),
        "got {err:?}"
    );
    assert_eq!(recipes.revision(), 0);
}

#[test]
fn failed_approval_preserves_previously_published() {
    let mut factory = AssetFactory::with_builtins();
    let mut recipes = RecipeRegistry::new();
    let first = factory
        .generate(gen_request(
            "fake.image",
            AssetKind::Image,
            "hero",
            1,
            None,
            json!({ "size_bytes": 128 }),
            None,
        ))
        .unwrap();
    let first_outcome = factory
        .approve(
            &first.id,
            &mut recipes,
            Principal::User,
            Timestamp(2000),
            None,
        )
        .unwrap();
    let published_before = recipes
        .derivative(&DerivativeId::new("hero"))
        .unwrap()
        .published
        .clone()
        .unwrap();

    // Second candidate for the same derivative; approval with a
    // stale expected revision must fail without touching the
    // published artifact, and the candidate stays Pending.
    let second = factory
        .generate(gen_request(
            "fake.image",
            AssetKind::Image,
            "hero",
            2,
            None,
            json!({ "size_bytes": 64 }),
            None,
        ))
        .unwrap();
    let err = factory
        .approve(
            &second.id,
            &mut recipes,
            Principal::User,
            Timestamp(3000),
            Some(999),
        )
        .unwrap_err();
    assert!(matches!(err, AssetFactoryError::Recipe(_)), "got {err:?}");
    let after = recipes.derivative(&DerivativeId::new("hero")).unwrap();
    assert_eq!(after.published.as_ref().unwrap(), &published_before);
    assert_eq!(
        after.published.as_ref().unwrap().fingerprint,
        first_outcome.fingerprint
    );
    assert_eq!(
        factory.candidate(&second.id).unwrap().state,
        CandidateState::Pending
    );
}

#[test]
fn profile_change_changes_fingerprint() {
    let mut factory = AssetFactory::with_builtins();
    factory
        .register_profile(ArtProfile {
            name: "neon-art".to_string(),
            version: "2.0.0".to_string(),
            kind: AssetKind::Image,
            params_by_provider: std::collections::BTreeMap::from([(
                "fake.image".to_string(),
                json!({ "style": "neon", "size_bytes": 1024 }),
            )]),
            license: "MIT-declared".to_string(),
        })
        .unwrap();
    let mut recipes = RecipeRegistry::new();
    let req = |profile: &str| {
        gen_request(
            "fake.image",
            AssetKind::Image,
            "hero",
            7,
            Some("same prompt"),
            json!({}),
            Some(profile),
        )
    };
    let a = factory.generate(req("pixel-art")).unwrap();
    let out_a = factory
        .approve(&a.id, &mut recipes, Principal::User, Timestamp(2000), None)
        .unwrap();
    let b = factory.generate(req("neon-art")).unwrap();
    let out_b = factory
        .approve(&b.id, &mut recipes, Principal::User, Timestamp(3000), None)
        .unwrap();
    assert_ne!(
        out_a.fingerprint, out_b.fingerprint,
        "profile is part of the C02 fingerprint"
    );
    assert_eq!(
        factory.candidate(&b.id).unwrap().provenance.license,
        "MIT-declared"
    );
}

#[test]
fn http_provider_real_client_against_loopback_and_secret_hygiene() {
    const SECRET: &str = "task228-test-secret-value";
    // SAFETY: distinct var names per test; no other thread reads them concurrently.
    unsafe { std::env::set_var("TASK228_HTTP_SECRET", SECRET) };
    // Response payload: base64 of b"png-bytes-from-server".
    let body = br#"{"data_base64":"cG5nLWJ5dGVzLWZyb20tc2VydmVy","model_version":"img-model-3"}"#;
    let (port, rx) = serve_once(200, body);
    let mut factory = AssetFactory::with_builtins();
    factory
        .register_provider(Arc::new(HttpProvider::new(
            HttpProviderConfig::new(
                "http.image",
                vec![AssetKind::Image],
                format!("http://127.0.0.1:{port}/generate"),
            )
            .with_credential(CredentialRef::EnvVar {
                name: "TASK228_HTTP_SECRET".to_string(),
            }),
        )))
        .unwrap();

    let candidate = factory
        .generate(gen_request(
            "http.image",
            AssetKind::Image,
            "server-hero",
            11,
            Some("server prompt"),
            json!({}),
            Some("pixel-art"),
        ))
        .unwrap();
    assert_eq!(candidate.bytes, b"png-bytes-from-server");
    assert_eq!(candidate.provenance.provider_id, "http.image");
    assert_eq!(
        candidate.provenance.model_version.as_deref(),
        Some("img-model-3")
    );

    // The real client really sent the credential on the wire…
    let head = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(
        head.contains(&format!("Authorization: Bearer {SECRET}")),
        "server must receive the bearer credential, head: {head}"
    );
    assert!(head.contains("server prompt") || head.contains("pixel-art"));

    // …and the secret appears in NO serialized payload or error.
    let payloads = [
        serde_json::to_string(&candidate.summary()).unwrap(),
        serde_json::to_string(&candidate.record()).unwrap(),
        serde_json::to_string(&factory.describe_provider("http.image").unwrap()).unwrap(),
        serde_json::to_string(&factory.ledger()).unwrap(),
        serde_json::to_string(&factory.candidate_summaries()).unwrap(),
        format!("{:?}", factory.candidate(&candidate.id).unwrap().provenance),
    ];
    for payload in &payloads {
        assert!(
            !payload.contains(SECRET),
            "secret leaked into serialized payload: {payload}"
        );
    }
    assert!(
        !candidate
            .bytes
            .windows(SECRET.len())
            .any(|w| w == SECRET.as_bytes())
    );
    unsafe { std::env::remove_var("TASK228_HTTP_SECRET") };
}

#[test]
fn http_provider_missing_credential_is_typed_and_never_calls_transport() {
    unsafe { std::env::remove_var("TASK228_MISSING_SECRET") };
    let counting = CountingTransport::default();
    let calls = counting.calls.clone();
    let mut factory = AssetFactory::with_builtins();
    factory
        .register_provider(Arc::new(HttpProvider::with_transport(
            HttpProviderConfig::new(
                "http.image",
                vec![AssetKind::Image],
                "http://127.0.0.1:9/generate",
            )
            .with_credential(CredentialRef::EnvVar {
                name: "TASK228_MISSING_SECRET".to_string(),
            }),
            Arc::new(counting),
        )))
        .unwrap();

    // Default policy: fail-closed typed error, no candidate, no call.
    let err = factory
        .generate(gen_request(
            "http.image",
            AssetKind::Image,
            "hero",
            1,
            None,
            json!({}),
            None,
        ))
        .unwrap_err();
    match &err {
        AssetFactoryError::MissingCredential { reference, message } => {
            assert!(reference.contains("TASK228_MISSING_SECRET"));
            assert!(message.contains("not set"), "got: {message}");
        }
        other => panic!("expected MissingCredential, got {other:?}"),
    }
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "transport must not be called"
    );
    assert!(factory.candidates().is_empty());

    // Fallback policy: declared procedural degradation, flagged.
    factory.set_offline_policy(OfflinePolicy::FallbackProcedural);
    let fallback = factory
        .generate(gen_request(
            "http.image",
            AssetKind::Image,
            "hero",
            1,
            None,
            json!({ "size_bytes": 64 }),
            None,
        ))
        .unwrap();
    assert!(fallback.provenance.fallback_used);
    assert_eq!(fallback.provenance.provider_id, "procedural.image");
    assert!(
        fallback
            .provenance
            .fallback_reason
            .as_deref()
            .unwrap_or_default()
            .contains("missing credential")
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0, "still no network call");
}

#[derive(Default)]
struct CountingTransport {
    calls: Arc<AtomicU64>,
}

impl editor_application::extension::asset_factory::HttpTransport for CountingTransport {
    fn post(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &[u8],
        _timeout_ms: u64,
    ) -> Result<editor_application::extension::asset_factory::HttpResponse, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(editor_application::extension::asset_factory::HttpResponse {
            status: 200,
            body: br#"{"data":"x"}"#.to_vec(),
        })
    }
}

#[test]
fn http_provider_unreachable_endpoint_is_typed() {
    // Bind then drop a listener to obtain a reliably closed port.
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let mut factory = AssetFactory::with_builtins();
    factory
        .register_provider(Arc::new(HttpProvider::new(HttpProviderConfig::new(
            "http.image",
            vec![AssetKind::Image],
            format!("http://127.0.0.1:{port}/generate?api_key=should-not-leak"),
        ))))
        .unwrap();
    let err = factory
        .generate(gen_request(
            "http.image",
            AssetKind::Image,
            "hero",
            1,
            None,
            json!({}),
            None,
        ))
        .unwrap_err();
    match &err {
        AssetFactoryError::Unreachable { endpoint, message } => {
            assert!(endpoint.contains("/generate"), "got endpoint {endpoint}");
            assert!(
                !endpoint.contains("should-not-leak"),
                "query must be stripped: {endpoint}"
            );
            assert!(!message.is_empty());
        }
        other => panic!("expected Unreachable, got {other:?}"),
    }
    assert!(factory.candidates().is_empty());
}

#[test]
fn period_budget_and_output_size_budget_stop_generation() {
    // Period call budget: 2 allowed, 3rd refused before dispatch.
    let mut factory = AssetFactory::with_builtins();
    let budget = ProviderBudget {
        timeout_ms: 5_000,
        max_output_bytes: 4096,
        max_calls_per_period: Some(2),
        max_bytes_per_period: None,
    };
    factory
        .register_provider(Arc::new(
            FakeProvider::new("limited.image", vec![AssetKind::Image]).with_budget(budget),
        ))
        .unwrap();
    let req = gen_request(
        "limited.image",
        AssetKind::Image,
        "hero",
        1,
        None,
        json!({ "size_bytes": 32 }),
        None,
    );
    factory.generate(req.clone()).unwrap();
    factory.generate(req.clone()).unwrap();
    let err = factory.generate(req.clone()).unwrap_err();
    match &err {
        AssetFactoryError::BudgetExceeded { message } => {
            assert!(message.contains("2 calls used of 2"), "got: {message}");
        }
        other => panic!("expected BudgetExceeded, got {other:?}"),
    }
    assert_eq!(
        factory.candidates().len(),
        2,
        "refused call records nothing"
    );
    assert_eq!(factory.ledger().calls.get("limited.image"), Some(&2));

    // Output-size budget: oversized candidate discarded.
    let mut factory2 = AssetFactory::with_builtins();
    let small = ProviderBudget {
        timeout_ms: 5_000,
        max_output_bytes: 64,
        max_calls_per_period: None,
        max_bytes_per_period: None,
    };
    factory2
        .register_provider(Arc::new(
            FakeProvider::new("tiny.image", vec![AssetKind::Image]).with_budget(small),
        ))
        .unwrap();
    let err = factory2
        .generate(gen_request(
            "tiny.image",
            AssetKind::Image,
            "hero",
            1,
            None,
            json!({ "size_bytes": 4096 }),
            None,
        ))
        .unwrap_err();
    match &err {
        AssetFactoryError::BudgetExceeded { message } => {
            assert!(message.contains("max_output_bytes"), "got: {message}");
        }
        other => panic!("expected BudgetExceeded, got {other:?}"),
    }
    assert!(
        factory2.candidates().is_empty(),
        "oversized candidate discarded"
    );
}

#[test]
fn cancellation_mid_run_preserves_published_and_records_no_candidate() {
    let calls = Arc::new(AtomicU64::new(0));
    let mut factory = AssetFactory::with_builtins();
    factory
        .register_provider(Arc::new(SlowProvider {
            calls: Arc::clone(&calls),
        }))
        .unwrap();
    let mut recipes = RecipeRegistry::new();

    // Publish a good artifact first (fake provider, same derivative).
    let good = factory
        .generate(gen_request(
            "fake.image",
            AssetKind::Image,
            "hero",
            3,
            None,
            json!({ "size_bytes": 128 }),
            None,
        ))
        .unwrap();
    factory
        .approve(
            &good.id,
            &mut recipes,
            Principal::User,
            Timestamp(2000),
            None,
        )
        .unwrap();
    let published_before = recipes
        .derivative(&DerivativeId::new("hero"))
        .unwrap()
        .published
        .clone()
        .unwrap();

    let started = std::time::Instant::now();
    let err = factory
        .generate(gen_request(
            "slow.image",
            AssetKind::Image,
            "hero",
            3,
            None,
            json!({}),
            None,
        ))
        .unwrap_err();
    assert!(
        matches!(err, AssetFactoryError::Cancelled { .. }),
        "expected Cancelled, got {err:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "cancellation took too long: {:?}",
        started.elapsed()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        factory.candidates().len(),
        1,
        "cancelled call records nothing"
    );
    let after = recipes.derivative(&DerivativeId::new("hero")).unwrap();
    assert_eq!(after.published.as_ref().unwrap(), &published_before);
}

#[test]
fn batch_import_dedup_alias_and_report() {
    let mut factory = AssetFactory::with_builtins();
    let entries = vec![
        ImportEntry {
            name: "hero.png".to_string(),
            bytes: b"PNGDATA-A".to_vec(),
        },
        ImportEntry {
            name: "hero-copy.png".to_string(),
            bytes: b"PNGDATA-A".to_vec(),
        },
        ImportEntry {
            name: "jump.wav".to_string(),
            bytes: b"RIFFfake".to_vec(),
        },
        ImportEntry {
            name: "notes.xyz".to_string(),
            bytes: b"???".to_vec(),
        },
        ImportEntry {
            name: "empty.png".to_string(),
            bytes: Vec::new(),
        },
    ];
    let report = factory
        .import_batch(entries, None, Principal::User, Timestamp(500))
        .unwrap();
    assert_eq!(report.processed, 5);
    assert_eq!(report.created, 2);
    assert_eq!(report.duplicates, 1);
    assert_eq!(report.errors, 2);

    let first_id = match &report.entries[0].outcome {
        BatchEntryOutcome::Created {
            candidate_id,
            sha256_hex,
        } => {
            assert_eq!(sha256_hex.len(), 64);
            candidate_id.clone()
        }
        other => panic!("expected Created, got {other:?}"),
    };
    match &report.entries[1].outcome {
        BatchEntryOutcome::Duplicate { alias_of, .. } => {
            assert_eq!(
                *alias_of, first_id,
                "duplicate must alias the first candidate"
            );
        }
        other => panic!("expected Duplicate, got {other:?}"),
    }
    assert!(matches!(
        report.entries[3].outcome,
        BatchEntryOutcome::Error { .. }
    ));
    assert!(matches!(
        report.entries[4].outcome,
        BatchEntryOutcome::Error { .. }
    ));
    assert_eq!(factory.candidates().len(), 2, "duplicate stores no copy");

    // Imported candidates are pending with import provenance.
    let imported = factory.candidate(&first_id).unwrap().clone();
    assert_eq!(imported.state, CandidateState::Pending);
    assert_eq!(imported.provenance.provider_id, "batch-import");
    assert_eq!(imported.provenance.source_name.as_deref(), Some("hero.png"));
    assert_eq!(imported.provenance.license, "undeclared");
    assert_eq!(imported.derivative_id, "imported/hero");

    // Re-importing the same bytes aliases again (idempotent batch).
    let again = factory
        .import_batch(
            vec![ImportEntry {
                name: "hero-again.png".to_string(),
                bytes: b"PNGDATA-A".to_vec(),
            }],
            None,
            Principal::User,
            Timestamp(600),
        )
        .unwrap();
    assert_eq!(again.duplicates, 1);
    assert_eq!(factory.candidates().len(), 2);

    // Approval publishes the imported bytes like any candidate.
    let mut recipes = RecipeRegistry::new();
    factory
        .approve(
            &first_id,
            &mut recipes,
            Principal::User,
            Timestamp(700),
            None,
        )
        .unwrap();
    assert_eq!(
        recipes
            .effective(&DerivativeId::new("imported/hero"))
            .unwrap()
            .content,
        b"PNGDATA-A"
    );

    // Unknown profile name fails the whole call before any entry.
    let err = factory
        .import_batch(
            vec![ImportEntry {
                name: "x.png".to_string(),
                bytes: b"x".to_vec(),
            }],
            Some("no-such-profile"),
            Principal::User,
            Timestamp(800),
        )
        .unwrap_err();
    assert!(
        matches!(err, AssetFactoryError::UnknownProfile(_)),
        "got {err:?}"
    );
}

#[test]
fn typed_errors_unknown_provider_profile_kind_and_invalid_profile() {
    let mut factory = AssetFactory::with_builtins();

    let err = factory
        .generate(gen_request(
            "nope.image",
            AssetKind::Image,
            "hero",
            1,
            None,
            json!({}),
            None,
        ))
        .unwrap_err();
    assert!(
        matches!(err, AssetFactoryError::UnknownProvider(_)),
        "got {err:?}"
    );

    let err = factory
        .generate(gen_request(
            "fake.image",
            AssetKind::Image,
            "hero",
            1,
            None,
            json!({}),
            Some("no-such-profile"),
        ))
        .unwrap_err();
    assert!(
        matches!(err, AssetFactoryError::UnknownProfile(_)),
        "got {err:?}"
    );

    let err = factory
        .generate(gen_request(
            "fake.audio",
            AssetKind::Image,
            "hero",
            1,
            None,
            json!({}),
            None,
        ))
        .unwrap_err();
    assert!(
        matches!(err, AssetFactoryError::KindMismatch(_)),
        "got {err:?}"
    );

    // Audio profile on an image request is a kind mismatch too.
    let err = factory
        .generate(gen_request(
            "fake.image",
            AssetKind::Image,
            "hero",
            1,
            None,
            json!({}),
            Some("retro-sfx"),
        ))
        .unwrap_err();
    assert!(
        matches!(err, AssetFactoryError::KindMismatch(_)),
        "got {err:?}"
    );

    // Missing seed: typed, nothing runs.
    let mut no_seed = gen_request(
        "fake.image",
        AssetKind::Image,
        "hero",
        1,
        None,
        json!({}),
        None,
    );
    no_seed.seed = None;
    let err = factory.generate(no_seed).unwrap_err();
    assert!(
        matches!(err, AssetFactoryError::InvalidRequest(_)),
        "got {err:?}"
    );
    assert!(factory.candidates().is_empty());

    // Invalid profile definitions are refused at registration.
    for bad in [
        ArtProfile {
            name: "bad-license".to_string(),
            version: "1.0.0".to_string(),
            kind: AssetKind::Image,
            params_by_provider: Default::default(),
            license: "  ".to_string(),
        },
        ArtProfile {
            name: "bad-version".to_string(),
            version: "v1".to_string(),
            kind: AssetKind::Image,
            params_by_provider: Default::default(),
            license: "MIT".to_string(),
        },
    ] {
        let err = factory.register_profile(bad).unwrap_err();
        assert!(
            matches!(err, AssetFactoryError::InvalidDefinition(_)),
            "got {err:?}"
        );
    }

    // Unknown candidate ids are typed everywhere.
    let mut recipes = RecipeRegistry::new();
    let err = factory
        .approve(
            "missing-id",
            &mut recipes,
            Principal::User,
            Timestamp(1),
            None,
        )
        .unwrap_err();
    assert!(
        matches!(err, AssetFactoryError::CandidateNotFound(_)),
        "got {err:?}"
    );
    let err = factory
        .reject("missing-id", Principal::User, Timestamp(1), "no")
        .unwrap_err();
    assert!(
        matches!(err, AssetFactoryError::CandidateNotFound(_)),
        "got {err:?}"
    );
}

#[test]
fn store_persistence_round_trip() {
    let store = InMemoryProjectStore::new();
    let mut factory = AssetFactory::with_builtins();
    let candidate = factory
        .generate(gen_request(
            "fake.audio",
            AssetKind::Audio,
            "coin",
            21,
            None,
            json!({ "preset": "coin" }),
            Some("retro-sfx"),
        ))
        .unwrap();
    factory.save_to_store(&store).unwrap();
    assert!(
        store
            .exists(
                &editor_application::extension::asset_factory::candidate_meta_path(&candidate.id)
            )
            .unwrap()
    );
    assert!(
        store
            .exists(
                &editor_application::extension::asset_factory::candidate_bin_path(&candidate.id)
            )
            .unwrap()
    );

    // Fresh factory + fresh process state reload everything.
    let mut loaded = AssetFactory::with_builtins();
    loaded.load_from_store(&store).unwrap();
    assert_eq!(loaded.candidates().len(), 1);
    let restored = loaded.candidate(&candidate.id).unwrap();
    assert_eq!(restored.bytes, candidate.bytes);
    assert_eq!(
        restored.provenance.profile_name.as_deref(),
        Some("retro-sfx")
    );
    assert_eq!(loaded.profile("pixel-art").is_some(), true);
    assert_eq!(
        loaded.ledger().calls.get("fake.audio"),
        factory.ledger().calls.get("fake.audio")
    );

    // Approval after reload publishes through a reloaded registry.
    let empty = load_recipe_registry(&store).unwrap();
    assert_eq!(empty.revision(), 0);
    let mut recipes = RecipeRegistry::new();
    loaded
        .approve(
            &candidate.id,
            &mut recipes,
            Principal::User,
            Timestamp(9000),
            None,
        )
        .unwrap();
    save_recipe_registry(&store, &recipes).unwrap();
    let reloaded_recipes = load_recipe_registry(&store).unwrap();
    assert_eq!(reloaded_recipes.revision(), recipes.revision());
    assert_eq!(
        reloaded_recipes
            .effective(&DerivativeId::new("coin"))
            .unwrap()
            .content,
        candidate.bytes.as_slice()
    );
}

#[test]
fn animation_kind_declared_with_fake_and_http_status_error_typed() {
    let mut factory = AssetFactory::with_builtins();
    let anim: AssetCandidate = factory
        .generate(gen_request(
            "fake.animation",
            AssetKind::Animation,
            "walk-cycle",
            4,
            None,
            json!({}),
            Some("sprite-loop"),
        ))
        .unwrap();
    assert_eq!(anim.kind, AssetKind::Animation);
    assert_eq!(anim.provenance.license, "CC0-1.0-declared");

    // Non-2xx from the real client is a typed HttpStatus, and the
    // secret (if the server echoes it) is redacted from the message.
    const SECRET: &str = "task228-status-secret";
    unsafe { std::env::set_var("TASK228_STATUS_SECRET", SECRET) };
    let body = format!("bad key {SECRET} supplied").into_bytes();
    let (port, _rx) = serve_once(401, &body);
    factory
        .register_provider(Arc::new(HttpProvider::new(
            HttpProviderConfig::new(
                "http.audio",
                vec![AssetKind::Audio],
                format!("http://127.0.0.1:{port}/tts"),
            )
            .with_credential(CredentialRef::EnvVar {
                name: "TASK228_STATUS_SECRET".to_string(),
            }),
        )))
        .unwrap();
    let err = factory
        .generate(gen_request(
            "http.audio",
            AssetKind::Audio,
            "voice",
            1,
            None,
            json!({}),
            None,
        ))
        .unwrap_err();
    match &err {
        AssetFactoryError::HttpStatus {
            status, message, ..
        } => {
            assert_eq!(*status, 401);
            assert!(
                !message.contains(SECRET),
                "secret must be redacted: {message}"
            );
            assert!(message.contains("[redacted]"));
        }
        other => panic!("expected HttpStatus, got {other:?}"),
    }
    unsafe { std::env::remove_var("TASK228_STATUS_SECRET") };
}
