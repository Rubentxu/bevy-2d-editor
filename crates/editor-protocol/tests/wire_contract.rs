//! TASK-331: TS↔Rust wire-contract golden.
//!
//! `wire-contract.json` next to this crate's `Cargo.toml` is a
//! committed golden GENERATED HERE from the real serde types the
//! frontend consumes across the WASM boundary — never hand-written
//! on the TS side:
//!
//! - `scene_snapshot`: a [`SceneDocument`] serialized exactly as
//!   `editor_bevy::get_scene_snapshot` serializes the active
//!   document (`serde_json::to_string(doc)`); the frontend reads
//!   this shape through `engine-bridge` / the SDK `SceneDocument`
//!   type (`frontend/src/sdk/types.ts`).
//! - `pending_change_set`: a [`PendingChangeSet`] serialized as
//!   the editor-WASM pending-changeset seam does
//!   (`submit_pending_change_set` / `get_pending_change_sets`),
//!   with its op built from a typed [`Command`] so the op wire
//!   form is the production `{"type": "CreateEntity", ...}` tag
//!   shape, not a hand-typed JSON literal.
//! - `error_codes` (TASK-336): the sorted stable strings of the
//!   full Rust `ErrorCode::ALL` vocabulary — every code a service
//!   can emit — so the node proof can assert the codes TypeScript
//!   branches on are all declared in Rust (renaming one regenerates
//!   this list and breaks the TS subset check until TS catches up).
//! - `typed_error`: `ProposalError::RevisionConflict::error_object()`,
//!   the typed `{code, message, expected_revision, actual_revision}`
//!   object the WASM bridge surfaces verbatim and the TS SDK error
//!   mapper (`sdkErrorFromCliFailure`) consumes. (The protocol
//!   `DispatchError` enum has no serde JSON form — Display text
//!   only — so it cannot anchor a JSON contract.)
//!
//! The node proof (`frontend/src/services/webmcp-adapter.test.ts`,
//! run by the quick gate's `frontend-node-tests` stage) compares
//! these three forms against the shapes its fake bridge and the
//! SDK mapper expect, so a Rust shape change that regenerates
//! this golden breaks the node test until TS is updated.
//!
//! Regenerate after an intentional wire change with:
//!   WIRE_CONTRACT_UPDATE=1 cargo test -p editor-protocol --test wire_contract

use std::collections::BTreeMap;
use std::path::Path;

use editor_model::command::Command;
use editor_model::component::ComponentInstance;
use editor_model::document::{Entity, SceneDocument};
use editor_model::ids::{LocalId, StableId};
use editor_model::error_code::ErrorCode;
use editor_model::pending_change_set::{PendingChangeSet, ProposalError};
use editor_model::schema::ComponentTypeId;
use editor_model::semantic_selection::ObservedRevision;

fn transform(x: i64, y: i64) -> ComponentInstance {
    ComponentInstance {
        type_id: ComponentTypeId::new("Transform2D"),
        values: serde_json::json!({ "translation": { "x": x, "y": y } }),
    }
}

fn entity(id: &str, name: &str, x: i64, y: i64) -> Entity {
    Entity {
        id: StableId::new(id),
        local_id: LocalId::default(),
        name: name.to_string(),
        parent: None,
        components: vec![transform(x, y)],
        extension_data: BTreeMap::new(),
    }
}

/// The golden rendered from the real types above. Deterministic:
/// fixed ids, timestamps and revisions, no clocks or randomness.
fn wire_contract_json() -> String {
    let scene_snapshot = SceneDocument {
        version: "1".to_string(),
        scene_id: "scene-1".to_string(),
        name: "Main".to_string(),
        entities: vec![entity("e1", "Player", 0, 0), entity("e2", "Enemy", 5, 5)],
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    };

    let create_coin = Command::CreateEntity {
        id: StableId::new("e3"),
        name: "Coin".to_string(),
        components: vec![transform(1, 2)],
    };
    let pending_change_set = PendingChangeSet {
        id: "cs-golden-1".to_string(),
        origin: editor_model::transaction::ChangeOrigin::Human,
        actor: editor_model::Principal::User,
        rationale: "wire-contract golden fixture".to_string(),
        ops: vec![serde_json::to_value(&create_coin).expect("CreateEntity always serializes")],
        submitted_at_ms: 1_700_000_000_000,
        base_revision: Some(ObservedRevision::new("3:scene-1")),
        selection: None,
    };

    let typed_error = ProposalError::RevisionConflict {
        expected: "3:scene-1".to_string(),
        actual: "4:scene-1".to_string(),
    }
    .error_object();

    let mut error_codes: Vec<&str> = ErrorCode::ALL.iter().map(|c| c.as_str()).collect();
    error_codes.sort_unstable();

    let golden = serde_json::json!({
        "error_codes": error_codes,
        "scene_snapshot":
            serde_json::to_value(&scene_snapshot).expect("scene snapshot always serializes"),
        "pending_change_set":
            serde_json::to_value(&pending_change_set).expect("pending change set always serializes"),
        "typed_error": typed_error,
    });
    format!(
        "{}\n",
        serde_json::to_string_pretty(&golden).expect("golden always serializes")
    )
}

#[test]
fn wire_contract_matches_committed_json() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("wire-contract.json");
    let expected = wire_contract_json();
    if std::env::var_os("WIRE_CONTRACT_UPDATE").is_some() {
        std::fs::write(&path, &expected).expect("write wire-contract.json golden file");
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "missing golden wire contract {} ({e}); regenerate with \
             WIRE_CONTRACT_UPDATE=1 cargo test -p editor-protocol --test wire_contract",
            path.display()
        )
    });
    assert_eq!(
        committed, expected,
        "wire-contract.json is stale; regenerate with \
         WIRE_CONTRACT_UPDATE=1 cargo test -p editor-protocol --test wire_contract"
    );

    // Round-trip sanity: every form deserializes back into its real
    // Rust type, and the changeset passes the production shape
    // validation (typed ops parse, origin/actor agree).
    let parsed: serde_json::Value =
        serde_json::from_str(&committed).expect("wire-contract.json is valid JSON");
    let doc: SceneDocument = serde_json::from_value(parsed["scene_snapshot"].clone())
        .expect("golden scene_snapshot is a SceneDocument");
    assert_eq!(doc.scene_id, "scene-1");
    assert_eq!(doc.entities.len(), 2);
    let changeset: PendingChangeSet = serde_json::from_value(parsed["pending_change_set"].clone())
        .expect("golden pending_change_set is a PendingChangeSet");
    changeset
        .validate_shape()
        .expect("golden pending change set is shape-valid");
    assert_eq!(
        changeset
            .typed_ops()
            .expect("golden ops are typed Commands")
            .len(),
        1
    );
    assert_eq!(parsed["typed_error"]["code"], "revision_conflict");

    // TASK-336: the golden's code set is exactly the Rust
    // `ErrorCode::ALL` vocabulary (sorted, duplicate-free), and
    // the anchored typed error's code belongs to it.
    let mut expected_codes: Vec<&str> = ErrorCode::ALL.iter().map(|c| c.as_str()).collect();
    expected_codes.sort_unstable();
    let golden_codes: Vec<&str> = parsed["error_codes"]
        .as_array()
        .expect("golden error_codes is an array")
        .iter()
        .map(|v| v.as_str().expect("error code is a string"))
        .collect();
    assert_eq!(
        golden_codes, expected_codes,
        "golden error_codes must equal the sorted ErrorCode::ALL strings"
    );
    assert!(
        expected_codes.contains(&"revision_conflict"),
        "typed_error code must be declared in error_codes"
    );
}
