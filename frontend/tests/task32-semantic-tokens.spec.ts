/**
 * TASK-32 — semantic tokens on touched surfaces (Hierarchy + Inspector).
 *
 * Evidence harness (tests/task32-harness.tsx): the real HierarchyPanel,
 * InspectorPanel and ComponentCard against the real src/styles.css —
 * no WASM. The editor bridge is the window object, so the harness
 * stubs list_scene_assets / get_resync_reports / logic-graph reads.
 *
 * Per theme (dark = :root tokens, light = [data-theme="light"]):
 *  - screenshots of hierarchy, inspector and the standalone
 *    ComponentCard column -> tests/task32-evidence/
 *  - computed-style token probes: element's computed value must equal
 *    a probe element styled with the same var(--token), proving the
 *    declaration resolves through the token (not a literal)
 *  - WCAG contrast measured from computed colors (oklch or rgb):
 *    text pairs >= 4.5 (AA), dots/focus ring >= 3 (UI component).
 *    Measured values are logged; failures fail the test — nothing is
 *    rounded up or waived here.
 *  - static guard: no hex literal remains in any touched rule in
 *    src/styles.css or in HierarchyPanel.tsx, and every TASK-32
 *    token is defined for both themes in tokens.css.
 *
 * Residual (live-unverifiable here): .override-reverted-banner only
 * appears after a real revert through the WASM asset pipeline; its
 * rule is covered by the static guard, not a live computed probe.
 *
 * Run (default config, domain project):
 *   npx playwright test tests/task32-semantic-tokens.spec.ts \
 *     --project=domain
 */
import { test, expect, type Page, type Locator } from "@playwright/test";
import { readFileSync, mkdirSync } from "fs";
import { join } from "path";

const HARNESS = "/tests/task32-harness.html";
const EVIDENCE_DIR = join(process.cwd(), "tests/task32-evidence");

type RGBA = { r: number; g: number; b: number; a: number };

function parseColor(raw: string): RGBA {
  const s = raw.trim();
  const rgb = s.match(
    /rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)(?:\s*,\s*([\d.]+))?\s*\)/,
  );
  if (rgb) {
    return {
      r: Number(rgb[1]),
      g: Number(rgb[2]),
      b: Number(rgb[3]),
      a: rgb[4] === undefined ? 1 : Number(rgb[4]),
    };
  }
  const ok = s.match(
    /oklch\(\s*([\d.]+%?)\s+([\d.]+)\s+([\d.]+)(?:\s*\/\s*([\d.]+%?))?\s*\)/,
  );
  if (ok) {
    const L =
      ok[1].endsWith("%") ? Number(ok[1].slice(0, -1)) / 100 : Number(ok[1]);
    const C = Number(ok[2]);
    const H = (Number(ok[3]) * Math.PI) / 180;
    const a = C * Math.cos(H);
    const b = C * Math.sin(H);
    const l = L + 0.3963377774 * a + 0.2158037573 * b;
    const m = L - 0.1055613458 * a - 0.0638541728 * b;
    const shoe = L - 0.0894841775 * a - 1.2914855480 * b;
    const [ll, mm, ss] = [l ** 3, m ** 3, shoe ** 3];
    const lin = [
      4.0767416621 * ll - 3.3077115913 * mm + 0.2309699292 * ss,
      -1.2684380046 * ll + 2.6097574011 * mm - 0.3413193965 * ss,
      -0.0041960863 * ll - 0.7034186147 * mm + 1.7076147010 * ss,
    ];
    const to255 = (v: number) =>
      Math.max(
        0,
        Math.min(255, Math.round(255 * (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055))),
      );
    return {
      r: to255(lin[0]),
      g: to255(lin[1]),
      b: to255(lin[2]),
      a: ok[4] === undefined ? 1 : ok[4].endsWith("%") ? Number(ok[4].slice(0, -1)) / 100 : Number(ok[4]),
    };
  }
  throw new Error(`Unparseable computed color: ${raw}`);
}

function luminance({ r, g, b }: RGBA): number {
  const f = (v: number) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
}

function contrast(fgRaw: string, bgRaw: string): number {
  const fg = parseColor(fgRaw);
  const bg = parseColor(bgRaw);
  // Composite translucent fg over bg (all asserted pairs are opaque,
  // but keep the math honest if a computed value ever carries alpha).
  const comp: RGBA = {
    r: fg.r * fg.a + bg.r * (1 - fg.a),
    g: fg.g * fg.a + bg.g * (1 - fg.a),
    b: fg.b * fg.a + bg.b * (1 - fg.a),
    a: 1,
  };
  const l1 = luminance(comp);
  const l2 = luminance(bg);
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

function toKebab(prop: string): string {
  return prop.replace(/([A-Z])/g, "-$1").toLowerCase();
}

async function computed(
  page: Page,
  locator: Locator,
  prop: string,
): Promise<string> {
  const handle = await locator.elementHandle();
  if (!handle) throw new Error(`element not found for ${prop}`);
  return page.evaluate(
    ([el, p]) => getComputedStyle(el as Element).getPropertyValue(p),
    [handle, toKebab(prop)] as const,
  );
}

/** Assert element's computed `prop` equals a probe styled var(--token). */
async function expectToken(
  page: Page,
  locator: Locator,
  prop: string,
  token: string,
): Promise<string> {
  const handle = await locator.elementHandle();
  if (!handle) throw new Error(`element not found for ${token}`);
  const values = await page.evaluate(
    ([el, p, tok]) => {
      const actual = getComputedStyle(el as Element).getPropertyValue(p);
      const probe = document.createElement("div");
      probe.style.setProperty(p, `var(${tok})`);
      if (p === "outline-color") {
        probe.style.outlineStyle = "solid";
        probe.style.outlineWidth = "2px";
      }
      document.body.appendChild(probe);
      const expected = getComputedStyle(probe).getPropertyValue(p);
      probe.remove();
      return { actual, expected };
    },
    [handle, toKebab(prop), token] as const,
  );
  expect(
    values.actual.length,
    `${prop} computed value must be non-empty (probe guard)`,
  ).toBeGreaterThan(0);
  expect(
    values.actual,
    `${prop} should resolve through ${token}`,
  ).toBe(values.expected);
  return values.actual;
}

async function expectContrast(
  page: Page,
  fgLocator: Locator,
  fgProp: string,
  bgLocator: Locator,
  bgProp: string,
  min: number,
  label: string,
  log: string[],
): Promise<void> {
  const fg = await computed(page, fgLocator, fgProp);
  const bg = await computed(page, bgLocator, bgProp);
  const ratio = contrast(fg, bg);
  log.push(`${label}: ${ratio.toFixed(2)}:1 (${fg} on ${bg})`);
  expect(ratio, `${label} contrast`).toBeGreaterThanOrEqual(min);
}

async function gotoHarness(page: Page): Promise<void> {
  await page.goto(HARNESS);
  await expect(page.locator('[data-testid="hierarchy-panel"]')).toBeVisible();
  await expect(page.locator('[data-testid="inspector-panel"]')).toBeVisible();
  await expect(
    page.locator('[data-testid="component-editor.Sprite2D"]'),
  ).toBeVisible();
  // Expand the Overrides section so summary chips + resync banner mount.
  await page
    .locator('[data-testid="inspector-section-overrides"] .inspector-section-header')
    .click();
  await expect(
    page.locator('[data-testid="resync-warning-banner"]'),
  ).toBeVisible({ timeout: 10_000 });
}

async function setTheme(page: Page, theme: "dark" | "light"): Promise<void> {
  await page.evaluate(
    (t) => document.documentElement.setAttribute("data-theme", t),
    theme,
  );
}

test.describe("TASK-32 semantic tokens", { tag: ["@domain"] }, () => {
  test.beforeAll(() => {
    mkdirSync(EVIDENCE_DIR, { recursive: true });
  });

  test("static guard: touched rules carry no hex; tokens defined per theme", async () => {
    const css = readFileSync(
      join(process.cwd(), "src/styles.css"),
      "utf8",
    ).replace(/\/\*[\s\S]*?\*\//g, "");
    const touched = [
      ".add-entity-btn",
      ".panel-search",
      ".entity:hover",
      ".entity.selected",
      ".entity-type-icon",
      ".entity .id",
      ".entity.drag-over",
      ".hierarchy-root-zone.drag-over",
      ".entity.keyboard-grabbed",
      ".badge-instance",
      ".badge-logic",
      ".badge-override-active",
      ".badge-override-stale",
      ".badge-override-conflict",
      ".badge-override-orphaned",
      ".badge-warning",
      ".inspector-section",
      ".inspector-section-header:focus-visible",
      ".inspector-section-chevron",
      ".inspector-section-title",
      ".inspector-section-badge",
      ".entity-id-label",
      ".inspector input.entity-name",
      ".component-card",
      ".component-card .type-id",
      ".component-card .remove-btn",
      ".field-label",
      ".field input",
      ".add-component button.add-btn",
      ".add-component .dropdown",
      ".add-component .dropdown-item:hover",
      ".add-component-search",
      ".new-schema-btn",
      ".override-summary",
      ".override-count.active",
      ".override-count.stale",
      ".override-count.orphaned",
      ".resync-reports",
      ".override-issues-toggle",
      ".override-issue",
      ".override-issue-code",
      ".override-indicator",
      ".resync-warning-banner",
      ".override-reverted-banner",
      ".override-revert-undo-btn",
    ];
    const ruleRe = /([^{}]+)\{([^{}]*)\}/g;
    let m: RegExpExecArray | null;
    const found = new Set<string>();
    while ((m = ruleRe.exec(css)) !== null) {
      const selectors = m[1].split(",").map((s) => s.trim());
      for (const sel of selectors) {
        if (touched.includes(sel)) {
          found.add(sel);
          expect(m[2], `${sel} must not contain hex`).not.toMatch(
            /#[0-9a-fA-F]{3,8}\b/,
          );
        }
      }
    }
    for (const sel of touched) {
      expect(found.has(sel), `touched selector present: ${sel}`).toBe(true);
    }

    const tsx = readFileSync(
      join(process.cwd(), "src/components/HierarchyPanel.tsx"),
      "utf8",
    );
    expect(tsx, "HierarchyPanel.tsx must not contain hex").not.toMatch(
      /#[0-9a-fA-F]{3,8}\b/,
    );
    const inspector = readFileSync(
      join(process.cwd(), "src/components/InspectorPanel.tsx"),
      "utf8",
    );
    expect(inspector).not.toMatch(/#[0-9a-fA-F]{3,8}\b/);

    const tokens = readFileSync(
      join(process.cwd(), "src/styles/tokens.css"),
      "utf8",
    );
    const perTheme = [
      "--color-focus",
      "--color-focus-bg",
      "--color-surface-selected",
      "--color-warning-text",
      "--color-warning-bg",
      "--color-warning-border",
      "--color-error",
      "--color-error-text",
      "--color-error-bg",
      "--color-error-border",
      "--color-error-strong",
      "--color-success-text",
      "--color-success-bg",
      "--color-success-border",
      "--color-badge-instance-text",
      "--color-badge-instance-bg",
      "--color-badge-instance-border",
      "--color-badge-logic-text",
      "--color-badge-logic-bg",
      "--color-badge-logic-border",
    ];
    for (const tok of perTheme) {
      const count = tokens.split(`${tok}:`).length - 1;
      expect(count, `${tok} defined for both themes`).toBeGreaterThanOrEqual(2);
    }
    expect(tokens.split("--color-on-error:").length - 1).toBe(1);
  });

  for (const theme of ["dark", "light"] as const) {
    test(`${theme}: hierarchy+inspector states resolve via tokens, AA contrast, screenshots`, async ({
      page,
    }) => {
      const log: string[] = [];
      await page.setViewportSize({ width: 1600, height: 900 });
      await gotoHarness(page);
      await setTheme(page, theme);

      const hierarchy = page.locator('[data-testid="hierarchy-panel"]');
      const inspector = page.locator('[data-testid="inspector-panel"]');
      const card = page.locator('[data-testid="component-editor.Sprite2D"]');

      // ── Hierarchy: .id (TASK-30 debt), unselected + selected rows ──
      const plainRow = page.locator('[data-testid="hierarchy-entity-broken-1"]');
      await expectToken(page, plainRow.locator(".id"), "color", "--color-ink-muted");
      await expectContrast(page, plainRow.locator(".id"), "color", hierarchy, "backgroundColor", 4.5, ".entity .id unselected", log);

      const selectedRow = page.locator('[data-testid="hierarchy-entity-inst_t32_root"]');
      await expect(selectedRow).toHaveClass(/selected/);
      await expectToken(page, selectedRow, "backgroundColor", "--color-surface-selected");
      await expectToken(page, selectedRow.locator(".id"), "color", "--color-ink-muted");
      await expectContrast(page, selectedRow.locator(".id"), "color", selectedRow, "backgroundColor", 4.5, ".entity .id on selected", log);
      await expectContrast(page, selectedRow.locator(".name"), "color", selectedRow, "backgroundColor", 4.5, ".entity .name on selected", log);
      await expectToken(page, plainRow.locator(".entity-type-icon"), "color", "--color-ink-muted");

      // ── Hierarchy badges: bg/text/border tokens + AA text ──
      const badges: Array<[string, string, string, string]> = [
        ["instance-badge-inst_b1_root", "--color-badge-instance-bg", "--color-badge-instance-text", "--color-badge-instance-border"],
        ["logic-badge-logic-1", "--color-badge-logic-bg", "--color-badge-logic-text", "--color-badge-logic-border"],
        ["override-badge-inst_b1_root", "--color-success-bg", "--color-success-text", "--color-success-border"],
        ["override-badge-inst_b2_root", "--color-warning-bg", "--color-warning-text", "--color-warning-border"],
        ["override-badge-inst_b3_root", "--color-error-bg", "--color-error-text", "--color-error-border"],
        ["override-badge-inst_b4_root", "--color-surface-hi", "--color-ink-muted", "--color-border-hi"],
        ["warning-badge-broken-1", "--color-warning-bg", "--color-warning-text", "--color-warning-border"],
      ];
      for (const [testId, bgTok, fgTok, borderTok] of badges) {
        const badge = page.locator(`[data-testid="${testId}"]`);
        await expect(badge).toBeVisible();
        await expectToken(page, badge, "backgroundColor", bgTok);
        await expectToken(page, badge, "color", fgTok);
        await expectToken(page, badge, "borderTopColor", borderTok);
        await expectContrast(page, badge, "color", badge, "backgroundColor", 4.5, `badge ${testId}`, log);
      }

      // ── Hierarchy tree-warning banner (inline style) ──
      const treeWarning = page.locator('[data-testid="hierarchy-tree-warning"]');
      await expect(treeWarning).toBeVisible();
      await expectToken(page, treeWarning, "color", "--color-warning-text");
      await expectContrast(page, treeWarning, "color", hierarchy, "backgroundColor", 4.5, "tree-warning", log);

      // ── Add-entity button ──
      const addBtn = page.locator('[data-testid="add-entity-btn"]');
      await expectToken(page, addBtn, "backgroundColor", "--color-surface-selected");
      await expectToken(page, addBtn, "color", "--color-ink");
      await expectContrast(page, addBtn, "color", addBtn, "backgroundColor", 4.5, "add-entity-btn", log);

      // ── Hierarchy search focus ──
      const search = page.locator('[data-testid="hierarchy-search"]');
      await search.focus();
      await expectToken(page, search, "borderTopColor", "--color-focus");
      await expectToken(page, search, "backgroundColor", "--color-bg");
      await expectContrast(page, search, "borderTopColor", hierarchy, "backgroundColor", 3, "search focus ring vs surface", log);

      // ── Drag-over + keyboard-grabbed focus states ──
      await plainRow.dispatchEvent("dragstart");
      const dropTarget = page.locator('[data-testid="hierarchy-entity-plain-1"]');
      await dropTarget.dispatchEvent("dragover");
      await expect(dropTarget).toHaveClass(/drag-over/);
      await expectToken(page, dropTarget, "outlineColor", "--color-focus");
      await expectToken(page, dropTarget, "backgroundColor", "--color-focus-bg");
      await expectContrast(page, dropTarget.locator(".name"), "color", dropTarget, "backgroundColor", 4.5, "drag-over row text", log);
      await plainRow.dispatchEvent("dragend");

      await dropTarget.focus();
      await expect(dropTarget).toBeFocused();
      await page.keyboard.press("Space");
      await expect(dropTarget).toHaveClass(/keyboard-grabbed/);
      await expectToken(page, dropTarget, "outlineColor", "--color-focus");
      await page.keyboard.press("Escape");

      // ── Inspector: section chrome ──
      const section = page.locator('[data-testid="inspector-section-overrides"]');
      await expectToken(page, section, "borderBottomColor", "--color-border");
      const sectionTitle = section.locator(".inspector-section-title");
      await expectToken(page, sectionTitle, "color", "--color-ink-muted");
      await expectContrast(page, sectionTitle, "color", inspector, "backgroundColor", 4.5, "inspector-section-title", log);
      const sectionBadge = page.locator('[data-testid="section-badge-overrides"]');
      await expectToken(page, sectionBadge, "backgroundColor", "--color-surface-hi");
      await expectToken(page, sectionBadge, "color", "--color-ink");
      await expectContrast(page, sectionBadge, "color", sectionBadge, "backgroundColor", 4.5, "inspector-section-badge", log);

      // Section header :focus-visible outline (keyboard modality first)
      await page.keyboard.press("Tab");
      const header = section.locator(".inspector-section-header");
      await header.focus();
      await expectToken(page, header, "outlineColor", "--color-focus");
      await expectContrast(page, header, "outlineColor", inspector, "backgroundColor", 3, "section-header focus ring", log);

      // ── Inspector: entity-name input ──
      const nameInput = page.locator(".inspector input.entity-name");
      await expectToken(page, nameInput, "backgroundColor", "--color-bg");
      await expectToken(page, nameInput, "borderTopColor", "--color-border");
      await nameInput.focus();
      await expectToken(page, nameInput, "borderTopColor", "--color-focus");
      const idLabel = page.locator(".entity-id-label");
      await expectToken(page, idLabel, "color", "--color-ink-muted");
      await expectContrast(page, idLabel, "color", inspector, "backgroundColor", 4.5, "entity-id-label", log);

      // ── Inspector: resync warning banner + override summary chips ──
      const banner = page.locator('[data-testid="resync-warning-banner"]');
      await expectToken(page, banner, "backgroundColor", "--color-warning-bg");
      await expectToken(page, banner, "color", "--color-warning-text");
      await expectToken(page, banner, "borderTopColor", "--color-warning-border");
      await expectContrast(page, banner, "color", banner, "backgroundColor", 4.5, "resync-warning-banner", log);

      const chips: Array<[string, string, string]> = [
        [".override-count.active", "--color-success-bg", "--color-success-text"],
        [".override-count.stale", "--color-warning-bg", "--color-warning-text"],
        [".override-count.orphaned", "--color-error-bg", "--color-error-text"],
        [".override-count.conflict", "--color-error-bg", "--color-error-text"],
      ];
      for (const [sel, bgTok, fgTok] of chips) {
        const chip = inspector.locator(sel);
        await expect(chip).toBeVisible();
        await expectToken(page, chip, "backgroundColor", bgTok);
        await expectToken(page, chip, "color", fgTok);
        await expectContrast(page, chip, "color", chip, "backgroundColor", 4.5, `chip ${sel}`, log);
      }
      const summary = page.locator('[data-testid="override-summary"]');
      await expectToken(page, summary, "backgroundColor", "--color-surface-hi");
      await expectToken(page, summary, "borderTopColor", "--color-border");

      // ── ComponentCard (standalone column): card, remove btn, fields ──
      await expectToken(page, card, "backgroundColor", "--color-surface-selected");
      const typeId = card.locator(".type-id");
      await expectToken(page, typeId, "color", "--color-ink");
      await expectContrast(page, typeId, "color", card, "backgroundColor", 4.5, "component-card type-id", log);

      const removeBtn = page.locator('[data-testid="remove-editor.Sprite2D"]');
      await expectToken(page, removeBtn, "backgroundColor", "--color-error-bg");
      await expectToken(page, removeBtn, "color", "--color-error-text");
      await expectContrast(page, removeBtn, "color", removeBtn, "backgroundColor", 4.5, "remove-btn", log);
      await removeBtn.hover();
      await expectToken(page, removeBtn, "backgroundColor", "--color-error-strong");
      await expectToken(page, removeBtn, "color", "--color-on-error");
      await expectContrast(page, removeBtn, "color", removeBtn, "backgroundColor", 4.5, "remove-btn:hover", log);

      const indicators: Array<[string, string]> = [
        ["asset", "--color-error"],
        ["label", "--color-warning"],
        ["opacity", "--color-focus"],
        ["tint", "--color-ink-muted"],
      ];
      for (const [field, tok] of indicators) {
        const dot = page.locator(`[data-testid="override-indicator-${field}"]`);
        await expect(dot).toBeVisible();
        await expectToken(page, dot, "backgroundColor", tok);
        await expectContrast(page, dot, "backgroundColor", card, "backgroundColor", 3, `indicator ${field}`, log);
      }

      const fieldLabel = card.locator(".field-label").first();
      await expectToken(page, fieldLabel, "color", "--color-ink-muted");
      await expectContrast(page, fieldLabel, "color", card, "backgroundColor", 4.5, "field-label", log);

      const fieldInput = page.locator('[data-testid="field-row-asset"] input').first();
      await fieldInput.focus();
      await expectToken(page, fieldInput, "borderTopColor", "--color-focus");
      await expectToken(page, fieldInput, "backgroundColor", "--color-bg");
      await expectContrast(page, fieldInput, "borderTopColor", card, "backgroundColor", 3, "field input focus vs card", log);

      // Add-component button (inside real InspectorPanel)
      const addComponentBtn = inspector.locator(".add-component button.add-btn");
      await expect(addComponentBtn).toBeVisible();
      await expectToken(page, addComponentBtn, "color", "--color-focus");
      await expectToken(page, addComponentBtn, "borderTopColor", "--color-focus");
      await expectToken(page, addComponentBtn, "backgroundColor", "--color-bg");

      // ── Screenshots (evidence artifacts, regenerated each run) ──
      await page.keyboard.press("Escape");
      await hierarchy.screenshot({ path: join(EVIDENCE_DIR, `${theme}-hierarchy.png`) });
      await inspector.screenshot({ path: join(EVIDENCE_DIR, `${theme}-inspector.png`) });
      await page
        .locator('[data-testid="task32-card-col"]')
        .screenshot({ path: join(EVIDENCE_DIR, `${theme}-component-card.png`) });
      await page.screenshot({ path: join(EVIDENCE_DIR, `${theme}-full.png`) });

      // eslint-disable-next-line no-console
      console.log(`[task32 ${theme}] measured contrasts:\n  ${log.join("\n  ")}`);
    });
  }
});
