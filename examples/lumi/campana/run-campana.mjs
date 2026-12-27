#!/usr/bin/env node
/**
 * TASK-569 [LUMI-15] — campaign runner: chains the eight Lumi
 * levels door-to-door and persists progress after every level.
 *
 * There is no in-engine door->next-scene transition (the TASK-568
 * gap named in campana.json), so this runner is the campaign-level
 * surface: a win in level N (the player reaches its Goal with every
 * pickup, proven by the real `play-scene` binary over the level's
 * committed win script) unlocks level N+1 as a separate scene with
 * the player respawned at its authored spawn. Progress lands in
 * `progreso.json` (beside this script unless --out) after EACH
 * level, so a failure stops the chain without losing earlier wins;
 * rerunning resumes (completed levels are skipped).
 *
 * Usage:
 *   node run-campana.mjs [--play-scene PATH] [--out PATH]
 *                        [--from nivel-N] [--force]
 *
 * --play-scene defaults to $PLAY_SCENE_BIN, then
 * <repo>/target/debug/play-scene, then .../release/play-scene.
 * --from nivel-N (re)starts the chain at that level, clearing its
 * and later levels' completion. --force replays everything.
 *
 * Exit 0 = every level completed in order. Exit 1 = a level did
 * not win (progress up to the previous level is already saved).
 */
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "../../..");
const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : dflt;
};
const has = (name) => args.includes(name);

function locatePlayScene() {
  const explicit = opt("--play-scene", process.env.PLAY_SCENE_BIN);
  if (explicit) return resolve(explicit);
  for (const profile of ["debug", "release"]) {
    const candidate = join(repoRoot, "target", profile, "play-scene");
    if (existsSync(candidate)) return candidate;
  }
  return join(repoRoot, "target", "debug", "play-scene");
}

const catalog = JSON.parse(readFileSync(join(here, "campana.json"), "utf8"));
const outPath = resolve(opt("--out", join(here, "progreso.json")));
const playScene = locatePlayScene();
const log = (msg) => console.log(`TASK569[campana] ${msg}`);

let progress = { campaign: catalog.campaign, levels: {} };
if (existsSync(outPath) && !has("--force")) {
  try {
    progress = JSON.parse(readFileSync(outPath, "utf8"));
    progress.levels ??= {};
  } catch {
    log(`existing ${outPath} is unreadable; starting fresh`);
  }
}
const from = opt("--from", null);
let reachedFrom = from === null;
const save = () => writeFileSync(outPath, JSON.stringify(progress, null, 2) + "\n");

log(`play-scene=${playScene} progreso=${outPath}${from ? ` from=${from}` : ""}`);
for (const level of catalog.levels) {
  if (level.id === from) reachedFrom = true;
  const previous = progress.levels[level.id];
  if (reachedFrom && previous?.completed && !has("--force")) {
    log(`${level.id}: already completed (${previous.result}), skipped`);
    continue;
  }
  if (!reachedFrom) {
    log(`${level.id}: before --from ${from}, skipped`);
    continue;
  }
  const scene = join(here, "scenes", `${level.id}.scene.json`);
  const script = join(here, "scripts", `${level.id}.win.txt`);
  const run = spawnSync(playScene, ["--scene", scene, "--script", script], {
    encoding: "utf8",
  });
  const resultLine = (run.stdout ?? "")
    .split("\n")
    .find((l) => l.startsWith("RESULT"));
  if (!resultLine) {
    progress.levels[level.id] = {
      completed: false,
      error: `play-scene exit ${run.status}: ${(run.stderr ?? "").trim()}`,
    };
    save();
    log(`${level.id}: FAILED to run (exit ${run.status}); progress saved`);
    process.exit(1);
  }
  const fields = Object.fromEntries(
    resultLine
      .slice("RESULT ".length)
      .split(" ")
      .filter((p) => p.includes("="))
      .map((p) => p.split(/=(.*)/s).slice(0, 2)),
  );
  const completed = fields.outcome === "win" && run.status === 0;
  progress.levels[level.id] = {
    completed,
    outcome: fields.outcome,
    score: fields.score,
    ticks: Number(fields.ticks),
    result: resultLine,
  };
  save();
  log(`${level.id}: ${resultLine} -> ${completed ? "saved, next unlocked" : "FAILED, chain stops"}`);
  if (!completed) process.exit(1);
}
save();
log(`campaign complete: ${catalog.levels.length}/${catalog.levels.length} levels`);
