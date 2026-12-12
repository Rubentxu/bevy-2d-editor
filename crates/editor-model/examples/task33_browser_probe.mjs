// TASK-33 browser probe: real Chromium via Playwright (cached build),
// vite dev server from the worktree, frontend's exact entityDepth algorithm
// (HierarchyPanel.tsx lines 38-54) over a generated 10k-entity hierarchy,
// plus the indexed alternative. Trace saved to /tmp/task33-trace.zip.
import { chromium } from "/tmp/task33-wt/frontend/node_modules/playwright/index.mjs";
import { spawn } from "node:child_process";

const FRONTEND = "/tmp/task33-wt/frontend";
const EXE =
  "/var/home/rubentxu/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome";

async function waitHealth(url, ms) {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    try {
      const r = await fetch(url);
      if (r.ok) return true;
    } catch {}
    await new Promise((r) => setTimeout(r, 500));
  }
  return false;
}

const vite = spawn("npx", ["vite", "--port", "5199", "--strictPort"], {
  cwd: FRONTEND,
  stdio: ["ignore", "pipe", "pipe"],
});
vite.stderr.on("data", (d) => process.stderr.write(`[vite] ${d}`));

let browser;
try {
  const ok = await waitHealth("http://localhost:5199/", 60_000);
  if (!ok) throw new Error("vite did not become healthy on :5199");
  browser = await chromium.launch({
    executablePath: EXE,
    headless: true,
    args: ["--no-sandbox"],
  });
  const context = await browser.newContext();
  await context.tracing.start({ screenshots: false, snapshots: true });
  const page = await context.newPage();
  await page.goto("http://localhost:5199/", { waitUntil: "domcontentloaded" });
  const results = await page.evaluate(() => {
    function makeEntities(n, branching) {
      const out = [];
      for (let i = 0; i < n; i++) {
        out.push({
          id: `e_${i}`,
          parent:
            i === 0
              ? null
              : branching === 0
                ? `e_${i - 1}`
                : `e_${Math.floor((i - 1) / branching)}`,
        });
      }
      return out;
    }
    // Exact port of HierarchyPanel.entityDepth.
    function entityDepth(entity, allEntities) {
      let depth = 0;
      let current = entity.parent;
      while (current) {
        const parent = allEntities.find((e) => e.id === current);
        if (!parent) break;
        depth += 1;
        current = parent.parent;
      }
      return depth;
    }
    function depthsLinear(all) {
      let sum = 0;
      for (const e of all) sum += entityDepth(e, all);
      return sum;
    }
    function depthsIndexed(all) {
      const idx = new Map(all.map((e, i) => [e.id, i]));
      const parentIdx = all.map((e) =>
        e.parent ? idx.get(e.parent) : undefined,
      );
      let sum = 0;
      for (let s = 0; s < all.length; s++) {
        let d = 0;
        let cur = parentIdx[s];
        while (cur !== undefined) {
          d += 1;
          cur = parentIdx[cur];
        }
        sum += d;
      }
      return sum;
    }
    function bench(fn, reps) {
      const times = [];
      let checksum = 0;
      for (let i = 0; i < reps; i++) {
        const t0 = performance.now();
        checksum = fn();
        times.push(performance.now() - t0);
      }
      times.sort((a, b) => a - b);
      return {
        p50: times[Math.floor(times.length / 2)],
        min: times[0],
        reps,
        checksum,
      };
    }
    const hier10k = makeEntities(10_000, 4);
    const chain1k = makeEntities(1_000, 0);
    return {
      ua: navigator.userAgent,
      hier10k_linear: bench(() => depthsLinear(hier10k), 5),
      hier10k_indexed: bench(() => depthsIndexed(hier10k), 15),
      chain1k_linear: bench(() => depthsLinear(chain1k), 3),
      chain1k_indexed: bench(() => depthsIndexed(chain1k), 15),
    };
  });
  await context.tracing.stop({ path: "/tmp/task33-trace.zip" });
  console.log(JSON.stringify(results, null, 2));
} finally {
  if (browser) await browser.close();
  vite.kill("SIGTERM");
}
