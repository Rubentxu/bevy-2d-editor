/**
 * TASK-31 — Inspector de overrides con quick fixes y multi-edit seguro.
 *
 * Real evidence (Playwright, WASM backend):
 * - AC1: a conflicting override (kind mismatch: number patch on a string
 *   asset field) shows origin + effective value next to the field and in
 *   the Overrides issues list, with a Revert quick fix; reverting offers
 *   Undo through the scene OperationLog, which restores the patch.
 * - AC2: two entities with divergent Vec2 translation.x but equal
 *   translation.y show mixed on the x axis only; committing x dispatches
 *   exactly one SetComponentFieldOnMultiple for "translation.x" and the
 *   commit is reversible with a single Undo.
 * - AC3: navigating from the Validation Center focuses the affected
 *   inspector field in the already-mounted panel (same DOM node, no
 *   second inspector rebuild).
 */
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

async function gotoReady(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1&skip-onboarding=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page);
}

async function loadScene(page: Page, sceneJson: object): Promise<void> {
  await page.evaluate(
    (json: string) => (window as any).__editorTest__.load_scene_json(json),
    JSON.stringify(sceneJson),
  );
  // The welcome overlay can remain in the DOM and intercepts pointer
  // events even with ?skip-welcome=1; remove it (validation inbox pattern).
  await page.evaluate(() => {
    document
      .querySelector('[data-testid="welcome-overlay"]')
      ?.remove();
  });
  await page.waitForTimeout(300);
}

function twoEntityScene() {
  return {
    version: "0.1",
    scene_id: "task31-multi",
    name: "Task31 Multi",
    entities: [
      {
        id: "t31-a",
        name: "Alpha",
        parent: null,
        components: [
          {
            type_id: "Transform2D",
            values: {
              translation: { x: 10, y: 5 },
              rotation: 0,
              scale: 1,
            },
          },
        ],
      },
      {
        id: "t31-b",
        name: "Bravo",
        parent: null,
        components: [
          {
            type_id: "Transform2D",
            values: {
              translation: { x: 20, y: 5 },
              rotation: 0,
              scale: 1,
            },
          },
        ],
      },
    ],
  };
}

async function selectBoth(page: Page): Promise<void> {
  await expect(
    page.locator("[data-testid='hierarchy-entity-t31-a']"),
  ).toBeVisible({ timeout: 10_000 });
  // Plain click first (deterministic single-select), then Ctrl+click adds
  // the second entity. Ctrl+click alone would toggle OFF entities that
  // are still selected after an Undo (which only clears the primary id).
  await page.locator("[data-testid='hierarchy-entity-t31-a']").click();
  await page.locator("[data-testid='hierarchy-entity-t31-b']").click({
    modifiers: ["ControlOrMeta"],
  });
  await expect(page.locator('[data-testid="inspector-multi"]')).toBeVisible();
}

/** Normalize get_scene_instances (Record or array shape) to a Record. */
async function getInstances(page: Page): Promise<Record<string, any>> {
  const raw = await page.evaluate(() => (window as any).__editorTest__.get_scene_instances());
  const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
  if (Array.isArray(parsed)) {
    const out: Record<string, any> = {};
    for (const inst of parsed) out[inst.instance_id] = inst;
    return out;
  }
  return parsed ?? {};
}

test.describe("TASK-31 Inspector overrides + multi-edit", { tag: ["@domain"] }, () => {
  test("AC2: Vec2 multi-edit distinguishes mixed per axis; single reversible commit", async ({
    page,
  }) => {
    await gotoReady(page);
    await loadScene(page, twoEntityScene());
    await selectBoth(page);

    const row = page.locator(
      '[data-testid="inspector-multi"] [data-testid="field-row-translation"]',
    );
    await expect(row).toHaveAttribute("data-field-state", "mixed");
    await expect(row).toHaveAttribute("data-mixed-axes", "x");

    const xInput = page.locator(
      '[data-testid="inspector-multi"] [data-testid="multi-field-translation-x"]',
    );
    const yInput = page.locator(
      '[data-testid="inspector-multi"] [data-testid="multi-field-translation-y"]',
    );
    await expect(xInput).toBeVisible();
    await expect(xInput).toHaveAttribute("data-axis-state", "mixed");
    await expect(xInput).toHaveAttribute("placeholder", "Mixed");
    await expect(yInput).toHaveAttribute("data-axis-state", "homogeneous");
    await expect(yInput).toHaveValue("5");

    // Capture dispatched commands to prove a single multi-edit commit.
    const dispatched: string[] = [];
    await page.exposeFunction("__t31Capture", (payload: string) => {
      dispatched.push(payload);
    });
    await page.evaluate(() => {
      const original = (window as any).__editorTest__.dispatch_command;
      (window as any).__editorTest__.dispatch_command = (payload: string) => {
        (window as any).__t31Capture(payload);
        return original.call(window, payload);
      };
    });

    await xInput.fill("99");
    await xInput.blur();
    await page.waitForTimeout(400);

    const matches = dispatched
      .map((raw) => {
        try {
          return JSON.parse(raw);
        } catch {
          return null;
        }
      })
      .filter((obj) => obj?.command?.type === "SetComponentFieldOnMultiple");
    expect(matches.length).toBe(1);
    expect(matches[0].command.entity_ids).toEqual(
      expect.arrayContaining(["t31-a", "t31-b"]),
    );
    expect(matches[0].command.type_id).toBe("Transform2D");
    expect(matches[0].command.field_path).toBe("translation.x");
    expect(matches[0].command.value).toBe(99);

    // After commit both entities share x=99: homogeneous editor shows it.
    const homogeneousX = page.locator(
      '[data-testid="inspector-multi"] [data-testid="field-translation-x"]',
    );
    await expect(homogeneousX).toBeVisible();
    await expect(homogeneousX).toHaveValue("99");

    // Single Undo must revert the whole multi-edit (mixed x returns).
    // Call the scene undo binding directly (same one handleUndo uses);
    // the 500 ms scene poll then refreshes the inspector. (Ctrl+Z is
    // gated on a polled can_undo flag and the Edit menu item proved
    // unreliable in this harness — both pre-existing app behaviors.)
    await page.evaluate(() => (window as any).__editorTest__.undo());
    await page.waitForTimeout(1_500);
    await selectBoth(page);
    const rowAfterUndo = page.locator(
      '[data-testid="inspector-multi"] [data-testid="field-row-translation"]',
    );
    await expect(rowAfterUndo).toHaveAttribute("data-mixed-axes", "x");
  });

  test("AC1: conflicting override shows origin/effective + Revert with Undo", async ({
    page,
  }) => {
    await gotoReady(page);
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.upsert_override_wasm === "function" &&
        typeof (window as any).__editorTest__.revert_override_wasm === "function",
      { timeout: WASM_LOAD_TIMEOUT },
    );

    // Create + save the source asset (string asset field "player.png").
    // create_scene_asset returns the catalog entry JSON.
    const created = await page.evaluate(async () => {
      const raw = await (window as any).__editorTest__.create_scene_asset(
        "Task31Conflict",
        "actor",
      );
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    const assetId = created.asset_id;
    const assetRef = created.logical_path;
    expect(assetId).toBeTruthy();
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.open_scene_asset(id),
      assetId,
    );
    // dispatch_asset_command parses a bare AssetCommand (serde tag
    // "type"), not a {command, metadata} envelope.
    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(
        JSON.stringify({
          type: "AddEntity",
          local_id: "root",
          name: "ConflictRoot",
          local_path: "/root",
          components: [],
        }),
      );
      (window as any).__editorTest__.dispatch_asset_command(
        JSON.stringify({
          type: "AddComponent",
          local_id: "root",
          type_id: "editor.Sprite2D",
          values: { asset: "player.png" },
        }),
      );
    });
    await page.evaluate(() => (window as any).__editorTest__.save_scene_asset());
    await page.evaluate(() => (window as any).__editorTest__.close_scene_asset());

    // Load a scene doc containing the placed instance + its materialized
    // child entity. NOTE (residual, pre-existing): the PlaceInstance
    // processor registers the instance but does not materialize child
    // entities into doc.entities, so the child row is seeded here in
    // the exact shape a projected doc would carry. The override patch
    // (number 42 on the string field) is kind-mismatched, so
    // override_field_status re-classifies it as "conflict" and
    // validateOverrides reports type_conflict against the real asset.
    const instanceId = "inst_task31a";
    const stableChildId = "inst_task31a_root";
    await loadScene(page, {
      version: "0.1",
      scene_id: "task31-ac1",
      name: "Task31 AC1",
      entities: [
        {
          id: stableChildId,
          name: "ConflictRoot",
          parent: null,
          components: [
            { type_id: "editor.Sprite2D", values: { asset: 42 } },
          ],
        },
      ],
      instances: {
        [instanceId]: {
          instance_id: instanceId,
          asset_ref: assetRef,
          asset_version_seen: 1,
          id_map: { root: stableChildId },
          instance_components: [],
          component_overrides: [
            {
              target_local_id: "root",
              component_type_id: "editor.Sprite2D",
              field_path: ["asset"],
              value: 42,
              // Stored status as resync would have classified it
              // (field_override_index echoes the stored status).
              status: "conflict",
            },
          ],
          orphaned_component_overrides: [],
        },
      },
    });

    const childRow = page.locator(
      `[data-testid="hierarchy-entity-${stableChildId}"]`,
    );
    await expect(childRow.first()).toBeVisible({ timeout: 15_000 });
    await childRow.first().click();

    const indicator = page.locator('[data-testid="override-indicator-asset"]');
    // Attached (the dot span has no layout box without the global theme
    // CSS); the conflict status is asserted via its title.
    await expect(indicator).toBeAttached({ timeout: 15_000 });
    await expect(indicator).toHaveAttribute("title", /conflict/);

    // Origin (asset ref + asset value) and effective value next to field.
    // Effective = resolved value: the conflicting patch is unresolved by
    // effectiveValues, so the asset value wins ("player.png"); the patch
    // value 42 is shown in the issue row below.
    const detail = page.locator('[data-testid="override-detail-asset"]');
    await expect(detail).toBeVisible();
    await expect(detail).toContainText("player.png");

    // Overrides zone: expand, issue row shows origin/effective/Revert.
    await page
      .locator(
        '[data-testid="inspector-section-overrides"] .inspector-section-header',
      )
      .click();
    const issue = page.locator('[data-testid="override-issue-0"]');
    await expect(issue).toBeVisible();
    await expect(issue).toContainText("type_conflict");
    await expect(
      page.locator('[data-testid="override-issue-origin-0"]'),
    ).toContainText("Origin:");
    await expect(
      page.locator('[data-testid="override-issue-effective-0"]'),
    ).toContainText("42");

    // Per-field Revert quick fix.
    await page.locator('[data-testid="revert-override-asset"]').click();
    await expect(
      page.locator('[data-testid="override-reverted-banner"]'),
    ).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="override-reverted-banner"]'),
    ).toContainText("editor.Sprite2D.asset");

    // serde skip_serializing_if omits empty override arrays entirely.
    const afterRevert = await getInstances(page);
    expect(afterRevert[instanceId].component_overrides ?? []).toHaveLength(0);

    // Undo restores the reverted override (scene OperationLog inverse).
    await page.locator('[data-testid="override-revert-undo"]').click();
    await expect(async () => {
      const afterUndo = await getInstances(page);
      expect((afterUndo[instanceId].component_overrides ?? []).length).toBe(1);
    }).toPass({ timeout: 15_000 });

    // TASK-699 (R26 b08): re-revert, then interleave another scene
    // operation before clicking Undo. The bound Undo must refuse
    // with an explicit conflict (raw log-top undo would consume the
    // interleaved CreateEntity instead of the revert): the banner
    // stays, the override stays reverted, and the interleaved
    // entity survives untouched.
    await page.locator('[data-testid="revert-override-asset"]').click();
    await expect(
      page.locator('[data-testid="override-reverted-banner"]'),
    ).toBeVisible({ timeout: 10_000 });
    await expect(async () => {
      const afterReRevert = await getInstances(page);
      expect(
        afterReRevert[instanceId].component_overrides ?? [],
      ).toHaveLength(0);
    }).toPass({ timeout: 15_000 });

    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_command(
        JSON.stringify({
          command: {
            type: "CreateEntity",
            id: "task699-interleaved",
            name: "Interleaved",
            components: [
              { type_id: "editor.Name", values: { name: "Interleaved" } },
            ],
          },
          metadata: { authorship: "test", timestamp: 0 },
        }),
      );
    });

    await page.locator('[data-testid="override-revert-undo"]').click();
    await expect(page.locator('[data-testid="toast-error"]')).toContainText(
      "Undo revert failed",
      { timeout: 10_000 },
    );
    await expect(page.locator('[data-testid="toast-error"]')).toContainText(
      "interleaved",
    );
    // Banner not cleared: no success was confirmed for the refused undo.
    await expect(
      page.locator('[data-testid="override-reverted-banner"]'),
    ).toBeVisible();
    // The revert is still in effect and the interleaved op was NOT undone.
    const afterRefusal = await getInstances(page);
    expect(afterRefusal[instanceId].component_overrides ?? []).toHaveLength(
      0,
    );
    const entityIds = await page.evaluate(() => {
      const raw = (window as any).__editorTest__.get_scene_snapshot();
      const snap = typeof raw === "string" ? JSON.parse(raw) : raw;
      return (snap?.entities ?? []).map((e: any) => e.id);
    });
    expect(entityIds).toContain("task699-interleaved");
  });

  test("AC3: validation navigation focuses affected field without rebuilding inspector", async ({
    page,
  }) => {
    await gotoReady(page);
    await loadScene(page, {
      version: "0.1",
      scene_id: "task31-nav",
      name: "Task31 Nav",
      entities: [
        {
          id: "t31-nav-1",
          name: "NavTarget",
          parent: null,
          components: [
            {
              type_id: "Transform2D",
              values: {
                translation: { x: 1, y: 2 },
                rotation: 0,
                scale: 1,
              },
            },
          ],
        },
      ],
    });
    await page.locator("[data-testid='hierarchy-entity-t31-nav-1']").click();
    await expect(
      page.locator('[data-testid="field-row-translation"]'),
    ).toBeVisible();

    // Remember the mounted inspector DOM node identity.
    await page.evaluate(() => {
      (window as any).__t31Panel = document.querySelector(
        '[data-testid="inspector-panel"]',
      );
    });

    // Open the Validation Center via the Tools menu.
    await page.evaluate(() => {
      document
        .querySelector('[data-testid="welcome-overlay"]')
        ?.remove();
    });
    const toolsTrigger = page.locator('button.menu-trigger:has-text("Tools")');
    const toolsDropdown = page.locator(
      '[data-testid="menu-dropdown"][aria-label="Tools menu"]',
    );
    await expect(toolsTrigger).toBeVisible({ timeout: 30_000 });
    await expect
      .poll(
        async () => {
          if (await toolsDropdown.isVisible()) return true;
          await expect(toolsTrigger).toBeVisible();
          await toolsTrigger
            .click({ timeout: 5_000 })
            .catch(() => undefined);
          return toolsDropdown.isVisible();
        },
        { timeout: 30_000 },
      )
      .toBe(true);
    const validationItem = toolsDropdown.locator(
      'button[role="menuitem"]:has-text("Validation Center")',
    );
    await expect(validationItem).toBeVisible();
    await validationItem.click();
    await expect(page.locator('[data-testid="validation-center"]')).toBeVisible();

    // Seed AFTER the center's first fetch (the seed queue drains on each
    // fetch), then refresh so the seeded issue appears.
    await page.evaluate(() => {
      (window as any).__registerSchemaIssue({
        severity: "error",
        category: "schema",
        domain: "code",
        code: "task31_field_issue",
        message: "Translation X looks wrong",
        affected_entity_id: "t31-nav-1",
        affected_component_type_id: "Transform2D",
        affected_field_path: "translation.x",
      });
    });
    await page.locator('[data-testid="vc-refresh-btn"]').click();

    const issueRow = page
      .locator('[data-testid="vc-list"] [data-testid^="vc-issue-"]')
      .filter({ hasText: "task31_field_issue" });
    await expect(issueRow).toBeVisible({ timeout: 10_000 });
    await issueRow.click();
    await expect(page.locator('[data-testid="vc-detail-navigate"]')).toBeVisible();
    await page.locator('[data-testid="vc-detail-navigate"]').click();

    const fieldRow = page.locator('[data-testid="field-row-translation"]');
    await expect(fieldRow).toHaveAttribute("data-field-focused", "true", {
      timeout: 10_000,
    });
    const activeTestId = await page.evaluate(
      () =>
        (document.activeElement as HTMLElement | null)?.dataset?.testid ??
        "",
    );
    expect(activeTestId).toContain("translation");

    // Same inspector DOM node: navigation focused in place, not rebuilt.
    const samePanel = await page.evaluate(
      () =>
        (window as any).__t31Panel ===
        document.querySelector('[data-testid="inspector-panel"]'),
    );
    expect(samePanel).toBe(true);
  });
});
