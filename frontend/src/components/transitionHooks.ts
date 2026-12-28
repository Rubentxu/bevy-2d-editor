/**
 * transitionHooks — TASK-632 (SES-03): structural mirror of
 * `editor_model::transition_hooks` (the canonical Rust document),
 * following the logicExplanation.ts pattern from TASK-615.
 *
 * Three concerns stay separate: the consumed screen topology
 * (TASK-630 `screen_flow` owns stack validation; this mirror only
 * checks membership), campaign rules (named typed conditions), and
 * behavior graphs (Logic Bricks a hook links to by node id).
 * Connection errors always name origin and destination, exactly
 * like the Rust `TransitionError::InvalidConnection` display.
 *
 * The hook runtime mirror is attempt-scoped: `release()` drops
 * fired hooks and per-actor states, and a hook fired with a stale
 * attempt generation is refused instead of reactivating (AC3).
 */

export type LifecyclePoint = "entry" | "loading" | "ready" | "exit" | "release";

export type TransitionPoint =
  | { kind: "lifecycle"; value: LifecyclePoint }
  | { kind: "screen"; value: string };

export type CompareOp = "eq" | "ne" | "lt" | "le" | "gt" | "ge";

export type ParamValue =
  { kind: "bool"; value: boolean } | { kind: "float"; value: number };

export type TypedCondition =
  | { kind: "always" }
  | { kind: "lifecycle"; phase: LifecyclePoint }
  | { kind: "screen"; id: string }
  | { kind: "attempt"; attempt: number }
  | { kind: "param_compare"; key: string; op: CompareOp; value: number }
  | { kind: "param_bool"; key: string; value: boolean }
  | { kind: "all"; conditions: TypedCondition[] };

export interface EvalContext {
  lifecycle: LifecyclePoint | null;
  screenId: string | null;
  attempt: number;
  params: Record<string, ParamValue>;
}

export interface CampaignRule {
  id: string;
  label: string;
  condition: TypedCondition;
}

export interface TransitionEdge {
  id: string;
  from: TransitionPoint;
  to: TransitionPoint;
  condition: TypedCondition;
  campaign_rule?: string;
}

export interface HookBinding {
  id: string;
  at: LifecyclePoint;
  graph_asset_id: string;
  behavior_node_id: string;
  condition: TypedCondition;
  campaign_rule?: string;
}

export interface ScreenNode {
  id: string;
  phase: string;
}

export interface TransitionDocument {
  topology: { root: string; screens: ScreenNode[] };
  campaign_rules: CampaignRule[];
  transitions: TransitionEdge[];
  hooks: HookBinding[];
  legacy_behavior_graphs: { asset_id: string; node_ids: string[] }[];
}

const LIFECYCLE_ORDER: Record<LifecyclePoint, number> = {
  entry: 0,
  loading: 1,
  ready: 2,
  exit: 3,
  release: 4,
};

/** Stable `lifecycle:<point>` / `screen:<id>` label, as in Rust errors. */
export function pointLabel(point: TransitionPoint): string {
  return point.kind === "lifecycle"
    ? `lifecycle:${point.value}`
    : `screen:${point.value}`;
}

function compareHolds(op: CompareOp, lhs: number, rhs: number): boolean {
  switch (op) {
    case "eq":
      return lhs === rhs;
    case "ne":
      return lhs !== rhs;
    case "lt":
      return lhs < rhs;
    case "le":
      return lhs <= rhs;
    case "gt":
      return lhs > rhs;
    case "ge":
      return lhs >= rhs;
  }
}

/** Pure evaluation of a typed condition against `ctx`. */
export function evaluateCondition(
  condition: TypedCondition,
  ctx: EvalContext,
): boolean {
  switch (condition.kind) {
    case "always":
      return true;
    case "lifecycle":
      return ctx.lifecycle === condition.phase;
    case "screen":
      return ctx.screenId === condition.id;
    case "attempt":
      return ctx.attempt === condition.attempt;
    case "param_compare": {
      const v = ctx.params[condition.key];
      return (
        v?.kind === "float" &&
        compareHolds(condition.op, v.value, condition.value)
      );
    }
    case "param_bool": {
      const v = ctx.params[condition.key];
      return v?.kind === "bool" && v.value === condition.value;
    }
    case "all":
      return condition.conditions.every((c) => evaluateCondition(c, ctx));
  }
}

function invalidConnection(
  from: TransitionPoint,
  to: TransitionPoint,
  detail: string,
): string {
  return `invalid connection ${pointLabel(from)} -> ${pointLabel(to)}: ${detail}`;
}

/** Validate one edge; the error string names origin and destination. */
export function validateEdge(
  doc: TransitionDocument,
  edge: TransitionEdge,
  existingIds: ReadonlySet<string>,
): string | null {
  if (edge.id === "" || existingIds.has(edge.id)) {
    return `duplicate id '${edge.id}'`;
  }
  for (const [point, role] of [
    [edge.from, "origin"],
    [edge.to, "destination"],
  ] as const) {
    if (
      point.kind === "screen" &&
      !doc.topology.screens.some((s) => s.id === point.value)
    ) {
      return invalidConnection(
        edge.from,
        edge.to,
        `${role} screen '${point.value}' is not in the consumed topology`,
      );
    }
  }
  if (edge.from.kind === "lifecycle" && edge.to.kind === "lifecycle") {
    if (LIFECYCLE_ORDER[edge.to.value] <= LIFECYCLE_ORDER[edge.from.value]) {
      return invalidConnection(
        edge.from,
        edge.to,
        "lifecycle spine only moves forward (entry -> loading -> ready -> exit -> release)",
      );
    }
  }
  if (edge.from.kind === edge.to.kind && edge.from.value === edge.to.value) {
    return invalidConnection(edge.from, edge.to, "self-connection");
  }
  if (
    edge.campaign_rule !== undefined &&
    !doc.campaign_rules.some((r) => r.id === edge.campaign_rule)
  ) {
    return invalidConnection(
      edge.from,
      edge.to,
      `unknown campaign rule '${edge.campaign_rule}'`,
    );
  }
  return null;
}

/** Validate a hook link; the error names hook, graph and node. */
export function validateHook(
  doc: TransitionDocument,
  hook: HookBinding,
): string | null {
  const graph = doc.legacy_behavior_graphs.find(
    (g) => g.asset_id === hook.graph_asset_id,
  );
  if (!graph || !graph.node_ids.includes(hook.behavior_node_id)) {
    return `hook '${hook.id}' in graph '${hook.graph_asset_id}' references unknown behavior node '${hook.behavior_node_id}'`;
  }
  if (
    hook.campaign_rule !== undefined &&
    !doc.campaign_rules.some((r) => r.id === hook.campaign_rule)
  ) {
    return `invalid connection ${hook.id} -> ${hook.behavior_node_id}: unknown campaign rule '${hook.campaign_rule}'`;
  }
  return null;
}

/** First validation error of the document, or `null` when valid. */
export function validateDocument(doc: TransitionDocument): string | null {
  const ids = new Set<string>();
  for (const edge of doc.transitions) {
    const err = validateEdge(doc, edge, ids);
    if (err !== null) return err;
    ids.add(edge.id);
  }
  const hookIds = new Set<string>();
  for (const hook of doc.hooks) {
    if (hookIds.has(hook.id)) return `duplicate id '${hook.id}'`;
    hookIds.add(hook.id);
    const err = validateHook(doc, hook);
    if (err !== null) return err;
  }
  return null;
}

/** Effective condition of an edge: its own condition ∧ campaign rule. */
export function effectiveCondition(
  doc: TransitionDocument,
  edgeId: string,
): TypedCondition | null {
  const edge = doc.transitions.find((t) => t.id === edgeId);
  if (!edge) return null;
  const rule =
    edge.campaign_rule === undefined
      ? undefined
      : doc.campaign_rules.find((r) => r.id === edge.campaign_rule);
  if (!rule) return edge.condition;
  return { kind: "all", conditions: [edge.condition, rule.condition] };
}

/** The reproducible demo document (mirrors the Rust integration test). */
export function demoTransitionDocument(): TransitionDocument {
  const lifecycle = (
    from: LifecyclePoint,
    to: LifecyclePoint,
    id: string,
  ): TransitionEdge => ({
    id,
    from: { kind: "lifecycle", value: from },
    to: { kind: "lifecycle", value: to },
    condition: { kind: "always" },
  });
  return {
    topology: {
      root: "playing",
      screens: [
        { id: "playing", phase: "Playing" },
        { id: "pause", phase: "Paused" },
      ],
    },
    campaign_rules: [
      {
        id: "level-unlocked",
        label: "Level unlocked",
        condition: {
          kind: "param_compare",
          key: "progress",
          op: "ge",
          value: 1,
        },
      },
    ],
    transitions: [
      lifecycle("entry", "loading", "enter-load"),
      lifecycle("loading", "ready", "load-ready"),
      lifecycle("ready", "exit", "ready-exit"),
      lifecycle("exit", "release", "exit-release"),
      {
        id: "ready-pause",
        from: { kind: "lifecycle", value: "ready" },
        to: { kind: "screen", value: "pause" },
        condition: { kind: "screen", id: "playing" },
        campaign_rule: "level-unlocked",
      },
    ],
    hooks: [
      {
        id: "patrol-hook",
        at: "ready",
        graph_asset_id: "pairs",
        behavior_node_id: "patrol-node",
        condition: { kind: "always" },
      },
      {
        id: "jump-hook",
        at: "ready",
        graph_asset_id: "pairs",
        behavior_node_id: "jump-node",
        condition: { kind: "param_bool", key: "grounded", value: true },
      },
    ],
    legacy_behavior_graphs: [
      {
        asset_id: "pairs",
        node_ids: ["patrol-node", "jump-node", "ready-hook"],
      },
    ],
  };
}

export interface FiredHook {
  hookId: string;
  attempt: number;
  at: LifecyclePoint;
}

export interface HookRuntime {
  enterAttempt(attempt: number): void;
  setLifecycle(point: LifecyclePoint): void;
  exitAttempt(): void;
  release(): void;
  setActorState(actor: string, behaviorNodeId: string, state: string): void;
  actorState(actor: string, behaviorNodeId: string): string | null;
  firedHooks(): FiredHook[];
  fireHook(
    doc: TransitionDocument,
    hookId: string,
    ctx: EvalContext,
  ): { ok: true; fired: FiredHook } | { ok: false; error: string };
}

/**
 * Attempt-scoped hook runtime mirror (AC3): per-(actor, node) states
 * stay independent, `release()` drops everything of the ending
 * attempt, and a stale-attempt fire is refused without mutation.
 */
export function createHookRuntime(): HookRuntime {
  let currentAttempt: number | null = null;
  let lifecycle: LifecyclePoint | null = null;
  const states = new Map<string, string>();
  const fired: FiredHook[] = [];
  const key = (actor: string, node: string): string => `${actor} ${node}`;

  return {
    enterAttempt(attempt) {
      currentAttempt = attempt;
      lifecycle = null;
      states.clear();
      fired.length = 0;
    },
    setLifecycle(point) {
      lifecycle = point;
    },
    exitAttempt() {
      lifecycle = "exit";
    },
    release() {
      currentAttempt = null;
      lifecycle = "release";
      states.clear();
      fired.length = 0;
    },
    setActorState(actor, behaviorNodeId, state) {
      if (currentAttempt === null) return;
      states.set(key(actor, behaviorNodeId), state);
    },
    actorState(actor, behaviorNodeId) {
      return states.get(key(actor, behaviorNodeId)) ?? null;
    },
    firedHooks() {
      return [...fired];
    },
    fireHook(doc, hookId, ctx) {
      const hook = doc.hooks.find((h) => h.id === hookId);
      if (!hook) return { ok: false, error: `unknown hook '${hookId}'` };
      if (currentAttempt === null) {
        return {
          ok: false,
          error: "no active attempt (hook fired after release)",
        };
      }
      if (ctx.attempt !== currentAttempt) {
        return {
          ok: false,
          error: `hook '${hookId}' fired with stale attempt ${ctx.attempt} (current ${currentAttempt}); old hooks never reactivate`,
        };
      }
      if (ctx.lifecycle !== hook.at || lifecycle !== hook.at) {
        return {
          ok: false,
          error: `hook '${hookId}' fires at ${hook.at}, not ${ctx.lifecycle ?? lifecycle}`,
        };
      }
      const rule =
        hook.campaign_rule === undefined
          ? undefined
          : doc.campaign_rules.find((r) => r.id === hook.campaign_rule);
      const effective: TypedCondition = rule
        ? { kind: "all", conditions: [hook.condition, rule.condition] }
        : hook.condition;
      if (!evaluateCondition(effective, ctx)) {
        return { ok: false, error: `hook '${hookId}' condition is false` };
      }
      const record: FiredHook = {
        hookId,
        attempt: currentAttempt,
        at: hook.at,
      };
      fired.push(record);
      return { ok: true, fired: record };
    },
  };
}
