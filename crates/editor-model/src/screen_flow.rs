//! Declarative screen-flow configuration and validation (TASK-630
//! domain core; pure home in `editor-model` since TASK-805).
//!
//! This module owns the serde document ([`ScreenFlowConfig`]), its
//! structural validation ([`validate_config`]: unknown screens,
//! impossible routes, automatic cycles, unreachable screens) and
//! the product default flow ([`default_config`]). It is pure data
//! and logic — no Bevy, no WASM — so the exact same contract backs
//! the preview stack in `editor-bevy` (`ScreenStack`/`ScreenPhase`
//! stay there), the WASM studio bridge, and the agent dispatch in
//! `editor-application` (`screen-flow-set-transition`, TASK-805):
//! what validates here validates on every channel, and a rejected
//! edit never reaches a stored file.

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
    /// Stable item id within its screen.
    pub id: String,
    /// Navigation DSL action (`pop`, `pop_to_root`, `push:<id>`, `host:<name>`).
    pub action: String,
}

/// One declaratively declared screen.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScreenDef {
    /// Stable screen id.
    pub id: String,
    /// Stable phase name (`Playing` / `Paused` / `Settings`).
    pub phase: String,
    /// Focusable items in declared order (empty only on the root).
    #[serde(default)]
    pub items: Vec<ScreenItem>,
}

/// One event-driven navigation edge.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TransitionDef {
    /// Origin screen id.
    pub from: String,
    /// Event name (`escape` in the default flow).
    pub event: String,
    /// Destination screen id (`Pop` ignores it at runtime).
    pub to: String,
    /// How the transition changes the stack.
    pub kind: NavKind,
}

/// One eventless edge: whenever `from` becomes the top screen, the
/// flow immediately continues to `to`. Chains must be acyclic —
/// validation rejects cycles, which would spin without input.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AutoEdge {
    /// Screen that, once on top, immediately continues.
    pub from: String,
    /// Destination screen id.
    pub to: String,
    /// How following the edge changes the stack.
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
    /// Every declared screen, in document order.
    pub screens: Vec<ScreenDef>,
    /// Event-driven navigation edges.
    #[serde(default)]
    pub transitions: Vec<TransitionDef>,
    /// Eventless edges (must be acyclic).
    #[serde(default)]
    pub automatic: Vec<AutoEdge>,
}

/// Why a flow document or a navigation request was rejected. Every
/// rejection leaves the stack exactly as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenFlowError {
    /// Two screens share an id.
    DuplicateScreen {
        /// screen or item id at fault, per variant.
        id: String,
    },
    /// A referenced screen (root, transition end, push target,
    /// automatic end) does not exist.
    UnknownScreen {
        /// screen or item id at fault, per variant.
        id: String,
        /// where the unknown screen was referenced.
        context: String,
    },
    /// A screen names a phase that is not a stable phase
    /// (`Playing` / `Paused` / `Settings`).
    UnknownPhase {
        /// screen at fault.
        screen: String,
        /// phase name declared by the screen.
        phase: String,
    },
    /// The root screen is not a `Playing` screen.
    RootNotPlaying {
        /// root screen id.
        root: String,
    },
    /// An overlay screen has no focusable item.
    EmptyScreen {
        /// screen at fault.
        screen: String,
    },
    /// Two items of one screen share an id.
    DuplicateItem {
        /// screen at fault.
        screen: String,
        /// item id at fault.
        item: String,
    },
    /// An item action does not parse, or pushes an unknown screen.
    InvalidAction {
        /// Screen owning the item.
        screen: String,
        /// Item at fault.
        item: String,
        /// Action string at fault.
        action: String,
    },
    /// The same `(from, event)` is declared twice.
    DuplicateTransition {
        /// origin screen id.
        from: String,
        /// event name.
        event: String,
    },
    /// A route that can never be taken: popping the root, pushing
    /// the root or the current screen, popping-to-root towards a
    /// non-root target, or an empty event name.
    ImpossibleRoute {
        /// Origin screen id.
        from: String,
        /// Event name (empty for the empty-event route).
        event: String,
        /// Why the route can never be taken.
        detail: String,
    },
    /// Eventless edges form a cycle and would loop forever.
    AutomaticCycle {
        /// the cycle, in traversal order.
        path: Vec<String>,
    },
    /// A declared screen can never be reached from the root.
    UnreachableScreen {
        /// screen or item id at fault, per variant.
        id: String,
    },
    /// Runtime navigation with no declared route for the event.
    NoTransition {
        /// origin screen id.
        from: String,
        /// event name.
        event: String,
    },
    /// Activating while the top screen has no focused item.
    NoFocusedItem {
        /// screen at fault.
        screen: String,
    },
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
        let Some(phase) = phase_kind(&screen.phase) else {
            return Err(ScreenFlowError::UnknownPhase {
                screen: screen.id.clone(),
                phase: screen.phase.clone(),
            });
        };
        if phase != PhaseKind::Playing && screen.items.is_empty() {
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
    if phase_kind(&root.phase) != Some(PhaseKind::Playing) {
        return Err(ScreenFlowError::RootNotPlaying {
            root: config.root.clone(),
        });
    }
    // Item actions must parse; push targets are checked in a second
    // pass once every screen id is known.
    for screen in &config.screens {
        for item in &screen.items {
            match parse_screen_item_action(&item.action) {
                Some(ScreenItemAction::Push(target)) => {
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
                Some(
                    ScreenItemAction::Pop | ScreenItemAction::PopToRoot | ScreenItemAction::Host(_),
                ) => {}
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
                if let Some(ScreenItemAction::Push(target)) = parse_screen_item_action(&item.action)
                {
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

/// The three stable phase names a screen may declare. The Bevy
/// `States` enum of the same names lives in `editor-bevy`; this
/// pure view exists so validation needs no engine dependency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PhaseKind {
    Playing,
    Paused,
    Settings,
}

fn phase_kind(name: &str) -> Option<PhaseKind> {
    match name {
        "Playing" => Some(PhaseKind::Playing),
        "Paused" => Some(PhaseKind::Paused),
        "Settings" => Some(PhaseKind::Settings),
        _ => None,
    }
}

/// Parsed form of one item's `action` DSL string (`pop`,
/// `pop_to_root`, `push:<screen-id>` or `host:<name>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenItemAction {
    /// Pop the current screen.
    Pop,
    /// Pop everything above the root screen.
    PopToRoot,
    /// Push the named screen.
    Push(String),
    /// Host action the stack records but never executes.
    Host(String),
}

/// Parse one item's `action` DSL string; `None` when it does not
/// parse (empty push/host target or unknown verb).
pub fn parse_screen_item_action(action: &str) -> Option<ScreenItemAction> {
    match action {
        "pop" => Some(ScreenItemAction::Pop),
        "pop_to_root" => Some(ScreenItemAction::PopToRoot),
        _ => {
            if let Some(target) = action.strip_prefix("push:") {
                if target.is_empty() {
                    None
                } else {
                    Some(ScreenItemAction::Push(target.to_string()))
                }
            } else if let Some(name) = action.strip_prefix("host:") {
                if name.is_empty() {
                    None
                } else {
                    Some(ScreenItemAction::Host(name.to_string()))
                }
            } else {
                None
            }
        }
    }
}
