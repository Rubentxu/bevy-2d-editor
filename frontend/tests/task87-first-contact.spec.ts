import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-87 — first-contact noise (F2/F9 + double-greeting suspicion).
 *
 * AC1 (F2): on a clean boot (fresh context, plain "/", no flags) the
 *   browser console carries no raw bus ptr/len lines
 *   (`[bridge] cmdView: ptr=… len=…` / `evtView: …`). Those two logs in
 *   engine-bridge.ts are now opt-in only (?debug-bridge=1 on a DEV
 *   build); the surrounding [bridge] lifecycle logs stay, so the test
 *   also asserts init actually reached bus creation.
 *
 * AC2 (F9): the "Loading WASM..." canvas text is legible in cold and
 *   hot states. The worst case is a light-preference first visit:
 *   --color-ink flips dark under [data-theme="light"] while the canvas
 *   background stays #0a0a14, so inherited ink had ~no contrast. The
 *   text now carries .engine-loading (explicit #f5f7fa). The test runs
 *   under colorScheme:"light", holds the engine in !ready by delaying
 *   the WASM glue request, and asserts the WCAG contrast ratio of the
 *   computed text color against the effective (ancestor) background —
 *   first navigation (cold) and again after a reload (hot).
 *
 * AC3 (double greeting, not reproduced): WelcomeOverlay (first-visit
 *   modal) and OnboardingBanner (bottom-left banner) both exist
 *   because they are sequential surfaces, not simultaneous ones:
 *   Welcome shows first; only after Skip/"Take the tour" without
 *   "Don't show again" does the banner appear as the next step.
 *   WelcomeDismissalContext enforces this (isChecking keeps both
 *   hidden during the OPFS check; welcomeVisible hides the banner),
 *   and AppShell mounts exactly one of each under one provider.
 *   This spec samples visibility from the very first paint of a
 *   clean first visit and asserts the two are never visible at once
 *   (existing suites: onboarding-no-duplicate.spec.ts S5,
 *   ux-welcome.spec.ts). If both were ever seen together, `both`
 *   would be > 0 and this test would fail.
 *
 * Config: playwright.task87.config.ts (port 5272). Each test gets a
 * fresh Playwright context (empty OPFS/localStorage), so every
 * navigation below is a genuine cold first visit.
 */

const WASM_LOAD_TIMEOUT = 120_000;

// Light preference is the AC2 worst case (see header). AC1/AC3 are
// theme-independent.
test.use({ colorScheme: "light" });

function relativeLuminance(rgb: [number, number, number]): number {
  const channel = (c: number) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  };
  const [r, g, b] = rgb.map(channel) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function parseRgb(css: string): [number, number, number] {
  const m = css.match(/rgba?\((\d+),\s*(\d+),\s*(\d+)/);
  if (!m) throw new Error(`unparseable color: ${css}`);
  return [Number(m[1]), Number(m[2]), Number(m[3])];
}

async function loadingContrast(page: Page): Promise<number> {
  const { color, bg } = await page.evaluate(() => {
    const el = document.querySelector<HTMLElement>(
      '[data-testid="engine-loading"]',
    );
    if (!el) throw new Error("engine-loading element not found");
    let bg = "rgba(0, 0, 0, 0)";
    let node: HTMLElement | null = el;
    while (node && (bg === "rgba(0, 0, 0, 0)" || bg === "transparent")) {
      node = node.parentElement;
      if (node) bg = getComputedStyle(node).backgroundColor;
    }
    return { color: getComputedStyle(el).color, bg };
  });
  const fg = relativeLuminance(parseRgb(color));
  const bgLum = relativeLuminance(parseRgb(bg));
  const [hi, lo] = fg >= bgLum ? [fg, bgLum] : [bgLum, fg];
  return (hi + 0.05) / (lo + 0.05);
}

test.describe("TASK-87 first contact", () => {
  test("AC1 clean boot: console shows no ptr/len bridge noise", async ({
    page,
  }) => {
    const logs: string[] = [];
    page.on("console", (msg) => logs.push(msg.text()));

    await page.goto("/", { waitUntil: "domcontentloaded" });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);

    // Init really ran past bus creation (the step that used to print
    // ptr/len), so the absence below is the gate working, not a
    // boot that never started.
    await expect
      .poll(() => logs.some((l) => l.includes("[bridge] Buses created")), {
        timeout: 30_000,
      })
      .toBe(true);

    // Let any late init logging flush before judging the console.
    await page.waitForTimeout(1000);

    const ptrLenNoise = logs.filter(
      (l) =>
        /ptr=\d+/.test(l) || l.includes("cmdView:") || l.includes("evtView:"),
    );
    expect(ptrLenNoise, JSON.stringify(ptrLenNoise)).toEqual([]);
  });

  test("AC2 loading text contrast >= 4.5:1 cold and on hot reload (light theme)", async ({
    page,
  }) => {
    // Hold the engine in !ready: delay the wasm-bindgen glue import so
    // the loading state stays on screen deterministically, cold or hot.
    await page.route("**/editor_application.js*", async (route) => {
      await new Promise((resolve) => setTimeout(resolve, 30_000));
      await route.continue().catch(() => undefined);
    });

    const loading = page.getByTestId("engine-loading");

    await page.goto("/", { waitUntil: "domcontentloaded" });
    await expect(loading).toBeVisible({ timeout: 30_000 });
    await expect(loading).toHaveText("Loading WASM...");
    // Prove the worst case really is in effect: light theme applied.
    await expect
      .poll(
        () =>
          page.evaluate(() =>
            document.documentElement.getAttribute("data-theme"),
          ),
        { timeout: 15_000 },
      )
      .toBe("light");
    expect(await loadingContrast(page)).toBeGreaterThanOrEqual(4.5);

    // Hot state: same page, fresh navigation, engine still held.
    await page.goto("/", { waitUntil: "domcontentloaded" });
    await expect(loading).toBeVisible({ timeout: 30_000 });
    expect(await loadingContrast(page)).toBeGreaterThanOrEqual(4.5);
  });

  test("AC3 clean first visit: Welcome and onboarding banner never visible together", async ({
    page,
  }) => {
    // Sample both surfaces' visibility from before the first app
    // script runs, so even a transient overlap during hydration
    // would be recorded.
    await page.addInitScript(() => {
      const w = window as any;
      w.__task87Saludo = { both: 0, welcome: 0, banner: 0, samples: 0 };
      const tick = () => {
        const vis = (sel: string) => {
          const el = document.querySelector(sel) as HTMLElement | null;
          if (!el) return false;
          const r = el.getBoundingClientRect();
          const cs = getComputedStyle(el);
          return (
            cs.display !== "none" &&
            cs.visibility !== "hidden" &&
            r.width > 0 &&
            r.height > 0
          );
        };
        const welcome = vis('[data-testid="welcome-overlay"]');
        const banner = vis('[data-testid="onboarding-banner"]');
        w.__task87Saludo.samples++;
        if (welcome) w.__task87Saludo.welcome++;
        if (banner) w.__task87Saludo.banner++;
        if (welcome && banner) w.__task87Saludo.both++;
      };
      tick();
      setInterval(tick, 20);
      new MutationObserver(tick).observe(document.documentElement, {
        subtree: true,
        childList: true,
        attributes: true,
      });
    });

    await page.goto("/", { waitUntil: "domcontentloaded" });
    // Fresh context = first visit: the Welcome modal is the one
    // greeting surface.
    await expect(page.getByTestId("welcome-overlay")).toBeVisible({
      timeout: 60_000,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1500);

    const saludo = await page.evaluate(() => (window as any).__task87Saludo);
    expect(saludo.samples).toBeGreaterThan(0);
    expect(saludo.welcome).toBeGreaterThan(0);
    expect(saludo.both).toBe(0);
    await expect(page.getByTestId("onboarding-banner")).not.toBeVisible();
  });
});
