/**
 * Headless node proof for the TASK-485 logic-binding command
 * builder/verifier (`logic-binding-command.ts`). Discovered by
 * the shared TASK-403 Node runner (`--profile all`); compiled
 * and run exactly like the sibling proofs.
 *
 * What is real: `buildLogicBindingCommands` (the single-Batch
 * inner commands) and the outcome verifiers over DispatchResult
 * shapes — the exact functions the Inspector's link handler
 * dispatches and confirms with. What is simulated: the dispatch
 * result envelopes (Rust-like wire shapes), not the processor —
 * the atomicity/history half is proven in Rust
 * (`processor::tests::test_task485_*`) and end-to-end in
 * `tests/task485-logic-binding-domain.spec.ts`.
 *
 * Contract asserted:
 * - complete component: only differing fields become
 *   SetComponentField commands; already-bound values build an
 *   empty command list (no-op, no history entry);
 * - incomplete component: ONE remove+add pair carrying over
 *   unrelated keys; absent component: ONE add;
 * - verification: an error result rethrows its cause verbatim;
 *   no-error requires the returned snapshot to show exactly one
 *   binding with the requested asset_id and integer version 1;
 *   removal requires zero bindings in the returned snapshot.
 */

import {
  buildLogicBindingCommands,
  verifyLogicBindingOutcome,
  verifyLogicBindingRemovalOutcome,
} from "./logic-binding-command";
import type { DispatchResult } from "./scene-state-controller";

let assertions = 0;
function ok(condition: boolean, label: string): void {
  assertions += 1;
  if (!condition) throw new Error(`assertion failed: ${label}`);
  console.log(`ok ${assertions} - ${label}`);
}
function eq(actual: unknown, expected: unknown, label: string): void {
  assertions += 1;
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) {
    throw new Error(`assertion failed: ${label} (got ${a}, want ${e})`);
  }
  console.log(`ok ${assertions} - ${label}`);
}
function throwsWith(fn: () => void, needle: string, label: string): void {
  assertions += 1;
  try {
    fn();
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e);
    if (!message.includes(needle)) {
      throw new Error(
        `assertion failed: ${label} (threw "${message}", want substring "${needle}")`,
      );
    }
    console.log(`ok ${assertions} - ${label}`);
    return;
  }
  throw new Error(`assertion failed: ${label} (did not throw)`);
}

const E = "ent-1";

// ── Builder: complete component changes BOTH fields ──────────────
eq(
  buildLogicBindingCommands(E, "next-graph", {
    asset_id: "prev-graph",
    version: 3,
  }),
  [
    {
      type: "SetComponentField",
      entity_id: E,
      type_id: "editor.LogicBinding",
      field_path: "asset_id",
      value: "next-graph",
    },
    {
      type: "SetComponentField",
      entity_id: E,
      type_id: "editor.LogicBinding",
      field_path: "version",
      value: 1,
    },
  ],
  "complete component: both differing fields in one command list",
);

// Only the differing field is dispatched.
eq(
  buildLogicBindingCommands(E, "next-graph", {
    asset_id: "next-graph",
    version: 3,
  }),
  [
    {
      type: "SetComponentField",
      entity_id: E,
      type_id: "editor.LogicBinding",
      field_path: "version",
      value: 1,
    },
  ],
  "complete component: only the differing field",
);

// Already bound as requested: no commands (no history entry).
eq(
  buildLogicBindingCommands(E, "next-graph", {
    asset_id: "next-graph",
    version: 1,
  }),
  [],
  "complete component already bound: empty command list",
);

// ── Builder: incomplete / absent component ───────────────────────
eq(
  buildLogicBindingCommands(E, "next-graph", { custom: true }),
  [
    { type: "RemoveComponent", entity_id: E, type_id: "editor.LogicBinding" },
    {
      type: "AddComponent",
      entity_id: E,
      type_id: "editor.LogicBinding",
      values: { custom: true, asset_id: "next-graph", version: 1 },
    },
  ],
  "incomplete component: one remove+add pair preserving unrelated keys",
);

eq(
  buildLogicBindingCommands(E, "next-graph", null),
  [
    {
      type: "AddComponent",
      entity_id: E,
      type_id: "editor.LogicBinding",
      values: { asset_id: "next-graph", version: 1 },
    },
  ],
  "absent component: one add with integer version 1",
);

// ── Verifier: set outcome ─────────────────────────────────────────
const snapWith = (values: Array<Record<string, unknown>>): DispatchResult => ({
  snapshot: {
    entities: [
      {
        id: E,
        components: values.map((v) => ({
          type_id: "editor.LogicBinding",
          values: v,
        })),
      },
    ],
  } as DispatchResult["snapshot"],
});

verifyLogicBindingOutcome(
  snapWith([{ asset_id: "next-graph", version: 1 }]),
  E,
  "next-graph",
);
ok(true, "set: verified snapshot passes");

throwsWith(
  () =>
    verifyLogicBindingOutcome({ error: "BatchFailed: boom" }, E, "next-graph"),
  "BatchFailed: boom",
  "set: error result rethrows its cause verbatim",
);

throwsWith(
  () => verifyLogicBindingOutcome({}, E, "next-graph"),
  "returned no document snapshot",
  "set: no-error without snapshot is not success",
);

throwsWith(
  () =>
    verifyLogicBindingOutcome(
      snapWith([{ asset_id: "prev-graph", version: 3 }]),
      E,
      "next-graph",
    ),
  "does not carry the requested values",
  "set: snapshot with stale values is not success",
);

throwsWith(
  () =>
    verifyLogicBindingOutcome(
      snapWith([
        { asset_id: "next-graph", version: 1 },
        { asset_id: "next-graph", version: 1 },
      ]),
      E,
      "next-graph",
    ),
  "exactly one",
  "set: duplicated binding in snapshot is not success",
);

// ── Verifier: removal outcome ─────────────────────────────────────
verifyLogicBindingRemovalOutcome(snapWith([]), E);
ok(true, "remove: empty snapshot passes");

throwsWith(
  () => verifyLogicBindingRemovalOutcome({ error: "nope" }, E),
  "nope",
  "remove: error result rethrows its cause verbatim",
);

throwsWith(
  () =>
    verifyLogicBindingRemovalOutcome(
      snapWith([{ asset_id: "next-graph", version: 1 }]),
      E,
    ),
  "still present",
  "remove: binding left in snapshot is not success",
);

console.log(
  `LOGIC-BINDING-COMMAND NODE PROOF: PASS (${assertions} assertions)`,
);
