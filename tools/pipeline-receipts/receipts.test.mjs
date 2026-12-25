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
function oracleTreeKey(dir) {
  const diff = spawnSync("git", ["diff", "HEAD"], { cwd: dir, maxBuffer: 64 * 1024 * 1024 }).stdout;
  const untracked = spawnSync(
    "git",
    ["ls-files", "--others", "--exclude-standard", "-z", "--", ":(exclude)frontend/target"],
    { cwd: dir, maxBuffer: 64 * 1024 * 1024 },
  ).stdout;
  const parts = [diff];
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
  assert.deepEqual(codes({ head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: QUICK_CHECKS }), []);
  for (const bad of [null, "str", 42, true, []]) {
    assert.deepEqual(codes(bad), ["not-object"], `receipt ${JSON.stringify(bad)}`);
  }
  assert.deepEqual(
    codes({ head: {}, treeKey: null, source: 7, checks: "x" }),
    ["head", "treeKey", "source", "checks", "checks", "checks", "checks"],
  );
  assert.deepEqual(codes({ head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: ["inventory"] }), ["checks", "checks", "checks"]);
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
  writeFileSync(receiptPath, JSON.stringify({ head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: QUICK_CHECKS }) + "\n");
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

function recordSync(dir, dest, source, checksJson, notrun = "", stamp = "") {
  return run("bash", [RECORD, dest, source, checksJson, notrun, stamp], { cwd: dir });
}

test("TASK-402 atomic publish under concurrency: readers never see a partial receipt; final is one whole payload", async (t) => {
  const { receiptProblems } = await import(join(TOOLS, "receipt-contract.mjs"));
  const dir = makeFixture(t);
  const destRel = "target/pipeline-receipts/quick.json";
  const destAbs = join(dir, destRel);
  const seed = recordSync(dir, destRel, QUICK_SOURCE, '["seed"]');
  assert.equal(seed.status, 0, seed.stderr);
  const head = git(dir, "rev-parse", "HEAD").trim();
  const tree = shellTreeKey(dir).stdout.trim();
  const writers = [];
  for (let i = 0; i < 8; i++) {
    writers.push(execFileP("bash", [RECORD, destRel, QUICK_SOURCE, JSON.stringify([`w${i}`]), "", ""], { cwd: dir }));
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
  assert.equal(recordSync(dir, destRel, QUICK_SOURCE, '["seed"]').status, 0);
  const before = readFileSync(destAbs, "utf8");
  // Malformed checks JSON must be caught by producer self-validation.
  let r = recordSync(dir, destRel, QUICK_SOURCE, "not-json");
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /NOT recorded/);
  assert.equal(readFileSync(destAbs, "utf8"), before);
  // Destination is a directory: refuse before touching anything.
  const dirDest = join(dir, "target/pipeline-receipts/a-directory");
  mkdirSync(dirDest, { recursive: true });
  r = recordSync(dir, "target/pipeline-receipts/a-directory", QUICK_SOURCE, '["x"]');
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /is a directory/);
  assert.deepEqual(readdirSync(dirDest), []);
  // Read-only receipt directory: temp creation fails, prior receipt intact.
  const receiptDir = dirname(destAbs);
  chmodSync(receiptDir, 0o500);
  try {
    r = recordSync(dir, destRel, QUICK_SOURCE, '["other"]');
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
  assert.equal(readFileSync(stampAbs, "utf8").trim(), shellTreeKey(dir).stdout.trim());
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
    writeFileSync(quickPath, JSON.stringify({ head, treeKey: tree, source: QUICK_SOURCE, checks: QUICK_CHECKS }) + "\n");
    writeFileSync(
      contractsPath,
      JSON.stringify({
        head,
        treeKey: tree,
        source: "pipelines/gates/contracts.pipeline.kts",
        checks: ["workspace-check", "editor-application-tests", "editor-bevy-tests"],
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
  writeFileSync(receiptPath, JSON.stringify({ head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: QUICK_CHECKS }));
  assert.equal(quickReceiptStatus(dir, opts).status, "valid");
  writeFileSync(receiptPath, JSON.stringify({ head: "h1", treeKey: "OTHER", source: QUICK_SOURCE, checks: QUICK_CHECKS }));
  assert.equal(quickReceiptStatus(dir, opts).status, "stale");
  writeFileSync(receiptPath, JSON.stringify({ head: "h1", treeKey: "t1", source: QUICK_SOURCE, checks: ["inventory"] }));
  assert.equal(quickReceiptStatus(dir, opts).status, "incomplete");
});
