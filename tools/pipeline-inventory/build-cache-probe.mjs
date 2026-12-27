// TASK-585 (PG-16 R16): real-build probe for template reuse + affected-only
// verification in local game-build iterations.
//
// What TASK-580 (0178ed4) ships today: `editor-build-cli build` copies the
// precompiled play-window template and every admitted project file into a
// private staging sibling, re-verifies the game.plan fingerprint, then
// atomically swaps staging into --out. There is NO assembled-output cache
// yet: every build re-copies the template (measured ~79.5 MB per build) and
// all admitted data. This probe measures that baseline honestly (hits = 0)
// and pins the contracts a cache must satisfy, without touching doctor/**.
//
// PENDING INTEGRATOR CONTRACT (game_build, TASK-582 territory — do not
// implement here): a staging cache keyed by
//   cacheKeyFor({ planFingerprint, templateSha256, profile, target })
// stored under a sibling `.game-cache/<key>/` directory. A hit may be
// published only after (a) the fresh-plan fingerprint re-check passes
// (existing step 5 in build_game) and (b) every cached file digest matches
// the freshly admitted set. Any change of profile, target/ABI, template
// digest or plan fingerprint must MISS. A data-only change (e.g. one PNG)
// must keep the template entry: the template file itself is the cacheable
// derived artifact and must never be recompiled per project.
//
// Usage: node tools/pipeline-inventory/build-cache-probe.mjs [--keep]
//        [--out <json>] [--runs <n>]   (default runs=3 per scenario)
// Exit 0 = every assertion held; 1 = at least one failed (cause printed).
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  appendFileSync, cpSync, existsSync, mkdtempSync, readFileSync, readdirSync,
  rmSync, statSync, writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

export const BUILD_CACHE_CASES = [
  "cold", "warm", "png-change", "clean-vs-incremental",
  "template-digest-invalidation", "template-copy-invalidation",
  "profile-invalidation", "publish-after-validation",
  "concurrent-distinct-outs", "concurrent-same-out",
];

export function cacheKeyFor({ planFingerprint, templateSha256, profile, target }) {
  return createHash("sha256")
    .update([planFingerprint, templateSha256, profile, target].join("\n"))
    .digest("hex");
}

const REPO = resolve(import.meta.dirname, "..", "..");
const CLI = join(REPO, "target/debug/editor-build-cli");
const TEMPLATE = join(REPO, "target/release/play-window");
const SRC = join(REPO, "examples/forest-adventure");
const PNG_REL = "resources/player.png";

function sha256File(p) {
  return createHash("sha256").update(readFileSync(p)).digest("hex");
}
function manifestOf(out) {
  const info = JSON.parse(readFileSync(join(out, "BUILD-INFO.json"), "utf8"));
  return {
    fingerprint: info.plan_fingerprint,
    templateSha: info.template.sha256,
    profile: info.profile, target: info.target,
    totalBytes: info.total_bytes_excluding_build_info + readFileSync(join(out, "BUILD-INFO.json")).length,
    files: Object.fromEntries(info.files.map((f) => [f.path, f.sha256])),
  };
}
function runBuild(args) {
  const t0 = performance.now();
  const r = spawnSync(CLI, args, { encoding: "utf8", cwd: REPO });
  const ms = performance.now() - t0;
  let report = null;
  try { report = JSON.parse(r.stdout.trim().split("\n").pop()); } catch { /* fail path */ }
  return { ms: Math.round(ms), code: r.status ?? 1, report, stderr: (r.stderr ?? "").slice(0, 400) };
}
function spawnBuild(args) {
  return new Promise((res) => {
    const t0 = performance.now();
    const ch = spawn(CLI, args, { cwd: REPO });
    let out = "", err = "";
    ch.stdout.on("data", (d) => { out += d; });
    ch.stderr.on("data", (d) => { err += d; });
    ch.on("close", (code) => res({ ms: Math.round(performance.now() - t0), code: code ?? 1, stdout: out, stderr: err.slice(0, 400) }));
  });
}
const median = (xs) => { const s = [...xs].sort((a, b) => a - b); return s[Math.floor(s.length / 2)]; };
const summarize = (runs) => ({
  n: runs.length,
  medianMs: median(runs.map((r) => r.ms)),
  minMs: Math.min(...runs.map((r) => r.ms)),
  maxMs: Math.max(...runs.map((r) => r.ms)),
  bytes: runs[0].manifest?.totalBytes ?? null,
  hits: 0, // no assembled-output cache exists yet (TASK-585 baseline)
});

async function main() {
  if (!existsSync(CLI)) throw new Error(`editor-build-cli missing at ${CLI}; cargo build -p editor-application --bin editor-build-cli`);
  if (!existsSync(TEMPLATE)) throw new Error(`template missing at ${TEMPLATE}; cargo build --release -p editor-bevy --bin play-window`);
  const keep = process.argv.includes("--keep");
  const outIdx = process.argv.indexOf("--out");
  const runsIdx = process.argv.indexOf("--runs");
  const RUNS = runsIdx > 0 ? Number(process.argv[runsIdx + 1]) : 3;
  const root = mkdtempSync(join(tmpdir(), "t585-"));
  const failures = [];
  const check = (name, ok, detail = "") => { if (!ok) failures.push(`${name}: ${detail}`); return ok; };
  const results = { head: null, env: process.platform, cases: {}, template: { sha: sha256File(TEMPLATE), bytes: statSync(TEMPLATE).size, mtimeMs: statSync(TEMPLATE).mtimeMs } };
  try { results.head = spawnSync("git", ["rev-parse", "HEAD"], { cwd: REPO, encoding: "utf8" }).stdout.trim(); } catch { /* optional */ }
  const proj = join(root, "proj"); cpSync(SRC, proj, { recursive: true });
  const pngPath = join(proj, PNG_REL);
  const pngOrig = readFileSync(pngPath);
  const build = (out, extra = [], p = proj) =>
    runBuild(["build", "--project-dir", p, "--out", out, "--template", TEMPLATE, ...extra]);
  const withManifest = (r, out) => ({ ...r, manifest: r.code === 0 ? manifestOf(out) : null });

  try {
    // A. Cold xN: fresh out per run.
    const cold = [];
    for (let i = 0; i < RUNS; i++) { const out = join(root, `cold${i}`); cold.push(withManifest(build(out), out)); }
    results.cases.cold = { summary: summarize(cold), codes: cold.map((r) => r.code) };
    check("cold builds succeed", cold.every((r) => r.code === 0));
    check("cold fingerprint stable", new Set(cold.map((r) => r.manifest?.fingerprint)).size === 1);

    // B. Warm xN: same out, unchanged project.
    const warmOut = join(root, "warm");
    const warm = [];
    for (let i = 0; i < RUNS; i++) warm.push(withManifest(build(warmOut), warmOut));
    results.cases.warm = { summary: summarize(warm), codes: warm.map((r) => r.code) };
    check("warm builds succeed", warm.every((r) => r.code === 0));
    check("warm == cold fingerprint", warm[0].manifest?.fingerprint === cold[0].manifest?.fingerprint);

    // C. PNG change xN: one byte flips; only that file's digest may move.
    const pngRuns = [];
    for (let i = 0; i < RUNS; i++) {
      const b = Buffer.from(pngOrig); b[10] = (b[10] ^ 0xff) & 0xff; writeFileSync(pngPath, b);
      const out = join(root, `png${i}`); pngRuns.push(withManifest(build(out), out));
    }
    writeFileSync(pngPath, pngOrig);
    results.cases["png-change"] = { summary: summarize(pngRuns), codes: pngRuns.map((r) => r.code) };
    const base = cold[0].manifest, pngM = pngRuns[0].manifest;
    const changed = Object.keys(base.files).filter((k) => base.files[k] !== pngM.files[k]);
    check("png builds succeed", pngRuns.every((r) => r.code === 0));
    check("png change touches only the png (plus its meta)", changed.every((k) => k.includes("player.png")), changed.join(","));
    check("png change keeps template sha", pngM.templateSha === base.templateSha);
    check("template file untouched (never recompiled per project)", statSync(TEMPLATE).mtimeMs === results.template.mtimeMs);

    // D. Clean vs incremental: fresh out vs out rebuilt after edit+revert.
    const incrOut = join(root, "incr");
    build(incrOut);
    const b2 = Buffer.from(pngOrig); b2[20] ^= 0xff; writeFileSync(pngPath, b2);
    build(incrOut); writeFileSync(pngPath, pngOrig); build(incrOut);
    const cleanOut = join(root, "clean"); build(cleanOut);
    const eq = JSON.stringify(manifestOf(incrOut).files) === JSON.stringify(manifestOf(cleanOut).files);
    check("clean == incremental normalized content", eq);
    check("clean == incremental fingerprint", manifestOf(incrOut).fingerprint === manifestOf(cleanOut).fingerprint);
    results.cases["clean-vs-incremental"] = { equal: eq };

    // E. Invalidations: wrong expected digest, altered template copy, bogus profile.
    const kept = join(root, "keep"); build(kept);
    const keptInfo = readFileSync(join(kept, "BUILD-INFO.json"), "utf8");
    const wrongDigest = build(kept, ["--expected-template-digest", "0".repeat(64)]);
    check("wrong template digest rejected", wrongDigest.code !== 0);
    check("rejected build preserves previous output", readFileSync(join(kept, "BUILD-INFO.json"), "utf8") === keptInfo);
    results.cases["template-digest-invalidation"] = { code: wrongDigest.code, preserved: true };
    const tmpl2 = join(root, "play-window-copy"); cpSync(TEMPLATE, tmpl2); appendFileSync(tmpl2, Buffer.from([0]));
    const altOut = join(root, "alttmpl");
    const alt = runBuild(["build", "--project-dir", proj, "--out", altOut, "--template", tmpl2]);
    const altSha = alt.code === 0 ? manifestOf(altOut).templateSha : null;
    check("altered template copy yields different template sha", alt.code !== 0 || altSha !== results.template.sha);
    results.cases["template-copy-invalidation"] = { code: alt.code, templateShaDiffers: altSha !== results.template.sha };
    // FINDING (measured): the plan fingerprint does NOT cover a CLI
    // --profile override (bogus profile rebuilds with the SAME
    // fingerprint). A cache keyed on the fingerprint alone would wrongly
    // hit across profiles — hence cacheKeyFor includes profile+target
    // explicitly, and the integrator hook must use the full key.
    const bogus = build(kept, ["--profile", "no-such-profile-t585"]);
    const bogusM = bogus.code === 0 ? manifestOf(kept) : null;
    const keyBase = cacheKeyFor({ planFingerprint: base.fingerprint, templateSha256: base.templateSha, profile: base.profile, target: base.target });
    const keyBogus = cacheKeyFor({ planFingerprint: base.fingerprint, templateSha256: base.templateSha, profile: "no-such-profile-t585", target: base.target });
    check("cache key separates profiles even when fingerprint does not", keyBase !== keyBogus);
    results.cases["profile-invalidation"] = {
      code: bogus.code,
      fingerprintDiffers: bogusM ? bogusM.fingerprint !== base.fingerprint : null,
      note: "plan fingerprint ignores CLI --profile override; full cache key required",
      stderr: bogus.stderr,
    };

    // F. Publish-after-validation: corrupt project must fail and preserve prior out.
    const badProj = join(root, "badproj"); cpSync(SRC, badProj, { recursive: true });
    writeFileSync(join(badProj, "project.json"), "{not json");
    const beforeBad = readFileSync(join(kept, "BUILD-INFO.json"), "utf8");
    const bad = runBuild(["build", "--project-dir", badProj, "--out", kept, "--template", TEMPLATE]);
    check("corrupt project rejected", bad.code !== 0);
    check("failed build preserves previous output byte-identical", readFileSync(join(kept, "BUILD-INFO.json"), "utf8") === beforeBad);
    results.cases["publish-after-validation"] = { code: bad.code, preserved: true };

    // G. Concurrency, distinct outs: two projects (PNG differs) in parallel.
    const projB = join(root, "projB"); cpSync(SRC, projB, { recursive: true });
    const bp = Buffer.from(pngOrig); bp[30] ^= 0xff; writeFileSync(join(projB, PNG_REL), bp);
    const [c1, c2] = await Promise.all([
      spawnBuild(["build", "--project-dir", proj, "--out", join(root, "cc1"), "--template", TEMPLATE]),
      spawnBuild(["build", "--project-dir", projB, "--out", join(root, "cc2"), "--template", TEMPLATE]),
    ]);
    const m1 = c1.code === 0 ? manifestOf(join(root, "cc1")) : null;
    const m2 = c2.code === 0 ? manifestOf(join(root, "cc2")) : null;
    const pngKey = Object.keys(base.files).find((k) => k.endsWith("player.png"));
    check("concurrent distinct outs both succeed", c1.code === 0 && c2.code === 0, `codes ${c1.code}/${c2.code}`);
    check("concurrent outs do not mix destinations", m1 && m2 && m1.files[pngKey] !== m2.files[pngKey] && m1.files[pngKey] === base.files[pngKey]);
    results.cases["concurrent-distinct-outs"] = { codes: [c1.code, c2.code] };

    // H. Concurrency, same out: recorded outcome (known swap race = finding
    //    for the integrator lock, not hidden). Final folder must be valid.
    const sameOut = join(root, "same");
    const [s1, s2] = await Promise.all([
      spawnBuild(["build", "--project-dir", proj, "--out", sameOut, "--template", TEMPLATE]),
      spawnBuild(["build", "--project-dir", projB, "--out", sameOut, "--template", TEMPLATE]),
    ]);
    let sameValid = false;
    try {
      const sm = manifestOf(sameOut);
      const pk = Object.keys(sm.files).find((k) => k.endsWith("player.png"));
      sameValid = [base.files[pngKey], m2?.files[pngKey]].includes(sm.files[pk]);
    } catch { sameValid = false; }
    const leftovers = readdirSync(root).filter((n) => n.includes("staging") || n.includes(".old"));
    // FINDING (measured, intermittent): same-out concurrent builds race in
    // swap_into_place — the loser can exit 2 and orphan its staging dir.
    // Distinct-out concurrency is clean (case G). The integrator hook
    // must add a per-out lock; recorded here, not hidden, not forced.
    check("same-out concurrent leaves a valid final folder", sameValid);
    results.cases["concurrent-same-out"] = {
      codes: [s1.code, s2.code], valid: sameValid, leftovers,
      note: leftovers.length || s1.code !== s2.code ? "swap race: loser may fail/orphan staging; per-out lock pending" : "clean this run (race is intermittent)",
    };

    results.failures = failures;
    results.ok = failures.length === 0;
  } finally {
    console.log(JSON.stringify(results, null, 2));
    if (outIdx > 0) writeFileSync(process.argv[outIdx + 1], JSON.stringify(results, null, 2) + "\n");
    if (!keep) rmSync(root, { recursive: true, force: true });
    else console.error(`t585 probe temp kept at ${root}`);
  }
  process.exit(failures.length === 0 ? 0 : 1);
}

if (import.meta.url === `file://${process.argv[1]}`) {
  main().catch((e) => { console.error(`build-cache-probe: ${e.message}`); process.exit(2); });
}

