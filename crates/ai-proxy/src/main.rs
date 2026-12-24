//! AI Proxy — local Rust HTTP proxy that holds the OpenAI API key server-side.
//!
//! Exposes `POST /v1/propose` which accepts `{ prompt, scene_snapshot, schemas }`
//! and returns command proposals from GPT-4o via function-calling.
//!
//! Usage:
//!     cargo run -p ai-proxy
//!
//! Environment variables:
//!     OPENAI_API_KEY               — required; OpenAI API key (never logged or returned)
//!     OPENAI_MODEL                 — model name (default: gpt-4o)
//!     PORT                         — port to bind (default: 11435)
//!     BIND_ADDR                    — bind address (default: 127.0.0.1; non-loopback
//!                                    requires AI_PROXY_ALLOW_NON_LOOPBACK=1)
//!     AI_PROXY_ALLOW_NON_LOOPBACK  — explicit opt-in for non-loopback binds (1/true/yes)
//!     TOKEN_THRESHOLD              — max tokens before scene truncation (default: 10000)
//!     ALLOWED_ORIGINS              — comma-separated CORS origins (default: http://localhost:5173;
//!                                    wildcard `*` is rejected)
//!     MAX_BODY_BYTES               — max request body bytes (default: 4194304)
//!     MAX_CONCURRENT_REQUESTS      — max concurrent provider calls (default: 4)
//!     UPSTREAM_TIMEOUT_SECS        — provider call timeout (default: 60)
//!     OPENAI_BASE_URL              — OpenAI-compatible base URL (default: https://api.openai.com/v1)
//!     AI_PROXY_ALLOW_ANONYMOUS_LOCAL — 1 = legacy Host-only identity without
//!                                    a session token (default: 0, fail-closed;
//!                                    clients use GET /v1/session + X-AI-Session)
//!     AI_PROXY_SESSION_TTL_SECS    — session lifetime seconds (default: 43200)
//!     AI_PROXY_MAX_CALLS_PER_SESSION — accumulated calls per session (default: 200)
//!     AI_PROXY_MAX_CALLS_GLOBAL    — accumulated calls process-wide (default: 1000)
//!     AI_PROXY_MAX_TOKENS_PER_SESSION — accumulated tokens per session (default: 2000000)
//!     AI_PROXY_MAX_TOKENS_GLOBAL   — accumulated tokens process-wide (default: 10000000)
//!
//! Invalid or unsafe values fail closed at startup with a clear error.

use clap::Parser;
use std::net::SocketAddr;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use ai_proxy::config::AppConfig;
use ai_proxy::server::build_router;

#[derive(Debug, Parser)]
#[command(name = "ai-proxy", version)]
#[command(about = "AI-assisted editing proxy — holds OpenAI key server-side")]
struct Args {
    /// Port to listen on (overrides PORT env var).
    #[arg(short, long, env = "PORT")]
    port: Option<u16>,

    /// OpenAI model to use (overrides OPENAI_MODEL env var).
    #[arg(long, env = "OPENAI_MODEL")]
    model: Option<String>,

    /// Maximum tokens before scene truncation (overrides TOKEN_THRESHOLD env var).
    #[arg(long, env = "TOKEN_THRESHOLD")]
    token_threshold: Option<usize>,

    /// Bind address (overrides BIND_ADDR env var; default 127.0.0.1).
    #[arg(long, env = "BIND_ADDR")]
    bind: Option<std::net::IpAddr>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Initialize tracing
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "ai_proxy=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    // Parse CLI args
    let args = Args::parse();

    // Load config (OPENAI_API_KEY is required)
    let mut config = AppConfig::from_env().map_err(|e| {
        eprintln!("ERROR: {}", e);
        e
    })?;

    // CLI overrides env
    if let Some(p) = args.port {
        config.port = p;
    }
    if let Some(m) = args.model {
        config.model = m;
    }
    if let Some(t) = args.token_threshold {
        config.token_threshold = t;
    }
    if let Some(b) = args.bind {
        config.bind_addr = b;
    }

    // Re-validate after CLI overrides so no path can start unvalidated.
    config.validate().map_err(|e| {
        eprintln!("ERROR: {}", e);
        e
    })?;

    let addr: SocketAddr = config.bind_socket_addr();

    let router = build_router(&config);

    tracing::info!("Starting AI proxy on {}", addr);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, router).await?;

    Ok(())
}
