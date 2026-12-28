//! TASK-269: playground workspace over the graphic session.
//!
//! The graphic lane runs the same composed flow as the
//! native session (discover → experiment → publish →
//! preview → apply → annotate → playtest → snapshot) over
//! the live document instead of stored bytes, delegating to
//! the same cores. These tests pin:
//! - flow JSON parity with the native lane (a native
//!   `PlaygroundFlow` serializes into a graphic flow with
//!   identical ids/kinds — the panel/WebMCP contract);
//! - the full flow from an empty document: the published
//!   variant applies through the port core, the staged
//!   proposal drains for the GUI book mirror, and the
//!   consumed id drains for removal;
//! - a publish+reject flow leaves the document untouched;
//! - an unknown variant stops the flow typed and stages
//!   nothing.
//!
//! Browser execution (GUI panel + WebMCP tools over the WASM
//! bridge) is proven by the Playwright smoke
//! `frontend/tests/task269-playground.spec.ts`; this file is
//! the host-side core proof.

use std::path::PathBuf;
use std::sync::Arc;

use editor_application::InMemoryProjectStore;
use editor_application::experiments::{
    ExperimentBudget, ExperimentSpec, GeneratorStepSpec, VariantSpec,
};
use editor_application::extension::ExtensionRegistry;
use editor_application::extension::generator::{
    GeneratorRegistry, PermissionGrants, describe_generator, install_generator_from_dir,
};
use editor_application::extension::kit::install_kit;
use editor_application::playground::{PlaygroundFlow, PlaygroundStep};
use editor_application::playground_graphic::{
    GraphicPlaygroundFlow, GraphicPlaygroundSession, GraphicPlaygroundStep,
};
use editor_model::SceneDocument;
use editor_model::command::Command as ModelCommand;
use editor_model::document::Entity;
use editor_model::ids::LocalId;

/// Test-only applier for the create/delete subset (same
/// pattern as tests/playground.rs): the graphic session
/// takes its applier injected, and the platformer variant
/// ops this test publishes are create/delete-shaped.
struct StubApply;

impl editor_model::operation_log::ApplyCommandFn for StubApply {
    fn apply(
        &self,
        doc: &mut SceneDocument,
        cmd: &ModelCommand,
    ) -> Result<ModelCommand, editor_model::command::CommandError> {
        use editor_model::command::CommandError;
        match cmd {
            ModelCommand::CreateEntity {
                id,
                name,
                components,
            } => {
                doc.entities.push(Entity {
                    id: id.clone(),
                    local_id: LocalId::new(id.as_str()),
                    name: name.clone(),
                    parent: None,
                    components: components.clone(),
                    extension_data: std::collections::BTreeMap::new(),
                });
                Ok(ModelCommand::DeleteEntity { id: id.clone() })
            }
            ModelCommand::DeleteEntity { id } => {
                let pos = doc
                    .entities
                    .iter()
                    .position(|e| &e.id == id)
                    .ok_or_else(|| CommandError::EntityNotFound(id.clone()))?;
                let removed = doc.entities.remove(pos);
                Ok(ModelCommand::CreateEntity {
                    id: id.clone(),
                    name: removed.name,
                    components: removed.components,
                })
            }
            _ => Ok(ModelCommand::Noop {}),
        }
    }
}
use gameplay_runtime::{
    REFERENCE_LAB_FINGERPRINT, ReplayRecorder, TickInput, build_reference_lab_app,
    reference_tick_dt,
};
use serde_json::{Value, json};

const EXPERIMENT: &str = "pg-exp";
const CHANGE_ID: &str = "exp:pg-exp:v43";

fn repo_dir(parts: &[&str]) -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    for part in parts {
        path.push(part);
    }
    path
}

fn empty_doc() -> SceneDocument {
    serde_json::from_value(json!({
        "version": "0.1",
        "scene_id": "graphic-scene",
        "name": "Graphic Scene",
        "entities": []
    }))
    .expect("empty document parses")
}

/// Store with the platformer kit + native generator installed
/// (same install the native playground test performs), so
/// the session's lazy registry hydration sees them.
fn graphic_session() -> GraphicPlaygroundSession {
    let store = Arc::new(InMemoryProjectStore::new());
    let mut extensions = ExtensionRegistry::with_builtins();
    install_kit(
        store.as_ref(),
        &mut extensions,
        &std::fs::read(repo_dir(&["kits", "platformer", "kit.json"])).unwrap(),
    )
    .expect("install platformer kit");
    let mut registry = GeneratorRegistry::with_builtins();
    install_generator_from_dir(
        store.as_ref(),
        &mut extensions,
        &mut registry,
        &repo_dir(&["kits", "generators", "platformer-native"]),
        PermissionGrants::default(),
    )
    .expect("install platformer generator");
    GraphicPlaygroundSession::with_store(Some(store))
}

fn step(seed: u64) -> GeneratorStepSpec {
    GeneratorStepSpec {
        generator_id: "gen.platformer.fragment".to_string(),
        seed,
        parameters: json!({}),
        step_id: String::new(),
        inputs: Vec::new(),
    }
}

fn experiment_spec() -> ExperimentSpec {
    ExperimentSpec {
        experiment_id: EXPERIMENT.to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![
            VariantSpec {
                variant_id: "v42".to_string(),
                steps: vec![step(42)],
            },
            VariantSpec {
                variant_id: "v43".to_string(),
                steps: vec![step(43)],
            },
        ],
    }
}

fn recorded_replay_text() -> String {
    let mut app = build_reference_lab_app();
    let mut recorder = ReplayRecorder::new(REFERENCE_LAB_FINGERPRINT, reference_tick_dt());
    for input in [
        TickInput::NONE,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::NONE,
    ] {
        recorder.record_tick(&mut app, input);
    }
    let replay = recorder
        .finish_with_app(&app)
        .expect("no shots pending after the last tick");
    serde_json::to_string(&replay).expect("replay serializes")
}

#[test]
fn graphic_flow_json_round_trips_native_flow() {
    // The panel/WebMCP contract: native flow JSON must read
    // as a graphic flow with identical id and step kinds.
    let native = PlaygroundFlow {
        flow_id: "pg-flow-1".to_string(),
        steps: vec![
            PlaygroundStep::Discover {
                query: Default::default(),
            },
            PlaygroundStep::RunExperiment {
                spec: experiment_spec(),
            },
            PlaygroundStep::PublishVariant {
                experiment_id: EXPERIMENT.to_string(),
                variant_id: "v43".to_string(),
                origin: "Agent".to_string(),
                actor: "agent:playground-test".to_string(),
                submitted_at_ms: 1000,
            },
            PlaygroundStep::PreviewChange {
                change_id: CHANGE_ID.to_string(),
            },
            PlaygroundStep::ApplyChange {
                change_id: CHANGE_ID.to_string(),
            },
            PlaygroundStep::RejectChange {
                change_id: CHANGE_ID.to_string(),
            },
            PlaygroundStep::Snapshot,
        ],
    };
    let value = serde_json::to_value(&native).expect("native flow serializes");
    let graphic: GraphicPlaygroundFlow =
        serde_json::from_value(value).expect("native flow JSON reads as graphic flow");
    assert_eq!(graphic.flow_id, native.flow_id);
    let native_kinds: Vec<&str> = native.steps.iter().map(|s| s.kind()).collect();
    let graphic_kinds: Vec<&str> = graphic.steps.iter().map(|s| s.kind()).collect();
    assert_eq!(graphic_kinds, native_kinds);
}

#[test]
fn graphic_full_flow_from_empty_document() {
    let mut session = graphic_session();
    let mut doc = empty_doc();
    let flow = GraphicPlaygroundFlow {
        flow_id: "gui-flow-1".to_string(),
        steps: vec![
            GraphicPlaygroundStep::Discover {
                query: Default::default(),
            },
            GraphicPlaygroundStep::RunExperiment {
                spec: experiment_spec(),
            },
            GraphicPlaygroundStep::PublishVariant {
                experiment_id: EXPERIMENT.to_string(),
                variant_id: "v43".to_string(),
                origin: "Agent".to_string(),
                actor: "agent:playground-test".to_string(),
                submitted_at_ms: 1000,
            },
            GraphicPlaygroundStep::PreviewChange {
                change_id: CHANGE_ID.to_string(),
            },
            GraphicPlaygroundStep::ApplyChange {
                change_id: CHANGE_ID.to_string(),
            },
            GraphicPlaygroundStep::Playtest {
                replay: recorded_replay_text(),
                window_radius: None,
                propose_correction: false,
                now_ms: 1001,
            },
            GraphicPlaygroundStep::Snapshot,
        ],
    };
    let report = session
        .run_flow(&mut doc, "graphic-session", &flow, &StubApply)
        .expect("flow executes");
    assert!(report.completed, "report: {report:?}");
    assert_eq!(report.steps.len(), flow.steps.len());
    // The winner applied: the empty document gained entities
    // through the shared port apply core.
    assert!(
        !doc.entities.is_empty(),
        "applied variant must create entities"
    );
    let apply_detail = &report.steps[4].detail;
    assert_eq!(apply_detail["apply_lane"], "graphic-port-apply");
    assert_eq!(apply_detail["change_id"], CHANGE_ID);
    // Discovery on the graphic lane declares its degraded
    // context instead of inventing kits/GDD sources.
    let discover_detail: Value = report.steps[0].detail.clone();
    let notes: Vec<&str> = discover_detail["notes"]
        .as_array()
        .expect("discover notes")
        .iter()
        .filter_map(|n| n.as_str())
        .collect();
    assert!(
        notes.iter().any(|n| n.contains("NOT_RUN")),
        "graphic discover note must declare degraded context: {notes:?}"
    );
    // Bridge mirror queues: the published proposal staged for
    // the GUI book, and its id consumed by the apply step.
    let staged = session.take_staged();
    assert_eq!(staged.len(), 1);
    assert_eq!(staged[0].id, CHANGE_ID);
    assert_eq!(session.take_consumed(), vec![CHANGE_ID.to_string()]);
    // Snapshot step: workspace diagnosis over the live doc.
    let snapshot_detail = &report.steps[6].detail;
    assert_eq!(snapshot_detail["scene"]["entity_count"], doc.entities.len());
    assert!(
        snapshot_detail["not_run"]
            .as_array()
            .expect("not_run array")
            .iter()
            .any(|n| n.as_str().is_some_and(|s| s.contains("assistant-provider"))),
        "snapshot must carry declared NOT_RUN surfaces"
    );

    // Second flow: annotate a created entity (the panel's
    // annotate step over the now-populated document).
    let entity_id = doc.entities[0].id.as_str().to_string();
    let annotate_flow = GraphicPlaygroundFlow {
        flow_id: "gui-flow-2".to_string(),
        steps: vec![GraphicPlaygroundStep::AnnotateEntity {
            entity_id,
            annotation_id: "note-1".to_string(),
            author: "agent:playground-test".to_string(),
            body: "variant v43 applied from the playground flow".to_string(),
            created_at_ms: 1002,
        }],
    };
    let report = session
        .run_flow(&mut doc, "graphic-session", &annotate_flow, &StubApply)
        .expect("annotate flow executes");
    assert!(report.completed, "report: {report:?}");
    assert_eq!(session.snapshot_at(&doc).annotations.len(), 1);
}

#[test]
fn graphic_publish_reject_leaves_document_untouched() {
    let mut session = graphic_session();
    let mut doc = empty_doc();
    let before = serde_json::to_value(&doc).expect("doc serializes");
    let flow = GraphicPlaygroundFlow {
        flow_id: "gui-flow-reject".to_string(),
        steps: vec![
            GraphicPlaygroundStep::RunExperiment {
                spec: experiment_spec(),
            },
            GraphicPlaygroundStep::PublishVariant {
                experiment_id: EXPERIMENT.to_string(),
                variant_id: "v42".to_string(),
                origin: "Agent".to_string(),
                actor: "agent:playground-test".to_string(),
                submitted_at_ms: 1000,
            },
            GraphicPlaygroundStep::RejectChange {
                change_id: "exp:pg-exp:v42".to_string(),
            },
        ],
    };
    let report = session
        .run_flow(&mut doc, "graphic-session", &flow, &StubApply)
        .expect("flow executes");
    assert!(report.completed, "report: {report:?}");
    assert_eq!(
        serde_json::to_value(&doc).expect("doc serializes"),
        before,
        "reject must write nothing"
    );
    assert!(session.change_sets().list().is_empty());
    // Staged mirror still drains (bridge inserts then the
    // consumed removal drops it — net effect: no GUI entry),
    // and the consumed id is reported for that removal.
    assert_eq!(session.take_staged().len(), 1);
    assert_eq!(session.take_consumed(), vec!["exp:pg-exp:v42".to_string()]);
}

#[test]
fn graphic_unknown_variant_stops_typed_and_stages_nothing() {
    let mut session = graphic_session();
    let mut doc = empty_doc();
    let flow = GraphicPlaygroundFlow {
        flow_id: "gui-flow-bad".to_string(),
        steps: vec![
            GraphicPlaygroundStep::RunExperiment {
                spec: experiment_spec(),
            },
            GraphicPlaygroundStep::PublishVariant {
                experiment_id: EXPERIMENT.to_string(),
                variant_id: "nope".to_string(),
                origin: "Agent".to_string(),
                actor: "agent:playground-test".to_string(),
                submitted_at_ms: 1000,
            },
            GraphicPlaygroundStep::Snapshot,
        ],
    };
    let report = session
        .run_flow(&mut doc, "graphic-session", &flow, &StubApply)
        .expect("flow reports instead of failing the call");
    assert!(!report.completed);
    assert_eq!(report.steps.len(), 2, "later steps must not run");
    let failure = report.failure.expect("typed failure present");
    assert_eq!(failure.kind, "publish_variant");
    assert_eq!(failure.error["code"], "unknown_variant");
    assert!(session.take_staged().is_empty());
    assert!(doc.entities.is_empty());
}

/// TASK-368: the graphic session seam exposes generator
/// discovery (list/describe) over the same lazily hydrated
/// registry experiment steps use, so the GUI picker can list
/// installed generators without typing an id.
#[test]
fn graphic_session_lists_and_describes_installed_generators() {
    let mut session = graphic_session();

    let listed = session
        .list_generators()
        .expect("list over installed records");
    assert_eq!(listed.len(), 1);
    let summary = &listed[0];
    assert_eq!(summary.id, "gen.platformer.fragment");
    assert_eq!(
        summary.class,
        editor_application::extension::generator::GeneratorClass::Native
    );

    let described = session
        .describe_generator("gen.platformer.fragment")
        .expect("describe the installed generator");
    assert_eq!(described.id, summary.id);
    // The verbatim JSON Schema is the picker contract: an
    // object schema whose properties carry each parameter.
    assert_eq!(described.parameters_schema["type"], "object");
    let properties = described.parameters_schema["properties"]
        .as_object()
        .expect("parameters_schema.properties present");
    assert!(
        !properties.is_empty(),
        "platformer schema declares parameters"
    );

    // Absent ids fail typed, never a phantom resolve.
    let err = session
        .describe_generator("gen.does.not.exist")
        .expect_err("unknown generator must fail");
    assert_eq!(err.error_object()["code"], "generator_not_found");

    // A store-less session hydrates builtins only: no installed
    // records, so the list is empty (not an error).
    let mut bare = GraphicPlaygroundSession::new();
    assert!(bare.list_generators().expect("bare list").is_empty());
}

/// TASK-378: discovery re-hydrates from the store on every call,
/// so a generator installed after the session's first list
/// becomes visible on the next list (the GUI "Reload
/// generators" contract) instead of the first hydration's
/// empty cache answering forever. Before the install, the
/// same session honestly lists nothing and describes the
/// pre-filled demo id as typed `generator_not_found`.
#[test]
fn graphic_session_discovery_sees_generators_installed_after_first_list() {
    let store = Arc::new(InMemoryProjectStore::new());
    let mut session = GraphicPlaygroundSession::with_store(Some(store.clone()));

    assert!(
        session.list_generators().expect("empty list").is_empty(),
        "fresh project store installs nothing"
    );
    let err = session
        .describe_generator("gen.platformer.fragment")
        .expect_err("describe before install must fail typed");
    assert_eq!(err.error_object()["code"], "generator_not_found");

    let mut extensions = ExtensionRegistry::with_builtins();
    install_kit(
        store.as_ref(),
        &mut extensions,
        &std::fs::read(repo_dir(&["kits", "platformer", "kit.json"])).unwrap(),
    )
    .expect("install platformer kit");
    let mut registry = GeneratorRegistry::with_builtins();
    install_generator_from_dir(
        store.as_ref(),
        &mut extensions,
        &mut registry,
        &repo_dir(&["kits", "generators", "platformer-native"]),
        PermissionGrants::default(),
    )
    .expect("install platformer generator into the shared store");

    let listed = session
        .list_generators()
        .expect("list after install re-hydrates");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, "gen.platformer.fragment");
    let described = session
        .describe_generator("gen.platformer.fragment")
        .expect("describe after install resolves");
    assert_eq!(described.id, "gen.platformer.fragment");
}

/// TASK-707: the graphic describe route and the native
/// `describe_generator` route project the same installed
/// record through the single `GeneratorDescription`
/// projection, so their payloads are field-for-field equal
/// (version, declared permissions, install-time grants,
/// verbatim schema, effective `output_kind`) and cannot
/// drift apart. The fixture grants differ from the declared
/// permissions on purpose (`write_assets` granted, not
/// declared) so a swapped permissions/grants source fails.
#[test]
fn graphic_describe_matches_native_description_field_for_field() {
    let store = Arc::new(InMemoryProjectStore::new());
    let mut extensions = ExtensionRegistry::with_builtins();
    install_kit(
        store.as_ref(),
        &mut extensions,
        &std::fs::read(repo_dir(&["kits", "platformer", "kit.json"])).unwrap(),
    )
    .expect("install platformer kit");
    let grants = PermissionGrants {
        network: false,
        write_assets: true,
    };
    let mut registry = GeneratorRegistry::with_builtins();
    install_generator_from_dir(
        store.as_ref(),
        &mut extensions,
        &mut registry,
        &repo_dir(&["kits", "generators", "platformer-native"]),
        grants,
    )
    .expect("install platformer generator with fixture grants");

    let native = describe_generator(
        store.as_ref(),
        &mut registry,
        &mut extensions,
        "gen.platformer.fragment",
    )
    .expect("native describe");
    let mut session = GraphicPlaygroundSession::with_store(Some(store));
    let graphic = session
        .describe_generator("gen.platformer.fragment")
        .expect("graphic describe");

    assert_eq!(graphic, native);
    assert_eq!(
        serde_json::to_value(&graphic).expect("graphic description serializes"),
        serde_json::to_value(&native).expect("native description serializes")
    );
    assert_eq!(graphic.version, "1.0.0");
    assert_eq!(graphic.grants, grants);
    assert!(!graphic.permissions.write_assets);
    assert_eq!(graphic.output_kind, "scene-fragment");
    assert_eq!(
        graphic.parameters_schema["properties"]["platform_count"]["default"],
        json!(2)
    );

    // The summary route over the same record shares the
    // common fields with the description projection.
    let listed = session.list_generators().expect("graphic list");
    assert_eq!(listed.len(), 1);
    let summary = &listed[0];
    assert_eq!(summary.version, graphic.version);
    assert_eq!(summary.algorithm_version, graphic.algorithm_version);
    assert_eq!(summary.budget, graphic.budget);
    assert_eq!(summary.permissions, graphic.permissions);
    assert_eq!(summary.input_kind, graphic.input_kind);
    assert_eq!(summary.output_kind, graphic.output_kind);
}

/// TASK-369: the graphic playtest step runs the shared replay
/// core (reference Lab verify + causal diagnosis) on this lane
/// instead of stopping typed `not_run`. A seeded input tamper
/// after a verified prefix diverges at tick 1; the detail
/// carries the diagnosis with the entity resolved by document
/// `StableId` (never by name), ranked hypotheses, and a typed
/// correction refusal (no staging). This is the exact detail
/// shape the PlaygroundPanel visor renders (pg-step-*).
#[test]
fn graphic_playtest_step_verifies_tampered_replay_and_diagnoses_by_stable_id() {
    use editor_model::component::ComponentInstance;
    use editor_model::ids::StableId;

    let mut session = GraphicPlaygroundSession::new();
    let mut doc = SceneDocument::default();
    doc.scene_id = "graphic-playtest-scene".to_string();
    doc.entities.push(Entity {
        id: StableId::new("ent-player"),
        local_id: LocalId::new("ent-player"),
        name: "Player".to_string(),
        parent: None,
        components: vec![
            ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("editor.Transform2D"),
                values: json!({ "translation": { "x": 0.0, "y": 26.0 } }),
            },
            ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("game.PlayerController"),
                values: json!({ "speed": 200.0, "jump_force": 400.0 }),
            },
        ],
        extension_data: Default::default(),
    });

    // Record the reference Lab replay, then tamper tick 1's
    // input (the seeded divergence the native lane pins):
    // tick 0 verifies, tick 1 diverges on Player.x.
    let mut app = build_reference_lab_app();
    let mut recorder = ReplayRecorder::new(REFERENCE_LAB_FINGERPRINT, reference_tick_dt());
    for input in [TickInput::NONE, TickInput::RIGHT, TickInput::RIGHT] {
        recorder.record_tick(&mut app, input);
    }
    let mut replay = recorder
        .finish_with_app(&app)
        .expect("no shots pending after the last tick");
    replay.ticks[1].input = TickInput::LEFT;

    let flow = GraphicPlaygroundFlow {
        flow_id: "gui-flow-playtest-369".to_string(),
        steps: vec![GraphicPlaygroundStep::Playtest {
            replay: replay.to_json(),
            window_radius: Some(2),
            propose_correction: true,
            now_ms: 1001,
        }],
    };
    let report = session
        .run_flow(&mut doc, "graphic-session", &flow, &StubApply)
        .expect("flow executes");
    assert!(report.completed, "report: {report:?}");
    let detail = &report.steps[0].detail;
    assert_eq!(detail["outcome"], "diverged", "detail: {detail}");
    assert_eq!(detail["first_divergent_tick"], 1);
    // Identity arrives by StableId from the diagnosis, with the
    // snapshot name kept display-only.
    let observation = &detail["diagnosis"]["observation"];
    assert_eq!(observation["entity_id"], "ent-player", "detail: {detail}");
    assert_eq!(observation["entity_name"], "Player");
    assert_eq!(observation["tick"], 1);
    assert_eq!(observation["difference_kind"], "entity_axis");
    let hypotheses = detail["diagnosis"]["hypotheses"]
        .as_array()
        .expect("hypotheses array");
    assert!(!hypotheses.is_empty(), "detail: {detail}");
    assert!(
        hypotheses
            .iter()
            .all(|h| h["kind"].is_string() && h["support"].is_string() && h["evidence"].is_string()),
        "each hypothesis carries kind/support/evidence: {hypotheses:?}"
    );
    // A verified-prefix divergence never grounds a correction:
    // typed refusal, nothing staged for the GUI book.
    assert_eq!(detail["correction"]["status"], "refused");
    assert_eq!(detail["correction"]["code"], "insufficient_evidence");
    assert!(session.take_staged().is_empty());
}
