//! Axum router and app state setup.
//!
//! Hardening (TASK-184):
//! - The upstream client is built from validated configuration (base URL +
//!   timeout); the API key stays server-side and is never logged.
//! - CORS never falls back to `Any`: only the configured origins are
//!   allowed, and only `GET`/`POST` with `Content-Type`.
//! - A `Host` guard requires a local host name (`localhost`, `127.0.0.1`,
//!   `::1`) as a second local-identity barrier on top of the loopback bind,
//!   so a page tricking the browser into calling the proxy with a foreign
//!   `Host` (DNS rebinding) is rejected with 403.
//! - Request bodies are capped (`max_body_bytes`): oversized requests are
//!   rejected with a structured 413 before JSON extraction; chunked bodies
//!   are additionally bounded by axum's `DefaultBodyLimit`.
//! - Session identity and accumulated budget (TASK-199, see
//!   `crate::session`): `POST /v1/propose` requires an ephemeral session
//!   token issued by `GET /v1/session` (header `X-AI-Session`), unless the
//!   operator explicitly opted in to anonymous-local mode. Invalid or
//!   missing identity is a structured 401 before the provider is called;
//!   an exhausted accumulated budget is a structured 429, also before
//!   any provider call. `/v1/health` stays unauthenticated (local `Host`
//!   guard still applies) and reveals nothing beyond liveness.

use axum::{
    extract::{DefaultBodyLimit, Request, State},
    http::{header, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tracing::info;

use crate::config::AppConfig;
use crate::error::AppError;
use crate::handlers::propose::AppState;
use crate::handlers::{health_handler, propose_handler, session_handler};
use crate::openai::OpenAIClient;
use crate::session::{
    BudgetConfig, BudgetTracker, SessionId, SessionStore, ANONYMOUS_SESSION_ID, SESSION_HEADER,
};

/// Reject requests whose `Host` is not a local name. Browsers always send
/// `Host` for the local frontend (`http://localhost:11435`), so this does
/// not change the happy-path contract; anything else fails closed.
async fn local_host_guard(req: Request, next: Next) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if !is_local_host(host) {
        return AppError::Forbidden(
            "proxy only accepts local Host (localhost/127.0.0.1/::1)".to_string(),
        )
        .into_response();
    }
    next.run(req).await
}

fn is_local_host(host: &str) -> bool {
    let name = host_name(host);
    matches!(name, "localhost" | "127.0.0.1" | "::1")
}

fn host_name(host: &str) -> &str {
    let trimmed = host.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        // IPv6 literal: [::1] or [::1]:11435
        match rest.find(']') {
            Some(end) => &rest[..end],
            None => trimmed,
        }
    } else if trimmed.matches(':').count() > 1 {
        // Bare IPv6 literal without brackets/port, e.g. "::1".
        trimmed
    } else {
        match trimmed.rsplit_once(':') {
            Some((name, port)) if port.chars().all(|c| c.is_ascii_digit()) && !port.is_empty() => {
                name
            }
            _ => trimmed,
        }
    }
}

/// Session identity guard for `/v1/propose` (TASK-199). By default the
/// `X-AI-Session` header must name a live session issued by
/// `GET /v1/session`; anything else is a structured 401 and the provider
/// is never called. In the explicit anonymous-local opt-in the validated
/// `Host` guard alone is the identity and all such calls share one
/// budget bucket. Other routes (`/v1/health`, `/v1/session`) pass
/// through: health is liveness-only and session issuance has its own
/// request-header requirement.
async fn session_auth_guard(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Response {
    if req.uri().path() != "/v1/propose" {
        return next.run(req).await;
    }
    if state.allow_anonymous_local {
        req.extensions_mut()
            .insert(SessionId(ANONYMOUS_SESSION_ID.to_string()));
        return next.run(req).await;
    }
    let token = req
        .headers()
        .get(SESSION_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_string());
    match token {
        Some(token) if state.sessions.validate(&token).await => {
            req.extensions_mut().insert(SessionId(token));
            next.run(req).await
        }
        _ => AppError::Unauthorized(
            "missing or invalid session; obtain one from GET /v1/session".to_string(),
        )
        .into_response(),
    }
}

/// Structured 413 for requests whose declared `Content-Length` exceeds the
/// configured body cap, before any body buffering happens.
async fn content_length_guard(
    State(limit): State<usize>,
    req: Request,
    next: Next,
) -> Response {
    if let Some(length) = req
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<usize>().ok())
    {
        if length > limit {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                Json(json!({
                    "error": format!("request body too large: {length} bytes exceeds limit of {limit} bytes")
                })),
            )
                .into_response();
        }
    }
    next.run(req).await
}

/// Build the axum Router with all routes and middleware.
pub fn build_router(config: &AppConfig) -> Router {
    // Create OpenAI client from validated configuration.
    let openai_client = Arc::new(OpenAIClient::with_endpoint(
        config.openai_api_key.clone(),
        config.model.clone(),
        config.openai_base_url.clone(),
        config.upstream_timeout_secs,
    ));

    let app_state = AppState::new(
        openai_client,
        config.token_threshold,
        config.max_concurrent,
        Arc::new(SessionStore::new(Duration::from_secs(config.session_ttl_secs))),
        Arc::new(BudgetTracker::new(BudgetConfig {
            max_calls_per_session: config.max_calls_per_session as u64,
            max_calls_global: config.max_calls_global as u64,
            max_tokens_per_session: config.max_tokens_per_session,
            max_tokens_global: config.max_tokens_global,
        })),
        config.allow_anonymous_local,
    );

    // CORS: only the configured origins (validated non-empty, no wildcard
    // at config load). An empty list here denies all cross-origin reads
    // instead of silently opening up.
    let allowed_origins: Vec<HeaderValue> = config
        .allowed_origins
        .iter()
        .filter_map(|origin| origin.parse::<HeaderValue>().ok())
        .collect();

    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(allowed_origins))
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([
            header::CONTENT_TYPE,
            header::HeaderName::from_static(SESSION_HEADER),
            header::HeaderName::from_static(crate::session::SESSION_REQUEST_HEADER),
        ]);

    // Layer order (outermost runs first): body limit, content-length,
    // local-Host guard, session auth, CORS, handler. So a foreign Host is
    // 403 before any session check, and unauthenticated propose calls are
    // 401 before the handler (and provider) are reached.
    let router = Router::new()
        .route("/v1/health", get(health_handler))
        .route("/v1/session", get(session_handler))
        .route("/v1/propose", post(propose_handler))
        .layer(cors)
        .layer(middleware::from_fn_with_state(
            app_state.clone(),
            session_auth_guard,
        ))
        .layer(middleware::from_fn(local_host_guard))
        .layer(middleware::from_fn_with_state(
            config.max_body_bytes,
            content_length_guard,
        ))
        .layer(DefaultBodyLimit::max(config.max_body_bytes))
        .with_state(app_state);

    info!(
        bind = %config.bind_socket_addr(),
        model = %config.model,
        token_threshold = config.token_threshold,
        allowed_origins = ?config.allowed_origins,
        max_body_bytes = config.max_body_bytes,
        max_concurrent = config.max_concurrent,
        upstream_timeout_secs = config.upstream_timeout_secs,
        allow_anonymous_local = config.allow_anonymous_local,
        session_ttl_secs = config.session_ttl_secs,
        max_calls_per_session = config.max_calls_per_session,
        max_calls_global = config.max_calls_global,
        max_tokens_per_session = config.max_tokens_per_session,
        max_tokens_global = config.max_tokens_global,
        "AI proxy server configured"
    );

    router
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_host_accepts_loopback_names() {
        assert!(is_local_host("localhost"));
        assert!(is_local_host("localhost:11435"));
        assert!(is_local_host("127.0.0.1:11435"));
        assert!(is_local_host("[::1]:11435"));
        assert!(is_local_host("::1"));
    }

    #[test]
    fn local_host_rejects_foreign_or_missing() {
        assert!(!is_local_host("evil.example.com"));
        assert!(!is_local_host("evil.example.com:11435"));
        assert!(!is_local_host("192.168.1.10:11435"));
        assert!(!is_local_host(""));
        assert!(!is_local_host("localhost.evil.com"));
    }
}
