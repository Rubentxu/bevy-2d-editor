#!/usr/bin/env node
/**
 * test-validar-campana-590.mjs — TASK-599 falsifiability test for
 * the hardened campaign validator (scripts/validar-campana-590.mjs).
 *
 * Runs the validator twice over an isolated COPY of the gravity
 * campaign project (--skip-package; binaries must already exist):
 *   baseline  untouched copy -> routes play_scene/replay PASS with
 *             primary evidence, paquete NOT_RUN (never credited),
 *             aggregate PARTIAL (not a silent PASS).
 *   mutated   nivel-3 pickup_1 moved off its platform in the copy
 *             -> accreditation must FALL: nivel-3 routes FAIL,
 *             verdict FAIL naming nivel-3, while nivel-1 still
 *             passes (only the mutated level diverges).
 *
 * Exit 0 = every assertion held. Exit 1 = first failed assertion
 * printed; the temp copy is removed unless --keep is given.
 */
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "..");
const PROJECT = join(repoRoot, "examples/lumi/campana/gravedad/project");
const keep = process.argv.includes("--keep");
const failures = [];
const check = (name, cond, detail = "") => {
  console.log(`${cond ? "ok  " : "FAIL"} ${name}${detail ? ` — ${detail}` : ""}`);
  if (!cond) failures.push(`${name} ${detail}`.trim());
};

for (const bin of ["target/debug/play-scene", "target/debug/play-window"]) {
  if (!existsSync(join(repoRoot, bin))) {
    console.error(`test-validar-590: falta ${bin}; compila: bld rust cargo build -p editor-bevy --bin play-scene --bin play-window`);
    process.exit(1);
  }
}

const work = mkdtempSync(join(tmpdir(), "test-validar590-"));
const cleanup = () => { if (!keep) rmSync(work, { recursive: true, force: true }); };

function runValidator(projectDir, out) {
  const r = spawnSync(process.execPath,
    [join(repoRoot, "scripts/validar-campana-590.mjs"), "--skip-package",
     "--project", projectDir, "--out", out],
    { encoding: "utf8", timeout: 600_000, cwd: repoRoot, maxBuffer: 64 * 1024 * 1024 });
  let evidence = null;
  try { evidence = JSON.parse(readFileSync(out, "utf8")); } catch { /* asserted below */ }
  return { exit: r.status, evidence, stdoutTail: (r.stdout ?? "").trim().split("\n").slice(-4).join(" | ") };
}

try {
  const copyDir = join(work, "project");
  cpSync(PROJECT, copyDir, { recursive: true });

  const base = runValidator(copyDir, join(work, "base.json"));
  check("baseline evidencia escrita", base.evidence !== null, base.stdoutTail);
  if (base.evidence) {
    const ev = base.evidence;
    check("baseline sin primer fallo", ev.first_failure === null, JSON.stringify(ev.first_failure));
    check("baseline veredicto PARTIAL (paquete NOT_RUN no se disfraza de PASS)",
      ev.verdict === "PARTIAL", `verdict=${ev.verdict}`);
    const cells = ev.summary?.route_cells ?? {};
    check("baseline conteos distinguen PASS/NOT_RUN", cells.PASS === 16 && cells.FAIL === 0 && cells.NOT_RUN === 8,
      JSON.stringify(cells));
    check("baseline paquete NOT_RUN x8", ev.summary?.by_route?.paquete?.NOT_RUN === 8);
    check("baseline paquete en superficies NOT_RUN", ev.summary?.not_run_surfaces?.includes("paquete") === true);
    for (const [id, L] of Object.entries(ev.levels)) {
      for (const route of ["play_scene", "replay"]) {
        const rec = L.routes[route];
        check(`${id}/${route} PASS con victoria observada`,
          rec.status === "PASS" && rec.victory_observed === true &&
          rec.primary_evidence?.trace_consumed === true &&
          (rec.primary_evidence?.declared_ticks ?? 0) > 0 &&
          /^[0-9a-f]{64}$/.test(rec.player_sha256 ?? "") &&
          rec.source?.scene_sha256 === L.scene_sha256 &&
          rec.source?.script_sha256 === L.script_sha256,
          `status=${rec.status} victory=${rec.victory_observed}`);
      }
      check(`${id}/paquete NOT_RUN sin evidencia`, L.routes.paquete.status === "NOT_RUN" && L.routes.paquete.victory_observed === false);
      check(`${id} snapshot de carga pre-tick`, L.load_snapshot?.recorded_before_first_tick === true && /^[0-9a-f]{64}$/.test(L.load_snapshot?.sha256 ?? ""));
    }
    check("mutación interna atribuida a pickup_1",
      ev.mutation_check?.status === "PASS" && ev.mutation_check?.attributed_entity === "pickup_1",
      JSON.stringify(ev.mutation_check?.load_snapshot_diff_entities));
    check("mutación de collider atribuida a player",
      ev.collider_mutation_check?.status === "PASS" && ev.collider_mutation_check?.attributed_entity === "player",
      JSON.stringify(ev.collider_mutation_check?.diff_entities));
    check("controles ejercitados completos",
      ev.controls?.status === "PASS" && (ev.controls?.not_exercised ?? []).length === 0,
      (ev.controls?.exercised ?? []).join(","));
    check("ventana NOT_RUN (timeout nunca acredita interacción)", ev.window?.status === "NOT_RUN");
    check("preview-chain nunca FAIL en baseline", ev.preview_chain_test?.status !== "FAIL", ev.preview_chain_test?.status);
  }

  // Deliberate mutation in the temporal copy: pickup_1 of nivel-3
  // off its platform. Accreditation must fall on nivel-3 only.
  const scenePath = join(copyDir, "scenes/nivel-3.scene.json");
  const doc = JSON.parse(readFileSync(scenePath, "utf8"));
  for (const e of doc.entities) {
    if (e.id === "pickup_1") {
      for (const c of e.components) {
        if (c.type_id === "editor.Transform2D") c.values.translation.x = -500;
      }
    }
  }
  writeFileSync(scenePath, JSON.stringify(doc, null, 2) + "\n");

  const mut = runValidator(copyDir, join(work, "mutated.json"));
  check("mutado evidencia escrita", mut.evidence !== null, mut.stdoutTail);
  if (mut.evidence) {
    const ev = mut.evidence;
    check("mutado veredicto FAIL", ev.verdict === "FAIL", `verdict=${ev.verdict}`);
    check("mutado primer fallo en nivel-3", ev.first_failure?.level === "nivel-3",
      JSON.stringify(ev.first_failure));
    check("mutado nivel-3 play_scene FAIL", ev.levels["nivel-3"]?.routes?.play_scene?.status === "FAIL",
      ev.levels["nivel-3"]?.routes?.play_scene?.status_reason ?? "");
    check("mutado nivel-1 play_scene sigue PASS", ev.levels["nivel-1"]?.routes?.play_scene?.status === "PASS");
    check("mutado conteos con FAIL>=1", (ev.summary?.route_cells?.FAIL ?? 0) >= 1,
      JSON.stringify(ev.summary?.route_cells));
  }
} finally {
  if (keep) console.log(`test-validar-590: work conservado en ${work}`);
  cleanup();
}

if (failures.length > 0) {
  console.error(`test-validar-590 FAIL (${failures.length}): ${failures.slice(0, 3).join(" | ")}`);
  process.exit(1);
}
console.log("test-validar-590 PASS (baseline PARTIAL honesto; mutación cae a FAIL en nivel-3)");
