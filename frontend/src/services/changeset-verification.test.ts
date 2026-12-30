/**
 * Headless node proof for applied-effect confirmation (TASK-786 AC2).
 * Bundled and run by the shared TASK-403 Node runner
 * (`node tools/pipeline-inventory/node-proofs.mjs`), same harness as
 * `toast-feedback.test.ts`.
 *
 * Why this layer: `useChangeWorkbench` cannot run headless, so the
 * exact pure rule it calls after an approval — confirm the previewed
 * effect in an independent snapshot — is proven here, and the
 * Playwright spec covers the visible journey (approve → receipt →
 * snapshot read). A success message without the independent read
 * must never confirm: every case below feeds the confirmation a
 * snapshot taken from a DIFFERENT state than the preview to prove
 * mismatches fail typed instead of passing on trust.
 *
 * Matrix:
 * - matching snapshot confirms (name + translation.x after-values)
 * - stale snapshot (pre-apply values) refuses naming the field
 * - missing entity / still-present removed entity refuse
 * - removed component still present refuses; absent confirms
 * - wrong JSON type (160 vs "160") refuses (strict equality)
 * - identity-only diff (no component_diffs) degrades honestly
 * - playground detail parsing: diff/scope/capability extracted,
 *   malformed details yield null instead of a guessed diff
 */

import {
  confirmAppliedEffect,
  diffDetailFromReportDetail,
} from "./changeset-verification";
import type { ChangeSetDiff } from "./EditorGateway";

let assertions = 0;

function check(condition: boolean, label: string): void {
  assertions += 1;
  if (!condition) throw new Error(`assertion failed: ${label}`);
  console.log(`ok ${assertions} - ${label}`);
}

const DIFF: ChangeSetDiff = {
  added_entities: [],
  removed_entities: [],
  modified_entities: ["hero"],
  added_instances: [],
  removed_instances: [],
  modified_instances: [],
  component_diffs: [
    {
      entity_id: "hero",
      component_type_id: "",
      kind: "modified",
      fields: [{ path: "name", before: "Hero", after: "HeroMoved" }],
    },
    {
      entity_id: "hero",
      component_type_id: "editor.Transform2D",
      kind: "modified",
      fields: [
        { path: "translation.x", before: 100, after: 160 },
        { path: "translation.y", before: 200, after: 200 },
      ],
    },
  ],
};

function snapshotWith(name: string, x: unknown, extra: unknown[] = []) {
  return {
    entities: [
      {
        id: "hero",
        name,
        components: [
          {
            type_id: "editor.Transform2D",
            values: { translation: { x, y: 200 } },
          },
          ...extra,
        ],
      },
    ],
  };
}

// matching snapshot confirms
{
  const r = confirmAppliedEffect(DIFF, snapshotWith("HeroMoved", 160));
  check(r.confirmed, `matching snapshot confirms (${r.detail})`);
  check(r.checkedFields === 3, "three fields checked");
}

// stale (pre-apply) snapshot refuses, naming the first field
{
  const r = confirmAppliedEffect(DIFF, snapshotWith("Hero", 100));
  check(!r.confirmed, "stale snapshot does not confirm");
  check(r.detail.includes("name"), `refusal names the field (${r.detail})`);
}

// name right but field value stale refuses on the component field
{
  const r = confirmAppliedEffect(DIFF, snapshotWith("HeroMoved", 100));
  check(!r.confirmed, "stale component value does not confirm");
  check(
    r.detail.includes("translation.x"),
    `refusal names translation.x (${r.detail})`,
  );
}

// strict JSON equality: string "160" is not number 160
{
  const r = confirmAppliedEffect(DIFF, snapshotWith("HeroMoved", "160"));
  check(!r.confirmed, "stringified number does not confirm");
}

// missing entity refuses
{
  const r = confirmAppliedEffect(DIFF, { entities: [] });
  check(!r.confirmed, "missing entity does not confirm");
}

// removed entity still present refuses; absent confirms
{
  const diff: ChangeSetDiff = {
    ...DIFF,
    modified_entities: [],
    removed_entities: ["gone"],
    component_diffs: [
      {
        entity_id: "gone",
        component_type_id: "",
        kind: "removed",
        fields: [{ path: "name", before: "Gone", after: null }],
      },
    ],
  };
  const present = confirmAppliedEffect(diff, {
    entities: [{ id: "gone", name: "Gone", components: [] }],
  });
  check(!present.confirmed, "still-present removed entity refuses");
  const absent = confirmAppliedEffect(diff, { entities: [] });
  check(absent.confirmed, "absent removed entity confirms");
}

// removed component still present refuses; absent confirms
{
  const diff: ChangeSetDiff = {
    ...DIFF,
    component_diffs: [
      {
        entity_id: "hero",
        component_type_id: "editor.Name",
        kind: "removed",
        fields: [{ path: "name", before: "Hero", after: null }],
      },
    ],
  };
  const present = confirmAppliedEffect(
    diff,
    snapshotWith("Hero", 100, [
      { type_id: "editor.Name", values: { name: "Hero" } },
    ]),
  );
  check(!present.confirmed, "still-present removed component refuses");
  const absent = confirmAppliedEffect(diff, snapshotWith("Hero", 100));
  check(absent.confirmed, "absent removed component confirms");
}

// identity-only diff degrades to identity checks, honestly labelled
{
  const diff: ChangeSetDiff = {
    added_entities: ["fresh"],
    removed_entities: [],
    modified_entities: [],
    added_instances: [],
    removed_instances: [],
    modified_instances: [],
  };
  const ok = confirmAppliedEffect(diff, {
    entities: [{ id: "fresh", name: "F", components: [] }],
  });
  check(ok.confirmed, "identity diff confirms present entity");
  check(
    ok.detail.includes("no per-component breakdown"),
    "identity degrade is declared in the detail",
  );
  const missing = confirmAppliedEffect(diff, { entities: [] });
  check(!missing.confirmed, "identity diff refuses missing entity");
}

// playground detail parsing
{
  const parsed = diffDetailFromReportDetail({
    change_id: "cs1",
    base_revision: "aaa",
    preview_revision: "bbb",
    op_count: 2,
    capability: "change_set.preview",
    scope: {
      surfaces: ["scene"],
      entity_ids: ["hero"],
      instance_ids: [],
      component_type_ids: ["editor.Transform2D"],
    },
    diff: {
      added_entities: [],
      removed_entities: [],
      modified_entities: ["hero"],
      added_instances: [],
      removed_instances: [],
      modified_instances: [],
      component_diffs: [
        {
          entity_id: "hero",
          component_type_id: "editor.Transform2D",
          kind: "modified",
          fields: [{ path: "translation.x", before: 100, after: 160 }],
        },
        { entity_id: 42, component_type_id: "x", kind: "modified", fields: [] },
      ],
    },
  });
  check(parsed !== null, "playground detail parses");
  check(parsed!.capability === "change_set.preview", "capability extracted");
  check(
    parsed!.scope?.entity_ids.join() === "hero",
    "scope entity ids extracted",
  );
  check(
    parsed!.diff.component_diffs?.length === 1,
    "malformed component diff dropped, valid kept",
  );
  const empty = diffDetailFromReportDetail({ nope: true });
  check(empty === null, "detail without diff yields null");
  const nul = diffDetailFromReportDetail(null);
  check(nul === null, "null detail yields null");
}

console.log(`CHANGESET-VERIFICATION PASS (${assertions} assertions)`);
