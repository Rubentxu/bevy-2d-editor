//! Declarative screen flow for Play (TASK-630, SES-02): stable
//! Bevy phases plus a configurable stack of screens and focus.
//!
//! The separation this module pins down:
//!
//! - **Stable phases** are a Bevy [`States`] enum ([`ScreenPhase`]):
//!   `Playing` / `Paused` / `Settings`. The preview installs it as
//!   engine state and mirrors the stack top into it every frame, so
//!   systems elsewhere gate on authoritative phase, not on ad-hoc
//!   booleans.
//! - **The screen stack** ([`ScreenStack`]) is configuration, not
//!   code: which screens exist, their items, which events navigate
//!   where, and which reactions are automatic comes from a
//!   [`ScreenFlowConfig`] document (the reconstructed R20
//!   `flujo.json` in `tests/fixtures/screen_flow/` is the default
//!   shape). Each stack frame remembers its focused item, so popping
//!   a screen restores focus exactly where the player left it.
//! - **The attempt is not here.** The stack overlays a TASK-626
//!   `PlaySession` attempt without touching its generation, phase or
//!   the document: opening pause/settings freezes simulation by
//!   gating, never by ending or restarting the attempt.
//! - **Advance is not here either.** Activating a `host:<name>`
//!   entry only records a pending action for the host to consume.
//!   Winning a level and advancing the campaign remain solely
//!   `CampaignRunner`'s decision (`gameplay-runtime`); the stack
//!   has no advance API and the HUD that observes alongside it
//!   (`HudSnapshot`, preview metrics) never feeds navigation.
//!
//! Validation rejects routes that can never be taken (unknown
//! screens/targets, popping the root, unreachable screens,
//! duplicated events) and automatic cycles (eventless transitions
//! that would loop without player input). Manual cycles such as
//! pause ⇄ settings are ordinary push/pop and stay legal.

use bevy::prelude::*;

/// Stable phase of the play surface (SES-02): the Bevy state every
/// other presentation system may gate on. Mirrored from the screen
/// stack top by the preview wiring; the stack remains the truth for
/// *which* screen and *which item* is focused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, States)]
pub enum ScreenPhase {
    #[default]
    Playing,
    Paused,
    Settings,
}

impl ScreenPhase {
    /// Parse a config phase name; `None` for unknown names.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "Playing" => Some(Self::Playing),
            "Paused" => Some(Self::Paused),
            "Settings" => Some(Self::Settings),
            _ => None,
        }
    }

    /// Config name of this phase.
    pub fn name(self) -> &'static str {
        match self {
            Self::Playing => "Playing",
            Self::Paused => "Paused",
            Self::Settings => "Settings",
        }
    }
}

/// How a declared transition changes the stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavKind {
    /// Push the target screen over the current one.
    Push,
    /// Pop the current screen, revealing the one below.
    Pop,
    /// Pop everything above the root screen.
    PopToRoot,
    /// Swap the current top for the target, keeping depth.
    Replace,
}

/// One focusable entry of a screen. `action` is the navigation DSL:
/// `pop`, `pop_to_root`, `push:<screen-id>`, or `host:<name>` for an
/// action the host consumes (the stack never executes it).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScreenItem {
    pub id: String,
    pub action: String,
}

/// One declaratively declared screen.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScreenDef {
    pub id: String,
    /// Stable phase name (`Playing` / `Paused` / `Settings`).
    pub phase: String,
    #[serde(default)]
    pub items: Vec<ScreenItem>,
}

/// One event-driven navigation edge.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TransitionDef {
    pub from: String,
    /// Event name (`escape` in the default flow).
    pub event: String,
    pub to: String,
    pub kind: NavKind,
}

/// One eventless edge: whenever `from` becomes the top screen, the
/// flow immediately continues to `to`. Chains must be acyclic —
/// validation rejects cycles, which would spin without input.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AutoEdge {
    pub from: String,
    pub to: String,
    #[serde(default = "default_auto_kind")]
    pub kind: NavKind,
}

fn default_auto_kind() -> NavKind {
    NavKind::Replace
}

/// The whole declarative flow document.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScreenFlowConfig {
    /// Root screen id (the gameplay surface; phase `Playing`).
    pub root: String,
    pub screens: Vec<ScreenDef>,
    #[serde(default)]
    pub transitions: Vec<TransitionDef>,
    #[serde(default)]
    pub automatic: Vec<AutoEdge>,
}

/// Why a flow document or a navigation request was rejected. Every
/// rejection leaves the stack exactly as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenFlowError {
    /// Two screens share an id.
    DuplicateScreen { id: String },
    /// A referenced screen (root, transition end, push target,
    /// automatic end) does not exist.
    UnknownScreen { id: String, context: String },
    /// A screen names a phase that is not a stable [`ScreenPhase`].
    UnknownPhase { screen: String, phase: String },
    /// The root screen is not a `Playing` screen.
    RootNotPlaying { root: String },
    /// An overlay screen has no focusable item.
    EmptyScreen { screen: String },
    /// Two items of one screen share an id.
    DuplicateItem { screen: String, item: String },
    /// An item action does not parse, or pushes an unknown screen.
    InvalidAction {
        screen: String,
        item: String,
        action: String,
    },
    /// The same `(from, event)` is declared twice.
    DuplicateTransition { from: String, event: String },
    /// A route that can never be taken: popping the root, pushing
    /// the root or the current screen, popping-to-root towards a
    /// non-root target, or an empty event name.
    ImpossibleRoute {
        from: String,
        event: String,
        detail: String,
    },
    /// Eventless edges form a cycle and would loop forever.
    AutomaticCycle { path: Vec<String> },
    /// A declared screen can never be reached from the root.
    UnreachableScreen { id: String },
    /// Runtime navigation with no declared route for the event.
    NoTransition { from: String, event: String },
    /// Activating while the top screen has no focused item.
    NoFocusedItem { screen: String },
}

impl std::fmt::Display for ScreenFlowError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DuplicateScreen { id } => write!(f, "duplicate screen '{id}'"),
            Self::UnknownScreen { id, context } => {
                write!(f, "unknown screen '{id}' referenced by {context}")
            }
            Self::UnknownPhase { screen, phase } => {
                write!(f, "screen '{screen}' declares unknown phase '{phase}'")
            }
            Self::RootNotPlaying { root } => {
                write!(f, "root screen '{root}' must declare phase Playing")
            }
            Self::EmptyScreen { screen } => {
                write!(f, "overlay screen '{screen}' has no focusable items")
            }
            Self::DuplicateItem { screen, item } => {
                write!(f, "screen '{screen}' duplicates item '{item}'")
            }
            Self::InvalidAction {
                screen,
                item,
                action,
            } => {
                write!(
                    f,
                    "screen '{screen}' item '{item}' has invalid action '{action}'"
                )
            }
            Self::DuplicateTransition { from, event } => {
                write!(f, "transition ({from}, {event}) declared twice")
            }
            Self::ImpossibleRoute {
                from,
                event,
                detail,
            } => {
                write!(f, "impossible route from '{from}' on '{event}': {detail}")
            }
            Self::AutomaticCycle { path } => {
                write!(f, "automatic transition cycle: {}", path.join(" -> "))
            }
            Self::UnreachableScreen { id } => {
                write!(f, "screen '{id}' is unreachable from the root")
            }
            Self::NoTransition { from, event } => {
                write!(f, "no transition from '{from}' on event '{event}'")
            }
            Self::NoFocusedItem { screen } => {
                write!(f, "screen '{screen}' has no focused item to activate")
            }
        }
    }
}

impl std::error::Error for ScreenFlowError {}

/// The product default flow (SES-02): Escape pushes pause over the
/// playing root, settings push over pause, and every close path
/// lands back on the screen that was underneath — settings close to
/// pause, never straight to gameplay.
pub fn default_config() -> ScreenFlowConfig {
    let item = |id: &str, action: &str| ScreenItem {
        id: id.to_string(),
        action: action.to_string(),
    };
    let tr = |from: &str, event: &str, to: &str, kind| TransitionDef {
        from: from.to_string(),
        event: event.to_string(),
        to: to.to_string(),
        kind,
    };
    ScreenFlowConfig {
        root: "playing".to_string(),
        screens: vec![
            ScreenDef {
                id: "playing".to_string(),
                phase: "Playing".to_string(),
                items: vec![],
            },
            ScreenDef {
                id: "pause".to_string(),
                phase: "Paused".to_string(),
                items: vec![
                    item("resume", "pop_to_root"),
                    item("settings", "push:settings"),
                    item("quit", "host:quit"),
                ],
            },
            ScreenDef {
                id: "settings".to_string(),
                phase: "Settings".to_string(),
                items: vec![item("back", "pop"), item("volume", "host:setting:volume")],
            },
        ],
        transitions: vec![
            tr("playing", "escape", "pause", NavKind::Push),
            tr("pause", "escape", "playing", NavKind::PopToRoot),
            tr("settings", "escape", "pause", NavKind::Pop),
        ],
        automatic: vec![],
    }
}

/// Validate a flow document before it may drive a stack. Rejects
/// impossible routes and automatic cycles with the exact screen or
/// edge at fault; a validated config never fails at navigation time
/// for a structural reason.
pub fn validate_config(config: &ScreenFlowConfig) -> Result<(), ScreenFlowError> {
    let mut by_id: std::collections::HashMap<&str, &ScreenDef> = std::collections::HashMap::new();
    for screen in &config.screens {
        if screen.id.is_empty() || by_id.insert(screen.id.as_str(), screen).is_some() {
            return Err(ScreenFlowError::DuplicateScreen {
                id: screen.id.clone(),
            });
        }
        let Some(phase) = ScreenPhase::from_name(&screen.phase) else {
            return Err(ScreenFlowError::UnknownPhase {
                screen: screen.id.clone(),
                phase: screen.phase.clone(),
            });
        };
        if phase != ScreenPhase::Playing && screen.items.is_empty() {
            return Err(ScreenFlowError::EmptyScreen {
                screen: screen.id.clone(),
            });
        }
        let mut item_ids = std::collections::HashSet::new();
        for item in &screen.items {
            if !item_ids.insert(item.id.as_str()) {
                return Err(ScreenFlowError::DuplicateItem {
                    screen: screen.id.clone(),
                    item: item.id.clone(),
                });
            }
        }
    }
    let root = by_id
        .get(config.root.as_str())
        .ok_or_else(|| ScreenFlowError::UnknownScreen {
            id: config.root.clone(),
            context: "root".to_string(),
        })?;
    if ScreenPhase::from_name(&root.phase) != Some(ScreenPhase::Playing) {
        return Err(ScreenFlowError::RootNotPlaying {
            root: config.root.clone(),
        });
    }
    // Item actions must parse; push targets are checked in a second
    // pass once every screen id is known.
    for screen in &config.screens {
        for item in &screen.items {
            match parse_action(&item.action) {
                Some(ItemAction::Push(target)) => {
                    if !by_id.contains_key(target.as_str()) {
                        return Err(ScreenFlowError::InvalidAction {
                            screen: screen.id.clone(),
                            item: item.id.clone(),
                            action: item.action.clone(),
                        });
                    }
                    if target == screen.id || target == config.root {
                        return Err(ScreenFlowError::ImpossibleRoute {
                            from: screen.id.clone(),
                            event: format!("activate:{}", item.id),
                            detail: format!("push action targets '{target}'"),
                        });
                    }
                }
                Some(ItemAction::Pop | ItemAction::PopToRoot | ItemAction::Host(_)) => {}
                None => {
                    return Err(ScreenFlowError::InvalidAction {
                        screen: screen.id.clone(),
                        item: item.id.clone(),
                        action: item.action.clone(),
                    });
                }
            }
        }
    }
    let mut seen_edges = std::collections::HashSet::new();
    for tr in &config.transitions {
        // The broken-link context names the origin edge (from + event)
        // so a dangling destination can be located without a search
        // (TASK-778 AC3).
        let to_role = format!("transition from '{}' on '{}' to", tr.from, tr.event);
        for (id, role) in [(&tr.from, "transition from".to_string()), (&tr.to, to_role)] {
            if !by_id.contains_key(id.as_str()) {
                return Err(ScreenFlowError::UnknownScreen {
                    id: id.clone(),
                    context: role.to_string(),
                });
            }
        }
        if tr.event.is_empty() || !seen_edges.insert((tr.from.clone(), tr.event.clone())) {
            return Err(if tr.event.is_empty() {
                ScreenFlowError::ImpossibleRoute {
                    from: tr.from.clone(),
                    event: String::new(),
                    detail: "empty event name".to_string(),
                }
            } else {
                ScreenFlowError::DuplicateTransition {
                    from: tr.from.clone(),
                    event: tr.event.clone(),
                }
            });
        }
        let impossible = match tr.kind {
            NavKind::Push => (tr.to == tr.from)
                .then_some("pushing the current screen onto itself")
                .or_else(|| (tr.to == config.root).then_some("pushing the root screen")),
            NavKind::Replace => (tr.to == tr.from).then_some("replacing a screen with itself"),
            NavKind::Pop => (tr.from == config.root).then_some("popping the root screen"),
            NavKind::PopToRoot => {
                if tr.from == config.root {
                    Some("popping to root from the root")
                } else if tr.to != config.root {
                    Some("pop_to_root must target the root")
                } else {
                    None
                }
            }
        };
        if let Some(detail) = impossible {
            return Err(ScreenFlowError::ImpossibleRoute {
                from: tr.from.clone(),
                event: tr.event.clone(),
                detail: detail.to_string(),
            });
        }
    }
    for edge in &config.automatic {
        let edge_to_role = format!("automatic edge from '{}' to", edge.from);
        for (id, role) in [
            (&edge.from, "automatic edge from".to_string()),
            (&edge.to, edge_to_role),
        ] {
            if !by_id.contains_key(id.as_str()) {
                return Err(ScreenFlowError::UnknownScreen {
                    id: id.clone(),
                    context: role.to_string(),
                });
            }
        }
    }
    // Automatic cycles never terminate without input: reject them.
    // DFS with an explicit path so the error names the whole loop.
    let mut adjacency: std::collections::HashMap<&str, Vec<&str>> =
        std::collections::HashMap::new();
    for edge in &config.automatic {
        adjacency
            .entry(edge.from.as_str())
            .or_default()
            .push(edge.to.as_str());
    }
    fn visit<'a>(
        node: &'a str,
        adjacency: &std::collections::HashMap<&'a str, Vec<&'a str>>,
        path: &mut Vec<&'a str>,
        done: &mut std::collections::HashSet<&'a str>,
    ) -> Result<(), ScreenFlowError> {
        if done.contains(node) {
            return Ok(());
        }
        if let Some(pos) = path.iter().position(|n| *n == node) {
            let mut cycle: Vec<String> = path[pos..].iter().map(|s| s.to_string()).collect();
            cycle.push(node.to_string());
            return Err(ScreenFlowError::AutomaticCycle { path: cycle });
        }
        path.push(node);
        if let Some(nexts) = adjacency.get(node) {
            for next in nexts {
                visit(next, adjacency, path, done)?;
            }
        }
        path.pop();
        done.insert(node);
        Ok(())
    }
    let mut done = std::collections::HashSet::new();
    let mut path = Vec::new();
    for node in adjacency.keys() {
        visit(node, &adjacency, &mut path, &mut done)?;
    }
    // Every declared screen must be reachable from the root through
    // transitions, item pushes or automatic edges.
    let mut reachable: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut frontier = vec![config.root.clone()];
    while let Some(id) = frontier.pop() {
        if !reachable.insert(id.clone()) {
            continue;
        }
        for tr in &config.transitions {
            if tr.from == id {
                frontier.push(tr.to.clone());
            }
        }
        for edge in &config.automatic {
            if edge.from == id {
                frontier.push(edge.to.clone());
            }
        }
        if let Some(screen) = by_id.get(id.as_str()) {
            for item in &screen.items {
                if let Some(ItemAction::Push(target)) = parse_action(&item.action) {
                    frontier.push(target);
                }
            }
        }
    }
    for screen in &config.screens {
        if !reachable.contains(screen.id.as_str()) {
            return Err(ScreenFlowError::UnreachableScreen {
                id: screen.id.clone(),
            });
        }
    }
    Ok(())
}

/// Parsed form of one item's `action` DSL string.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ItemAction {
    Pop,
    PopToRoot,
    Push(String),
    Host(String),
}

fn parse_action(action: &str) -> Option<ItemAction> {
    match action {
        "pop" => Some(ItemAction::Pop),
        "pop_to_root" => Some(ItemAction::PopToRoot),
        _ => {
            if let Some(target) = action.strip_prefix("push:") {
                if target.is_empty() {
                    None
                } else {
                    Some(ItemAction::Push(target.to_string()))
                }
            } else if let Some(name) = action.strip_prefix("host:") {
                if name.is_empty() {
                    None
                } else {
                    Some(ItemAction::Host(name.to_string()))
                }
            } else {
                None
            }
        }
    }
}

/// One stack entry: a screen plus the item the player had focused
/// when they left it. Focus lives in the frame, so popping back to
/// a screen restores its focus instead of resetting it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenFrame {
    pub screen_id: String,
    pub focus: usize,
}

/// The live screen stack over the playing root.
///
/// Invariants: the bottom frame is always the configured root and
/// is never popped; frames are ordered root → … → top. Navigation
/// either succeeds completely (including any automatic chain) or
/// returns an error with the stack untouched.
#[derive(Debug, Clone, Resource)]
pub struct ScreenStack {
    config: ScreenFlowConfig,
    frames: Vec<ScreenFrame>,
    pending_action: Option<String>,
}

impl Default for ScreenStack {
    fn default() -> Self {
        Self::new(default_config()).expect("default screen flow must validate")
    }
}

impl ScreenStack {
    /// Build a stack from a validated config; the stack starts at
    /// the root screen with no pending host action.
    pub fn new(config: ScreenFlowConfig) -> Result<Self, ScreenFlowError> {
        validate_config(&config)?;
        let root = config.root.clone();
        Ok(Self {
            config,
            frames: vec![ScreenFrame {
                screen_id: root,
                focus: 0,
            }],
            pending_action: None,
        })
    }

    /// The config this stack navigates by.
    pub fn config(&self) -> &ScreenFlowConfig {
        &self.config
    }

    /// Forget every overlay and any pending host action, back at
    /// the root. Used when an attempt ends: screens never outlive
    /// the attempt they were opened over.
    pub fn reset(&mut self) {
        self.frames.truncate(1);
        self.frames[0].focus = 0;
        self.pending_action = None;
    }

    fn screen_def(&self, id: &str) -> Option<&ScreenDef> {
        self.config.screens.iter().find(|s| s.id == id)
    }

    /// Screen ids bottom-to-top (`["playing"]` at rest).
    pub fn screen_ids(&self) -> Vec<&str> {
        self.frames.iter().map(|f| f.screen_id.as_str()).collect()
    }

    /// Id of the top (visible) screen.
    pub fn top(&self) -> &str {
        &self
            .frames
            .last()
            .expect("stack always holds the root")
            .screen_id
    }

    /// Number of frames on the stack (1 = gameplay only).
    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    /// Stable phase of the top screen.
    pub fn phase(&self) -> ScreenPhase {
        self.screen_def(self.top())
            .and_then(|s| ScreenPhase::from_name(&s.phase))
            .unwrap_or(ScreenPhase::Playing)
    }

    /// True while any overlay sits over the root: simulation must
    /// stay frozen for as long as this holds.
    pub fn blocks_simulation(&self) -> bool {
        self.frames.len() > 1
    }

    /// Currently focused item id of the top screen, if it has items.
    pub fn focused_item(&self) -> Option<&str> {
        let frame = self.frames.last()?;
        let screen = self.screen_def(&frame.screen_id)?;
        screen.items.get(frame.focus).map(|item| item.id.as_str())
    }

    /// Move focus within the top screen, wrapping at both ends.
    /// No-op on a screen without items (the playing root).
    pub fn move_focus(&mut self, delta: i64) {
        let Some(frame) = self.frames.last() else {
            return;
        };
        let (screen_id, focus) = (frame.screen_id.clone(), frame.focus);
        let Some(screen) = self.screen_def(&screen_id) else {
            return;
        };
        let len = screen.items.len() as i64;
        if len == 0 {
            return;
        }
        let next = ((focus as i64 + delta).rem_euclid(len)) as usize;
        if let Some(frame) = self.frames.last_mut() {
            frame.focus = next;
        }
    }

    /// Window focus was lost and (maybe) regained: the stack and
    /// its remembered focus are untouched by definition — recovery
    /// is the *absence* of change here. Held-key release lives in
    /// the input wiring, which resets its edge memory so nothing
    /// held at focus loss looks fresh on return.
    pub fn on_focus_lost(&mut self) {}

    /// Take the pending host action (`host:<name>` activations),
    /// if any. The stack never executes it: the host decides what
    /// it means (quit ends the attempt via the normal Exit request;
    /// campaign advance is never a host action of the stack).
    pub fn take_pending_action(&mut self) -> Option<String> {
        self.pending_action.take()
    }

    /// Peek at the pending host action without consuming it.
    pub fn pending_action(&self) -> Option<&str> {
        self.pending_action.as_deref()
    }
}

impl ScreenStack {
    /// Apply one navigation kind. `Pop` ignores `to` (the revealed
    /// frame is whatever is below); every other kind uses it.
    fn apply_nav(
        &mut self,
        to: &str,
        kind: NavKind,
        from: &str,
        event: &str,
    ) -> Result<(), ScreenFlowError> {
        match kind {
            NavKind::Push => {
                if self.screen_def(to).is_none() {
                    return Err(ScreenFlowError::UnknownScreen {
                        id: to.to_string(),
                        context: format!("push from '{from}'"),
                    });
                }
                self.frames.push(ScreenFrame {
                    screen_id: to.to_string(),
                    focus: 0,
                });
            }
            NavKind::Pop => {
                if self.frames.len() <= 1 {
                    return Err(ScreenFlowError::ImpossibleRoute {
                        from: from.to_string(),
                        event: event.to_string(),
                        detail: "cannot pop the root screen".to_string(),
                    });
                }
                self.frames.pop();
            }
            NavKind::PopToRoot => self.frames.truncate(1),
            NavKind::Replace => {
                if self.screen_def(to).is_none() {
                    return Err(ScreenFlowError::UnknownScreen {
                        id: to.to_string(),
                        context: format!("replace from '{from}'"),
                    });
                }
                let top = self.frames.last_mut().expect("root frame exists");
                top.screen_id = to.to_string();
                top.focus = 0;
            }
        }
        Ok(())
    }

    /// Follow eventless edges from the current top. Validation
    /// proved the chains acyclic; the step cap is a hard stop, not
    /// a control-flow mechanism.
    fn follow_automatic(&mut self) -> Result<(), ScreenFlowError> {
        for _ in 0..16 {
            let top = self.top().to_string();
            let Some(edge) = self
                .config
                .automatic
                .iter()
                .find(|e| e.from == top)
                .cloned()
            else {
                return Ok(());
            };
            self.apply_nav(&edge.to.clone(), edge.kind, &top, "automatic")?;
        }
        Err(ScreenFlowError::AutomaticCycle {
            path: vec![self.top().to_string()],
        })
    }

    /// Handle a named navigation event (`escape` in the default
    /// flow). With no declared route from the top screen the event
    /// is rejected as impossible and the stack is unchanged.
    pub fn handle_event(&mut self, event: &str) -> Result<(), ScreenFlowError> {
        let from = self.top().to_string();
        let Some(tr) = self
            .config
            .transitions
            .iter()
            .find(|t| t.from == from && t.event == event)
            .cloned()
        else {
            return Err(ScreenFlowError::NoTransition {
                from,
                event: event.to_string(),
            });
        };
        let snapshot = self.frames.clone();
        if let Err(err) = self.apply_nav(&tr.to.clone(), tr.kind, &from, event) {
            self.frames = snapshot;
            return Err(err);
        }
        if let Err(err) = self.follow_automatic() {
            self.frames = snapshot;
            return Err(err);
        }
        Ok(())
    }

    /// The `escape` event of the default flow: push pause from
    /// gameplay, pop one screen from any overlay.
    pub fn escape(&mut self) -> Result<(), ScreenFlowError> {
        self.handle_event("escape")
    }

    /// Activate the focused item of the top screen. Navigation
    /// actions (`pop`, `pop_to_root`, `push:<id>`) move the stack;
    /// `host:<name>` actions are recorded as pending for the host.
    /// On the item-less root this is an error, never a jump or an
    /// advance: the stack has no such authority.
    pub fn activate_focused(&mut self) -> Result<(), ScreenFlowError> {
        let (screen_id, action) = {
            let frame = self.frames.last().expect("root frame exists");
            let Some(screen) = self.screen_def(&frame.screen_id) else {
                return Err(ScreenFlowError::NoFocusedItem {
                    screen: frame.screen_id.clone(),
                });
            };
            let Some(item) = screen.items.get(frame.focus) else {
                return Err(ScreenFlowError::NoFocusedItem {
                    screen: frame.screen_id.clone(),
                });
            };
            (frame.screen_id.clone(), item.action.clone())
        };
        let snapshot = self.frames.clone();
        let result = match parse_action(&action) {
            Some(ItemAction::Pop) => {
                self.apply_nav(&screen_id.clone(), NavKind::Pop, &screen_id, "activate")
            }
            Some(ItemAction::PopToRoot) => self.apply_nav(
                &self.config.root.clone(),
                NavKind::PopToRoot,
                &screen_id,
                "activate",
            ),
            Some(ItemAction::Push(target)) => {
                self.apply_nav(&target, NavKind::Push, &screen_id, "activate")
            }
            Some(ItemAction::Host(name)) => {
                self.pending_action = Some(name);
                Ok(())
            }
            None => Err(ScreenFlowError::InvalidAction {
                screen: screen_id.clone(),
                item: self.focused_item().unwrap_or("").to_string(),
                action: action.clone(),
            }),
        };
        if let Err(err) = result {
            self.frames = snapshot;
            return Err(err);
        }
        if let Err(err) = self.follow_automatic() {
            self.frames = snapshot;
            return Err(err);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The six reconstructed R20 cases (`flujo.json` fixture) run
    /// against the pure stack: Escape, keyboard focus, focus-loss
    /// recovery, and settings closing back to pause — never to
    /// gameplay, never losing the screens underneath.
    #[test]
    fn r20_flujo_cases() {
        let doc: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/screen_flow/flujo.json"))
                .expect("flujo.json parses");
        let config: ScreenFlowConfig =
            serde_json::from_value(doc["config"].clone()).expect("config parses");
        validate_config(&config).expect("fixture config validates");
        // The fixture config and the shipped default must stay identical.
        assert_eq!(
            config,
            default_config(),
            "flujo.json config drifted from default"
        );
        let cases = doc["cases"].as_array().expect("cases array");
        assert_eq!(cases.len(), 6, "six R20 cases");
        for case in cases {
            let id = case["id"].as_str().expect("case id");
            let mut stack = ScreenStack::new(config.clone()).expect("stack builds");
            for event in case["events"].as_array().expect("events") {
                let event = event.as_str().expect("event name");
                let result = match event {
                    "escape" => stack.escape(),
                    "focus_next" => {
                        stack.move_focus(1);
                        Ok(())
                    }
                    "focus_prev" => {
                        stack.move_focus(-1);
                        Ok(())
                    }
                    "activate" => stack.activate_focused(),
                    "focus_loss" => {
                        stack.on_focus_lost();
                        Ok(())
                    }
                    other => panic!("case {id}: unknown event '{other}'"),
                };
                result.unwrap_or_else(|e| panic!("case {id}: event '{event}' failed: {e}"));
            }
            let expect = &case["expect"];
            let want_stack: Vec<&str> = expect["stack"]
                .as_array()
                .expect("expect stack")
                .iter()
                .map(|s| s.as_str().expect("screen id"))
                .collect();
            assert_eq!(stack.screen_ids(), want_stack.as_slice(), "case {id} stack");
            assert_eq!(
                stack.phase().name(),
                expect["phase"].as_str().expect("expect phase"),
                "case {id} phase"
            );
            let want_focus = match expect["focused"].as_str() {
                Some(f) => Some(f.to_string()),
                None => None,
            };
            assert_eq!(
                stack.focused_item().map(str::to_string),
                want_focus,
                "case {id} focused item"
            );
        }
    }

    /// AC3: routes that were never declared are rejected at runtime
    /// with the stack untouched — there is no direct
    /// playing→settings jump in the default flow.
    #[test]
    fn impossible_runtime_route_is_rejected_without_touching_stack() {
        let mut stack = ScreenStack::default();
        let err = stack
            .handle_event("open_settings")
            .expect_err("must reject");
        assert!(matches!(
            err,
            ScreenFlowError::NoTransition { ref from, ref event }
                if from == "playing" && event == "open_settings"
        ));
        assert_eq!(stack.screen_ids(), ["playing"]);
        // Activating on the item-less root is likewise rejected:
        // the stack cannot invent a jump or an advance.
        assert!(stack.activate_focused().is_err());
        assert_eq!(stack.screen_ids(), ["playing"]);
    }

    /// AC3: structural impossibilities are rejected at validation —
    /// unknown targets, popping the root, unreachable screens.
    #[test]
    fn validation_rejects_impossible_routes() {
        // Unknown transition target.
        let mut cfg = default_config();
        cfg.transitions.push(TransitionDef {
            from: "pause".to_string(),
            event: "nowhere".to_string(),
            to: "ghost".to_string(),
            kind: NavKind::Replace,
        });
        assert!(matches!(
            validate_config(&cfg),
            Err(ScreenFlowError::UnknownScreen { .. })
        ));
        // Popping the root can never be taken.
        let mut cfg = default_config();
        cfg.transitions[0].kind = NavKind::Pop;
        cfg.transitions[0].to = "playing".to_string();
        assert!(matches!(
            validate_config(&cfg),
            Err(ScreenFlowError::ImpossibleRoute { .. })
        ));
        // A screen nothing reaches is dead configuration.
        let mut cfg = default_config();
        cfg.screens.push(ScreenDef {
            id: "orphan".to_string(),
            phase: "Paused".to_string(),
            items: vec![ScreenItem {
                id: "back".to_string(),
                action: "pop".to_string(),
            }],
        });
        assert!(matches!(
            validate_config(&cfg),
            Err(ScreenFlowError::UnreachableScreen { .. })
        ));
    }

    /// AC3: an eventless cycle would navigate forever without
    /// input, so it is rejected; an acyclic automatic chain runs
    /// to completion instead.
    #[test]
    fn automatic_cycles_rejected_acyclic_chains_run() {
        let mut cfg = default_config();
        cfg.automatic = vec![
            AutoEdge {
                from: "pause".to_string(),
                to: "settings".to_string(),
                kind: NavKind::Replace,
            },
            AutoEdge {
                from: "settings".to_string(),
                to: "pause".to_string(),
                kind: NavKind::Replace,
            },
        ];
        assert!(matches!(
            validate_config(&cfg),
            Err(ScreenFlowError::AutomaticCycle { .. })
        ));

        let mut cfg = default_config();
        cfg.automatic = vec![AutoEdge {
            from: "pause".to_string(),
            to: "settings".to_string(),
            kind: NavKind::Replace,
        }];
        let mut stack = ScreenStack::new(cfg).expect("acyclic chain validates");
        stack.escape().expect("escape applies");
        assert_eq!(
            stack.screen_ids(),
            ["playing", "settings"],
            "automatic chain lands on settings and stops"
        );
        assert_eq!(stack.phase(), ScreenPhase::Settings);
    }

    /// AC3 layering: the stack surfaces host actions but decides
    /// nothing about campaigns. A repeated win advances exactly
    /// once — the second observation is `AlreadyApplied` — no
    /// matter how often any observing layer re-reads the outcome.
    #[test]
    fn repeated_win_advances_exactly_once_and_stack_never_advances() {
        use gameplay_runtime::{CampaignCatalog, CampaignProgress, CampaignRunner, OutcomeAction};
        let catalog = CampaignCatalog::parse(
            r#"{"game_id":"demo","levels":[{"id":"nivel-1"},{"id":"nivel-2"}]}"#,
            None,
        )
        .expect("catalog parses");
        let mut runner =
            CampaignRunner::new(catalog.clone(), CampaignProgress::new("demo", "demo"));
        assert_eq!(
            runner.on_outcome("nivel-1", "win", 1, 1, 10),
            OutcomeAction::Advance {
                to: "nivel-2".to_string()
            },
            "first win advances once"
        );
        assert_eq!(
            runner.on_outcome("nivel-1", "win", 1, 1, 10),
            OutcomeAction::AlreadyApplied,
            "repeated win must not advance a second level"
        );
        assert_eq!(runner.progress.completed_count(&catalog), 1);
        assert_eq!(runner.resume_level(), Some("nivel-2".to_string()));

        // The stack consumed alongside (pause round-trip) changes
        // nothing about that decision.
        let mut stack = ScreenStack::default();
        stack.escape().expect("pause opens");
        assert_eq!(stack.take_pending_action(), None, "no hidden host action");
        stack.escape().expect("resume closes");
        assert_eq!(
            runner.on_outcome("nivel-1", "win", 1, 1, 10),
            OutcomeAction::AlreadyApplied,
            "still applied exactly once after a pause round-trip"
        );
    }
}
