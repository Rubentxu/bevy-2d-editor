// Close a Backlog.md task only with valid gate receipts (TASK-326).
//
// Verifies that BOTH receipts exist and match the current HEAD +
// working-tree fingerprint (same key formula as the TASK-296 quick
// receipt and the TASK-326 contracts receipt):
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
//     --dry-run   verify receipts and print the exact CLI command, mutate nothing
//     --evidence  extra text appended to the receipt evidence line
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";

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
    "Usage: node scripts/backlog-close.mjs TASK-XXX [--dry-run] [--evidence \"<text>\"]",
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

// Same fingerprint as the receipt stages:
//   { git diff HEAD; git status --porcelain; } | sha256sum | cut -c1-64
function currentHeadAndTree() {
  const head = gitBuffer(["rev-parse", "HEAD"]).toString("utf8").trim();
  const payload = Buffer.concat([
    gitBuffer(["diff", "HEAD"]),
    gitBuffer(["status", "--porcelain"]),
  ]);
  const treeKey = createHash("sha256").update(payload).digest("hex").slice(0, 64);
  return { head, treeKey };
}

function checkGate(gate, head, treeKey) {
  const problems = [];
  if (!existsSync(gate.receipt)) {
    problems.push(
      `missing receipt ${gate.receipt}; run: ${gate.run}`,
    );
    return problems;
  }
  let receipt;
  try {
    receipt = JSON.parse(readFileSync(gate.receipt, "utf8"));
  } catch (e) {
    problems.push(`unparseable receipt ${gate.receipt} (${e.message}); run: ${gate.run}`);
    return problems;
  }
  if (receipt.head !== head)
    problems.push(
      `stale receipt ${gate.receipt} for head ${String(receipt.head).slice(0, 12)} (current ${head.slice(0, 12)}); run: ${gate.run}`,
    );
  if (receipt.treeKey !== treeKey)
    problems.push(
      `stale receipt ${gate.receipt} for tree ${String(receipt.treeKey).slice(0, 12)} (current ${treeKey.slice(0, 12)}); run: ${gate.run}`,
    );
  if (receipt.source !== gate.source)
    problems.push(
      `receipt ${gate.receipt} source is ${String(receipt.source)} (expected ${gate.source}); run: ${gate.run}`,
    );
  const checks = Array.isArray(receipt.checks) ? receipt.checks : [];
  for (const required of gate.requiredChecks) {
    if (!checks.includes(required))
      problems.push(
        `receipt ${gate.receipt} lacks required check "${required}"; run: ${gate.run}`,
      );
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
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (a === "--dry-run") dryRun = true;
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

  const { line, argv: editArgv } = planClose(taskId, head, treeKey, evidence);
  console.log(`EVIDENCE ${line}`);
  if (dryRun) {
    console.log(`DRY-RUN would run: backlog ${editArgv.join(" ")}`);
    return 0;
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
