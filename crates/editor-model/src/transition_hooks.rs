//! Transitions + hooks over the graph editor (TASK-632, SES-03).
//!
//! Three concerns stay separate in one document:
//!
//! - **Screen topology** ([`ScreenTopology`]): root + screen ids/phases
//!   consumed by value from the TASK-630 `screen_flow` stack. This
//!   module never re-validates the stack (no second DFS/reachability);
//!   it only checks that a named screen exists in the consumed view.
//! - **Campaign rules** ([`CampaignRule`]): named typed conditions a
//!   transition or hook may reference. Editing a rule changes when
//!   edges fire, never the topology or the behavior graphs.
//! - **Behavior graph** ([`TransitionDocument::legacy_behavior_graphs`]):
//!   existing `LogicGraphAsset` documents (Logic Bricks) a hook links
//!   to by node id. Edits here never mutate them; link validation runs
//!   through the GraphKernel logic dialect (`LogicGraphDialectMut`).
//!
//! Lifecycle spine (TASK-626 phases): entry → loading → ready →
//! exit → release. [`TransitionEditor::connect`] validates one edge
//! at a time and every rejection names origin and destination.

use crate::graph_kernel::GraphMut;
use crate::graph_kernel::logic_dialect::LogicGraphDialectMut;
use crate::logic_graph::{LogicEdge, LogicGraphAsset, NodeId, PortId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// Lifecycle spine points (TASK-626 `PlayPhase` lifecycle).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecyclePoint {
    /// Attempt entry requested.
    Entry,
    /// Resources resolving; no ticks run.
    Loading,
    /// Attempt captured; ticks may run.
    Ready,
    /// Attempt leaving play.
    Exit,
    /// Attempt artifacts released.
    Release,
}

impl LifecyclePoint {
    /// Stable `lifecycle:<point>` label used in errors.
    pub fn label(self) -> &'static str {
        match self {
            Self::Entry => "lifecycle:entry",
            Self::Loading => "lifecycle:loading",
            Self::Ready => "lifecycle:ready",
            Self::Exit => "lifecycle:exit",
            Self::Release => "lifecycle:release",
        }
    }
    /// Spine position: lifecycle→lifecycle edges must move forward.
    pub fn order(self) -> u8 {
        match self {
            Self::Entry => 0,
            Self::Loading => 1,
            Self::Ready => 2,
            Self::Exit => 3,
            Self::Release => 4,
        }
    }
}

/// One endpoint of a transition: a lifecycle point or a screen id.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum TransitionPoint {
    /// A lifecycle spine point.
    Lifecycle(LifecyclePoint),
    /// A consumed screen id.
    Screen(String),
}

impl TransitionPoint {
    /// Stable `lifecycle:<point>` / `screen:<id>` label for errors.
    pub fn label(&self) -> String {
        match self {
            Self::Lifecycle(p) => p.label().to_string(),
            Self::Screen(id) => format!("screen:{id}"),
        }
    }
}

/// One consumed screen (`screen_flow` owns stack validation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenNode {
    /// Screen id as declared in `screen_flow`.
    pub id: String,
    /// Stable phase name (`Playing` / `Paused` / `Settings`).
    pub phase: String,
}

/// Consumed topology view: root + screens. No stack semantics here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenTopology {
    /// Root (gameplay) screen id.
    pub root: String,
    /// Consumed screens.
    #[serde(default)]
    pub screens: Vec<ScreenNode>,
}

impl ScreenTopology {
    /// Whether `id` exists in the consumed topology.
    pub fn contains(&self, id: &str) -> bool {
        self.screens.iter().any(|s| s.id == id)
    }
    /// Build the consumed view from `(id, phase)` pairs, e.g. mapped
    /// from a `ScreenFlowConfig` by the caller.
    pub fn from_pairs(root: impl Into<String>, pairs: Vec<(String, String)>) -> Self {
        Self {
            root: root.into(),
            screens: pairs
                .into_iter()
                .map(|(id, phase)| ScreenNode { id, phase })
                .collect(),
        }
    }
}

/// Numeric comparison for typed parameter conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompareOp {
    /// Equal.
    Eq,
    /// Not equal.
    Ne,
    /// Strictly less.
    Lt,
    /// Less or equal.
    Le,
    /// Strictly greater.
    Gt,
    /// Greater or equal.
    Ge,
}

impl CompareOp {
    /// Whether `lhs op rhs` holds.
    pub fn holds(self, lhs: f64, rhs: f64) -> bool {
        match self {
            Self::Eq => lhs == rhs,
            Self::Ne => lhs != rhs,
            Self::Lt => lhs < rhs,
            Self::Le => lhs <= rhs,
            Self::Gt => lhs > rhs,
            Self::Ge => lhs >= rhs,
        }
    }
}

/// Parameter value in an [`EvalContext`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ParamValue {
    /// Boolean parameter.
    Bool(bool),
    /// Float parameter.
    Float(f64),
}

/// Typed condition guarding a transition or hook. Evaluation is pure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TypedCondition {
    /// Unconditional.
    Always,
    /// Current lifecycle point equals `phase`.
    Lifecycle {
        /// Required lifecycle point.
        phase: LifecyclePoint,
    },
    /// Current screen equals `id`.
    Screen {
        /// Required screen id.
        id: String,
    },
    /// Current attempt generation equals `attempt`.
    Attempt {
        /// Required attempt generation.
        attempt: u64,
    },
    /// Numeric parameter comparison.
    ParamCompare {
        /// Parameter key.
        key: String,
        /// Comparison operator.
        op: CompareOp,
        /// Threshold value.
        value: f64,
    },
    /// Boolean parameter equality.
    ParamBool {
        /// Parameter key.
        key: String,
        /// Required boolean value.
        value: bool,
    },
    /// Conjunction of sub-conditions.
    All {
        /// Sub-conditions (all must hold).
        conditions: Vec<TypedCondition>,
    },
}

impl TypedCondition {
    /// Pure evaluation against `ctx`.
    pub fn evaluate(&self, ctx: &EvalContext) -> bool {
        match self {
            Self::Always => true,
            Self::Lifecycle { phase } => ctx.lifecycle == Some(*phase),
            Self::Screen { id } => ctx.screen_id.as_deref() == Some(id.as_str()),
            Self::Attempt { attempt } => ctx.attempt == *attempt,
            Self::ParamCompare { key, op, value } => matches!(
                ctx.params.get(key),
                Some(ParamValue::Float(v)) if op.holds(*v, *value)
            ),
            Self::ParamBool { key, value } => {
                matches!(ctx.params.get(key), Some(ParamValue::Bool(v)) if v == value)
            }
            Self::All { conditions } => conditions.iter().all(|c| c.evaluate(ctx)),
        }
    }
}

/// Facts a typed condition evaluates against (no runtime state).
#[derive(Debug, Clone, PartialEq)]
pub struct EvalContext {
    /// Current lifecycle point, if any.
    pub lifecycle: Option<LifecyclePoint>,
    /// Current screen id, if any.
    pub screen_id: Option<String>,
    /// Current attempt generation.
    pub attempt: u64,
    /// Typed parameters (missing keys evaluate false).
    pub params: BTreeMap<String, ParamValue>,
}

/// A named campaign rule: independent of topology and behavior graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CampaignRule {
    /// Rule id referenced by transitions/hooks.
    pub id: String,
    /// Human label for the inspector.
    #[serde(default)]
    pub label: String,
    /// Typed condition this rule contributes.
    pub condition: TypedCondition,
}

/// One connectable edge between two transition points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitionEdge {
    /// Edge id.
    pub id: String,
    /// Origin point.
    pub from: TransitionPoint,
    /// Destination point.
    pub to: TransitionPoint,
    /// Typed guard on this edge.
    #[serde(default = "default_always")]
    pub condition: TypedCondition,
    /// Optional campaign rule conjoined with `condition`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campaign_rule: Option<String>,
}

fn default_always() -> TypedCondition {
    TypedCondition::Always
}

/// A hook: at a lifecycle point, link to one behavior-graph node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HookBinding {
    /// Hook id.
    pub id: String,
    /// Lifecycle point at which the hook fires.
    pub at: LifecyclePoint,
    /// Behavior graph (`LogicGraphAsset.asset_id`) holding the node.
    pub graph_asset_id: String,
    /// Behavior node id the hook links to.
    pub behavior_node_id: String,
    /// Typed guard on this hook.
    #[serde(default = "default_always")]
    pub condition: TypedCondition,
    /// Optional campaign rule conjoined with `condition`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campaign_rule: Option<String>,
}

/// The transitions/hooks document. Legacy behavior graphs ride along
/// untouched (`#[serde(default)]` keeps pre-632 documents readable).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitionDocument {
    /// Consumed screen topology (owned by `screen_flow`, not re-validated).
    pub topology: ScreenTopology,
    /// Campaign rules, separate from topology and behavior graphs.
    #[serde(default)]
    pub campaign_rules: Vec<CampaignRule>,
    /// Transition edges between lifecycle/screen points.
    #[serde(default)]
    pub transitions: Vec<TransitionEdge>,
    /// Hook links from lifecycle points to behavior nodes.
    #[serde(default)]
    pub hooks: Vec<HookBinding>,
    /// Legacy behavior graphs carried untouched (AC2).
    #[serde(default)]
    pub legacy_behavior_graphs: Vec<LogicGraphAsset>,
}

impl Default for TransitionDocument {
    fn default() -> Self {
        Self {
            topology: ScreenTopology {
                root: String::new(),
                screens: vec![],
            },
            campaign_rules: vec![],
            transitions: vec![],
            hooks: vec![],
            legacy_behavior_graphs: vec![],
        }
    }
}

/// Rejection of a connection or document. Connection errors always
/// carry both endpoint labels (AC1); hook errors name hook, graph
/// and behavior node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionError {
    /// Connection rejected; names origin and destination (AC1).
    InvalidConnection {
        /// Origin label (`lifecycle:<point>` / `screen:<id>`).
        from: String,
        /// Destination label.
        to: String,
        /// Why it was rejected.
        detail: String,
    },
    /// An id is already in use.
    DuplicateId {
        /// Offending id.
        id: String,
    },
    /// Hook links to a behavior node that does not exist.
    UnknownBehaviorNode {
        /// Hook id.
        hook: String,
        /// Behavior graph asset id.
        graph: String,
        /// Missing behavior node id.
        node: String,
    },
    /// Document JSON did not parse.
    Parse {
        /// Serde error message.
        message: String,
    },
}

impl std::fmt::Display for TransitionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidConnection { from, to, detail } => {
                write!(f, "invalid connection {from} -> {to}: {detail}")
            }
            Self::DuplicateId { id } => write!(f, "duplicate id '{id}'"),
            Self::UnknownBehaviorNode { hook, graph, node } => write!(
                f,
                "hook '{hook}' in graph '{graph}' references unknown behavior node '{node}'"
            ),
            Self::Parse { message } => write!(f, "transition document parse failed: {message}"),
        }
    }
}

impl std::error::Error for TransitionError {}

impl TransitionDocument {
    fn rule(&self, id: &str) -> Option<&CampaignRule> {
        self.campaign_rules.iter().find(|r| r.id == id)
    }

    fn invalid(
        from: &TransitionPoint,
        to: &TransitionPoint,
        detail: impl Into<String>,
    ) -> TransitionError {
        TransitionError::InvalidConnection {
            from: from.label(),
            to: to.label(),
            detail: detail.into(),
        }
    }

    /// Validate one edge against topology, rules and the spine.
    pub fn validate_edge(
        &self,
        edge: &TransitionEdge,
        existing_ids: &HashSet<&str>,
    ) -> Result<(), TransitionError> {
        if edge.id.is_empty() || existing_ids.contains(edge.id.as_str()) {
            return Err(TransitionError::DuplicateId {
                id: edge.id.clone(),
            });
        }
        for (point, role) in [(&edge.from, "origin"), (&edge.to, "destination")] {
            if let TransitionPoint::Screen(id) = point {
                if !self.topology.contains(id) {
                    return Err(Self::invalid(
                        &edge.from,
                        &edge.to,
                        format!("{role} screen '{id}' is not in the consumed topology"),
                    ));
                }
            }
        }
        if let (TransitionPoint::Lifecycle(a), TransitionPoint::Lifecycle(b)) =
            (&edge.from, &edge.to)
        {
            if b.order() <= a.order() {
                return Err(Self::invalid(
                    &edge.from,
                    &edge.to,
                    "lifecycle spine only moves forward (entry -> loading -> ready -> exit -> release)",
                ));
            }
        }
        if edge.from == edge.to {
            return Err(Self::invalid(&edge.from, &edge.to, "self-connection"));
        }
        if let Some(rule_id) = &edge.campaign_rule {
            if self.rule(rule_id).is_none() {
                return Err(Self::invalid(
                    &edge.from,
                    &edge.to,
                    format!("unknown campaign rule '{rule_id}'"),
                ));
            }
        }
        Ok(())
    }

    /// Validate a hook link through the GraphKernel logic dialect:
    /// the target node must exist in the named behavior graph.
    pub fn validate_hook(&self, hook: &HookBinding) -> Result<(), TransitionError> {
        let Some(graph) = self
            .legacy_behavior_graphs
            .iter()
            .find(|g| g.asset_id == hook.graph_asset_id)
        else {
            return Err(TransitionError::UnknownBehaviorNode {
                hook: hook.id.clone(),
                graph: hook.graph_asset_id.clone(),
                node: hook.behavior_node_id.clone(),
            });
        };
        let mut scratch = graph.clone();
        let hook_node = NodeId::new(format!("__hook:{}", hook.id));
        let target = NodeId::new(&hook.behavior_node_id);
        scratch.nodes.push(crate::logic_graph::LogicNode {
            node_id: hook_node.clone(),
            role: crate::logic_graph::LogicNodeRole::Sensor,
            node_type_id: crate::logic_graph::NodeTypeId::new("sensor.lifecycle_hook"),
            field_values: serde_json::Value::Null,
            controller_id: None,
        });
        let mut dialect = LogicGraphDialectMut::new(&mut scratch);
        let (Some(src), Some(dst)) = (
            dialect.node_index_of(&hook_node),
            dialect.node_index_of(&target),
        ) else {
            return Err(TransitionError::UnknownBehaviorNode {
                hook: hook.id.clone(),
                graph: hook.graph_asset_id.clone(),
                node: hook.behavior_node_id.clone(),
            });
        };
        dialect
            .add_edge(
                src,
                dst,
                LogicEdge {
                    from_node: hook_node,
                    from_port: PortId::new("out"),
                    to_node: target,
                    to_port: PortId::new("in"),
                },
            )
            .map_err(|e| TransitionError::InvalidConnection {
                from: hook.id.clone(),
                to: hook.behavior_node_id.clone(),
                detail: format!("graph kernel rejected hook link: {e}"),
            })?;
        drop(dialect);
        if let Some(rule_id) = &hook.campaign_rule {
            if self.rule(rule_id).is_none() {
                return Err(TransitionError::InvalidConnection {
                    from: hook.id.clone(),
                    to: hook.behavior_node_id.clone(),
                    detail: format!("unknown campaign rule '{rule_id}'"),
                });
            }
        }
        Ok(())
    }

    /// Validate the whole document; first defect wins, deterministically.
    pub fn validate(&self) -> Result<(), TransitionError> {
        let mut ids: HashSet<&str> = HashSet::new();
        for edge in &self.transitions {
            self.validate_edge(edge, &ids)?;
            ids.insert(edge.id.as_str());
        }
        let mut hook_ids: HashSet<&str> = HashSet::new();
        for hook in &self.hooks {
            if !hook_ids.insert(hook.id.as_str()) {
                return Err(TransitionError::DuplicateId {
                    id: hook.id.clone(),
                });
            }
            self.validate_hook(hook)?;
        }
        Ok(())
    }

    fn effective(rule: Option<&CampaignRule>, condition: &TypedCondition) -> TypedCondition {
        match rule {
            Some(r) => TypedCondition::All {
                conditions: vec![condition.clone(), r.condition.clone()],
            },
            None => condition.clone(),
        }
    }

    /// Effective (edge condition ∧ campaign rule) for one transition.
    pub fn effective_condition(&self, edge_id: &str) -> Option<TypedCondition> {
        let edge = self.transitions.iter().find(|t| t.id == edge_id)?;
        let rule = edge.campaign_rule.as_deref().and_then(|id| self.rule(id));
        Some(Self::effective(rule, &edge.condition))
    }
}

/// Reversible editor: every successful edit snapshots the prior
/// document; undo/redo swap snapshots whole (flow + legacy graphs).
pub struct TransitionEditor {
    doc: TransitionDocument,
    undo_stack: Vec<TransitionDocument>,
    redo_stack: Vec<TransitionDocument>,
}

impl TransitionEditor {
    /// Wrap a document with empty undo/redo stacks.
    pub fn new(doc: TransitionDocument) -> Self {
        Self {
            doc,
            undo_stack: vec![],
            redo_stack: vec![],
        }
    }

    /// The current document.
    pub fn document(&self) -> &TransitionDocument {
        &self.doc
    }

    fn commit(&mut self, next: TransitionDocument) -> Result<(), TransitionError> {
        next.validate()?;
        self.undo_stack.push(std::mem::replace(&mut self.doc, next));
        self.redo_stack.clear();
        Ok(())
    }

    /// Connect one transition edge (AC1). Returns the stored edge.
    pub fn connect(&mut self, edge: TransitionEdge) -> Result<TransitionEdge, TransitionError> {
        let mut next = self.doc.clone();
        let ids: HashSet<&str> = next.transitions.iter().map(|t| t.id.as_str()).collect();
        self.doc.validate_edge(&edge, &ids)?;
        next.transitions.push(edge.clone());
        self.commit(next)?;
        Ok(edge)
    }

    /// Link one hook to a behavior-graph node (AC1).
    pub fn link_hook(&mut self, hook: HookBinding) -> Result<HookBinding, TransitionError> {
        self.doc.validate_hook(&hook)?;
        if self.doc.hooks.iter().any(|h| h.id == hook.id) {
            return Err(TransitionError::DuplicateId {
                id: hook.id.clone(),
            });
        }
        let mut next = self.doc.clone();
        next.hooks.push(hook.clone());
        self.commit(next)?;
        Ok(hook)
    }

    /// Upsert a campaign rule (AC: rules separate from topology/graph).
    pub fn upsert_campaign_rule(&mut self, rule: CampaignRule) -> Result<(), TransitionError> {
        let mut next = self.doc.clone();
        if let Some(existing) = next.campaign_rules.iter_mut().find(|r| r.id == rule.id) {
            *existing = rule;
        } else {
            next.campaign_rules.push(rule);
        }
        self.commit(next)
    }

    /// Effective condition of one edge (edge ∧ campaign rule).
    pub fn effective_condition(&self, edge_id: &str) -> Option<TypedCondition> {
        self.doc.effective_condition(edge_id)
    }

    /// Undo the last edit. `false` when nothing is undoable.
    pub fn undo(&mut self) -> Result<bool, TransitionError> {
        let Some(previous) = self.undo_stack.pop() else {
            return Ok(false);
        };
        self.redo_stack
            .push(std::mem::replace(&mut self.doc, previous));
        Ok(true)
    }

    /// Redo the last undone edit. `false` when nothing is redoable.
    pub fn redo(&mut self) -> Result<bool, TransitionError> {
        let Some(next) = self.redo_stack.pop() else {
            return Ok(false);
        };
        self.undo_stack.push(std::mem::replace(&mut self.doc, next));
        Ok(true)
    }

    /// Serialize for reopen (AC2). Legacy graphs ride along verbatim.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(&self.doc)
    }

    /// Reopen from [`Self::to_json`] output; validates before use.
    pub fn from_json(json: &str) -> Result<Self, TransitionError> {
        let doc: TransitionDocument =
            serde_json::from_str(json).map_err(|e| TransitionError::Parse {
                message: e.to_string(),
            })?;
        doc.validate()?;
        Ok(Self::new(doc))
    }
}

/// Per-actor behavior state (AC3): keyed by (actor, behavior node),
/// so enemy patrol and player jump never share an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorBehaviorState {
    /// Actor owning this behavior (e.g. `enemy`, `player`).
    pub actor: String,
    /// Behavior node this state belongs to.
    pub behavior_node_id: String,
    /// Authored state label (e.g. `patrolling:right`).
    pub state: String,
    /// Owning attempt generation.
    pub attempt: u64,
}

/// One fired hook record, tagged with its owning attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiredHook {
    /// Hook that fired.
    pub hook_id: String,
    /// Attempt generation that fired it.
    pub attempt: u64,
    /// Lifecycle point it fired at.
    pub at: LifecyclePoint,
}

/// Why a hook fire was refused; nothing is mutated on refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookRuntimeError {
    /// Hook id not in the document.
    UnknownHook {
        /// Offending hook id.
        hook_id: String,
    },
    /// No attempt is active (never entered, or already released).
    NoActiveAttempt,
    /// Hook fired with a previous attempt's generation (AC3).
    StaleAttempt {
        /// Hook id.
        hook_id: String,
        /// Generation the fire carried.
        fired_attempt: u64,
        /// Current attempt generation.
        current_attempt: u64,
    },
    /// Hook fired outside its lifecycle point.
    WrongLifecycle {
        /// Hook id.
        hook_id: String,
        /// Lifecycle point the hook is bound to.
        expected: LifecyclePoint,
        /// Lifecycle point observed.
        actual: Option<LifecyclePoint>,
    },
    /// Typed condition evaluated false.
    ConditionFalse {
        /// Hook id.
        hook_id: String,
    },
}

impl std::fmt::Display for HookRuntimeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownHook { hook_id } => write!(f, "unknown hook '{hook_id}'"),
            Self::NoActiveAttempt => write!(f, "no active attempt (hook fired after release)"),
            Self::StaleAttempt {
                hook_id,
                fired_attempt,
                current_attempt,
            } => write!(
                f,
                "hook '{hook_id}' fired with stale attempt {fired_attempt} (current {current_attempt}); old hooks never reactivate"
            ),
            Self::WrongLifecycle {
                hook_id,
                expected,
                actual,
            } => write!(f, "hook '{hook_id}' fires at {expected:?}, not {actual:?}"),
            Self::ConditionFalse { hook_id } => write!(f, "hook '{hook_id}' condition is false"),
        }
    }
}

impl std::error::Error for HookRuntimeError {}

/// Attempt-scoped hook runtime (AC3). `release` drops every fired
/// record and actor state of the ending attempt; a later attempt
/// only fires hooks stamped with its own generation.
#[derive(Debug, Default)]
pub struct HookRuntime {
    current_attempt: Option<u64>,
    lifecycle: Option<LifecyclePoint>,
    states: BTreeMap<(String, String), ActorBehaviorState>,
    fired: Vec<FiredHook>,
}

impl HookRuntime {
    /// Empty runtime with no active attempt.
    pub fn new() -> Self {
        Self::default()
    }

    /// Begin an attempt; previous fired/state records never carry over.
    pub fn enter_attempt(&mut self, attempt: u64) {
        self.current_attempt = Some(attempt);
        self.lifecycle = None;
        self.states.clear();
        self.fired.clear();
    }

    /// Move the runtime lifecycle spine to `point`.
    pub fn set_lifecycle(&mut self, point: LifecyclePoint) {
        self.lifecycle = Some(point);
    }

    /// Exit the attempt: lifecycle moves to Exit; states stay until
    /// release but no hook may fire outside Ready-gated conditions.
    pub fn exit_attempt(&mut self) {
        self.lifecycle = Some(LifecyclePoint::Exit);
    }

    /// Release the attempt (TASK-626 salida/liberación): all fired
    /// hooks and actor states of this attempt are discarded.
    pub fn release(&mut self) {
        self.current_attempt = None;
        self.lifecycle = Some(LifecyclePoint::Release);
        self.states.clear();
        self.fired.clear();
    }

    /// Set one actor's behavior state (no-op without an active attempt).
    pub fn set_actor_state(
        &mut self,
        actor: impl Into<String>,
        behavior_node_id: impl Into<String>,
        state: impl Into<String>,
    ) {
        let Some(attempt) = self.current_attempt else {
            return;
        };
        let record = ActorBehaviorState {
            actor: actor.into(),
            behavior_node_id: behavior_node_id.into(),
            state: state.into(),
            attempt,
        };
        self.states.insert(
            (record.actor.clone(), record.behavior_node_id.clone()),
            record,
        );
    }

    /// One actor's state for one behavior node, if present.
    pub fn actor_state(&self, actor: &str, behavior_node_id: &str) -> Option<&ActorBehaviorState> {
        self.states
            .get(&(actor.to_string(), behavior_node_id.to_string()))
    }

    /// Hooks fired in the current attempt, in fire order.
    pub fn fired_hooks(&self) -> &[FiredHook] {
        &self.fired
    }

    /// Fire one hook if attempt, lifecycle and typed condition agree.
    pub fn fire_hook(
        &mut self,
        doc: &TransitionDocument,
        hook_id: &str,
        ctx: &EvalContext,
    ) -> Result<FiredHook, HookRuntimeError> {
        let hook = doc.hooks.iter().find(|h| h.id == hook_id).ok_or_else(|| {
            HookRuntimeError::UnknownHook {
                hook_id: hook_id.to_string(),
            }
        })?;
        let Some(current) = self.current_attempt else {
            return Err(HookRuntimeError::NoActiveAttempt);
        };
        if ctx.attempt != current {
            return Err(HookRuntimeError::StaleAttempt {
                hook_id: hook_id.to_string(),
                fired_attempt: ctx.attempt,
                current_attempt: current,
            });
        }
        if ctx.lifecycle != Some(hook.at) || self.lifecycle != Some(hook.at) {
            return Err(HookRuntimeError::WrongLifecycle {
                hook_id: hook_id.to_string(),
                expected: hook.at,
                actual: ctx.lifecycle.or(self.lifecycle),
            });
        }
        let rule = hook.campaign_rule.as_deref().and_then(|id| doc.rule(id));
        if !TransitionDocument::effective(rule, &hook.condition).evaluate(ctx) {
            return Err(HookRuntimeError::ConditionFalse {
                hook_id: hook_id.to_string(),
            });
        }
        let fired = FiredHook {
            hook_id: hook_id.to_string(),
            attempt: current,
            at: hook.at,
        };
        self.fired.push(fired.clone());
        Ok(fired)
    }
}
