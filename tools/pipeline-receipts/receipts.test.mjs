// TASK-402 proof suite for the CI receipt contract: stable identity
// during execution (start stamp), fail-closed capture errors (never a
// PASS), atomic publication under concurrency, write-failure safety,
// and the single shared validation contract. Run:
//   node --test tools/pipeline-receipts/receipts.test.mjs
// All fixtures are throwaway git repos under os.tmpdir(); nothing here
// touches the real tree, the real receipts, or Backlog.md.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFile, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync,
  rmSync, statSync, writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const execFileP = promisify(execFile);
const TOOLS = dirname(fileURLToPath(import.meta.url));
const REPO = resolve(TOOLS, "..", "..");
const TREE_KEY = join(TOOLS, "tree-key.sh");
const CAPTURE = join(TOOLS, "capture-start-tree.sh");
const RECORD = join(TOOLS, "record-receipt.sh");
const QUICK_CHECK = join(TOOLS, "check-quick-receipt.mjs");
const GENERIC_CHECK = join(TOOLS, "check-receipt.mjs");
const QUICK_SOURCE = "pipelines/ci/quick.pipeline.kts";
const QUICK_CHECKS = ["inventory", "pipelines-validate", "frontend-node-tests", "editor-model-lib"];

function run(cmd, args, opts = {}) {
  const r = spawnSync(cmd, args, { maxBuffer: 64 * 1024 * 1024, ...opts });
  return {
    status: r.status,
    stdout: String(r.stdout ?? ""),
    stderr: String(r.stderr ?? ""),
  };
}
function git(dir, ...args) {
  const r = run("git", args, { cwd: dir });
  assert.equal(r.status, 0, `git ${args.join(" ")} failed: ${r.stderr}`);
  return r.stdout;
}
// Fixture: committed base (.gitignore target/, tracked.txt), then a
// dirty state: modified tracked file + untracked text/binary/non-UTF8
// files + excluded frontend/target residue. Returns the dir path.
function makeFixture(t) {
  const dir = mkdtempSync(join(tmpdir(), "receipts-fixture-"));
  t.after(() => rmSync(dir, { recursive: true, force: true, maxRetries: 3 }));
  git(dir, "init", "-q", "-b", "main");
  git(dir, "config", "user.email", "receipts@test.invalid");
  git(dir, "config", "user.name", "receipts-test");
  git(dir, "config", "commit.gpgsign", "false");
  writeFileSync(join(dir, ".gitignore"), "target/\n");
  writeFileSync(join(dir, "tracked.txt"), "v1\n");
  git(dir, "add", "-A");
  git(dir, "commit", "-q", "-m", "chore: base fixture");
  writeFileSync(join(dir, "tracked.txt"), "v2\n");
  writeFileSync(join(dir, "new-file.txt"), "hello\n");
  writeFileSync(join(dir, "binary.bin"), Buffer.from([0, 255, 1, 254]));
  const badName = Buffer.concat([
    Buffer.from(join(dir, "bad-"), "utf8"),
    Buffer.from([0xff]),
    Buffer.from(".bin", "utf8"),
  ]);
  writeFileSync(badName, "non-utf8 name\n");
  mkdirSync(join(dir, "frontend/target"), { recursive: true });
  writeFileSync(join(dir, "frontend/target/junk.txt"), "build residue excluded from the key\n");
  return dir;
}
function shellTreeKey(dir) {
  return run("bash", [TREE_KEY], { cwd: dir });
}
function splitZBuffer(buf) {
  const out = [];
  let start = 0;
  for (let i = 0; i < buf.length; i++) {
    if (buf[i] === 0) {
      if (i > start) out.push(buf.subarray(start, i));
      start = i + 1;
    }
  }
  if (start < buf.length) out.push(buf.subarray(start));
  return out;
}
// Independent oracle: the former standalone JS fingerprint algorithm
// (pre-TASK-402 backlog-close), reimplemented here only as an oracle
// to prove the canonical shell algorithm byte-identical to it.
// TASK-694: a complete run identity for hand-written fixtures.
function validRun(head, treeKey, source = QUICK_SOURCE) {
  return {
    runId: "run-test-fixture",
    source,
    profile: "quick",
    headStart: head,
    headEnd: head,
    treeKeyStart: treeKey,
    treeKeyEnd: treeKey,
    startedAt: "2026-01-01T00:00:00Z",
    endedAt: "2026-01-01T00:01:00Z",
    targetDir: "/tmp/receipts-target",
    tool: { git: "git version fixture", node: "v-fixture" },
  };
}
function oracleTreeKey(dir) {
  // TASK-694: payload starts with the HEAD line (clean commits differ).
  const head = spawnSync("git", ["rev-parse", "HEAD"], { cwd: dir, maxBuffer: 64 * 1024 * 1024 }).stdout;
  const diff = spawnSync("git", ["diff", "HEAD"], { cwd: dir, maxBuffer: 64 * 1024 * 1024 }).stdout;
  const untracked = spawnSync(
    "git",
    ["ls-files", "--others", "--exclude-standard", "-z", "--", ":(exclude)frontend/target"],
    { cwd: dir, maxBuffer: 64 * 1024 * 1024 },
  ).stdout;
  const parts = [head, diff];
  for (const rel of splitZBuffer(untracked)) {
    const abs = Buffer.concat([Buffer.from(dir + "/", "utf8"), rel]);
    let st;
    try {
      st = statSync(abs);
    } catch {
      continue;
    }
    if (!st.isFile()) continue;
    const hex = createHash("sha256").update(readFileSync(abs)).digest("hex");
    parts.push(Buffer.from(hex + " ", "utf8"), rel, Buffer.from("\n", "utf8"));
  }
  return createHash("sha256").update(Buffer.concat(parts)).digest("hex").slice(0, 64);
}

test("TASK-402 shell tree-key === JS oracle === backlog-close delegation (incl. non-UTF8 untracked name)", async (t) => {
  const dir = makeFixture(t);
  const listed = spawnSync("git", ["ls-files", "--others", "--exclude-standard", "-z"], { cwd: dir }).stdout;
  assert.ok(listed.includes(0xff), "fixture must exercise the non-UTF-8 filename");
  const shell = shellTreeKey(dir);
  assert.equal(shell.status, 0, shell.stderr);
  assert.match(shell.stdout.trim(), /^[0-9a-f]{64}$/);
  assert.equal(shell.stdout.trim(), oracleTreeKey(dir), "shell fingerprint must stay byte-identical to the former JS algorithm");
  const { currentHeadAndTree } = await import(join(REPO, "scripts/backlog-close.mjs"));
  const prevCwd = process.cwd();
  try {
    process.chdir(dir);
    const got = currentHeadAndTree();
    assert.equal(got.treeKey, shell.stdout.trim(), "backlog-close must delegate to the canonical shell algorithm");
    assert.equal(got.head, git(dir, "rev-parse", "HEAD").trim());
  } finally {
    process.chdir(prevCwd);
  }
});

test("TASK-402 tree-key fails closed: unreadable untracked file or non-git dir prints nothing on stdout", (t) => {
  const dir = makeFixture(t);
  const secret = join(dir, "secret.txt");
  writeFileSync(secret, "unreadable during capture\n");
  chmodSync(secret, 0o000);
  try {
    const r = shellTreeKey(dir);
    assert.notEqual(r.status, 0, "unreadable untracked content must not produce a fingerprint");
    assert.equal(r.stdout.trim(), "", `stdout must stay empty on capture failure, got: ${r.stdout}`);
    assert.match(r.stderr, /cannot hash untracked file 'secret\.txt'/);
  } finally {
    chmodSync(secret, 0o644);
  }
  const plain = mkdtempSync(join(tmpdir(), "receipts-nogit-"));
  t.after(() => rmSync(plain, { recursive: true, force: true }));
  const r2 = shellTreeKey(plain);
  assert.notEqual(r2.status, 0);
  assert.equal(r2.stdout.trim(), "");
  assert.match(r2.stderr, /not inside a git work tree/);
});

test("TASK-402 shared contract: weird receipts yield problems, never throws, never PASS", async (t) => {
  const { receiptProblems, readReceipt } = await import(join(TOOLS, "receipt-contract.mjs"));
  const expected = { head: "h1", treeKey: "t1", source: QUICK_SOURCE, requiredChecks: QUICK_CHECKS };
  const codes = (r) => receiptProblems(r, expected).map((p) => p.code);
  assert.deepEqual(codes({ head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: QUICK_CHECKS, run: validRun("h1", "t1") }), []);
  for (const bad of [null, "str", 42, true, []]) {
    assert.deepEqual(codes(bad), ["not-object"], `receipt ${JSON.stringify(bad)}`);
  }
  assert.deepEqual(
    codes({ head: {}, treeKey: null, source: 7, checks: "x" }),
    ["head", "treeKey", "source", "run", "checks", "checks", "checks", "checks"],
  );
  assert.deepEqual(codes({ head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: ["inventory"], run: validRun("h1", "t1") }), ["checks", "checks", "checks"]);
  // TASK-694: old-format / identity-incomplete receipts are never PASS.
  assert.deepEqual(codes({ head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: QUICK_CHECKS }), ["run"]);
  const runCases = [
    [{ ...validRun("h1", "t1"), runId: "" }, "runId"],
    [{ ...validRun("h1", "t1"), headStart: "OTHER" }, "headStart"],
    [{ ...validRun("h1", "t1"), headEnd: "OTHER" }, "headEnd"],
    [{ ...validRun("h1", "t1"), treeKeyStart: "OTHER" }, "treeKeyStart"],
    [{ ...validRun("h1", "t1"), treeKeyEnd: "OTHER" }, "treeKeyEnd"],
    [{ ...validRun("h1", "t1"), source: "elsewhere" }, "run.source"],
    [{ ...validRun("h1", "t1"), profile: "" }, "run.profile"],
    [{ ...validRun("h1", "t1"), targetDir: "" }, "run.targetDir"],
    [{ ...validRun("h1", "t1"), startedAt: "not-a-date" }, "startedAt"],
    [{ ...validRun("h1", "t1"), endedAt: "2025-01-01T00:00:00Z" }, "endedAt"],
    [{ ...validRun("h1", "t1"), tool: null }, "run.tool"],
    [{ ...validRun("h1", "t1"), tool: { git: "", node: "v1" } }, "tool.git"],
    [{ ...validRun("h1", "t1"), tool: { git: "g" } }, "tool.node"],
  ];
  for (const [run, needle] of runCases) {
    const problems = receiptProblems({ head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: QUICK_CHECKS, run }, expected);
    assert.ok(problems.some((p) => p.code === "run" && p.message.includes(needle)), `run case ${needle}: ${JSON.stringify(problems)}`);
  }
  assert.ok(
    receiptProblems(
      { head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: QUICK_CHECKS, run: validRun("h1", "t1") },
      { ...expected, runId: "run-other" },
    ).some((p) => p.code === "run" && p.message.includes("runId mismatch")),
    "expected runId mismatch must be named",
  );
  const dir = mkdtempSync(join(tmpdir(), "receipts-contract-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  assert.equal(readReceipt(join(dir, "missing.json")).problem.code, "missing");
  const broken = join(dir, "broken.json");
  writeFileSync(broken, "{");
  assert.equal(readReceipt(broken).problem.code, "unparseable");
  const nullFile = join(dir, "null.json");
  writeFileSync(nullFile, "null\n");
  const parsed = readReceipt(nullFile);
  assert.equal(parsed.problem, null);
  assert.deepEqual(receiptProblems(parsed.receipt, expected).map((p) => p.code), ["not-object"]);
});

test("TASK-402 check CLIs agree with the contract (silent PASS, named FAIL, no TypeError on null)", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "receipts-cli-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const receiptPath = join(dir, "quick.json");
  writeFileSync(receiptPath, JSON.stringify({ head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: QUICK_CHECKS, run: validRun("h1", "t1") }) + "\n");
  let r = run("node", [QUICK_CHECK, receiptPath, "h1", "t1", "inventory"], { cwd: REPO });
  assert.equal(r.status, 0, r.stderr);
  assert.equal(r.stdout, "", "valid check stays silent");
  r = run("node", [GENERIC_CHECK, receiptPath, "h1", "t1", QUICK_SOURCE, "inventory,pipelines-validate"], { cwd: REPO });
  assert.equal(r.status, 0, r.stderr);
  r = run("node", [GENERIC_CHECK, receiptPath, "h1", "t1", QUICK_SOURCE, "inventory,nope"], { cwd: REPO });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /lacks required check "nope"/);
  writeFileSync(receiptPath, "null\n");
  r = run("node", [QUICK_CHECK, receiptPath, "h1", "t1", "inventory"], { cwd: REPO });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /not a JSON object/);
  assert.doesNotMatch(r.stderr, /TypeError/);
  writeFileSync(receiptPath, "{");
  r = run("node", [QUICK_CHECK, receiptPath, "h1", "t1", "inventory"], { cwd: REPO });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /cannot parse/);
  r = run("node", [QUICK_CHECK, join(dir, "missing.json"), "h1", "t1", "inventory"], { cwd: REPO });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /cannot read/);
  r = run("node", [QUICK_CHECK], { cwd: REPO });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /usage:/);
});

function recordSync(dir, dest, source, checksJson, notrun = "", stamp = "", profile = "", metrics = "") {
  // TASK-694: minting requires a run stamp. Stamp "auto" captures a
  // fresh per-call stamp (unique path, so concurrent writers each own
  // their run) with the mint's source/profile before recording.
  let stampPath = stamp;
  if (stamp === "auto") {
    stampPath = `target/pipeline-receipts/.test-start-${process.pid}-${Math.random().toString(16).slice(2)}.tree`;
    const cap = run("bash", [CAPTURE, stampPath, source, profile || "quick"], { cwd: dir });
    assert.equal(cap.status, 0, `auto capture failed: ${cap.stderr}`);
  }
  return run("bash", [RECORD, dest, source, checksJson, notrun, stampPath, profile, metrics], { cwd: dir });
}

test("TASK-402 atomic publish under concurrency: readers never see a partial receipt; final is one whole payload", async (t) => {
  const { receiptProblems } = await import(join(TOOLS, "receipt-contract.mjs"));
  const dir = makeFixture(t);
  const destRel = "target/pipeline-receipts/quick.json";
  const destAbs = join(dir, destRel);
  const seed = recordSync(dir, destRel, QUICK_SOURCE, '["seed"]', "", "auto");
  assert.equal(seed.status, 0, seed.stderr);
  const head = git(dir, "rev-parse", "HEAD").trim();
  const tree = shellTreeKey(dir).stdout.trim();
  const writers = [];
  for (let i = 0; i < 8; i++) {
    // TASK-694: each concurrent writer owns an isolated run stamp.
    const stamp = `target/pipeline-receipts/.writer-start-${i}.tree`;
    writers.push(
      execFileP("bash", [CAPTURE, stamp, QUICK_SOURCE, "quick"], { cwd: dir }).then(() =>
        execFileP("bash", [RECORD, destRel, QUICK_SOURCE, JSON.stringify([`w${i}`]), "", stamp, "quick"], { cwd: dir }),
      ),
    );
  }
  let writersDone = false;
  const counts = { reads: 0, whole: 0, partial: 0 };
  const reader = (async () => {
    while (!writersDone) {
      try {
        const parsed = JSON.parse(readFileSync(destAbs, "utf8"));
        counts.reads += 1;
        if (parsed && Array.isArray(parsed.checks) && parsed.checks.length === 1 && parsed.head === head && parsed.treeKey === tree) {
          counts.whole += 1;
        } else {
          counts.partial += 1;
        }
      } catch (e) {
        if (e.code !== "ENOENT") counts.partial += 1;
      }
      await new Promise((r) => setTimeout(r, 1));
    }
  })();
  try {
    await Promise.all(writers);
  } finally {
    writersDone = true;
  }
  await reader;
  t.diagnostic(`concurrent readers: reads=${counts.reads} whole=${counts.whole} partial=${counts.partial}`);
  assert.ok(counts.reads > 0, "reader must have polled during publication");
  assert.equal(counts.partial, 0, "no reader may ever observe a truncated/torn receipt");
  const final = JSON.parse(readFileSync(destAbs, "utf8"));
  assert.match(final.checks[0], /^w[0-7]$/, "final receipt is exactly one writer's whole payload");
  assert.deepEqual(receiptProblems(final, { head, treeKey: tree, source: QUICK_SOURCE, requiredChecks: final.checks }), []);
  const leftovers = readdirSync(dirname(destAbs)).filter((n) => n.startsWith(".record-receipt."));
  assert.deepEqual(leftovers, [], "no temp receipts may linger after publish");
});

test("TASK-402 write failures publish nothing and preserve the prior receipt byte-for-byte", (t) => {
  const dir = makeFixture(t);
  const destRel = "target/pipeline-receipts/quick.json";
  const destAbs = join(dir, destRel);
  assert.equal(recordSync(dir, destRel, QUICK_SOURCE, '["seed"]', "", "auto").status, 0);
  const before = readFileSync(destAbs, "utf8");
  // Malformed checks JSON must be caught by producer self-validation.
  let r = recordSync(dir, destRel, QUICK_SOURCE, "not-json", "", "auto");
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /NOT recorded/);
  assert.equal(readFileSync(destAbs, "utf8"), before);
  // Destination is a directory: refuse before touching anything.
  const dirDest = join(dir, "target/pipeline-receipts/a-directory");
  mkdirSync(dirDest, { recursive: true });
  r = recordSync(dir, "target/pipeline-receipts/a-directory", QUICK_SOURCE, '["x"]', "", "auto");
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /is a directory/);
  assert.deepEqual(readdirSync(dirDest), []);
  // Read-only receipt directory: temp creation fails, prior receipt intact.
  // The stamp is captured BEFORE the chmod so the failure under test is
  // record-receipt's own temp creation, not the auto-capture helper's.
  const roStamp = "target/pipeline-receipts/.ro-start.tree";
  assert.equal(run("bash", [CAPTURE, roStamp, QUICK_SOURCE, "quick"], { cwd: dir }).status, 0);
  const receiptDir = dirname(destAbs);
  chmodSync(receiptDir, 0o500);
  try {
    r = recordSync(dir, destRel, QUICK_SOURCE, '["other"]', "", roStamp);
    assert.notEqual(r.status, 0, `stderr was: ${r.stderr}`);
    assert.match(r.stderr, /NOT recorded/);
  } finally {
    chmodSync(receiptDir, 0o755);
  }
  assert.equal(readFileSync(destAbs, "utf8"), before, "failed publish must leave the previous complete receipt untouched");
  const leftovers = readdirSync(receiptDir).filter((n) => n.startsWith(".record-receipt."));
  assert.deepEqual(leftovers, [], "failed publish must clean its temp file");
});

test("TASK-402 start stamp: mid-execution change refuses mint; missing stamp refuses; capture failure leaves no stamp", (t) => {
  const dir = makeFixture(t);
  const destRel = "target/pipeline-receipts/quick.json";
  const destAbs = join(dir, destRel);
  const stampRel = "target/pipeline-receipts/.quick-start.tree";
  const stampAbs = join(dir, stampRel);
  let r = run("bash", [CAPTURE, stampRel], { cwd: dir });
  assert.equal(r.status, 0, r.stderr);
  // TASK-694: the stamp is a per-run JSON identity, not a bare treeKey.
  const stampJson = JSON.parse(readFileSync(stampAbs, "utf8"));
  assert.equal(stampJson.format, "pipeline-run-stamp/v1");
  assert.match(stampJson.runId, /^run-/);
  assert.equal(stampJson.headStart, git(dir, "rev-parse", "HEAD").trim());
  assert.equal(stampJson.treeKeyStart, shellTreeKey(dir).stdout.trim());
  assert.equal(typeof stampJson.startedAt, "string");
  assert.equal(stampJson.profile, "default");
  assert.ok(stampJson.targetDir.endsWith("target"), `targetDir recorded: ${stampJson.targetDir}`);
  assert.match(stampJson.tool.git, /^git version /);
  assert.match(stampJson.tool.node, /^v/);
  assert.match(stampJson.tool.treeKeySha256, /^[0-9a-f]{64}$/);
  assert.match(stampJson.tool.captureStartTreeSha256, /^[0-9a-f]{64}$/);
  assert.ok(existsSync(`${stampAbs}.claim`), "capture claims the stamp slot for its run");
  // Inputs change while the gate "runs": minting must refuse (red site).
  writeFileSync(join(dir, "tracked.txt"), "v3-mid-run-edit\n");
  r = recordSync(dir, destRel, QUICK_SOURCE, JSON.stringify(QUICK_CHECKS), "", stampRel);
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /tree changed during execution/);
  assert.match(r.stderr, /NOT recorded/);
  assert.equal(existsSync(destAbs), false, "no receipt may be minted for a changed tree");
  // Restore the exact captured content: minting succeeds against the stamp.
  writeFileSync(join(dir, "tracked.txt"), "v2\n");
  r = recordSync(dir, destRel, QUICK_SOURCE, JSON.stringify(QUICK_CHECKS), "", stampRel);
  assert.equal(r.status, 0, r.stderr);
  assert.ok(existsSync(destAbs));
  // TASK-694: the receipt carries the stamp's run identity with both
  // extremes, and a successful mint consumes stamp+claim (no re-mint).
  const minted = JSON.parse(readFileSync(destAbs, "utf8"));
  assert.equal(minted.run.runId, stampJson.runId);
  assert.equal(minted.run.headStart, minted.head);
  assert.equal(minted.run.headEnd, minted.head);
  assert.equal(minted.run.treeKeyStart, minted.treeKey);
  assert.equal(minted.run.treeKeyEnd, minted.treeKey);
  assert.equal(minted.run.source, QUICK_SOURCE);
  assert.ok(minted.run.endedAt >= minted.run.startedAt, `${minted.run.startedAt}..${minted.run.endedAt}`);
  assert.equal(existsSync(stampAbs), false, "successful mint consumes its stamp");
  assert.equal(existsSync(`${stampAbs}.claim`), false, "successful mint consumes its claim");
  // Missing stamp at mint time: refuse, prior receipt untouched.
  const before = readFileSync(destAbs, "utf8");
  r = recordSync(dir, destRel, QUICK_SOURCE, JSON.stringify(QUICK_CHECKS), "", "target/pipeline-receipts/.absent-stamp");
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /start stamp .* missing/);
  assert.equal(readFileSync(destAbs, "utf8"), before);
  // Capture failure (unreadable untracked) leaves no stamp behind.
  const secret = join(dir, "secret.txt");
  writeFileSync(secret, "capture must fail\n");
  chmodSync(secret, 0o000);
  const stamp2 = join(dir, "target/pipeline-receipts/.second-stamp");
  try {
    r = run("bash", [CAPTURE, stamp2], { cwd: dir });
    assert.notEqual(r.status, 0);
    assert.equal(existsSync(stamp2), false);
  } finally {
    chmodSync(secret, 0o644);
  }
});

test("TASK-402 backlog-close dry-run over the shared contract: valid passes, null blocked cleanly, capture failure blocked", (t) => {
  const dir = makeFixture(t);
  const head = git(dir, "rev-parse", "HEAD").trim();
  const tree = shellTreeKey(dir).stdout.trim();
  const receiptDir = join(dir, "target/pipeline-receipts");
  mkdirSync(receiptDir, { recursive: true });
  const quickPath = join(receiptDir, "quick.json");
  const contractsPath = join(receiptDir, "contracts.json");
  const writeValid = () => {
    writeFileSync(quickPath, JSON.stringify({ head, treeKey: tree, source: QUICK_SOURCE, checks: QUICK_CHECKS, run: validRun(head, tree) }) + "\n");
    writeFileSync(
      contractsPath,
      JSON.stringify({
        head,
        treeKey: tree,
        source: "pipelines/gates/contracts.pipeline.kts",
        checks: ["workspace-check", "editor-application-tests", "editor-bevy-tests"],
        run: validRun(head, tree, "pipelines/gates/contracts.pipeline.kts"),
      }) + "\n",
    );
  };
  writeValid();
  const close = () => run("node", [join(REPO, "scripts/backlog-close.mjs"), "TASK-402", "--dry-run"], { cwd: dir });
  let r = close();
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /RECEIPT OK quick/);
  assert.match(r.stdout, /RECEIPT OK contracts/);
  assert.match(r.stdout, /DRY-RUN would run: backlog task edit TASK-402/);
  // TASK-694: old-format receipts (no run identity) block the close too.
  writeFileSync(
    contractsPath,
    JSON.stringify({ head, treeKey: tree, source: "pipelines/gates/contracts.pipeline.kts", checks: ["workspace-check", "editor-application-tests", "editor-bevy-tests"] }) + "\n",
  );
  r = close();
  assert.equal(r.status, 1);
  assert.match(r.stderr, /CLOSE BLOCKED gate "contracts": .*lacks run identity/);
  assert.doesNotMatch(r.stdout, /DRY-RUN/);
  writeValid();
  // JSON-null contracts receipt: formerly a TypeError crash; now a clean block.
  writeFileSync(contractsPath, "null\n");
  r = close();
  assert.equal(r.status, 1);
  assert.match(r.stderr, /CLOSE BLOCKED gate "contracts": receipt target\/pipeline-receipts\/contracts\.json is not a JSON object/);
  assert.doesNotMatch(r.stderr, /TypeError/);
  // Capture failure: unreadable untracked file must block, never close.
  writeValid();
  const secret = join(dir, "secret.txt");
  writeFileSync(secret, "blocks fingerprint\n");
  chmodSync(secret, 0o000);
  try {
    r = close();
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /cannot compute HEAD\+tree fingerprint/);
    assert.match(r.stderr, /cannot hash untracked file 'secret\.txt'/);
    assert.doesNotMatch(r.stdout, /DRY-RUN/);
  } finally {
    chmodSync(secret, 0o644);
  }
});

test("TASK-402 selection receipt status over the shared contract (null is unparseable, never valid)", async (t) => {
  const { quickReceiptStatus } = await import(join(TOOLS, "..", "pipeline-inventory/selection.mjs"));
  const dir = mkdtempSync(join(tmpdir(), "receipts-selection-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const receiptDir = join(dir, "target/pipeline-receipts");
  mkdirSync(receiptDir, { recursive: true });
  const receiptPath = join(receiptDir, "quick.json");
  const opts = { head: "h1", treeKey: "t1" };
  assert.equal(quickReceiptStatus(dir, opts).status, "absent");
  writeFileSync(receiptPath, "null\n");
  assert.equal(quickReceiptStatus(dir, opts).status, "unparseable");
  writeFileSync(receiptPath, JSON.stringify({ head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: QUICK_CHECKS, run: validRun("h1", "t1") }));
  assert.equal(quickReceiptStatus(dir, opts).status, "valid");
  // TASK-694: old-format receipt (no run identity) reads stale, never valid.
  writeFileSync(receiptPath, JSON.stringify({ head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: QUICK_CHECKS }));
  assert.equal(quickReceiptStatus(dir, opts).status, "stale");
  writeFileSync(receiptPath, JSON.stringify({ head: "h1", treeKey: "OTHER", source: QUICK_SOURCE, checks: QUICK_CHECKS }));
  assert.equal(quickReceiptStatus(dir, opts).status, "stale");
  writeFileSync(receiptPath, JSON.stringify({ head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: ["inventory"], run: validRun("h1", "t1") }));
  assert.equal(quickReceiptStatus(dir, opts).status, "incomplete");
});

// TASK-694: clean fixture (base commit only, tree clean afterwards).
function makeCleanFixture(t) {
  const dir = mkdtempSync(join(tmpdir(), "receipts-clean-"));
  t.after(() => rmSync(dir, { recursive: true, force: true, maxRetries: 3 }));
  git(dir, "init", "-q", "-b", "main");
  git(dir, "config", "user.email", "receipts@test.invalid");
  git(dir, "config", "user.name", "receipts-test");
  git(dir, "config", "commit.gpgsign", "false");
  writeFileSync(join(dir, ".gitignore"), "target/\n");
  writeFileSync(join(dir, "tracked.txt"), "v1\n");
  git(dir, "add", "-A");
  git(dir, "commit", "-q", "-m", "chore: clean base");
  return dir;
}

test("TASK-694 two different clean commits fingerprint differently; a HEAD move mid-run refuses mint and cross-commit reuse", (t) => {
  const dir = makeCleanFixture(t);
  const destRel = "target/pipeline-receipts/quick.json";
  const destAbs = join(dir, destRel);
  const stampRel = "target/pipeline-receipts/.quick-start.tree";
  const headA = git(dir, "rev-parse", "HEAD").trim();
  const treeA = shellTreeKey(dir).stdout.trim();
  // Mint a complete receipt at clean commit A.
  assert.equal(run("bash", [CAPTURE, stampRel, QUICK_SOURCE, "quick"], { cwd: dir }).status, 0);
  let r = recordSync(dir, destRel, QUICK_SOURCE, JSON.stringify(QUICK_CHECKS), "", stampRel, "quick");
  assert.equal(r.status, 0, r.stderr);
  const receiptA = readFileSync(destAbs, "utf8");
  // Second clean commit B: empty diff, but fingerprint and HEAD differ.
  writeFileSync(join(dir, "tracked.txt"), "v2-clean\n");
  git(dir, "add", "-A");
  git(dir, "commit", "-q", "-m", "chore: clean second");
  const headB = git(dir, "rev-parse", "HEAD").trim();
  const treeB = shellTreeKey(dir).stdout.trim();
  assert.notEqual(headB, headA);
  assert.notEqual(treeB, treeA, "empty diff must still distinguish clean commits (TASK-694)");
  assert.equal(oracleTreeKey(dir), treeB);
  // The A receipt does not validate as evidence for B.
  r = run("node", [QUICK_CHECK, destAbs, headB, treeB, "inventory"], { cwd: REPO });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /invalid/);
  // A run that starts at B and sees HEAD move to C mid-execution cannot mint.
  assert.equal(run("bash", [CAPTURE, stampRel, QUICK_SOURCE, "quick"], { cwd: dir }).status, 0);
  writeFileSync(join(dir, "tracked.txt"), "v3-clean\n");
  git(dir, "add", "-A");
  git(dir, "commit", "-q", "-m", "chore: clean third");
  r = recordSync(dir, destRel, QUICK_SOURCE, JSON.stringify(QUICK_CHECKS), "", stampRel, "quick");
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /HEAD changed during execution/);
  assert.match(r.stderr, /NOT recorded/);
  assert.equal(readFileSync(destAbs, "utf8"), receiptA, "refused mint leaves the prior receipt byte-identical");
});

test("TASK-694 simultaneous runs on one stamp path: second capture refused untouched; isolated stamp paths mint whole receipts", (t) => {
  const dir = makeFixture(t);
  const destRel = "target/pipeline-receipts/quick.json";
  const destAbs = join(dir, destRel);
  const stampRel = "target/pipeline-receipts/.shared-start.tree";
  const stampAbs = join(dir, stampRel);
  assert.equal(run("bash", [CAPTURE, stampRel, QUICK_SOURCE, "quick"], { cwd: dir }).status, 0);
  const firstStamp = readFileSync(stampAbs, "utf8");
  const firstRun = JSON.parse(firstStamp).runId;
  // Second simultaneous run on the same stamp path: refused, no overwrite.
  let r = run("bash", [CAPTURE, stampRel, QUICK_SOURCE, "quick"], { cwd: dir });
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /already claimed by a concurrent run/);
  assert.equal(readFileSync(stampAbs, "utf8"), firstStamp, "refused capture leaves the owner's stamp byte-identical");
  // The owning run still mints; afterwards the path is free for a new run.
  r = recordSync(dir, destRel, QUICK_SOURCE, JSON.stringify(QUICK_CHECKS), "", stampRel, "quick");
  assert.equal(r.status, 0, r.stderr);
  assert.equal(JSON.parse(readFileSync(destAbs, "utf8")).run.runId, firstRun);
  assert.equal(run("bash", [CAPTURE, stampRel, QUICK_SOURCE, "quick"], { cwd: dir }).status, 0);
  assert.notEqual(JSON.parse(readFileSync(stampAbs, "utf8")).runId, firstRun);
  // Isolated paths: two runs mint sequentially; final receipt is one whole run.
  const s1 = "target/pipeline-receipts/.iso1.tree";
  const s2 = "target/pipeline-receipts/.iso2.tree";
  assert.equal(run("bash", [CAPTURE, s1, QUICK_SOURCE, "quick"], { cwd: dir }).status, 0);
  assert.equal(run("bash", [CAPTURE, s2, QUICK_SOURCE, "quick"], { cwd: dir }).status, 0);
  const run1 = JSON.parse(readFileSync(join(dir, s1), "utf8")).runId;
  const run2 = JSON.parse(readFileSync(join(dir, s2), "utf8")).runId;
  assert.notEqual(run1, run2);
  assert.equal(recordSync(dir, destRel, QUICK_SOURCE, '["iso-1"]', "", s1, "quick").status, 0);
  assert.equal(recordSync(dir, destRel, QUICK_SOURCE, '["iso-2"]', "", s2, "quick").status, 0);
  const final = JSON.parse(readFileSync(destAbs, "utf8"));
  assert.deepEqual(final.checks, ["iso-2"]);
  assert.equal(final.run.runId, run2, "last whole publish wins; no torn or foreign evidence");
  assert.equal(existsSync(join(dir, s1)), false);
  assert.equal(existsSync(join(dir, s2)), false);
});

test("TASK-694 mint guards: no stamp, legacy bare-treeKey stamp, tampered claim, source/profile mismatch all refuse without touching dest", (t) => {
  const dir = makeFixture(t);
  const destRel = "target/pipeline-receipts/quick.json";
  const destAbs = join(dir, destRel);
  const stampRel = "target/pipeline-receipts/.guard-start.tree";
  const stampAbs = join(dir, stampRel);
  // No stamp at all: usage failure, nothing published.
  let r = recordSync(dir, destRel, QUICK_SOURCE, '["x"]', "", "");
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /usage:/);
  assert.equal(existsSync(destAbs), false);
  assert.equal(run("bash", [CAPTURE, stampRel, QUICK_SOURCE, "quick"], { cwd: dir }).status, 0);
  const goodStamp = readFileSync(stampAbs, "utf8");
  const goodClaim = readFileSync(`${stampAbs}.claim`, "utf8");
  // Legacy bare-treeKey stamp content is not a TASK-694 identity.
  writeFileSync(stampAbs, shellTreeKey(dir).stdout);
  r = recordSync(dir, destRel, QUICK_SOURCE, '["x"]', "", stampRel, "quick");
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /not a pipeline-run-stamp\/v1/);
  assert.equal(existsSync(destAbs), false);
  writeFileSync(stampAbs, goodStamp);
  // Tampered claim: the stamp's run no longer owns the slot.
  writeFileSync(`${stampAbs}.claim`, "run-bogus 1\n");
  r = recordSync(dir, destRel, QUICK_SOURCE, '["x"]', "", stampRel, "quick");
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /claim mismatch/);
  assert.equal(existsSync(destAbs), false);
  writeFileSync(`${stampAbs}.claim`, goodClaim);
  // Evidence-origin and profile mismatches refuse; the stamp survives both.
  r = recordSync(dir, destRel, "pipelines/gates/contracts.pipeline.kts", '["x"]', "", stampRel, "quick");
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /evidence origin mismatch/);
  r = recordSync(dir, destRel, QUICK_SOURCE, '["x"]', "", stampRel, "contracts");
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /profile mismatch/);
  assert.equal(existsSync(destAbs), false);
  assert.equal(existsSync(stampAbs), true, "refused mints do not consume the stamp");
  // The intact stamp still mints.
  r = recordSync(dir, destRel, QUICK_SOURCE, JSON.stringify(QUICK_CHECKS), "", stampRel, "quick");
  assert.equal(r.status, 0, r.stderr);
  assert.ok(existsSync(destAbs));
});

// TASK-717: superset accreditation over the shared contract.
const SUPERSET_CHECK = join(TOOLS, "check-superset-receipt.mjs");
const CONTRACTS_SOURCE = "pipelines/gates/contracts.pipeline.kts";

test("TASK-717 superset accredits subset only same revision/target/profile/features; subset, failure and NOT_RUN never reused", async (t) => {
  const { coverageProblems, CHECK_COVERAGE } = await import(join(TOOLS, "receipt-contract.mjs"));
  const contractsChecks = ["editor-model-tests", "editor-application-tests", "gallery-corpus"];
  const receipt = (over = {}) => ({
    head: "h1", treeKey: "t1", source: CONTRACTS_SOURCE, checks: contractsChecks,
    run: validRun("h1", "t1", CONTRACTS_SOURCE), ...over,
  });
  const exp = { head: "h1", treeKey: "t1", source: CONTRACTS_SOURCE };
  const msgs = (ps) => ps.map((p) => p.message).join("; ");
  // A superset check accredits its subsets at the same revision.
  assert.deepEqual(coverageProblems(receipt(), exp, { requiredCheck: "editor-model-lib", viaChecks: ["editor-model-tests"] }), []);
  assert.deepEqual(coverageProblems(receipt(), exp, { requiredCheck: "gallery-corpus", viaChecks: ["editor-application-tests"] }), []);
  assert.deepEqual(
    coverageProblems(receipt(), exp, { requiredCheck: "editor-model-lib", viaChecks: ["editor-model-tests"], targetDir: "/tmp/receipts-target" }),
    [],
    "matching targetDir accredits",
  );
  // A subset never accredits its superset: the test list is not satisfied.
  const quick = { head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: QUICK_CHECKS, run: validRun("h1", "t1") };
  let probs = coverageProblems(quick, { head: "h1", treeKey: "t1", source: QUICK_SOURCE }, { requiredCheck: "editor-model-tests", viaChecks: ["editor-model-lib"] });
  assert.ok(probs.some((p) => p.code === "coverage" && p.message.includes("editor-model:tests")), msgs(probs));
  assert.ok(probs.some((p) => p.code === "coverage" && p.message.includes("editor-model:doc")), msgs(probs));
  // Different revision or source never accredits.
  assert.ok(coverageProblems(receipt(), { ...exp, head: "OTHER" }, { requiredCheck: "editor-model-lib", viaChecks: ["editor-model-tests"] }).some((p) => p.code === "head"));
  assert.ok(coverageProblems(receipt(), { ...exp, treeKey: "OTHER" }, { requiredCheck: "editor-model-lib", viaChecks: ["editor-model-tests"] }).some((p) => p.code === "treeKey"));
  assert.ok(coverageProblems(receipt(), { ...exp, source: QUICK_SOURCE }, { requiredCheck: "editor-model-lib", viaChecks: ["editor-model-tests"] }).some((p) => p.code === "source"));
  // Failure is never reused: absent accrediting check, or tampered into
  // checks[] while also recorded NOT_RUN.
  probs = coverageProblems(receipt({ checks: ["gallery-corpus"] }), exp, { requiredCheck: "editor-model-lib", viaChecks: ["editor-model-tests"] });
  assert.ok(probs.some((p) => p.code === "checks" && p.message.includes('"editor-model-tests"')), msgs(probs));
  probs = coverageProblems(
    receipt({ notRun: [{ check: "editor-model-tests", status: "NOT_RUN", testsExecuted: 0, testsNotRun: 16 }] }),
    exp,
    { requiredCheck: "editor-model-lib", viaChecks: ["editor-model-tests"] },
  );
  assert.ok(probs.some((p) => p.code === "coverage" && /never reused/.test(p.message)), msgs(probs));
  // Wrong target dir never accredits.
  probs = coverageProblems(receipt(), exp, { requiredCheck: "editor-model-lib", viaChecks: ["editor-model-tests"], targetDir: "/tmp/other-target" });
  assert.ok(probs.some((p) => p.code === "coverage" && p.message.includes("targetDir mismatch")), msgs(probs));
  // The union of two checks can satisfy the segment list (synthetic registry).
  const seg = (segments, extra = {}) => ({ segments, cargoProfile: "dev", features: "default", ...extra });
  const unionReg = { req: seg(["a", "b"]), v1: seg(["a"]), v2: seg(["b"]) };
  assert.deepEqual(
    coverageProblems(receipt({ checks: ["v1", "v2"] }), exp, { requiredCheck: "req", viaChecks: ["v1", "v2"], registry: unionReg }),
    [],
  );
  // Profile/features mismatch never accredits: release evidence is not
  // interchangeable with dev evidence (full gate mints no receipt).
  probs = coverageProblems(
    receipt({ checks: ["v1"] }), exp,
    { requiredCheck: "req", viaChecks: ["v1"], registry: { req: seg(["a"]), v1: seg(["a"], { cargoProfile: "release" }) } },
  );
  assert.ok(probs.some((p) => p.code === "coverage" && /cargo profile mismatch.*release/.test(p.message)), msgs(probs));
  probs = coverageProblems(
    receipt({ checks: ["v1"] }), exp,
    { requiredCheck: "req", viaChecks: ["v1"], registry: { req: seg(["a"]), v1: seg(["a"], { features: "all" }) } },
  );
  assert.ok(probs.some((p) => p.code === "coverage" && /features mismatch/.test(p.message)), msgs(probs));
  // Unknown checks refuse instead of defaulting to a PASS.
  probs = coverageProblems(receipt(), exp, { requiredCheck: "nope", viaChecks: ["editor-model-tests"] });
  assert.ok(probs.some((p) => p.code === "coverage" && /no coverage registry entry/.test(p.message)), msgs(probs));
  // Registry pins: every accreditable check is dev/default, the gallery
  // segment lives inside editor-application-tests, and the full gate's
  // release workspace step is not an accreditation source at all.
  for (const [name, cov] of Object.entries(CHECK_COVERAGE)) {
    assert.equal(cov.cargoProfile, "dev", `${name} must be dev profile`);
    assert.equal(cov.features, "default", `${name} must be default features`);
  }
  assert.deepEqual(CHECK_COVERAGE["editor-model-lib"].segments, ["editor-model:lib"]);
  assert.ok(CHECK_COVERAGE["editor-application-tests"].segments.includes("editor-application:gallery_corpus"));
  assert.ok(!("rust-workspace" in CHECK_COVERAGE), "full gate publishes no receipt and accredits nothing");
});

test("TASK-717 superset CLI (silent PASS, named FAIL) and pipeline wiring pins keep focal routes and check identities", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "receipts-superset-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const receiptPath = join(dir, "contracts.json");
  const writeContracts = (checks, extra = {}) => writeFileSync(
    receiptPath,
    JSON.stringify({ head: "h1", treeKey: "t1", source: CONTRACTS_SOURCE, checks, run: validRun("h1", "t1", CONTRACTS_SOURCE), ...extra }) + "\n",
  );
  writeContracts(["editor-model-tests", "editor-application-tests", "gallery-corpus"]);
  let r = run("node", [SUPERSET_CHECK, receiptPath, "h1", "t1", CONTRACTS_SOURCE, "editor-model-lib", "editor-model-tests", "/tmp/receipts-target"], { cwd: REPO });
  assert.equal(r.status, 0, r.stderr);
  assert.equal(r.stdout, "", "valid superset accreditation stays silent");
  r = run("node", [SUPERSET_CHECK, receiptPath, "h1", "t1", CONTRACTS_SOURCE, "editor-model-lib", "editor-model-tests", "/tmp/other-target"], { cwd: REPO });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /targetDir mismatch/);
  // Subset receipt cannot accredit the superset check.
  writeContracts(["editor-model-lib"]);
  r = run("node", [SUPERSET_CHECK, receiptPath, "h1", "t1", CONTRACTS_SOURCE, "editor-model-tests", "editor-model-lib"], { cwd: REPO });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /editor-model:tests/);
  assert.match(r.stderr, /editor-model:doc/);
  r = run("node", [SUPERSET_CHECK, join(dir, "missing.json"), "h1", "t1", CONTRACTS_SOURCE, "editor-model-lib", "editor-model-tests"], { cwd: REPO });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /cannot read/);
  r = run("node", [SUPERSET_CHECK], { cwd: REPO });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /usage:/);
  // Wiring pins: registry and pipeline text cannot drift silently, the
  // focal/mandatory routes survive, and every check identity stays in
  // its gate's receipt checks[] (metrics/receipts per check preserved).
  const quickText = readFileSync(join(REPO, "pipelines/ci/quick.pipeline.kts"), "utf8");
  const contractsText = readFileSync(join(REPO, "pipelines/gates/contracts.pipeline.kts"), "utf8");
  assert.match(quickText, /check-superset-receipt\.mjs/);
  assert.match(quickText, /cargo test -p editor-model --lib --locked/, "quick focal lib route preserved");
  assert.match(quickText, /"editor-model-lib"/, "quick receipt keeps the editor-model-lib check identity");
  assert.match(contractsText, /check-quick-receipt\.mjs target\/pipeline-receipts\/quick\.json[^\n]*editor-model-lib/, "contracts partial route keys on the quick lib check");
  assert.match(contractsText, /cargo test -p editor-model --locked/, "contracts full editor-model fallback preserved");
  assert.match(contractsText, /cargo test -p editor-model --doc --locked/, "contracts disjoint remainder includes doctests");
  assert.match(contractsText, /\.editor-application-tests\.status/, "gallery evidence status file wired");
  assert.match(contractsText, /cargo test -p editor-application --test gallery_corpus --locked/, "gallery focal route preserved (inventory wiring)");
  assert.match(contractsText, /"editor-model-tests"/, "contracts receipt keeps editor-model-tests identity");
  assert.match(contractsText, /"gallery-corpus"/, "contracts receipt keeps gallery-corpus identity");
  assert.match(contractsText, /"editor-application-tests"/, "contracts receipt keeps editor-application-tests identity");
});

test("TASK-727 per-check metrics: coherent entries pass, incoherent entries are named problems (never a silent PASS)", async (t) => {
  const { receiptProblems, checkMetricsProblems } = await import(join(TOOLS, "receipt-contract.mjs"));
  const expected = { head: "h1", treeKey: "t1", source: QUICK_SOURCE, requiredChecks: QUICK_CHECKS };
  const base = { head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: QUICK_CHECKS, run: validRun("h1", "t1") };
  const env = { platform: "linux", arch: "x64", node: "v25.9.0", load1: 2.5 };
  const good = {
    ...base,
    notRun: [{ check: "opensandbox-provider-tests", status: "NOT_RUN", testsExecuted: 0, testsNotRun: 16 }],
    checkMetrics: [
      { check: "inventory", status: "PASS", durationS: 0.3, memoryMaxRssKb: 51200, profile: "quick", coldWarm: "warm", environment: env },
      { check: "opensandbox-provider-tests", status: "NOT_RUN", durationS: null, memoryMaxRssKb: null, coldWarm: null },
    ],
  };
  assert.deepEqual(receiptProblems(good, expected), [], "coherent PASS/NOT_RUN metrics validate clean");
  assert.deepEqual(checkMetricsProblems({ ...base }), [], "absent metrics stay valid (older receipts)");
  const named = (receipt, needle) =>
    assert.ok(
      receiptProblems(receipt, expected).some((p) => p.code === "checkMetrics" && p.message.includes(needle)),
      `${needle}: ${JSON.stringify(receiptProblems(receipt, expected))}`,
    );
  named({ ...base, checkMetrics: "x" }, "not an array");
  named({ ...base, checkMetrics: [{ check: "inventory", status: "OK", durationS: 1, memoryMaxRssKb: null }] }, "status OK");
  named({ ...base, checkMetrics: [{ check: "inventory", status: "PASS", durationS: -1, memoryMaxRssKb: null }] }, "durationS -1");
  named({ ...base, checkMetrics: [{ check: "inventory", status: "PASS", durationS: null, memoryMaxRssKb: null }] }, "measured durationS");
  named({ ...base, checkMetrics: [{ check: "inventory", status: "PASS", memoryMaxRssKb: null }] }, "durationS is required");
  named({ ...base, checkMetrics: [{ check: "inventory", status: "PASS", durationS: 1, memoryMaxRssKb: 0 }] }, "memoryMaxRssKb 0");
  named({ ...base, checkMetrics: [{ check: "inventory", status: "PASS", durationS: 1 }] }, "memoryMaxRssKb is required");
  named({ ...base, checkMetrics: [{ check: "inventory", status: "PASS", durationS: 1, memoryMaxRssKb: null, coldWarm: "hot" }] }, 'coldWarm hot');
  named({ ...base, checkMetrics: [{ check: "inventory", status: "PASS", durationS: 1, memoryMaxRssKb: null }, { check: "inventory", status: "PASS", durationS: 2, memoryMaxRssKb: null }] }, "duplicate metric");
  named({ ...base, checkMetrics: [{ check: "nope", status: "PASS", durationS: 1, memoryMaxRssKb: null }] }, "absent from checks[]");
  named({ ...base, checkMetrics: [{ check: "inventory", status: "FAIL", durationS: 1, memoryMaxRssKb: null }] }, "listed in checks[]");
  named({ ...base, checkMetrics: [{ check: "opensandbox-provider-tests", status: "NOT_RUN", durationS: 3, memoryMaxRssKb: null }] }, "NOT_RUN entries carry durationS null");
  named({ ...base, checkMetrics: [{ check: "opensandbox-provider-tests", status: "NOT_RUN", durationS: null, memoryMaxRssKb: null }] }, "without a matching notRun[] entry");
});

test("TASK-727 single aggregator: median/p95 over PASS only, FAIL/NOT_RUN counted, variants and profiles never pool", async () => {
  const { aggregateCheckMetrics, summarizeDurations } = await import(join(TOOLS, "receipt-contract.mjs"));
  assert.equal(summarizeDurations([]), null);
  assert.equal(summarizeDurations("x"), null);
  assert.deepEqual(summarizeDurations([5]), { count: 1, minS: 5, medianS: 5, p95S: 5, maxS: 5 });
  const receipt = (checkMetrics, profile = "quick") => ({ run: { profile }, checkMetrics });
  const m = (over) => ({ check: "editor-model-lib", status: "PASS", durationS: 1, memoryMaxRssKb: null, coldWarm: "warm", environment: { platform: "linux", arch: "x64" }, ...over });
  const groups = aggregateCheckMetrics([
    receipt([m({ durationS: 1, memoryMaxRssKb: 1000 })]),
    receipt([m({ durationS: 2, memoryMaxRssKb: 3000 })]),
    receipt([m({ durationS: 3, memoryMaxRssKb: null })]),
    receipt([m({ durationS: 4, memoryMaxRssKb: 2000 })]),
    receipt([m({ status: "FAIL", durationS: 99, memoryMaxRssKb: 9999 })]),
    receipt([{ check: "editor-model-lib", status: "NOT_RUN", durationS: null, memoryMaxRssKb: null, coldWarm: "warm", environment: { platform: "linux", arch: "x64" } }]),
    receipt([m({ durationS: 50, coldWarm: "cold" })]),
    receipt([m({ durationS: 60 })], "contracts"),
    receipt([m({ durationS: 70, environment: { platform: "darwin", arch: "arm64" } })]),
    receipt([{ check: "inventory", status: "PASS", durationS: 0.3, memoryMaxRssKb: null }]),
    null,
    "junk",
    receipt([{ check: "", status: "PASS", durationS: 1, memoryMaxRssKb: null }, { check: "bad", status: "PASS", durationS: 1, memoryMaxRssKb: null }, { check: "bad", status: "PASS", durationS: 9, memoryMaxRssKb: null }]),
  ]);
  const warm = groups.find((g) => g.check === "editor-model-lib" && g.coldWarm === "warm" && g.profile === "quick" && g.environment.platform === "linux");
  assert.ok(warm, JSON.stringify(groups));
  assert.equal(warm.samples, 6, "4 PASS + 1 FAIL + 1 NOT_RUN samples recorded");
  assert.deepEqual(warm.statuses, { PASS: 4, FAIL: 1, NOT_RUN: 1 });
  assert.deepEqual(warm.duration, { count: 4, minS: 1, medianS: 2.5, p95S: 4, maxS: 4 }, "FAIL 99s never enters the PASS distribution");
  assert.deepEqual(warm.memory, { count: 3, maxRssKb: 3000, medianRssKb: 2000 });
  assert.deepEqual(warm.segments, ["editor-model:lib"], "semantic cohort carried from CHECK_COVERAGE (TASK-717)");
  assert.equal(warm.cargoProfile, "dev");
  const cold = groups.find((g) => g.check === "editor-model-lib" && g.coldWarm === "cold");
  assert.deepEqual(cold.duration, { count: 1, minS: 50, medianS: 50, p95S: 50, maxS: 50 }, "cold never pools with warm");
  assert.equal(cold.memory, null, "unobserved memory stays null, never fabricated");
  assert.ok(groups.some((g) => g.check === "editor-model-lib" && g.profile === "contracts"), "different profile is its own group");
  assert.ok(groups.some((g) => g.check === "editor-model-lib" && g.environment.platform === "darwin"), "different environment is its own group");
  const bad = groups.find((g) => g.check === "bad");
  assert.equal(bad.samples, 1, "duplicate metric within one receipt counted once");
  assert.equal(bad.duration.medianS, 1);
});

test("TASK-727 record-receipt mints coherent checkMetrics and refuses incoherent ones byte-identical", (t) => {
  const dir = makeFixture(t);
  const destRel = "target/pipeline-receipts/quick.json";
  const destAbs = join(dir, destRel);
  const metrics = JSON.stringify([
    { check: "inventory", status: "PASS", durationS: 0.25, memoryMaxRssKb: 40960, profile: "quick", coldWarm: "warm", environment: { platform: "linux", arch: "x64", node: "v1", load1: 1.25 } },
  ]);
  const ok = recordSync(dir, destRel, QUICK_SOURCE, '["inventory"]', "", "auto", "quick", `,"checkMetrics":${metrics}`);
  assert.equal(ok.status, 0, ok.stderr);
  const minted = JSON.parse(readFileSync(destAbs, "utf8"));
  assert.deepEqual(minted.checkMetrics, JSON.parse(metrics));
  const before = readFileSync(destAbs, "utf8");
  // PASS metric for a check absent from checks[]: self-validation refuses.
  const bad = recordSync(
    dir, destRel, QUICK_SOURCE, '["inventory"]', "", "auto", "quick",
    ',"checkMetrics":[{"check":"nope","status":"PASS","durationS":1,"memoryMaxRssKb":null}]',
  );
  assert.notEqual(bad.status, 0);
  assert.match(bad.stderr, /NOT recorded/);
  assert.equal(readFileSync(destAbs, "utf8"), before, "refused mint leaves the prior receipt byte-identical");
  const broken = recordSync(dir, destRel, QUICK_SOURCE, '["inventory"]', "", "auto", "quick", ',"checkMetrics":[{');
  assert.notEqual(broken.status, 0);
  assert.match(broken.stderr, /check-metrics fragment is not valid JSON/);
  assert.equal(readFileSync(destAbs, "utf8"), before);
  // TASK-727: the notRun fragment had the same sentinel-key bug
  // (minted notRun:1, evidence lost); the minted receipt now carries
  // the fragment's array verbatim.
  const notrunEntries = [{ check: "opensandbox-provider-tests", status: "NOT_RUN", testsExecuted: 0, testsNotRun: 16 }];
  const withNotRun = recordSync(dir, destRel, QUICK_SOURCE, '["inventory"]', `,"notRun":${JSON.stringify(notrunEntries)}`, "auto", "quick");
  assert.equal(withNotRun.status, 0, withNotRun.stderr);
  assert.deepEqual(JSON.parse(readFileSync(destAbs, "utf8")).notRun, notrunEntries);
});
