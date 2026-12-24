// Host-side extension session tokens (TASK-303, audit Baja: the WASM
// bridge did not authenticate the caller — page JS declared
// `extension_id`/`origin`/`actor` and could impersonate another
// registered extension).
//
// The host issues an opaque, unguessable token when an extension is
// registered (or when a host-seeded extension's session is minted) and
// stores the binding token → extension_id here, in memory only. Bridge
// operations that act as an extension present the token; the host
// resolves the identity from this map and never trusts an identity
// declared by the caller. Revocation happens on unregister.
//
// This module is deliberately pure (std only, token entropy supplied by
// the caller) so the binding logic is testable natively despite the
// crate being wasm32-only; see `crates/editor-wasm/tests/extension_auth.rs`.

use std::collections::BTreeMap;

/// In-memory map of live session tokens to the extension id each token
/// was issued for. Tokens are never derived from caller-supplied strings
/// (the WASM side mints UUIDv4 values host-side).
#[derive(Debug, Default)]
pub struct ExtensionSessionStore {
    by_token: BTreeMap<String, String>,
}

impl ExtensionSessionStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Bind `token` to `extension_id`. Re-issuing the same token replaces
    /// its previous binding.
    pub fn issue(&mut self, token: String, extension_id: String) {
        self.by_token.insert(token, extension_id);
    }

    /// Resolve a presented token to the extension it was issued for.
    /// An extension id, a foreign token, or a revoked token never
    /// resolves — only the exact issued token does.
    pub fn resolve(&self, token: &str) -> Option<String> {
        self.by_token.get(token).cloned()
    }

    /// Revoke every token issued for `extension_id` (called on
    /// unregister). Returns how many tokens were removed.
    pub fn revoke_extension(&mut self, extension_id: &str) -> usize {
        let before = self.by_token.len();
        self.by_token.retain(|_, id| id != extension_id);
        before - self.by_token.len()
    }

    // Used by the native test harness (tests/extension_auth.rs); the
    // wasm side only needs issue/resolve/revoke_extension.
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.by_token.is_empty()
    }
}
