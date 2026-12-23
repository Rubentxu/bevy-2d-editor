//! Session identity and accumulated consumption budget (TASK-199).
//!
//! Threat model and design, resolving the TASK-184 tension ("no token
//! because it would break the local frontend contract"):
//! - The proxy is a loopback-only local tool. B13 requires a *real*
//!   session identity instead of treating "any local process / any Host
//!   trick" as authorised, so identity is now an ephemeral session token
//!   issued by this proxy itself (`GET /v1/session`), held only in memory,
//!   never persisted and never logged.
//! - The local GUI obtains a session with no user friction: a single
//!   `fetch` from its own origin (see `frontend/src/services/ai-assistant.ts`).
//!   Issuance requires the custom `X-AI-Session-Request` header, which
//!   forces a CORS preflight in browsers, so a drive-by website cannot
//!   silently mint a session (CORS only allows configured origins).
//!   A non-browser local process can still mint one; that residual is
//!   bounded by the per-session and global budgets below and is the same
//!   trust boundary as TASK-184's loopback bind.
//! - `POST /v1/propose` requires the `X-AI-Session` header by default.
//!   Missing/invalid/expired tokens fail closed with a structured 401
//!   before the provider is touched. The legacy `Host`-only mode remains
//!   available only as the explicit `AI_PROXY_ALLOW_ANONYMOUS_LOCAL=1`
//!   opt-in (dev/back-compat), never as the silent default.
//! - Consumption is accounted per session *and* globally for the process:
//!   calls are always counted (reserved before the provider call, so a
//!   failing upstream call still consumed quota); tokens are counted
//!   when the provider reports `usage`. Budgets are process-lifetime
//!   (no durable persistence exists to reuse) and reset on restart.

use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::Mutex as AsyncMutex;

/// Header carrying the session token on `POST /v1/propose`.
pub const SESSION_HEADER: &str = "x-ai-session";
/// Header a client must send to request session issuance. Being a custom
/// header, browsers must preflight it, which CORS restricts to the
/// configured origins.
pub const SESSION_REQUEST_HEADER: &str = "x-ai-session-request";

/// Session bucket used in the explicit anonymous-local opt-in mode.
pub const ANONYMOUS_SESSION_ID: &str = "anonymous-local";

/// Upper bound on live sessions; issuance prunes expired entries first
/// and refuses new sessions beyond this cap.
const MAX_LIVE_SESSIONS: usize = 4096;

/// Validated session identity carried through request extensions.
#[derive(Debug, Clone)]
pub struct SessionId(pub String);

/// In-memory store of issued session tokens. Tokens are random 256-bit
/// hex strings kept only as map keys in process memory: never written to
/// disk, never logged.
pub struct SessionStore {
    ttl: Duration,
    sessions: AsyncMutex<HashMap<String, Instant>>,
}

impl SessionStore {
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            sessions: AsyncMutex::new(HashMap::new()),
        }
    }

    pub fn ttl_secs(&self) -> u64 {
        self.ttl.as_secs()
    }

    /// Issue a fresh session token, or `None` when the live-session cap
    /// is reached even after pruning expired entries.
    pub async fn issue(&self) -> Option<String> {
        let now = Instant::now();
        let mut sessions = self.sessions.lock().await;
        sessions.retain(|_, expires_at| *expires_at > now);
        if sessions.len() >= MAX_LIVE_SESSIONS {
            return None;
        }
        let token = random_token();
        sessions.insert(token.clone(), now + self.ttl);
        Some(token)
    }

    /// True when `token` names a live (unexpired) session. Expired entries
    /// are evicted lazily here.
    pub async fn validate(&self, token: &str) -> bool {
        if token.is_empty() {
            return false;
        }
        let mut sessions = self.sessions.lock().await;
        match sessions.get(token) {
            Some(expires_at) if *expires_at > Instant::now() => true,
            Some(_) => {
                sessions.remove(token);
                false
            }
            None => false,
        }
    }
}

/// 256-bit random token as lowercase hex. Reads `/dev/urandom` (the proxy
/// targets the same Unix hosts as TASK-184); if that is unavailable, falls
/// back to mixing time, pid and a counter through a hasher.
fn random_token() -> String {
    let mut bytes = [0u8; 32];
    if let Ok(mut file) = std::fs::File::open("/dev/urandom") {
        if file.read_exact(&mut bytes).is_ok() {
            return hex(&bytes);
        }
    }
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seed = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut state = nanos ^ ((std::process::id() as u64) << 32) ^ seed;
    for byte in &mut bytes {
        // xorshift64*: deterministic stream seeded from the values above.
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        *byte = (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 56) as u8;
    }
    hex(&bytes)
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Configured accumulated-consumption limits.
#[derive(Debug, Clone, Copy)]
pub struct BudgetConfig {
    pub max_calls_per_session: u64,
    pub max_calls_global: u64,
    pub max_tokens_per_session: u64,
    pub max_tokens_global: u64,
}

/// Accumulated consumption counters.
#[derive(Debug, Clone, Copy, Default)]
pub struct Consumption {
    pub calls: u64,
    pub tokens: u64,
}

#[derive(Default)]
struct BudgetInner {
    per_session: HashMap<String, Consumption>,
    global: Consumption,
}

/// Process-lifetime accounting of provider consumption, per session and
/// global. All mutations are serialised through one mutex so concurrent
/// requests cannot race past a cap.
pub struct BudgetTracker {
    config: BudgetConfig,
    inner: AsyncMutex<BudgetInner>,
}

impl BudgetTracker {
    pub fn new(config: BudgetConfig) -> Self {
        Self {
            config,
            inner: AsyncMutex::new(BudgetInner::default()),
        }
    }

    /// Reserve one provider call for `session`. On success the call is
    /// already counted for both the session and the process (a call that
    /// then fails upstream still consumed quota). On exhaustion returns a
    /// structured message and the caller must not touch the provider.
    ///
    /// Token caps are checked against already-accounted usage, so a token
    /// cap can be exceeded by at most the final in-flight call's usage;
    /// call caps are hard caps checked before the reservation.
    pub async fn try_reserve_call(&self, session: &str) -> Result<(), String> {
        let mut inner = self.inner.lock().await;
        let session_use = inner
            .per_session
            .get(session)
            .copied()
            .unwrap_or_default();
        let global_use = inner.global;
        if session_use.calls >= self.config.max_calls_per_session {
            return Err(format!(
                "session call budget exhausted: {} calls reached the limit of {}",
                session_use.calls, self.config.max_calls_per_session
            ));
        }
        if global_use.calls >= self.config.max_calls_global {
            return Err(format!(
                "global call budget exhausted: {} calls reached the limit of {}",
                global_use.calls, self.config.max_calls_global
            ));
        }
        if self.config.max_tokens_per_session > 0
            && session_use.tokens >= self.config.max_tokens_per_session
        {
            return Err(format!(
                "session token budget exhausted: {} tokens reached the limit of {}",
                session_use.tokens, self.config.max_tokens_per_session
            ));
        }
        if self.config.max_tokens_global > 0
            && global_use.tokens >= self.config.max_tokens_global
        {
            return Err(format!(
                "global token budget exhausted: {} tokens reached the limit of {}",
                global_use.tokens, self.config.max_tokens_global
            ));
        }
        inner
            .per_session
            .entry(session.to_string())
            .or_default()
            .calls += 1;
        inner.global.calls += 1;
        Ok(())
    }

    /// Account provider-reported tokens for a completed call. A missing
    /// usage report accounts zero tokens (calls are always accounted).
    pub async fn record_tokens(&self, session: &str, total_tokens: Option<u64>) {
        let Some(tokens) = total_tokens else {
            return;
        };
        let mut inner = self.inner.lock().await;
        inner
            .per_session
            .entry(session.to_string())
            .or_default()
            .tokens += tokens;
        inner.global.tokens += tokens;
    }

    /// Current consumption for a session plus the process-global
    /// counters, for logging/support. Never includes token material.
    pub async fn snapshot(&self, session: &str) -> (Consumption, Consumption) {
        let inner = self.inner.lock().await;
        (
            inner.per_session.get(session).copied().unwrap_or_default(),
            inner.global,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn issued_tokens_are_unique_and_validate() {
        let store = SessionStore::new(Duration::from_secs(60));
        let a = store.issue().await.unwrap();
        let b = store.issue().await.unwrap();
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
        assert!(store.validate(&a).await);
        assert!(store.validate(&b).await);
        assert!(!store.validate("nope").await);
        assert!(!store.validate("").await);
    }

    #[tokio::test]
    async fn expired_sessions_do_not_validate() {
        let store = SessionStore::new(Duration::from_millis(1));
        let token = store.issue().await.unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(!store.validate(&token).await);
    }

    #[tokio::test]
    async fn call_budget_is_enforced_per_session_and_globally() {
        let budget = BudgetTracker::new(BudgetConfig {
            max_calls_per_session: 2,
            max_calls_global: 3,
            max_tokens_per_session: 1_000_000,
            max_tokens_global: 1_000_000,
        });
        budget.try_reserve_call("s1").await.unwrap();
        budget.try_reserve_call("s1").await.unwrap();
        assert!(budget.try_reserve_call("s1").await.is_err());
        budget.try_reserve_call("s2").await.unwrap();
        // Global cap (3) now reached even for a fresh session.
        assert!(budget.try_reserve_call("s3").await.is_err());
    }

    #[tokio::test]
    async fn token_budget_blocks_after_accounted_usage() {
        let budget = BudgetTracker::new(BudgetConfig {
            max_calls_per_session: 100,
            max_calls_global: 100,
            max_tokens_per_session: 150,
            max_tokens_global: 1_000_000,
        });
        budget.try_reserve_call("s1").await.unwrap();
        budget.record_tokens("s1", Some(100)).await;
        budget.try_reserve_call("s1").await.unwrap();
        budget.record_tokens("s1", Some(100)).await;
        assert!(budget.try_reserve_call("s1").await.is_err());
        let (session, global) = budget.snapshot("s1").await;
        assert_eq!(session.calls, 2);
        assert_eq!(session.tokens, 200);
        assert_eq!(global.tokens, 200);
    }
}
