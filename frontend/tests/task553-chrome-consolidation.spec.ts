/**
 * TASK-553 — Chrome consolidado (auditoría UX-2, shots 01/20):
 *  1. Una sola acción primaria Play visible por contexto (menubar +
 *     ModeContextBar mostraban dos «Play» a la vez en escena).
 *  2. La tira de pestañas del dock inferior se lee completa a 1280px
 *     («Playg» pegado a Move, «nsole» con Playground activo, Gallery
 *     fuera de pantalla) o hace scroll horizontal alcanzable de la
 *     propia tira hasta Playground y Gallery.
 *  3. A 800px no hay overflow horizontal nuevo y el dock sigue
 *     operable (pestaña compacta Tools → tira → Gallery).
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/** Dismiss the Welcome overlay if present (same pattern as mode-context-bar.spec). */
async function dismissWelcomeIfPresent(page: Page): Promise<void> {
  await page.waitForTimeout(500);
  const overlay = page.locator('[data-testid="welcome-overlay"]');
  if ((await overlay.count()) === 0) return;
  try {
    await overlay
      .locator('[data-testid="welcome-skip-btn"]')
      .click({ force: true, timeout: 5_000 });
    await expect(overlay).not.toBeVisible({ timeout: 5_000 });
  } catch {
    /* swallow */
  }
}

async function gotoEditor(
  page: Page,
  width: number,
  height: number,
): Promise<void> {
  await page.setViewportSize({ width, height });
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page);
  await dismissWelcomeIfPresent(page);
}

/** Buttons currently visible whose accessible text contains `word`
 * as a whole word (so the Playground dock tab never counts as Play). */
async function visibleButtonsMatching(
  page: Page,
  word: string,
): Promise<string[]> {
  return page.evaluate((w) => {
    const re = new RegExp(`\\b${w}\\b`);
    const out: string[] = [];
    for (const el of document.querySelectorAll("button")) {
      const r = el.getBoundingClientRect();
      if (r.width === 0 || r.height === 0) continue;
      const name = el.textContent?.trim() ?? "";
      if (re.test(name)) {
        out.push(
          `${el.getAttribute("data-testid") ?? el.className}="${name}"`,
        );
      }
    }
    return out;
  }, word);
}

interface StripMetrics {
  stripLeft: number;
  stripRight: number;
  scrollWidth: number;
  clientWidth: number;
  scrollable: boolean;
  tabs: { id: string; left: number; right: number; fullyVisible: boolean }[];
}

async function stripMetrics(page: Page): Promise<StripMetrics> {
  return page.evaluate(() => {
    const strip = document.querySelector(".bottom-dock-tabs");
    if (!strip) throw new Error("bottom-dock-tabs not found");
    const sr = strip.getBoundingClientRect();
    const tabs = Array.from(
      strip.querySelectorAll<HTMLElement>(".bottom-dock-tab"),
    ).map((el) => {
      const r = el.getBoundingClientRect();
      return {
        id: el.getAttribute("data-testid") ?? "?",
        left: Math.round(r.left),
        right: Math.round(r.right),
        fullyVisible: r.left >= sr.left - 1 && r.right <= sr.right + 1,
      };
    });
    return {
      stripLeft: Math.round(sr.left),
      stripRight: Math.round(sr.right),
      scrollWidth: strip.scrollWidth,
      clientWidth: strip.clientWidth,
      scrollable: strip.scrollWidth > strip.clientWidth,
      tabs,
    };
  });
}

const DOCK_TAB_IDS = [
  "console",
  "search",
  "output",
  "problems",
  "workbench",
  "playground",
  "gallery",
];

test.describe("TASK-553 chrome consolidado", () => {
  test("1280 escena: un solo Play visible y operable por nombre accesible", async ({
    page,
  }) => {
    await gotoEditor(page, 1280, 720);

    // Exactamente un botón Play visible (el del menubar localizable
    // por nombre accesible); el duplicado de la barra de contexto
    // ya no existe en el DOM.
    const plays = await visibleButtonsMatching(page, "Play");
    expect(plays, `Play visibles: ${plays.join(" | ")}`).toHaveLength(1);
    expect(plays[0]).toContain("play-btn");
    await expect(
      page.locator('[data-testid="mode-context-bar-play-btn"]'),
    ).toHaveCount(0);
    await expect(page.getByTestId("play-btn")).toBeVisible();

    // El que queda funciona: Play por nombre accesible entra en
    // modo play y deja un único Stop visible.
    await page.getByRole("button", { name: /Play/ }).click();
    await expect(
      page.locator('[data-testid="mode-context-bar-mode"]'),
    ).toContainText("Play", { timeout: 15_000 });
    // En modo play hay superficies propias de la vista previa
    // (overlay del canvas, banner «Stop preview»); la acción
    // primaria de chrome es una sola: el Stop de la menubar.
    const stops = (await visibleButtonsMatching(page, "Stop")).filter(
      (s) => s.startsWith("stop-btn=") || s.startsWith("mode-context-bar-"),
    );
    expect(stops, `Stop de chrome visibles: ${stops.join(" | ")}`).toHaveLength(1);
    expect(stops[0]).toContain("stop-btn");
    await expect(
      page.locator('[data-testid="mode-context-bar-stop-btn"]'),
    ).toHaveCount(0);

    await page.getByTestId("stop-btn").click();
    await expect(
      page.locator('[data-testid="mode-context-bar-mode"]'),
    ).toContainText("Scene", { timeout: 15_000 });
    await expect(page.getByTestId("play-btn")).toBeVisible();
  });

  test("1280 dock: todas las pestañas legibles o scroll de la tira alcanzable hasta Playground/Gallery", async ({
    page,
  }) => {
    await gotoEditor(page, 1280, 720);
    await expect(page.locator(".bottom-dock-tabs")).toBeVisible();

    const before = await stripMetrics(page);
    console.log(
      `[task553] strip antes: client=${before.clientWidth} scroll=${before.scrollWidth} ` +
        before.tabs.map((t) => `${t.id}:${t.left}-${t.right}`).join(" "),
    );

    const allVisible = before.tabs.every((t) => t.fullyVisible);
    if (allVisible) {
      for (const id of DOCK_TAB_IDS) {
        const tab = before.tabs.find(
          (t) => t.id === `bottom-dock-tab-${id}`,
        );
        expect(tab, `pestaña ${id} presente`).toBeTruthy();
        expect(
          tab!.fullyVisible,
          `pestaña ${id} legible completa sin scroll a 1280`,
        ).toBe(true);
      }
    } else {
      // Solo vale si la propia tira hace scroll horizontal y cada
      // pestaña puede traerse entera a la ventana visible (en
      // particular Playground y Gallery, las cortadas en la foto).
      expect(
        before.scrollable,
        "la tira debe hacer scroll-x si no caben todas las pestañas",
      ).toBe(true);
      for (const id of DOCK_TAB_IDS) {
        await page.evaluate((tabId) => {
          const strip = document.querySelector(".bottom-dock-tabs");
          const tab = document.querySelector(
            `[data-testid="bottom-dock-tab-${tabId}"]`,
          );
          if (!strip || !tab) return;
          const sr = strip.getBoundingClientRect();
          const tr = tab.getBoundingClientRect();
          if (tr.left < sr.left) strip.scrollBy({ left: tr.left - sr.left });
          else if (tr.right > sr.right)
            strip.scrollBy({ left: tr.right - sr.right });
        }, id);
        await page.waitForTimeout(250);
        const m = await stripMetrics(page);
        const tab = m.tabs.find((t) => t.id === `bottom-dock-tab-${id}`);
        expect(
          tab?.fullyVisible,
          `scroll de la tira trae ${id} completa a la ventana visible`,
        ).toBe(true);
      }
    }
    // Nombres accesibles conservados en las siete pestañas.
    for (const label of [
      "Console",
      "Search",
      "Output",
      "Problems",
      "Workbench",
      "Playground",
      "Gallery",
    ]) {
      await expect(
        page.getByRole("tab", { name: new RegExp(label) }),
      ).toBeVisible();
    }

    // Gallery operable al final de la tira y Playground activable
    // (el contenedor del panel se direcciona por id, sin testid).
    await page.getByTestId("bottom-dock-tab-gallery").click();
    await expect(page.locator("#bottom-dock-panel-gallery")).toBeVisible();
    await page.getByTestId("bottom-dock-tab-playground").click();
    await expect(page.locator("#bottom-dock-panel-playground")).toBeVisible();
    await expect(
      page.getByTestId("bottom-dock-tab-playground"),
    ).toHaveAttribute("aria-selected", "true");
  });

  test("800: sin overflow horizontal nuevo, Play único y dock operable", async ({
    page,
  }) => {
    await gotoEditor(page, 800, 600);

    const overflow = await page.evaluate(() => ({
      scrollWidth: document.documentElement.scrollWidth,
      innerWidth: window.innerWidth,
    }));
    console.log(
      `[task553] 800px scrollWidth=${overflow.scrollWidth} innerWidth=${overflow.innerWidth}`,
    );
    expect(
      overflow.scrollWidth,
      "sin overflow horizontal de página a 800px",
    ).toBeLessThanOrEqual(overflow.innerWidth + 1);

    const plays = await visibleButtonsMatching(page, "Play");
    expect(plays, `Play visibles a 800: ${plays.join(" | ")}`).toHaveLength(1);
    await expect(page.getByTestId("play-btn")).toBeVisible();

    // El dock inferior compacto se abre desde la pestaña Tools y
    // su tira debe dejar Gallery alcanzable (visible o con scroll).
    await page.getByTestId("dock-compact-tab-tools").click();
    await expect(page.locator(".bottom-dock-tabs")).toBeVisible();
    const before = await stripMetrics(page);
    console.log(
      `[task553] 800 strip: client=${before.clientWidth} scroll=${before.scrollWidth}`,
    );
    if (!before.tabs.every((t) => t.fullyVisible)) {
      expect(before.scrollable).toBe(true);
      await page.evaluate(() => {
        const strip = document.querySelector(".bottom-dock-tabs");
        if (strip) strip.scrollLeft = strip.scrollWidth;
      });
      await page.waitForTimeout(300);
    }
    const after = await stripMetrics(page);
    const gallery = after.tabs.find(
      (t) => t.id === "bottom-dock-tab-gallery",
    );
    expect(gallery?.fullyVisible, "Gallery legible a 800").toBe(true);
    await page.getByTestId("bottom-dock-tab-gallery").click();
    await expect(page.locator("#bottom-dock-panel-gallery")).toBeVisible();
  });
});
