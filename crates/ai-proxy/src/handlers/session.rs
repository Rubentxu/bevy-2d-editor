//! `GET /v1/session` handler (TASK-199): issues an ephemeral session
//! token for a local client such as the editor GUI.
//!
//! Issuance requires the custom `X-AI-Session-Request` header. Browsers
//! must CORS-preflight custom headers and the proxy only allows the
//! configured origins, so a drive-by website cannot mint a session; a
//! same-host non-browser client can, bounded by the budgets in
//! [`crate::session`]. The local-`Host` guard in `server.rs` still applies.

use axum::{extract::State, http::HeaderMap, Json};
use serde::Serialize;
use tracing::info;

use crate::error::AppError;
use crate::handlers::propose::AppState;
use crate::session::SESSION_REQUEST_HEADER;

/// Session issuance response. The token is returned only here: it is
/// never logged by the proxy and never persisted server-side beyond the
/// in-memory session store.
#[derive(Serialize)]
pub struct SessionResponse {
    pub session_token: String,
    pub expires_in_secs: u64,
}

/// `GET /v1/session` — mint a new ephemeral session token.
pub async fn session_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<SessionResponse>, AppError> {
    let requested = headers
        .get(SESSION_REQUEST_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim() == "1")
        .unwrap_or(false);
    if !requested {
        return Err(AppError::Forbidden(
            "session issuance requires the X-AI-Session-Request header".to_string(),
        ));
    }
    let token = state
        .sessions
        .issue()
        .await
        .ok_or(AppError::TooManyRequests)?;
    // Deliberately no token in the log line.
    info!(endpoint = "/v1/session", "session issued");
    Ok(Json(SessionResponse {
        expires_in_secs: state.sessions.ttl_secs(),
        session_token: token,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers_with(request: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(value) = request {
            headers.insert(
                SESSION_REQUEST_HEADER,
                HeaderValue::from_str(value).unwrap(),
            );
        }
        headers
    }

    #[test]
    fn only_explicit_request_header_counts() {
        let check = |h: &HeaderMap| {
            h.get(SESSION_REQUEST_HEADER)
                .and_then(|value| value.to_str().ok())
                .map(|value| value.trim() == "1")
                .unwrap_or(false)
        };
        assert!(check(&headers_with(Some("1"))));
        assert!(!check(&headers_with(Some("yes"))));
        assert!(!check(&headers_with(None)));
    }
}
