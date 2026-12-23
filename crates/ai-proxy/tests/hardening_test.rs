//! TASK-184 hardening tests: restrictive configuration, local identity,
//! consumption/concurrency limits and secret redaction, all against a
//! fake OpenAI-compatible provider bound to loopback on an ephemeral port.
//! No test ever contacts a real provider: the upstream base URL always
//! points at the in-process fake below, and the fake is aborted at the
//! end of every test.

use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderMap, Request, StatusCode},
    routing::post,
    Json, Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tokio::sync::Mutex;
use tower::ServiceExt;

use ai_proxy::config::AppConfig;
use ai_proxy::server::build_router;

/// Sentinel secret configured in the proxy under test. Assertions prove it
/// never appears in responses, even when the fake upstream echoes it back.
const SENTINEL: &str = "SENTINEL-SECRET-DO-NOT-LEAK-184";

#[derive(Clone)]
enum FakeMode {
    Ok,
    /// Echo the received bearer credential into a 500 error body.
    EchoSecretInError,
    Slow(Duration),
}

#[derive(Clone)]
struct FakeState {
    mode: Arc<Mutex<FakeMode>>,
    seen_auth: Arc<Mutex<Option<String>>>,
    hits: Arc<AtomicUsize>,
}

fn ok_chat_response() -> Value {
    json!({
        "model": "fake-model",
        "choices": [{
            "message": {
                "tool_calls": [{
                    "function": {
                        "name": "propose_commands",
                        "arguments": "{\"commands\":[{\"type\":\"CreateEntity\",\"id\":\"ent_ai_1\",\"name\":\"Fake\",\"components\":[]}],\"rationale\":\"fake ok\"}"
                    }
                }],
                "content": null
            }
        }]
    })
}

async fn fake_handler(
    State(state): State<FakeState>,
    headers: HeaderMap,
    Json(_body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    state.hits.fetch_add(1, Ordering::SeqCst);
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    *state.seen_auth.lock().await = auth.clone();
    match state.mode.lock().await.clone() {
        FakeMode::Ok => (StatusCode::OK, Json(ok_chat_response())),
        FakeMode::EchoSecretInError => {
            let credential = auth
                .as_deref()
                .and_then(|a| a.strip_prefix("Bearer "))
                .unwrap_or("");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": format!("upstream boom, credential was {credential}")})),
            )
        }
        FakeMode::Slow(delay) => {
            tokio::time::sleep(delay).await;
            (StatusCode::OK, Json(ok_chat_response()))
        }
    }
}

/// Start the fake provider on an ephemeral loopback port.
/// Returns (base_url, state, abort handle). Caller must abort the handle.
async fn start_fake(mode: FakeMode) -> (String, FakeState, tokio::task::AbortHandle) {
    let state = FakeState {
        mode: Arc::new(Mutex::new(mode)),
        seen_auth: Arc::new(Mutex::new(None)),
        hits: Arc::new(AtomicUsize::new(0)),
    };
    let app = Router::new()
        .route("/v1/chat/completions", post(fake_handler))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://127.0.0.1:{port}/v1"), state, handle.abort_handle())
}

fn test_config(openai_base_url: String) -> AppConfig {
    AppConfig {
        openai_api_key: SENTINEL.to_string(),
        port: 11435,
        model: "fake-model".to_string(),
        token_threshold: 10_000,
        allowed_origins: vec!["http://localhost:5173".to_string()],
        bind_addr: IpAddr::from([127, 0, 0, 1]),
        allow_non_loopback: false,
        max_body_bytes: 4 * 1024 * 1024,
        max_concurrent: 4,
        upstream_timeout_secs: 10,
        openai_base_url,
    }
}

fn valid_body() -> Value {
    json!({
        "prompt": "add a player",
        "scene_snapshot": {"entities": []},
        "schemas": [{"type_id": "editor.Transform2D", "fields": [{"name": "translation", "type": "Vec2"}]}]
    })
}

fn propose_request(host: Option<&str>, body: Value) -> Request<Body> {
    let body_string = body.to_string();
    let mut builder = Request::builder()
        .method("POST")
        .uri("/v1/propose")
        .header(header::CONTENT_TYPE, "application/json")
        // Real `fetch` calls always send Content-Length for a string body;
        // set it explicitly so oneshot requests match wire behaviour.
        .header(header::CONTENT_LENGTH, body_string.len().to_string());
    if let Some(host) = host {
        builder = builder.header(header::HOST, host);
    }
    builder.body(Body::from(body_string)).unwrap()
}

async fn body_string(res: axum::response::Response) -> String {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn happy_path_against_fake_provider_and_no_secret_in_response() {
    let (base_url, fake, abort) = start_fake(FakeMode::Ok).await;
    // The upstream is the loopback fake by construction: no external call.
    assert!(base_url.starts_with("http://127.0.0.1:"));
    let app = build_router(&test_config(base_url));

    let res = app
        .oneshot(propose_request(Some("localhost:11435"), valid_body()))
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let body = body_string(res).await;
    assert!(body.contains("CreateEntity"), "body: {body}");
    assert!(body.contains("fake-model"), "body: {body}");
    assert!(!body.contains(SENTINEL), "secret leaked in body: {body}");

    assert_eq!(fake.hits.load(Ordering::SeqCst), 1);
    let seen_auth = fake.seen_auth.lock().await.clone();
    assert_eq!(seen_auth.as_deref(), Some(format!("Bearer {SENTINEL}").as_str()));
    abort.abort();
}

#[tokio::test]
async fn upstream_error_echoing_secret_is_redacted() {
    let (base_url, _fake, abort) = start_fake(FakeMode::EchoSecretInError).await;
    let app = build_router(&test_config(base_url));

    let res = app
        .oneshot(propose_request(Some("localhost:11435"), valid_body()))
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::BAD_GATEWAY);
    let body = body_string(res).await;
    assert!(!body.contains(SENTINEL), "secret leaked in error body: {body}");
    assert!(body.contains("[REDACTED]"), "expected redaction marker: {body}");
    abort.abort();
}

#[tokio::test]
async fn oversized_body_is_rejected_with_413() {
    let (base_url, fake, abort) = start_fake(FakeMode::Ok).await;
    let mut config = test_config(base_url);
    config.max_body_bytes = 1024;
    let app = build_router(&config);

    let oversized = json!({
        "prompt": "x".repeat(4096),
        "scene_snapshot": {"entities": []},
        "schemas": [{"type_id": "editor.Transform2D"}]
    });
    let res = app
        .oneshot(propose_request(Some("localhost:11435"), oversized))
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let body = body_string(res).await;
    assert!(body.contains("error"), "expected structured error: {body}");
    assert_eq!(fake.hits.load(Ordering::SeqCst), 0, "provider must not be called");
    abort.abort();
}

#[tokio::test]
async fn foreign_or_missing_host_is_rejected_with_403() {
    let (base_url, fake, abort) = start_fake(FakeMode::Ok).await;
    let app = build_router(&test_config(base_url));

    let res = app
        .clone()
        .oneshot(propose_request(Some("evil.example.com"), valid_body()))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let res = app
        .oneshot(propose_request(None, valid_body()))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert_eq!(fake.hits.load(Ordering::SeqCst), 0, "provider must not be called");
    abort.abort();
}

#[tokio::test]
async fn excess_concurrency_is_rejected_with_429() {
    let (base_url, _fake, abort) =
        start_fake(FakeMode::Slow(Duration::from_millis(500))).await;
    let mut config = test_config(base_url);
    config.max_concurrent = 1;
    let app = build_router(&config);

    let first = {
        let app = app.clone();
        tokio::spawn(async move {
            app.oneshot(propose_request(Some("localhost:11435"), valid_body()))
                .await
                .unwrap()
        })
    };
    // Let the first request reach the (slow) provider and hold the permit.
    tokio::time::sleep(Duration::from_millis(100)).await;

    let second = app
        .oneshot(propose_request(Some("localhost:11435"), valid_body()))
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
    let body = body_string(second).await;
    assert!(body.contains("error"), "expected structured error: {body}");

    let first_res = first.await.unwrap();
    assert_eq!(first_res.status(), StatusCode::OK);
    abort.abort();
}

#[tokio::test]
async fn upstream_timeout_is_reported_as_502() {
    let (base_url, _fake, abort) =
        start_fake(FakeMode::Slow(Duration::from_secs(3))).await;
    let mut config = test_config(base_url);
    config.upstream_timeout_secs = 1;
    let app = build_router(&config);

    let res = app
        .oneshot(propose_request(Some("localhost:11435"), valid_body()))
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::BAD_GATEWAY);
    abort.abort();
}

#[tokio::test]
async fn health_endpoint_accepts_local_host() {
    let (base_url, _fake, abort) = start_fake(FakeMode::Ok).await;
    let app = build_router(&test_config(base_url));

    let req = Request::builder()
        .method("GET")
        .uri("/v1/health")
        .header(header::HOST, "127.0.0.1:11435")
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    abort.abort();
}
