/**
 * TASK-30 — hierarchy accessible by keyboard alone (H6.06).
 *
 * Characterization of the pre-TASK-30 panel (verified in source):
 * rows were plain <div>s with a roving tabIndex (TASK-36) but no
 * tree roles/aria, no expand/collapse, no panel-local F2, Escape
 * only inside the rename input, and mouse drag as the only
 * reparent path. Arrow/Home/End/Page moved focus+selection.
 *
 * Pattern implemented (APG treeview, flat variant): the scrolling
 * zone is role=tree; every row is a treeitem with aria-level,
 * aria-selected, aria-expanded (parents only) and
 * aria-setsize/aria-posinset computed over the visible sibling
 * set. Flat DOM is required by TASK-36 windowing (unmounted rows
 * cannot carry state), so hierarchy is conveyed by aria-level
 * rather than nested groups. Alongside the pre-existing roving
 * tabIndex this keeps exactly one tab stop in the list.
 *
 * Keyboard map (zone handler, inert while typing in inputs):
 *  ArrowDown/Up, Home/End, PageDown/Up — move (focus+selection)
 *  ArrowRight — expand collapsed parent, else first child
 *  ArrowLeft  — collapse expanded parent, else parent row
 *  F2 — rename focused row; Enter commits; Escape cancels
 *  Space — grab focused row / drop on focused row (reparent)
 *  Shift+Space — drop grabbed row at the scene root
 *  Escape — cancel grab, else clear search
 *
 * AC3 seam proof: keyboard drops emit through the same onReparent
 * prop as mouse drag (recorded in __task30.reparentLog) and the
 * fake parent applies/rejects exactly like the production
 * SceneApi path (TASK-16 spec proves the envelope, the error
 * toast and undo-restore against the real backend). The drag
 * equivalence test below pins keyboard intent === drag intent.
 *
 * Harness-based (TASK-36 pattern): no WASM, isolated port config
 * tests/task30.playwright.config.ts. No row .click() anywhere —
 * keyboard only (locator.focus() + page.keyboard).
 *
 * Run:
 *   ./node_modules/.bin/playwright test \
 *     --config=tests/task30.playwright.config.ts
 */
import { test, expect, type Page } from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";

const HARNESS = "/tests/task30-harness.html";

async function gotoHarness(page: Page): Promise<void> {
  await page.goto(HARNESS);
  await expect(page.locator('[data-testid="hierarchy-panel"]')).toBeVisible();
  await expect(
    page.locator('[data-testid="hierarchy-entity-root-a"]'),
  ).toBeVisible();
}

function row(page: Page, id: string) {
  return page.locator(`[data-testid="hierarchy-entity-${id}"]`);
}

async function focusRow(page: Page, id: string): Promise<void> {
  await row(page, id).focus();
  await expect(row(page, id)).toBeFocused();
}

async function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(() =>
    document.activeElement?.getAttribute("data-testid"),
  );
}

async function expectFocused(page: Page, id: string): Promise<void> {
  await expect.poll(() => activeTestId(page)).toBe(`hierarchy-entity-${id}`);
}

test.describe("TASK-30 hierarchy keyboard a11y", { tag: ["@domain"] }, () => {
  test("AC1: tree semantics — roles, aria-level/selected/expanded/setsize, one tab stop", async ({
    page,
  }) => {
    await gotoHarness(page);

    const zone = page.locator(".hierarchy-root-zone");
    await expect(zone).toHaveAttribute("role", "tree");
    await expect(zone).toHaveAttribute("aria-label", "Hierarchy");

    // Root rows: level 1, posinset among 3 root siblings.
    await expect(row(page, "root-a")).toHaveAttribute("role", "treeitem");
    await expect(row(page, "root-a")).toHaveAttribute("aria-level", "1");
    await expect(row(page, "root-a")).toHaveAttribute("aria-setsize", "3");
    await expect(row(page, "root-a")).toHaveAttribute("aria-posinset", "1");
    await expect(row(page, "root-a")).toHaveAttribute("aria-expanded", "true");
    await expect(row(page, "root-c")).toHaveAttribute("aria-posinset", "3");
    // Leaf root: no aria-expanded.
    await expect(row(page, "root-c")).not.toHaveAttribute("aria-expanded");

    // Child / grandchild levels and sibling positions.
    await expect(row(page, "a-child1")).toHaveAttribute("aria-level", "2");
    await expect(row(page, "a-child1")).toHaveAttribute("aria-setsize", "2");
    await expect(row(page, "a-child1")).toHaveAttribute("aria-posinset", "1");
    await expect(row(page, "a-child2")).toHaveAttribute("aria-posinset", "2");
    await expect(row(page, "a-grand")).toHaveAttribute("aria-level", "3");
    await expect(row(page, "a-grand")).toHaveAttribute("aria-setsize", "1");
    await expect(row(page, "a-grand")).not.toHaveAttribute("aria-expanded");

    // Selection is exposed and follows the roving focus.
    await expect(row(page, "root-a")).toHaveAttribute("aria-selected", "false");
    await focusRow(page, "a-child1");
    await page.keyboard.press("ArrowDown");
    await expectFocused(page, "a-grand");
    await expect(row(page, "a-grand")).toHaveAttribute("aria-selected", "true");
    await expect(row(page, "a-child1")).toHaveAttribute(
      "aria-selected",
      "false",
    );

    // Exactly one tab stop among rows (roving tabindex, TASK-36).
    const tabStops = await page.evaluate(
      () =>
        Array.from(
          document.querySelectorAll('[data-testid^="hierarchy-entity-"]'),
        ).filter((el) => (el as HTMLElement).tabIndex === 0).length,
    );
    expect(tabStops).toBe(1);
  });

  test("AC1: axe reports no critical/serious violations in the panel", async ({
    page,
  }) => {
    await gotoHarness(page);
    await focusRow(page, "root-a");
    // color-contrast is excluded deliberately: the dim .id text
    // color is pre-existing token debt owned by TASK-32 (styles.css
    // is out of this task's whitelist). Every other WCAG rule —
    // including the aria-required-children/aria-valid-attr family
    // this task is about — must stay at zero critical/serious.
    const results = await new AxeBuilder({ page })
      .include('[data-testid="hierarchy-panel"]')
      .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"])
      .disableRules(["color-contrast"])
      .analyze();
    const critical = results.violations.filter(
      (v) => v.impact === "critical" || v.impact === "serious",
    );
    if (critical.length > 0) {
      // eslint-disable-next-line no-console
      console.error(
        "axe critical/serious violations:\n" +
          critical
            .map(
              (v) =>
                `  - [${v.impact}] ${v.id} (${v.nodes.length} nodes): ${v.help}`,
            )
            .join("\n"),
      );
    }
    expect(critical).toEqual([]);
  });

  test("AC2: arrows/Home/End move focus and selection together", async ({
    page,
  }) => {
    await gotoHarness(page);
    await focusRow(page, "root-a");

    await page.keyboard.press("ArrowDown");
    await expectFocused(page, "a-child1");
    await page.keyboard.press("ArrowDown");
    await expectFocused(page, "a-grand");
    await page.keyboard.press("ArrowUp");
    await expectFocused(page, "a-child1");

    await page.keyboard.press("End");
    await expectFocused(page, "root-c");
    await expect(row(page, "root-c")).toHaveAttribute("aria-selected", "true");

    await page.keyboard.press("Home");
    await expectFocused(page, "root-a");
    await expect(row(page, "root-a")).toHaveAttribute("aria-selected", "true");

    // Clamped at both ends.
    await page.keyboard.press("ArrowUp");
    await expectFocused(page, "root-a");
  });

  test("AC2: ArrowRight expands / descends, ArrowLeft collapses / ascends", async ({
    page,
  }) => {
    await gotoHarness(page);
    await focusRow(page, "root-a");

    // Collapse: children hidden, aria-expanded=false, focus stays.
    await page.keyboard.press("ArrowLeft");
    await expect(row(page, "root-a")).toHaveAttribute("aria-expanded", "false");
    await expect(row(page, "a-child1")).toHaveCount(0);
    await expectFocused(page, "root-a");

    // Expand again.
    await page.keyboard.press("ArrowRight");
    await expect(row(page, "root-a")).toHaveAttribute("aria-expanded", "true");
    await expect(row(page, "a-child1")).toBeVisible();
    await expectFocused(page, "root-a");

    // ArrowRight on an expanded parent moves to its first child.
    await page.keyboard.press("ArrowRight");
    await expectFocused(page, "a-child1");

    // ArrowLeft on an expanded parent collapses it (APG); a second
    // ArrowLeft on the now-collapsed row ascends to its parent.
    await page.keyboard.press("ArrowLeft");
    await expect(row(page, "a-child1")).toHaveAttribute(
      "aria-expanded",
      "false",
    );
    await expect(row(page, "a-grand")).toHaveCount(0);
    await page.keyboard.press("ArrowLeft");
    await expectFocused(page, "root-a");

    // ArrowLeft on a leaf root is a no-op (stays clamped).
    await page.keyboard.press("End");
    await page.keyboard.press("ArrowLeft");
    await expectFocused(page, "root-c");
  });

  test("AC2: F2 rename commits with Enter (spaces typed literally), focus returns to row", async ({
    page,
  }) => {
    await gotoHarness(page);
    await focusRow(page, "a-child1");

    await page.keyboard.press("F2");
    const input = page.locator('[data-testid="hierarchy-rename-input"]');
    await expect(input).toBeVisible();
    await expect(input).toBeFocused();

    // Typing Space inside the rename input must NOT grab/navigate.
    await page.keyboard.press("Control+A");
    await page.keyboard.type("Renamed Child");
    await expect(
      page.locator('[data-testid="hierarchy-grab-status"]'),
    ).toHaveCount(0);
    await page.keyboard.press("Enter");

    await expect
      .poll(() => page.evaluate(() => (window as any).__task30.renameLog))
      .toEqual([["a-child1", "Renamed Child"]]);
    await expect(row(page, "a-child1")).toContainText("Renamed Child");
    await expectFocused(page, "a-child1");
  });

  test("AC2: Escape in rename cancels and returns focus to the row", async ({
    page,
  }) => {
    await gotoHarness(page);
    await focusRow(page, "a-child2");
    await page.keyboard.press("F2");
    const input = page.locator('[data-testid="hierarchy-rename-input"]');
    await expect(input).toBeVisible();
    await page.keyboard.press("Control+A");
    await page.keyboard.type("Discarded Name");
    await page.keyboard.press("Escape");

    await expect(input).toHaveCount(0);
    await expect(row(page, "a-child2")).toContainText("Alpha Second");
    await expect
      .poll(() => page.evaluate(() => (window as any).__task30.renameLog))
      .toEqual([]);
    await expectFocused(page, "a-child2");
  });

  test("AC2: typing in search does not navigate/grab; Escape clears search", async ({
    page,
  }) => {
    await gotoHarness(page);
    await focusRow(page, "root-a");
    const selectsBefore = await page.evaluate(
      () => (window as any).__task30.selectLog.length,
    );

    const search = page.locator('[data-testid="hierarchy-search"]');
    await search.focus();
    await page.keyboard.type("Needle");
    await expect(row(page, "a-grand")).toBeVisible();
    await expect(row(page, "root-a")).toBeVisible(); // ancestor kept
    await expect(row(page, "root-b")).toHaveCount(0);

    // Space and arrows while typing affect the query, not the tree.
    await page.keyboard.press("Space");
    await page.keyboard.press("ArrowDown");
    await expect(
      page.locator('[data-testid="hierarchy-grab-status"]'),
    ).toHaveCount(0);
    const selectsAfter = await page.evaluate(
      () => (window as any).__task30.selectLog.length,
    );
    expect(selectsAfter).toBe(selectsBefore);

    await page.keyboard.press("Escape");
    await expect(search).toHaveValue("");
    await expect(row(page, "root-b")).toBeVisible();
    await expect(row(page, "root-c")).toBeVisible();
  });

  test("AC2+AC3: Space grab/drop reparents onto the focused row (same intent as drag)", async ({
    page,
  }) => {
    await gotoHarness(page);
    await focusRow(page, "b-child");

    await page.keyboard.press("Space");
    await expect(row(page, "b-child")).toHaveClass(/keyboard-grabbed/);
    await expect(
      page.locator('[data-testid="hierarchy-grab-status"]'),
    ).toContainText("Beta Child");

    await page.keyboard.press("ArrowDown"); // → root-c
    await expectFocused(page, "root-c");
    await page.keyboard.press("Space");

    await expect
      .poll(() => page.evaluate(() => (window as any).__task30.reparentLog))
      .toEqual([["b-child", "root-c"]]);
    await expect(row(page, "b-child")).toHaveAttribute("aria-level", "2");
    await expect(row(page, "b-child")).not.toHaveClass(/keyboard-grabbed/);
    await expect(
      page.locator('[data-testid="hierarchy-grab-status"]'),
    ).toHaveCount(0);
  });

  test("AC2: Shift+Space drops the grabbed row at the scene root", async ({
    page,
  }) => {
    await gotoHarness(page);
    await focusRow(page, "a-child1");
    await page.keyboard.press("Space");
    await page.keyboard.press("Shift+Space");

    await expect
      .poll(() => page.evaluate(() => (window as any).__task30.reparentLog))
      .toEqual([["a-child1", null]]);
    await expect(row(page, "a-child1")).toHaveAttribute("aria-level", "1");
  });

  test("AC2: Escape cancels a grab without emitting an intent", async ({
    page,
  }) => {
    await gotoHarness(page);
    await focusRow(page, "a-child2");
    await page.keyboard.press("Space");
    await expect(row(page, "a-child2")).toHaveClass(/keyboard-grabbed/);
    await page.keyboard.press("Escape");
    await expect(row(page, "a-child2")).not.toHaveClass(/keyboard-grabbed/);
    await expect
      .poll(() => page.evaluate(() => (window as any).__task30.reparentLog))
      .toEqual([]);
  });

  test("AC2: keyboard drop onto a descendant surfaces the cycle seam error, tree unchanged", async ({
    page,
  }) => {
    await gotoHarness(page);
    await focusRow(page, "root-a");
    await page.keyboard.press("Space"); // grab root-a
    await page.keyboard.press("ArrowDown"); // a-child1
    await page.keyboard.press("ArrowDown"); // a-grand (descendant)
    await page.keyboard.press("Space"); // drop → cycle

    // Same intent drag would emit; the seam rejects it like drag.
    await expect
      .poll(() => page.evaluate(() => (window as any).__task30.reparentLog))
      .toEqual([["root-a", "a-grand"]]);
    await expect
      .poll(() => page.evaluate(() => (window as any).__task30.errors))
      .toEqual(["Reparent failed: WouldCreateCycle: root-a"]);
    await expect(row(page, "root-a")).toHaveAttribute("aria-level", "1");
    await expect(row(page, "a-grand")).toHaveAttribute("aria-level", "3");
  });

  test("AC3: drag drop emits the identical onReparent intent shape", async ({
    page,
  }) => {
    await gotoHarness(page);
    // Same sequence as entity-drag-drop.spec.ts / TASK-16 spec.
    await row(page, "a-child2").dispatchEvent("dragstart");
    await page.waitForFunction(
      () =>
        document
          .querySelector('[data-testid="hierarchy-entity-a-child2"]')
          ?.classList.contains("dragging"),
      undefined,
      { timeout: 5_000 },
    );
    await row(page, "root-c").dispatchEvent("dragover");
    await row(page, "root-c").dispatchEvent("drop");
    await row(page, "a-child2").dispatchEvent("dragend");

    await expect
      .poll(() => page.evaluate(() => (window as any).__task30.reparentLog))
      .toEqual([["a-child2", "root-c"]]);
  });

  test("AC2: after the focused row is deleted, focus lands on a neighbouring row", async ({
    page,
  }) => {
    await gotoHarness(page);
    await focusRow(page, "a-child1");
    await page.evaluate(() =>
      (window as any).__task30.removeEntity("a-child1"),
    );

    await expect(row(page, "a-child1")).toHaveCount(0);
    // Focus must not fall to <body>: the panel moves it to the row
    // that took the deleted row's place.
    await expect
      .poll(async () => {
        const id = await activeTestId(page);
        return id?.startsWith("hierarchy-entity-") ?? false;
      })
      .toBe(true);
    await expectFocused(page, "a-grand");
  });
});
