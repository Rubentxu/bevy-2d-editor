//! Native tests for the host-side extension session store (TASK-303).
//!
//! The crate is wasm32-only (`#![cfg(target_arch = "wasm32")]` in
//! `lib.rs`), so the pure store module is pulled in directly here; the
//! same source is compiled into the WASM crate as `mod extension_auth`.

mod extension_auth {
    include!("../src/extension_auth.rs");
}

use extension_auth::ExtensionSessionStore;

const EXT_A: &str = "builtin.logic-bricks.controllers";
const EXT_B: &str = "builtin.logic-recipes";
const TOKEN_A: &str = "3f8a2c1e-0000-4000-8000-00000000000a";
const TOKEN_B: &str = "3f8a2c1e-0000-4000-8000-00000000000b";

#[test]
fn token_resolves_to_the_extension_it_was_issued_for() {
    let mut store = ExtensionSessionStore::new();
    store.issue(TOKEN_A.to_string(), EXT_A.to_string());
    assert_eq!(store.resolve(TOKEN_A).as_deref(), Some(EXT_A));
}

#[test]
fn declared_extension_id_is_not_a_handle() {
    // The pre-TASK-303 bridge accepted a caller-declared extension id;
    // that string must never resolve as a session handle.
    let mut store = ExtensionSessionStore::new();
    store.issue(TOKEN_A.to_string(), EXT_A.to_string());
    assert_eq!(store.resolve(EXT_A), None);
    assert_eq!(store.resolve(EXT_B), None);
}

#[test]
fn foreign_handle_never_authorizes_as_another_extension() {
    let mut store = ExtensionSessionStore::new();
    store.issue(TOKEN_A.to_string(), EXT_A.to_string());
    store.issue(TOKEN_B.to_string(), EXT_B.to_string());

    // A caller holding A's token but declaring B's identity: resolution
    // yields A (the host-side binding), never the declared B. The submit
    // path builds origin/actor from this resolved id only.
    let resolved = store.resolve(TOKEN_A).expect("A's token is live");
    assert_eq!(resolved, EXT_A);
    assert_ne!(resolved, EXT_B);

    // B's token likewise resolves only to B, and unknown tokens to none.
    assert_eq!(store.resolve(TOKEN_B).as_deref(), Some(EXT_B));
    assert_eq!(store.resolve("not-an-issued-token"), None);
    assert_eq!(store.resolve(""), None);
}

#[test]
fn unregister_revokes_all_tokens_of_that_extension_only() {
    let mut store = ExtensionSessionStore::new();
    store.issue(TOKEN_A.to_string(), EXT_A.to_string());
    store.issue(TOKEN_B.to_string(), EXT_B.to_string());
    let extra_a = "3f8a2c1e-0000-4000-8000-00000000000c";
    store.issue(extra_a.to_string(), EXT_A.to_string());

    assert_eq!(store.revoke_extension(EXT_A), 2);
    assert_eq!(store.resolve(TOKEN_A), None);
    assert_eq!(store.resolve(extra_a), None);
    // Other extensions' sessions survive the revocation.
    assert_eq!(store.resolve(TOKEN_B).as_deref(), Some(EXT_B));
    assert!(!store.is_empty());
}
