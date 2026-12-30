//! WASM bridge for the screen-flow studio (TASK-778).
//!
//! Thin adapter over the pure [`crate::screen_flow_session`]: draft
//! editing, graph selection, validation (broken-link origin),
//! save/reopen and the keyboard preview stack all decide in Rust.
//! React only forwards intent (selected node, edited transition
//! fields, preview keys) and renders the returned state. The config
//! on the wire is the same serde `ScreenFlowConfig` contract the
//! agent consumes — what the panel saves is what reopening reads.

use std::sync::{Mutex, MutexGuard, OnceLock};

use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

use crate::screen_flow::{NavKind, ScreenFlowError};
use crate::screen_flow_session::ScreenFlowSession;

static SCREEN_FLOW_SESSION: OnceLock<Mutex<ScreenFlowSession>> = OnceLock::new();

fn session() -> MutexGuard<'static, ScreenFlowSession> {
    SCREEN_FLOW_SESSION
        .get_or_init(|| Mutex::new(ScreenFlowSession::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Structured form of a flow error: stable `kind`, human `message`,
/// and the origin fields a broken link must name (screen/edge/item).
fn error_json(error: &ScreenFlowError) -> Value {
    let mut payload = json!({
        "kind": error_kind(error),
        "message": error.to_string(),
    });
    let obj = payload.as_object_mut().expect("fresh json object");
    match error {
        ScreenFlowError::UnknownScreen { id, context } => {
            obj.insert("id".into(), json!(id));
            obj.insert("origin".into(), json!(context));
        }
        ScreenFlowError::UnknownPhase { screen, phase } => {
            obj.insert("screen".into(), json!(screen));
            obj.insert("phase".into(), json!(phase));
            obj.insert("origin".into(), json!(screen));
        }
        ScreenFlowError::RootNotPlaying { root } => {
            obj.insert("root".into(), json!(root));
            obj.insert("origin".into(), json!(root));
        }
        ScreenFlowError::EmptyScreen { screen } => {
            obj.insert("screen".into(), json!(screen));
            obj.insert("origin".into(), json!(screen));
        }
        ScreenFlowError::DuplicateScreen { id } => {
            obj.insert("id".into(), json!(id));
            obj.insert("origin".into(), json!(id));
        }
        ScreenFlowError::DuplicateItem { screen, item } => {
            obj.insert("screen".into(), json!(screen));
            obj.insert("item".into(), json!(item));
            obj.insert("origin".into(), json!(screen));
        }
        ScreenFlowError::InvalidAction {
            screen,
            item,
            action,
        } => {
            obj.insert("screen".into(), json!(screen));
            obj.insert("item".into(), json!(item));
            obj.insert("action".into(), json!(action));
            obj.insert("origin".into(), json!(screen));
        }
        ScreenFlowError::DuplicateTransition { from, event } => {
            obj.insert("from".into(), json!(from));
            obj.insert("event".into(), json!(event));
            obj.insert("origin".into(), json!(from));
        }
        ScreenFlowError::ImpossibleRoute {
            from,
            event,
            detail,
        } => {
            obj.insert("from".into(), json!(from));
            obj.insert("event".into(), json!(event));
            obj.insert("detail".into(), json!(detail));
            obj.insert("origin".into(), json!(from));
        }
        ScreenFlowError::AutomaticCycle { path } => {
            obj.insert("path".into(), json!(path));
            if let Some(first) = path.first() {
                obj.insert("origin".into(), json!(first));
            }
        }
        ScreenFlowError::UnreachableScreen { id } => {
            obj.insert("id".into(), json!(id));
            obj.insert("origin".into(), json!(id));
        }
        ScreenFlowError::NoTransition { from, event } => {
            obj.insert("from".into(), json!(from));
            obj.insert("event".into(), json!(event));
            obj.insert("origin".into(), json!(from));
        }
        ScreenFlowError::NoFocusedItem { screen } => {
            obj.insert("screen".into(), json!(screen));
            obj.insert("origin".into(), json!(screen));
        }
    }
    payload
}

fn error_kind(error: &ScreenFlowError) -> &'static str {
    match error {
        ScreenFlowError::DuplicateScreen { .. } => "duplicate_screen",
        ScreenFlowError::UnknownScreen { .. } => "unknown_screen",
        ScreenFlowError::UnknownPhase { .. } => "unknown_phase",
        ScreenFlowError::RootNotPlaying { .. } => "root_not_playing",
        ScreenFlowError::EmptyScreen { .. } => "empty_screen",
        ScreenFlowError::DuplicateItem { .. } => "duplicate_item",
        ScreenFlowError::InvalidAction { .. } => "invalid_action",
        ScreenFlowError::DuplicateTransition { .. } => "duplicate_transition",
        ScreenFlowError::ImpossibleRoute { .. } => "impossible_route",
        ScreenFlowError::AutomaticCycle { .. } => "automatic_cycle",
        ScreenFlowError::UnreachableScreen { .. } => "unreachable_screen",
        ScreenFlowError::NoTransition { .. } => "no_transition",
        ScreenFlowError::NoFocusedItem { .. } => "no_focused_item",
    }
}

fn state_json(session: &ScreenFlowSession) -> Value {
    let validation = session.validation();
    let preview = session.preview();
    json!({
        "config": session.draft(),
        "saved_config": session.saved(),
        "selected": session.selected(),
        "dirty": session.dirty(),
        "valid": validation.is_ok(),
        "validation_error": validation.as_ref().err().map(error_json),
        "preview": {
            "stack": preview.screen_ids(),
            "top": preview.top(),
            "phase": preview.phase().name(),
            "focused": preview.focused_item(),
            "depth": preview.depth(),
            "blocks_simulation": preview.blocks_simulation(),
            "pending_action": preview.pending_action(),
        },
    })
}

fn ok_state(session: &ScreenFlowSession) -> String {
    json!({ "ok": true, "state": state_json(session) }).to_string()
}

fn err_response(error: &ScreenFlowError, session: &ScreenFlowSession) -> String {
    json!({
        "ok": false,
        "error": error_json(error),
        "state": state_json(session),
    })
    .to_string()
}

fn parse_kind(kind: &str) -> Option<NavKind> {
    match kind {
        "push" => Some(NavKind::Push),
        "pop" => Some(NavKind::Pop),
        "pop_to_root" => Some(NavKind::PopToRoot),
        "replace" => Some(NavKind::Replace),
        _ => None,
    }
}

/// Current studio state: draft + saved configs, graph selection,
/// validation verdict and the preview stack.
#[wasm_bindgen]
pub fn screen_flow_get() -> String {
    let guard = session();
    ok_state(&guard)
}

/// Select a screen node in the graph (menu / pause / settings …).
/// Unknown ids are a typed error and keep the selection.
#[wasm_bindgen]
pub fn screen_flow_select(screen_id: &str) -> String {
    let mut guard = session();
    match guard.select(screen_id) {
        Ok(()) => ok_state(&guard),
        Err(error) => err_response(&error, &guard),
    }
}

/// Modify one declared transition of the draft. The edit lands even
/// when it breaks the flow (that is how a broken link is authored);
/// the returned state's `validation_error` then names the origin
/// edge and `screen_flow_save` refuses to write. An undeclared
/// edge or an unknown kind is a typed error without mutation.
#[wasm_bindgen]
pub fn screen_flow_set_transition(from: &str, event: &str, to: &str, kind: &str) -> String {
    let mut guard = session();
    let Some(kind) = parse_kind(kind) else {
        return json!({
            "ok": false,
            "error": {
                "kind": "invalid_kind",
                "message": format!("unknown transition kind '{kind}'"),
                "origin": from,
            },
            "state": state_json(&guard),
        })
        .to_string();
    };
    match guard.set_transition(from, event, to, kind) {
        Ok(()) => ok_state(&guard),
        Err(error) => err_response(&error, &guard),
    }
}

/// Save the draft. While the draft is invalid the write is blocked:
/// the typed origin error comes back and the saved config is
/// unchanged (visible in the returned state).
#[wasm_bindgen]
pub fn screen_flow_save() -> String {
    let mut guard = session();
    match guard.save() {
        Ok(()) => ok_state(&guard),
        Err(error) => err_response(&error, &guard),
    }
}

/// Discard the draft and reopen from the saved config.
#[wasm_bindgen]
pub fn screen_flow_reopen() -> String {
    let mut guard = session();
    guard.reopen();
    ok_state(&guard)
}

/// Drive the preview by one key event: `escape`, `focus_next`,
/// `focus_prev`, `activate`, `focus_loss`, `reset`.
#[wasm_bindgen]
pub fn screen_flow_preview(event: &str) -> String {
    let mut guard = session();
    match guard.preview_event(event) {
        Ok(()) => ok_state(&guard),
        Err(error) => err_response(&error, &guard),
    }
}
