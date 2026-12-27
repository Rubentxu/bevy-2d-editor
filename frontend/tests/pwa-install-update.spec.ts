/**
 * TASK-529 (DIST-10) — installable PWA bundle, honest update state.
 *
 * Real browser over the autonomous bundle bytes only: the spec
 * spawns `scripts/serve-bundle.mjs` on its own ports (53129 /
 * 53130, never :5173) serving a throwaway copy of `frontend/dist`
 * under /tmp/task529. Scenarios:
 *
 *  1. Manifest linked + valid, icons reach the declared sizes,
 *     service worker registered/active/controlling, caches named
 *     by the bundle buildId, precache holds the entry JS + WASM,
 *     and NO cached URL is project data (/examples, /gallery,
 *     /kits). `beforeinstallprompt` firing is observed and logged;
 *     headless Chrome may withhold it, which is recorded as
 *     NOT_RUN for the prompt itself while every installability
 *     prerequisite is asserted for real.
 *  2. Offline after first load: open the shipped demo, create +
 *     rename + save an entity, disconnect, reload — the editor
 *     reopens from the SW shell + OPFS project, and a second
 *     offline create/rename/save persists.
 *  3. Update N → N+1 on the SAME origin: the served bytes are
 *     mutated to a v2 (new buildId in sw.js/build-identity.json +
 *     marker in index.html). The page must offer the update
 *     (banner), must NOT reload silently (same JS realm, marker
 *     absent, editor still running), and only the explicit
 *     "Update & reload" click switches — atomically, old caches
 *     deleted, marker present, editor ready on v2.
 *  4. A second origin (other port) has its own OPFS: the project
 *     saved on origin 1 is absent there (AC #3 — changing
 *     port/domain/profile requires the TASK-523 backup/restore).
 *
 * Screenshots land in /tmp/task529/ as evidence.
 */

import { test, expect, type Page } from "@playwright/test";
import { spawn, type ChildProcess } from "node:child_process";
import { cp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const FRONTEND_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const DIST_DIR = join(FRONTEND_ROOT, "dist");
const SERVE_SCRIPT = join(FRONTEND_ROOT, "scripts", "serve-bundle.mjs");
const WORK_DIR = "/tmp/task529";
const V1_DIR = join(WORK_DIR, "v1");
const ORIGIN2_DIR = join(WORK_DIR, "origin2");
const PORT = 53129;
const PORT2 = 53130;
const ORIGIN = `http://127.0.0.1:${PORT}`;
const ORIGIN2 = `http://127.0.0.1:${PORT2}`;
const LOAD_TIMEOUT = 60_000;
const DEMO_ENTITY_NAMES = ["Player", "Ground", "Platform", "Coin", "Goal"];

let server1: ChildProcess | null = null;

async function resetBundleCopy(dest: string): Promise<void> {
  await rm(dest, { recursive: true, force: true });
  await cp(DIST_DIR, dest, { recursive: true });
}

async function waitForServer(port: number): Promise<void> {
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/`);
      if (res.ok) return;
    } catch {
      /* not up yet */
    }
    await new Promise((r) => setTimeout(r, 250));
  }
  throw new Error(`serve-bundle on :${port} did not come up`);
}

async function startBundleServer(
  rootDir: string,
  port: number,
): Promise<ChildProcess> {
  const child = spawn(
    "node",
    [SERVE_SCRIPT, rootDir, "--port", String(port), "--host", "127.0.0.1"],
    {
      cwd: FRONTEND_ROOT,
      stdio: ["ignore", "pipe", "pipe"],
    },
  );
  child.stderr?.on("data", (chunk) =>
    process.stderr.write(`[serve-bundle :${port}] ${chunk}`),
  );
  await waitForServer(port);
  return child;
}

async function stopServer(child: ChildProcess | null): Promise<void> {
  if (!child || child.exitCode !== null) return;
  child.kill("SIGTERM");
  await Promise.race([
    new Promise((r) => child.once("exit", r)),
    new Promise((r) => setTimeout(r, 5_000)).then(() => child.kill("SIGKILL")),
  ]);
}

async function shot(page: Page, name: string): Promise<void> {
  await mkdir(WORK_DIR, { recursive: true });
  await page.screenshot({ path: join(WORK_DIR, name), fullPage: true });
}

async function saveViaToolbar(page: Page): Promise<void> {
  await page.locator('[data-testid="save-btn"]').click();
  const modal = page.locator('[data-testid="save-scene-modal"]');
  await modal
    .waitFor({ state: "visible", timeout: 3_000 })
    .catch(() => undefined);
  if (await modal.isVisible().catch(() => false)) {
    await page.locator('[data-testid="save-scene-confirm-btn"]').click();
  }
}

async function expectOpfsSceneContains(
  page: Page,
  text: string,
): Promise<void> {
  await expect
    .poll(
      async () => {
        const res = await page.evaluate(async () => {
          const w = window as unknown as {
            opfs_load_file?: (
              p: string,
            ) => Promise<{ ok: boolean; value?: string }>;
          };
          return w.opfs_load_file?.("scenes/DemoPlataformas.scene.json");
        });
        return res?.ok ? (res.value ?? "") : "";
      },
      { timeout: 30_000, message: `OPFS scene contains ${text}` },
    )
    .toContain(text);
}

async function createAndRenameEntity(
  page: Page,
  fromRe: RegExp,
  newName: string,
): Promise<void> {
  const panel = page.locator('[data-testid="hierarchy-panel"]');
  const countBefore = await panel
    .locator(
      '[data-testid^="hierarchy-entity-"]:not([data-testid^="hierarchy-entity-input-"])',
    )
    .count();
  await page.locator('[data-testid="add-entity-btn"]').first().click();
  await expect(
    panel.locator(
      '[data-testid^="hierarchy-entity-"]:not([data-testid^="hierarchy-entity-input-"])',
    ),
  ).toHaveCount(countBefore + 1, { timeout: LOAD_TIMEOUT });
  const newRow = panel
    .locator(
      '[data-testid^="hierarchy-entity-"]:not([data-testid^="hierarchy-entity-input-"])',
    )
    .filter({ hasNotText: fromRe })
    .first();
  await expect(newRow, "the added entity row is in the hierarchy").toBeVisible({
    timeout: LOAD_TIMEOUT,
  });
  await newRow.click();
  const nameInput = page
    .locator(
      '[data-testid^="entity-name-"]:not([data-testid^="entity-name-error"])',
    )
    .first();
  await expect(nameInput).toBeVisible({ timeout: LOAD_TIMEOUT });
  await nameInput.fill(newName);
  await nameInput.press("Enter");
  await expect(panel).toContainText(newName, { timeout: LOAD_TIMEOUT });
}

/** Mutate the served v1 copy into a v2 (new buildId + index marker). */
async function mutateServedBundleToV2(): Promise<{
  oldId: string;
  newId: string;
}> {
  const identity = JSON.parse(
    await readFile(join(V1_DIR, "build-identity.json"), "utf8"),
  ) as { buildId: string };
  const oldId = identity.buildId;
  const newId = `${oldId}v2`;
  const sw = await readFile(join(V1_DIR, "sw.js"), "utf8");
  expect(sw).toContain(oldId);
  await writeFile(join(V1_DIR, "sw.js"), sw.split(oldId).join(newId));
  const biText = await readFile(join(V1_DIR, "build-identity.json"), "utf8");
  await writeFile(
    join(V1_DIR, "build-identity.json"),
    biText.split(oldId).join(newId),
  );
  const indexHtml = await readFile(join(V1_DIR, "index.html"), "utf8");
  await writeFile(
    join(V1_DIR, "index.html"),
    indexHtml.replace(
      "<title>Bevy 2D Editor</title>",
      "<title>Bevy 2D Editor</title><!--PWA_V2_MARKER-->",
    ),
  );
  console.log(`[task529] served bundle mutated to v2: ${oldId} -> ${newId}`);
  return { oldId, newId };
}

async function openDemo(page: Page): Promise<void> {
  await page.locator('[data-testid="menu-file"] .menu-trigger').click();
  const menuItem = page.locator('[data-testid="open-demo-plataformas-btn"]');
  await expect(menuItem).toBeVisible({ timeout: LOAD_TIMEOUT });
  await menuItem.click();
  const panel = page.locator('[data-testid="hierarchy-panel"]');
  await expect(panel).toBeVisible({ timeout: LOAD_TIMEOUT });
  for (const name of DEMO_ENTITY_NAMES) {
    await expect(panel).toContainText(name, { timeout: LOAD_TIMEOUT });
  }
}

test.describe.serial("TASK-529 PWA install/update", () => {
  test.setTimeout(300_000);

  test.beforeAll(async () => {
    await mkdir(WORK_DIR, { recursive: true });
    await resetBundleCopy(V1_DIR);
    server1 = await startBundleServer(V1_DIR, PORT);
    console.log(
      `[task529] bundle v1 served at ${ORIGIN} (copy of frontend/dist)`,
    );
  });

  test.afterAll(async () => {
    await stopServer(server1);
    server1 = null;
  });

  test.beforeEach(async () => {
    // Fresh v1 bytes per test (scenario 3 mutates its copy).
    await resetBundleCopy(V1_DIR);
  });

  test("manifest + SW registered, versioned precache, no project data cached", async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1600, height: 1000 });
    await page.addInitScript(() => {
      (window as unknown as { __pwaPromptFired?: boolean }).__pwaPromptFired =
        false;
      window.addEventListener("beforeinstallprompt", () => {
        (window as unknown as { __pwaPromptFired?: boolean }).__pwaPromptFired =
          true;
      });
    });

    await page.goto(`${ORIGIN}/?skip-welcome=1`);
    await waitForEditorReady(page, 120_000);

    // SW active + controlling (clients.claim on activate).
    await expect
      .poll(
        async () =>
          page.evaluate(async () => {
            const reg = await navigator.serviceWorker.getRegistration();
            return {
              active: reg?.active?.state ?? null,
              controlling: !!navigator.serviceWorker.controller,
              scope: reg?.scope ?? null,
            };
          }),
        { timeout: 30_000, message: "SW active and controlling" },
      )
      .toMatchObject({
        active: "activated",
        controlling: true,
        scope: `${ORIGIN}/`,
      });

    const info = await page.evaluate(async () => {
      const identityRes = await fetch("/build-identity.json", {
        cache: "no-cache",
      });
      const identity = (await identityRes.json()) as { buildId: string };
      const cacheNames = await caches.keys();
      const cachedUrls: string[] = [];
      for (const name of cacheNames) {
        const cache = await caches.open(name);
        for (const req of await cache.keys()) cachedUrls.push(req.url);
      }
      const entrySrc =
        document
          .querySelector('script[src*="/assets/"]')
          ?.getAttribute("src") ?? "";
      const iconInfo = async (src: string) => {
        const r = await fetch(src);
        const buf = new Uint8Array(await r.arrayBuffer());
        const view = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
        return {
          status: r.status,
          type: r.headers.get("content-type"),
          width: buf.length > 24 ? view.getUint32(16) : 0,
          height: buf.length > 24 ? view.getUint32(20) : 0,
        };
      };
      const manifestRes = await fetch("/manifest.webmanifest");
      const manifest = (await manifestRes.json()) as Record<string, unknown>;
      return {
        buildId: identity.buildId,
        cacheNames,
        cachedHasEntry: cachedUrls.some(
          (u) => entrySrc !== "" && u.endsWith(entrySrc),
        ),
        cachedHasWasm: cachedUrls.some((u) => u.endsWith(".wasm")),
        cachedPaths: cachedUrls.map((u) => new URL(u).pathname),
        manifestType: manifestRes.headers.get("content-type"),
        manifest,
        icon192: await iconInfo("/pwa/icon-192.png"),
        icon512: await iconInfo("/pwa/icon-512.png"),
      };
    });

    console.log(
      `[task529] buildId=${info.buildId} caches=${JSON.stringify(info.cacheNames)} cachedUrls=${info.cachedPaths.length}`,
    );
    expect(info.buildId).toMatch(/^[0-9a-f]{8,}$/);
    expect(info.cacheNames.some((n) => n.includes(info.buildId))).toBe(true);
    expect(info.cachedHasEntry, "precache holds the entry script").toBe(true);
    expect(info.cachedHasWasm, "precache holds the WASM").toBe(true);
    for (const path of info.cachedPaths) {
      expect(
        path.startsWith("/examples/") ||
          path.startsWith("/gallery/") ||
          path.startsWith("/kits/"),
        `project data must never be SW-cached: ${path}`,
      ).toBe(false);
      expect(
        path.startsWith("/assets/") ||
          path === "/index.html" ||
          path === "/manifest.webmanifest" ||
          path.startsWith("/pwa/"),
        `only the versioned shell may be cached: ${path}`,
      ).toBe(true);
    }

    expect(info.manifestType).toContain("application/manifest+json");
    const manifest = info.manifest as {
      name?: string;
      start_url?: string;
      scope?: string;
      display?: string;
      icons?: Array<{ src: string; sizes: string; type: string }>;
    };
    expect(manifest.name).toBe("Bevy 2D Editor");
    expect(manifest.start_url).toBe("/");
    expect(manifest.scope).toBe("/");
    expect(manifest.display).toBe("standalone");
    expect(manifest.icons?.map((i) => i.sizes)).toEqual(
      expect.arrayContaining(["192x192", "512x512"]),
    );
    expect(info.icon192).toMatchObject({
      status: 200,
      width: 192,
      height: 192,
    });
    expect(info.icon192.type).toContain("image/png");
    expect(info.icon512).toMatchObject({
      status: 200,
      width: 512,
      height: 512,
    });

    // Install prompt: observed, not assumed. Headless Chrome may
    // withhold beforeinstallprompt; that outcome is recorded
    // literally and the install button must agree with it.
    const promptFired = await page
      .waitForFunction(
        () =>
          (window as unknown as { __pwaPromptFired?: boolean })
            .__pwaPromptFired === true,
        undefined,
        { timeout: 20_000, polling: 500 },
      )
      .then(() => true)
      .catch(() => false);
    const installBtn = page.getByTestId("pwa-install-btn");
    if (promptFired) {
      await expect(installBtn).toBeVisible({ timeout: 10_000 });
      console.log(
        "[task529] beforeinstallprompt FIRED; app install button visible",
      );
    } else {
      expect(await installBtn.count()).toBe(0);
      console.log(
        "[task529] NOT_RUN beforeinstallprompt: headless Chrome did not fire it within 20s; " +
          "manifest/SW/icons prerequisites verified above, install button correctly absent",
      );
    }
    await shot(page, "01-manifest-sw.png");
  });

  test("offline reopen + edit + save after disconnect", async ({ page }) => {
    await page.setViewportSize({ width: 1600, height: 1000 });
    await page.goto(`${ORIGIN}/?skip-welcome=1`);
    await waitForEditorReady(page, 120_000);
    await openDemo(page);
    await createAndRenameEntity(
      page,
      /Player|Ground|Platform|Coin|Goal/,
      "PwaOfflineProbe",
    );
    await saveViaToolbar(page);
    await expectOpfsSceneContains(page, "PwaOfflineProbe");
    console.log("[task529] online create/save persisted to OPFS");

    await page.context().setOffline(true);
    try {
      await page.reload();
      await waitForEditorReady(page, 120_000);
      const panel = page.locator('[data-testid="hierarchy-panel"]');
      await expect(panel).toContainText("PwaOfflineProbe", {
        timeout: LOAD_TIMEOUT,
      });
      await shot(page, "02-offline-reopened.png");
      console.log(
        "[task529] offline reload: editor ready from SW shell, OPFS project restored",
      );

      await createAndRenameEntity(
        page,
        /Player|Ground|Platform|Coin|Goal|PwaOfflineProbe/,
        "PwaOfflineSecond",
      );
      await saveViaToolbar(page);
      await expectOpfsSceneContains(page, "PwaOfflineSecond");
      console.log("[task529] offline create/rename/save persisted to OPFS");
    } finally {
      await page.context().setOffline(false);
    }
  });

  test("update N -> N+1 offered without mixing or silent reload; consent switches atomically", async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1600, height: 1000 });
    await page.goto(`${ORIGIN}/?skip-welcome=1`);
    await waitForEditorReady(page, 120_000);

    const { oldId, newId } = await mutateServedBundleToV2();

    await page.evaluate(() => {
      (window as unknown as { __pwaRealm?: string }).__pwaRealm = "v1-realm";
    });
    await page.evaluate(async () => {
      const reg = await navigator.serviceWorker.getRegistration();
      await reg?.update();
    });

    const banner = page.getByTestId("pwa-update-banner");
    await expect(
      banner,
      "update banner offered after reg.update()",
    ).toBeVisible({
      timeout: 30_000,
    });
    await expect(banner).toContainText("New editor version available");
    await expect(banner).toContainText("→");
    await shot(page, "03-update-offered.png");

    const realm = await page.evaluate(
      () => (window as unknown as { __pwaRealm?: string }).__pwaRealm,
    );
    expect(realm, "no silent reload: same JS realm still running v1").toBe(
      "v1-realm",
    );
    const htmlNow = await page.evaluate(
      () => document.documentElement.outerHTML,
    );
    expect(htmlNow, "v2 index marker absent while on v1").not.toContain(
      "PWA_V2_MARKER",
    );
    expect(
      await page.evaluate(
        () =>
          (window as unknown as { __bevyEngineStarted?: boolean })
            .__bevyEngineStarted,
      ),
      "v1 editor still running coherently",
    ).toBe(true);
    console.log(
      "[task529] banner shown, v1 realm untouched (no silent reload, no mixed shell)",
    );

    await page.getByTestId("pwa-update-now").click();
    await expect
      .poll(
        async () => page.evaluate(() => document.documentElement.outerHTML),
        { timeout: 60_000, message: "consented reload serves the v2 shell" },
      )
      .toContain("PWA_V2_MARKER");
    await waitForEditorReady(page, 120_000);
    const cacheNames = await page.evaluate(async () => caches.keys());
    console.log(
      `[task529] after consent: caches=${JSON.stringify(cacheNames)}`,
    );
    expect(
      cacheNames.some((n) => n.endsWith(oldId)),
      "old build caches deleted",
    ).toBe(false);
    expect(
      cacheNames.some((n) => n.endsWith(newId)),
      "new build caches active",
    ).toBe(true);
    await shot(page, "04-after-update.png");
  });

  test("dismissed update stays dismissed after reload; v1 keeps serving", async ({
    page,
  }) => {
    await page.goto(`${ORIGIN}/?skip-welcome=1`);
    await waitForEditorReady(page, 120_000);
    const { oldId } = await mutateServedBundleToV2();
    await page.evaluate(async () => {
      const reg = await navigator.serviceWorker.getRegistration();
      await reg?.update();
    });
    await expect(page.getByTestId("pwa-update-banner")).toBeVisible({
      timeout: 30_000,
    });
    await page.getByTestId("pwa-update-dismiss").click();
    await expect(page.getByTestId("pwa-update-banner")).toHaveCount(0);
    console.log("[task529] update dismissed; v1 continues without reload");

    await page.reload();
    await waitForEditorReady(page, 120_000);
    // Give the waiting-worker ask (MessageChannel) time to resolve.
    await page.waitForTimeout(3_000);
    expect(await page.getByTestId("pwa-update-banner").count()).toBe(0);
    const html = await page.evaluate(() => document.documentElement.outerHTML);
    expect(html, "still the v1 shell after reload").not.toContain("PWA_V2_MARKER");
    const cacheNames = await page.evaluate(async () => caches.keys());
    expect(cacheNames.some((n) => n.endsWith(oldId)), "v1 caches intact").toBe(true);
    console.log("[task529] after reload: no banner re-offer this session, v1 shell + caches intact");
  });

  test("browser without serviceWorker keeps the normal web route", async ({ page }) => {
    await page.addInitScript(() => {
      // Remove the prototype accessor so `'serviceWorker' in
      // navigator` is genuinely false, as in a browser without SW.
      const w = window as unknown as { __pwaSwRemoved?: boolean };
      try {
        w.__pwaSwRemoved = Reflect.deleteProperty(
          Object.getPrototypeOf(navigator),
          "serviceWorker",
        );
      } catch {
        w.__pwaSwRemoved = false;
      }
    });
    await page.goto(`${ORIGIN}/?skip-welcome=1`);
    await waitForEditorReady(page, 120_000);
    const hasSw = await page.evaluate(() => "serviceWorker" in navigator);
    expect(hasSw, "init script removed navigator.serviceWorker").toBe(false);
    expect(await page.getByTestId("pwa-update-banner").count()).toBe(0);
    expect(await page.getByTestId("pwa-install-btn").count()).toBe(0);
    await expect(page.locator('[data-testid="hierarchy-panel"]')).toBeVisible({
      timeout: LOAD_TIMEOUT,
    });
    console.log("[task529] no-SW browser: editor boots and works as a normal web page, no PWA chrome");
  });

  test("other origin (other port) has separate OPFS — backup/restore required to move", async ({
    page,
  }) => {
    await resetBundleCopy(ORIGIN2_DIR);
    const server2 = await startBundleServer(ORIGIN2_DIR, PORT2);
    try {
      await page.goto(`${ORIGIN2}/?skip-welcome=1`);
      await waitForEditorReady(page, 120_000);
      const scene = await page.evaluate(async () => {
        const w = window as unknown as {
          opfs_load_file?: (
            p: string,
          ) => Promise<{ ok: boolean; value?: string }>;
        };
        return w.opfs_load_file?.("scenes/DemoPlataformas.scene.json");
      });
      expect(scene?.ok, "origin 2 OPFS has no scene from origin 1").not.toBe(
        true,
      );
      console.log(
        "[task529] AC3: different port = different OPFS (no scene here); moving a project " +
          "across origins requires the TASK-523 backup/restore flow",
      );
    } finally {
      await stopServer(server2);
    }
  });
});
