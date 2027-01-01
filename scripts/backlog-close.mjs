// Close a Backlog.md task only with valid gate receipts (TASK-326).
//
// Verifies that BOTH receipts exist and match the current HEAD +
// working-tree fingerprint (TASK-402: fingerprint via the single
// canonical tools/pipeline-receipts/tree-key.sh, validation via the
// shared tools/pipeline-receipts/receipt-contract.mjs):
//   target/pipeline-receipts/quick.json     (pipelines/ci/quick.pipeline.kts)
//   target/pipeline-receipts/contracts.json (pipelines/gates/contracts.pipeline.kts)
// Only then runs, via the official CLI:
//   backlog task edit <id> --status Done --append-final-summary "<evidence line>"
// Without a valid receipt for a gate it exits non-zero naming the
// missing gate and the command that mints its receipt. Opt-in tool:
// direct `backlog task edit` use is unchanged. No receipt format of
// its own — it consumes the TASK-296 format as-is.
//
// Usage:
//   node scripts/backlog-close.mjs TASK-XXX [--dry-run] [--evidence "<text>"]
//     [--assessment <json>]
//     --dry-run   verify receipts and print the exact CLI command, mutate nothing
//     --evidence  extra text appended to the receipt evidence line
//     --assessment  delivery-assessment JSON (see below)
//
// Delivery-assessment guard (R07-B1, contract agent-skills a6136fc):
// the producer (delegation_contract.assess_acceptance/project_acceptance)
// emits JSON, so the assessment is consumed from --assessment <json>,
// never scraped from prose (no word regex anywhere below). A task ficha
// may additionally DECLARE applicable obligations in one structured
// fenced block (```delivery-obligations ... ```, JSON): that block is
// only the applicability trigger; verdicts always come from the
// assessment rows. Semantics mirror a6136fc: FAIL/BLOCKED propagate,
// globalVerdict NOT_VERIFIED/NOT_RUN/PARTIAL map to NOT_RUN (blocking
// when any mandatory obligation applies; PASS never compensates),
// PASS on the wrong surface is insufficient (downgraded to NOT_RUN),
// evidenceRefs are required for every row except NOT_RUN. This tool
// does not recompute producer digests and grants no authority (same
// stance as board_crud.delivery_guard); it adds no CI gate — it only
// refuses this local close. Tasks without a declaration block and
// without --assessment keep the receipts-only behavior.
import { spawnSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";
import { receiptFileProblems } from "../tools/pipeline-receipts/receipt-contract.mjs";

const TREE_KEY_SCRIPT = fileURLToPath(new URL("../tools/pipeline-receipts/tree-key.sh", import.meta.url));

const GATES = [
  {
    name: "quick",
    receipt: "target/pipeline-receipts/quick.json",
    source: "pipelines/ci/quick.pipeline.kts",
    run: "bld rust pipelinek run pipelines/ci/quick.pipeline.kts",
    requiredChecks: ["inventory", "pipelines-validate", "frontend-node-tests", "editor-model-lib"],
  },
  {
    name: "contracts",
    receipt: "target/pipeline-receipts/contracts.json",
    source: "pipelines/gates/contracts.pipeline.kts",
    run: "bld rust pipelinek run pipelines/gates/contracts.pipeline.kts",
    requiredChecks: ["workspace-check", "editor-application-tests", "editor-bevy-tests"],
  },
];

function usage() {
  console.error(
    'Usage: node scripts/backlog-close.mjs TASK-XXX [--dry-run] [--evidence "<text>"] [--assessment <json>]',
  );
}

function gitBuffer(args) {
  const r = spawnSync("git", args, { maxBuffer: 64 * 1024 * 1024 });
  if (r.error) throw new Error(`git ${args.join(" ")} failed to run: ${r.error.message}`);
  if (r.status !== 0)
    throw new Error(
      `git ${args.join(" ")} exited ${r.status}: ${String(r.stderr ?? "")}`.trim(),
    );
  return r.stdout; // Buffer
}

// TASK-402: the fingerprint algorithm lives ONLY in
// tools/pipeline-receipts/tree-key.sh (the producer stages' script:
// `git diff HEAD` plus per-untracked-file content hashes, frontend/target
// excluded). This consumer invokes it instead of reimplementing it, so
// shell and JS cannot drift; receipts.test.mjs proves the result
// byte-identical to the former standalone JS algorithm on fixtures
// (incl. non-UTF-8 filenames and unreadable-untracked fail-closed).
// Failures throw: main() turns them into ERROR + exit 1, never a close.
export function currentHeadAndTree() {
  const head = gitBuffer(["rev-parse", "HEAD"]).toString("utf8").trim();
  const r = spawnSync("bash", [TREE_KEY_SCRIPT], { maxBuffer: 1024 * 1024 });
  if (r.error) throw new Error(`tree-key.sh failed to run: ${r.error.message}`);
  if (r.status !== 0)
    throw new Error(
      `tree-key.sh exited ${r.status}: ${String(r.stderr ?? "")}`.trim(),
    );
  const treeKey = String(r.stdout ?? "").trim();
  if (!/^[0-9a-f]{64}$/.test(treeKey))
    throw new Error(`tree-key.sh returned malformed fingerprint ${JSON.stringify(treeKey)}`);
  return { head, treeKey };
}

// TASK-402: validation via the shared contract (receipt-contract.mjs).
// Capture/read/parse errors and JSON-null receipts degrade to named
// problems here, never to a throw or a PASS (the former inline version
// crashed with a TypeError on a `null` receipt).
function checkGate(gate, head, treeKey) {
  const { receipt, problems } = receiptFileProblems(gate.receipt, {
    head,
    treeKey,
    source: gate.source,
    requiredChecks: gate.requiredChecks,
  });
  return problems.map((p) => {
    switch (p.code) {
      case "missing":
        return `missing receipt ${gate.receipt}; run: ${gate.run}`;
      case "head":
        return `stale receipt ${gate.receipt} for head ${String(receipt.head).slice(0, 12)} (current ${head.slice(0, 12)}); run: ${gate.run}`;
      case "treeKey":
        return `stale receipt ${gate.receipt} for tree ${String(receipt.treeKey).slice(0, 12)} (current ${treeKey.slice(0, 12)}); run: ${gate.run}`;
      case "source":
        return `receipt ${gate.receipt} source is ${String(receipt.source)} (expected ${gate.source}); run: ${gate.run}`;
      case "checks":
        return `receipt ${gate.receipt} ${p.message}; run: ${gate.run}`;
      case "not-object":
        return `receipt ${gate.receipt} is not a JSON object; run: ${gate.run}`;
      default:
        return `${p.message}; run: ${gate.run}`;
    }
  });
}

const ROW_STATUSES = new Set(["PASS", "FAIL", "BLOCKED", "NOT_RUN"]);
const GLOBAL_VERDICTS = new Set([
  "PASS", "PASS_VERIFIED", "FAIL", "BLOCKED", "NOT_VERIFIED", "NOT_RUN", "PARTIAL",
]);

// Locate the task ficha under backlog/tasks/ (cwd-relative, like the
// receipts). Absent dir/file means "no declaration" (legacy and
// fixture repos keep receipts-only behavior); a PRESENT but malformed
// declaration block fails closed via returned problems.
export function declaredObligations(taskId) {
  const problems = [];
  const dir = join("backlog", "tasks");
  let names;
  try {
    names = readdirSync(dir);
  } catch {
    return { declared: null, problems };
  }
  const prefix = `task-${taskId.slice(5)} - `;
  const file = names.find((n) => n.startsWith(prefix) && n.endsWith(".md"));
  if (!file) return { declared: null, problems };
  let text;
  try {
    text = readFileSync(join(dir, file), "utf8");
  } catch (e) {
    problems.push(`cannot read task file ${file}: ${e.message}`);
    return { declared: null, problems };
  }
  const blocks = [];
  let current = null;
  for (const line of text.split("\n")) {
    if (current === null && line.trim() === "```delivery-obligations") current = [];
    else if (current !== null && line.trim() === "```") { blocks.push(current.join("\n")); current = null; }
    else if (current !== null) current.push(line);
  }
  if (current !== null) problems.push(`unterminated delivery-obligations block in ${file}`);
  if (blocks.length === 0) return { declared: null, problems };
  if (blocks.length > 1) {
    problems.push(`multiple delivery-obligations blocks in ${file}; exactly one allowed`);
    return { declared: null, problems };
  }
  let parsed;
  try {
    parsed = JSON.parse(blocks[0]);
  } catch (e) {
    problems.push(`delivery-obligations block in ${file} is not valid JSON: ${e.message}`);
    return { declared: null, problems };
  }
  if (!parsed || typeof parsed !== "object" || parsed.schemaVersion !== 1 || !Array.isArray(parsed.obligations)) {
    problems.push(`delivery-obligations block in ${file} must be {schemaVersion:1, obligations:[...]}`);
    return { declared: null, problems };
  }
  if (parsed.taskId !== undefined && parsed.taskId !== taskId) {
    problems.push(`delivery-obligations taskId ${String(parsed.taskId)} != ${taskId}`);
    return { declared: null, problems };
  }
  const declared = new Map();
  for (const row of parsed.obligations) {
    if (!row || typeof row.id !== "string" || !row.id.trim()) {
      problems.push("delivery-obligations row without string id");
      continue;
    }
    if (declared.has(row.id)) problems.push(`duplicate declared obligation ${row.id}`);
    declared.set(row.id, {
      mandatory: row.mandatory === undefined ? true : row.mandatory === true,
      requiredSurface: typeof row.requiredSurface === "string" && row.requiredSurface.trim() ? row.requiredSurface.trim() : undefined,
    });
  }
  return { declared, problems };
}

function rowProblems(label, row) {
  const problems = [];
  if (!ROW_STATUSES.has(row.status)) {
    problems.push(`${label}: invalid status ${JSON.stringify(row.status)}`);
    return problems;
  }
  if (row.status !== "NOT_RUN" && (!Array.isArray(row.evidenceRefs) || row.evidenceRefs.length === 0)) {
    problems.push(`${label}: ${row.status} without evidenceRefs (required except NOT_RUN)`);
  }
  return problems;
}

// Effective status of a PASS row under a required surface (a6136fc):
// wrong or missing surface downgrades PASS to NOT_RUN (insufficient).
function effectiveStatus(row, requiredSurface) {
  if (row.status === "PASS" && requiredSurface && row.surface !== requiredSurface) {
    return { status: "NOT_RUN", wrongSurface: true };
  }
  return { status: row.status, wrongSurface: false };
}

export function evaluateAssessment(taskId, declared, assessment, parseError = null) {
  const problems = [];
  const declaredMandatory = declared ? [...declared.values()].filter((o) => o.mandatory).length : 0;
  if (parseError) return [`cannot load --assessment: ${parseError}`];
  if (assessment === null || assessment === undefined) {
    if (declaredMandatory > 0) {
      problems.push(
        `sin assessment: la ficha declara ${declaredMandatory} obligacion(es) obligatoria(s); pasa --assessment <delivery-assessment.json>`,
      );
    }
    return problems;
  }
  if (typeof assessment !== "object" || Array.isArray(assessment)) {
    return ["assessment is not a JSON object"];
  }
  if (assessment.kind !== undefined && assessment.kind !== "delivery-assessment") {
    problems.push(`assessment kind ${JSON.stringify(assessment.kind)} != "delivery-assessment"`);
  }
  if (assessment.schemaVersion !== undefined && assessment.schemaVersion !== 1) {
    problems.push(`assessment schemaVersion ${JSON.stringify(assessment.schemaVersion)} != 1`);
  }
  if (assessment.taskId !== undefined && assessment.taskId !== taskId) {
    problems.push(`assessment taskId ${String(assessment.taskId)} != ${taskId}`);
  }
  if (assessment.status === "FAIL" || assessment.status === "BLOCKED") {
    problems.push(`assessment status ${assessment.status} (contract priority)`);
  }
  const rows = new Map();
  if (assessment.obligations !== undefined && !Array.isArray(assessment.obligations)) {
    problems.push("assessment obligations must be an array");
  }
  for (const row of assessment.obligations ?? []) {
    if (!row || typeof row.id !== "string" || !row.id.trim()) {
      problems.push("assessment obligation row without string id");
      continue;
    }
    if (rows.has(row.id)) problems.push(`duplicate assessment obligation ${row.id}`);
    rows.set(row.id, row);
    problems.push(...rowProblems(`obligation ${row.id}`, row));
  }
  if (assessment.targetEvidence !== undefined) {
    const t = assessment.targetEvidence;
    if (!t || typeof t !== "object") problems.push("targetEvidence must be an object");
    else problems.push(...rowProblems("targetEvidence", t));
    if (t && (t.status === "FAIL" || t.status === "BLOCKED")) {
      problems.push(`targetEvidence ${t.status} (contract priority)`);
    }
  }
  const anyMandatory =
    declaredMandatory > 0 || [...rows.values()].some((r) => r.mandatory === true);
  if (assessment.globalVerdict !== undefined) {
    const v = assessment.globalVerdict;
    if (!GLOBAL_VERDICTS.has(v)) problems.push(`invalid globalVerdict ${JSON.stringify(v)}`);
    else if (v === "FAIL" || v === "BLOCKED") problems.push(`globalVerdict ${v} (contract priority)`);
    else if ((v === "NOT_VERIFIED" || v === "NOT_RUN" || v === "PARTIAL") && anyMandatory) {
      problems.push(`globalVerdict ${v} maps to NOT_RUN with mandatory obligations applicable`);
    }
  }
  if (declared) {
    for (const [id, decl] of declared) {
      const row = rows.get(id);
      const mandatory = decl.mandatory || (row?.mandatory === true);
      const requiredSurface = decl.requiredSurface ?? row?.requiredSurface;
      if (mandatory) {
        if (!row) {
          problems.push(`obligación obligatoria ${id} sin fila en assessment (sin PASS)`);
        } else if (ROW_STATUSES.has(row.status)) {
          const eff = effectiveStatus(row, requiredSurface);
          if (eff.status !== "PASS") {
            problems.push(
              eff.wrongSurface
                ? `obligación obligatoria ${id}: PASS en superficie ${JSON.stringify(row.surface)} != exigida ${JSON.stringify(requiredSurface)} (insuficiente)`
                : `obligación obligatoria ${id} en ${eff.status} (exigida PASS${requiredSurface ? ` en superficie ${requiredSurface}` : ""})`,
            );
          }
        }
      } else if (row && (row.status === "FAIL" || row.status === "BLOCKED")) {
        problems.push(`obligation ${id} (opcional) en ${row.status} (FAIL/BLOCKED conservan prioridad)`);
      }
    }
  } else {
    for (const [id, row] of rows) {
      if (row.mandatory !== true) {
        if (row.status === "FAIL" || row.status === "BLOCKED") {
          problems.push(`obligation ${id} (opcional) en ${row.status} (FAIL/BLOCKED conservan prioridad)`);
        }
        continue;
      }
      if (!ROW_STATUSES.has(row.status)) continue;
      const eff = effectiveStatus(row, row.requiredSurface);
      if (eff.status !== "PASS") {
        problems.push(
          eff.wrongSurface
            ? `obligación obligatoria ${id}: PASS en superficie ${JSON.stringify(row.surface)} != exigida ${JSON.stringify(row.requiredSurface)} (insuficiente)`
            : `obligación obligatoria ${id} en ${eff.status} (exigida PASS${row.requiredSurface ? ` en superficie ${row.requiredSurface}` : ""})`,
        );
      }
    }
  }
  for (const [id, row] of rows) {
    if (declared && !declared.has(id) && row.mandatory === true) {
      problems.push(`obligación no declarada en ficha marcada obligatoria: ${id}`);
    }
  }
  return problems;
}

export function planClose(taskId, head, treeKey, evidenceExtra = "") {
  const date = new Date().toISOString().slice(0, 10);
  let line =
    `Receipts quick+contracts valid for HEAD ${head.slice(0, 12)} ` +
    `tree ${treeKey.slice(0, 12)}; closed via scripts/backlog-close.mjs ${date}.`;
  if (evidenceExtra) line += ` ${evidenceExtra}`;
  return {
    line,
    argv: ["task", "edit", taskId, "--status", "Done", "--append-final-summary", line],
  };
}

function main(argv) {
  const args = argv.slice(2);
  let taskId = null;
  let dryRun = false;
  let evidence = "";
  let assessmentPath = null;
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (a === "--dry-run") dryRun = true;
    else if (a === "--assessment") {
      if (i + 1 >= args.length) {
        console.error("ERROR: --assessment needs a value");
        usage();
        return 2;
      }
      assessmentPath = args[++i];
    }
    else if (a === "--evidence") {
      if (i + 1 >= args.length) {
        console.error("ERROR: --evidence needs a value");
        usage();
        return 2;
      }
      evidence = args[++i];
    } else if (a === "-h" || a === "--help") {
      usage();
      return 0;
    } else if (!taskId && /^TASK-\d+$/i.test(a)) taskId = a.toUpperCase();
    else {
      console.error(`ERROR: unexpected argument "${a}"`);
      usage();
      return 2;
    }
  }
  if (!taskId) {
    console.error("ERROR: a TASK-<number> id is required");
    usage();
    return 2;
  }

  let head, treeKey;
  try {
    ({ head, treeKey } = currentHeadAndTree());
  } catch (e) {
    console.error(`ERROR: cannot compute HEAD+tree fingerprint: ${e.message}`);
    return 1;
  }
  console.log(`HEAD ${head} tree ${treeKey}`);

  const failures = [];
  // R07-B1: delivery-assessment guard (structured JSON only). Runs
  // alongside the receipt gates; either failure refuses the close.
  const { declared, problems: declaredProblems } = declaredObligations(taskId);
  let assessment = null;
  let assessmentError = null;
  let assessmentNote = "";
  if (assessmentPath) {
    try {
      assessment = JSON.parse(readFileSync(assessmentPath, "utf8"));
      assessmentNote = ` Assessment OK via --assessment ${basename(assessmentPath)}.`;
    } catch (e) {
      assessmentError = `${assessmentPath}: ${e.message}`;
    }
  }
  const assessmentProblems = [
    ...declaredProblems,
    ...evaluateAssessment(taskId, declared, assessment, assessmentError),
  ];
  if (assessmentProblems.length === 0) {
    console.log(
      declared
        ? `ASSESSMENT OK ${taskId}: ${declared.size} declared obligation(s), mandatory set satisfied${assessmentPath ? "" : " (no applicable mandatory obligations)"}`
        : `ASSESSMENT OK ${taskId}: no declared obligations in ficha${assessmentPath ? "" : " and no --assessment given"}`,
    );
  } else {
    for (const p of assessmentProblems) {
      console.error(`ASSESSMENT BLOCKED ${taskId}: ${p}`);
      failures.push(`assessment "${taskId}": ${p}`);
    }
  }
  for (const gate of GATES) {
    const problems = checkGate(gate, head, treeKey);
    if (problems.length === 0) {
      console.log(`RECEIPT OK ${gate.name}: ${gate.receipt} valid for HEAD+tree`);
    } else {
      for (const p of problems) failures.push(`gate "${gate.name}": ${p}`);
    }
  }
  if (failures.length > 0) {
    for (const f of failures) console.error(`CLOSE BLOCKED ${f}`);
    console.error(
      `CLOSE BLOCKED ${taskId}: not closing without valid quick+contracts receipts for current HEAD+tree`,
    );
    return 1;
  }

  const { line, argv: editArgv } = planClose(taskId, head, treeKey, evidence + (assessmentPath ? assessmentNote : ""));
  console.log(`EVIDENCE ${line}`);
  if (dryRun) {
    console.log(`DRY-RUN would run: backlog ${editArgv.join(" ")}`);
    return 0;
  }
  // TASK-402: identity must still hold at mutation time. Recompute
  // HEAD+tree immediately before closing; any drift (edits or commits
  // landing between verification and mutation) blocks the close.
  try {
    const again = currentHeadAndTree();
    if (again.head !== head || again.treeKey !== treeKey) {
      console.error(
        `CLOSE BLOCKED ${taskId}: HEAD+tree changed during verification (was head ${head.slice(0, 12)} tree ${treeKey.slice(0, 12)}, now head ${again.head.slice(0, 12)} tree ${again.treeKey.slice(0, 12)}); receipts no longer describe the current tree, re-run the gates`,
      );
      return 1;
    }
  } catch (e) {
    console.error(`CLOSE BLOCKED ${taskId}: cannot re-verify HEAD+tree fingerprint before closing: ${e.message}`);
    return 1;
  }
  const edit = spawnSync("backlog", editArgv, { stdio: "inherit" });
  if (edit.error) {
    console.error(`ERROR: failed to run backlog CLI: ${edit.error.message}`);
    return 1;
  }
  if (edit.status !== 0) {
    console.error(`ERROR: backlog task edit exited ${edit.status}; task ${taskId} not confirmed closed`);
    return edit.status ?? 1;
  }
  console.log(`CLOSED ${taskId} with quick+contracts receipts for HEAD ${head.slice(0, 12)}`);
  return 0;
}

const isMain = process.argv[1] && import.meta.url === `file://${process.argv[1]}`;
if (isMain) process.exit(main(process.argv));
