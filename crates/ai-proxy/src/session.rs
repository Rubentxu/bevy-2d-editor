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

use std::collections::{HashMap, VecDeque};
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

/// Upper bound on `BudgetTracker` per-session entries (TASK-309). The
/// tracker previously grew without bound under session churn because
/// nothing evicted expired sessions' entries. It now tracks at most as
/// many sessions as the `SessionStore` can hold live, evicting
/// oldest-first-seen entries FIFO; [`BudgetTracker::forget_session`]
/// is the explicit expiry hook for callers that learn a session ended.
const MAX_TRACKED_SESSIONS: usize = MAX_LIVE_SESSIONS;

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

/// 256-bit random token as lowercase hex, from the OS RNG via
/// `getrandom` (TASK-300). There is deliberately no fallback stream: if
/// OS randomness is unavailable the process fails closed (panic) rather
/// than minting a predictable token.
fn random_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .expect("session token generation requires OS randomness (getrandom)");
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
    /// Session ids in first-seen order, parallel to `per_session` keys;
    /// the front is the FIFO eviction victim when the cap is reached.
    order: VecDeque<String>,
    global: Consumption,
}

impl BudgetInner {
    /// Ensure `session` has a tracked entry, evicting oldest-first-seen
    /// entries (FIFO) while at the [`MAX_TRACKED_SESSIONS`] cap.
    /// Eviction resets only that session's per-session counters if it
    /// later returns; the process-global counters are never evicted.
    fn ensure_tracked(&mut self, session: &str) {
        if self.per_session.contains_key(session) {
            return;
        }
        while self.per_session.len() >= MAX_TRACKED_SESSIONS {
            match self.order.pop_front() {
                Some(oldest) => {
                    self.per_session.remove(&oldest);
                }
                None => break,
            }
        }
        self.per_session
            .insert(session.to_string(), Consumption::default());
        self.order.push_back(session.to_string());
    }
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
        inner.ensure_tracked(session);
        inner
            .per_session
            .get_mut(session)
            .expect("ensure_tracked inserted the session entry")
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
        inner.ensure_tracked(session);
        inner
            .per_session
            .get_mut(session)
            .expect("ensure_tracked inserted the session entry")
            .tokens += tokens;
        inner.global.tokens += tokens;
    }

    /// Drop `session`'s per-session entry (TASK-309): the expiry hook
    /// for callers that learn the session ended (e.g. an expired token
    /// rejected by `SessionStore`). The global counters are untouched.
    /// Without any caller invoking this, the [`MAX_TRACKED_SESSIONS`]
    /// FIFO cap still bounds the map; this hook only frees the entry
    /// sooner.
    pub async fn forget_session(&self, session: &str) {
        let mut inner = self.inner.lock().await;
        inner.per_session.remove(session);
        inner.order.retain(|s| s != session);
    }

    /// Number of per-session entries currently tracked, for
    /// logging/support. Bounded by [`MAX_TRACKED_SESSIONS`].
    pub async fn tracked_session_count(&self) -> usize {
        self.inner.lock().await.per_session.len()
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

    fn generous_budget() -> BudgetTracker {
        BudgetTracker::new(BudgetConfig {
            max_calls_per_session: 1_000_000,
            max_calls_global: 10_000_000,
            max_tokens_per_session: 1_000_000_000,
            max_tokens_global: 1_000_000_000,
        })
    }

    #[tokio::test]
    async fn tracked_sessions_are_bounded_by_fifo_eviction() {
        // TASK-309: churn beyond the cap must not grow the map without
        // bound; oldest-first-seen entries are evicted, global counters
        // survive eviction.
        let budget = generous_budget();
        for i in 0..(MAX_TRACKED_SESSIONS + 5) {
            budget.try_reserve_call(&format!("s{i}")).await.unwrap();
        }
        assert_eq!(budget.tracked_session_count().await, MAX_TRACKED_SESSIONS);
        let (evicted, global) = budget.snapshot("s0").await;
        assert_eq!(evicted.calls, 0, "oldest session was evicted");
        assert_eq!(global.calls, (MAX_TRACKED_SESSIONS + 5) as u64);
        let (latest, _) = budget
            .snapshot(&format!("s{}", MAX_TRACKED_SESSIONS + 4))
            .await;
        assert_eq!(latest.calls, 1);
    }

    #[tokio::test]
    async fn forget_session_drops_only_that_entry() {
        let budget = generous_budget();
        budget.try_reserve_call("s1").await.unwrap();
        budget.try_reserve_call("s2").await.unwrap();
        budget.forget_session("s1").await;
        assert_eq!(budget.tracked_session_count().await, 1);
        let (gone, global) = budget.snapshot("s1").await;
        assert_eq!(gone.calls, 0);
        assert_eq!(global.calls, 2, "global counters are never pruned");
        let (kept, _) = budget.snapshot("s2").await;
        assert_eq!(kept.calls, 1);
    }
}
