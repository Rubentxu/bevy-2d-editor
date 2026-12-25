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
//     --dry-run   verify receipts and print the exact CLI command, mutate nothing
//     --evidence  extra text appended to the receipt evidence line
import { spawnSync } from "node:child_process";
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
