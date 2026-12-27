#!/usr/bin/env bash
# Packaged-SDK consumer proof (TASK-527, DIST-08).
#
# Builds the @bevy2d/editor-sdk tarball once (`npm pack`, using the
# frontend's locked TypeScript), installs it into an isolated Node
# project OUTSIDE the checkout, and runs real CLI / persistent /
# MCP sessions from the installed package against the native
# binaries extracted from a release candidate (baseline glibc,
# TASK-521). Also proves a version-mismatched binary is rejected
# by name (`incompatible_version`) on every Node transport, that
# a mismatch writes nothing, that errors are not successes, and
# that no server child leaks after dispose.
#
# Usage:
#   scripts/test-sdk-packaged-consumer.sh [candidate-dir]
# CANDIDATE_DIR env overrides the argument; without either, the
# newest candidate under dist/candidates whose manifest version
# equals the SDK package version is used.
#
# Registry publication is NOT_RUN here by design (operator
# scope/token decision, TASK-527 AC#4): this proves consumption
# from the locally built tarball only.
set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PASS=0
FAIL=0
ok() { PASS=$((PASS + 1)); echo "PASS $1"; }
bad() { FAIL=$((FAIL + 1)); echo "FAIL $1 ${2:-}"; }
fatal() { echo "FAIL $1"; echo "SDK PACKAGED CONSUMER PASS=$PASS FAIL=$((FAIL + 1))"; exit 1; }

SDK_VERSION="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["version"])' "$ROOT/frontend/src/sdk/package.json")"
WORKSPACE_VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/p' "$ROOT/Cargo.toml" | sed -n 's/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
[ -n "$SDK_VERSION" ] && [ "$SDK_VERSION" = "$WORKSPACE_VERSION" ] \
  && ok "version-identity sdk=$SDK_VERSION workspace=$WORKSPACE_VERSION" \
  || bad "version-identity sdk=$SDK_VERSION workspace=$WORKSPACE_VERSION"

CANDIDATE_DIR="${1:-${CANDIDATE_DIR:-}}"
if [ -z "$CANDIDATE_DIR" ]; then
  CANDIDATE_DIR="$(SDK_VERSION="$SDK_VERSION" ROOT="$ROOT" python3 - <<'PY'
import json, os, glob
root = os.environ["ROOT"]; ver = os.environ["SDK_VERSION"]
best = None
for mp in glob.glob(os.path.join(root, "dist/candidates/*/CANDIDATE-MANIFEST.json")):
    try:
        m = json.load(open(mp))
    except Exception:
        continue
    if m.get("version") == ver and (best is None or m.get("built_at_utc", "") > best[0]):
        best = (m.get("built_at_utc", ""), os.path.dirname(mp))
print(best[1] if best else "")
PY
)"
fi
[ -n "$CANDIDATE_DIR" ] && [ -f "$CANDIDATE_DIR/CANDIDATE-MANIFEST.json" ] \
  || fatal "candidate-dir not found (pass one or set CANDIDATE_DIR)"
case "$CANDIDATE_DIR" in
  /*) ;;
  *) CANDIDATE_DIR="$ROOT/$CANDIDATE_DIR" ;;
esac
MANIFEST_VERSION="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("version",""))' "$CANDIDATE_DIR/CANDIDATE-MANIFEST.json" 2>/dev/null || true)"
[ "$MANIFEST_VERSION" = "$SDK_VERSION" ] \
  && ok "candidate-manifest version=$MANIFEST_VERSION candidate=$(basename "$CANDIDATE_DIR")" \
  || bad "candidate-manifest version=$MANIFEST_VERSION sdk=$SDK_VERSION"
NATIVE_TARBALL="$(python3 -c 'import json,sys; m=json.load(open(sys.argv[1])); print(next(a["file"] for a in m["artifacts"] if a["role"]=="native-package"))' "$CANDIDATE_DIR/CANDIDATE-MANIFEST.json")"
[ -f "$CANDIDATE_DIR/$NATIVE_TARBALL" ] || fatal "native tarball missing: $CANDIDATE_DIR/$NATIVE_TARBALL"

TMP="$(mktemp -d /tmp/sdk-packed-consumer.XXXXXX)"
trap 'rm -rf "$TMP"' EXIT
echo "consumer workdir: $TMP (removed on exit)"
tar -xzf "$CANDIDATE_DIR/$NATIVE_TARBALL" -C "$TMP"
NATIVE_ROOT="$(tar -tzf "$CANDIDATE_DIR/$NATIVE_TARBALL" | head -n 1 | cut -d/ -f1)"
BIN="$TMP/$NATIVE_ROOT/bin"
[ -x "$BIN/editor-scene-cli" ] \
  || fatal "candidate binaries not extracted at $BIN"

# Baseline pairing (TASK-521): max GLIBC symbol <= 2.39, --version == SDK.
for b in editor-scene-cli editor-sdk-server editor-mcp-server; do
  max="$(objdump -T "$BIN/$b" 2>/dev/null | grep -oE 'GLIBC_[0-9]+\.[0-9]+' | sed 's/GLIBC_//' | sort -V | tail -n 1)"
  if [ -n "$max" ] && [ "$(printf '%s\n2.39\n' "$max" | sort -V | tail -n 1)" = "2.39" ]; then
    ok "baseline-glibc $b max=GLIBC_$max <= 2.39"
  else
    bad "baseline-glibc $b max=${max:-<none>}"
  fi
done
for b in editor-scene-cli editor-sdk-server editor-mcp-server play-scene; do
  out="$(timeout 10 "$BIN/$b" --version 2>/dev/null | head -n 1)"
  [ "$out" = "$b $SDK_VERSION" ] \
    && ok "binary-version $b -> $out" \
    || bad "binary-version $b -> '${out:-<empty>}' expected '$b $SDK_VERSION'"
done

# --- pack once from locked frontend deps (frontend lockfile pins tsc) ---
[ -x "$ROOT/frontend/node_modules/.bin/tsc" ] || fatal "frontend typescript missing (frontend/node_modules/.bin/tsc)"
mkdir -p "$TMP/pack"
if (cd "$ROOT/frontend/src/sdk" && PATH="$ROOT/frontend/node_modules/.bin:$PATH" \
      npm pack --pack-destination "$TMP/pack" --cache "$TMP/npm-cache" >"$TMP/pack.log" 2>&1); then
  TGZ="$(echo "$TMP"/pack/*.tgz)"
  ok "npm-pack $(sha256sum "$TGZ" | awk '{print $1}') $(basename "$TGZ")"
else
  bad "npm-pack" "$(tail -n 5 "$TMP/pack.log")"
  fatal "cannot continue without tarball"
fi
for entry in package/package.json package/README.md package/LICENSE-MIT package/LICENSE-APACHE \
             package/dist/index.js package/dist/index.d.ts \
             package/dist/cli-transport.js package/dist/cli-transport.d.ts \
             package/dist/persistent-transport.js package/dist/persistent-transport.d.ts \
             package/dist/mcp-transport.js package/dist/mcp-transport.d.ts; do
  tar -tzf "$TGZ" | grep -qx "$entry" \
    && ok "tgz-entry $entry" \
    || bad "tgz-entry $entry missing"
done
for lic in LICENSE-MIT LICENSE-APACHE; do
  want="$(sha256sum "$ROOT/$lic" | awk '{print $1}')"
  got="$(tar -xzOf "$TGZ" "package/$lic" 2>/dev/null | sha256sum | awk '{print $1}')"
  [ "$want" = "$got" ] \
    && ok "tgz-license $lic byte-identical to repo root" \
    || bad "tgz-license $lic want=$want got=$got"
done

# --- isolated consumer project: install from tarball only ---
mkdir -p "$TMP/consumer"
(cd "$TMP/consumer" && npm init -y >/dev/null 2>&1 \
  && npm install --no-audit --no-fund --ignore-scripts --cache "$TMP/npm-cache" "$TGZ" >"$TMP/install.log" 2>&1) \
  && ok "consumer-install from tarball (isolated, no repo paths)" \
  || bad "consumer-install" "$(tail -n 5 "$TMP/install.log")"
cat "$TMP/install.log" | tail -n 2

# --- consumer program: bare package specifiers only (no repo paths) ---
cat > "$TMP/consumer/consumer.mjs" <<'CONSUMER_EOF'
import {
  EditorSdk,
  SDK_VERSION,
  entity,
  scene,
  transform2D,
  vec2,
} from "@bevy2d/editor-sdk";
import { createNodeCliTransport } from "@bevy2d/editor-sdk/cli-transport.js";
import { createNodePersistentTransport } from "@bevy2d/editor-sdk/persistent-transport.js";
import { createNodeMcpTransport } from "@bevy2d/editor-sdk/mcp-transport.js";
import {
  chmodSync,
  existsSync,
  mkdirSync,
  readFileSync,
  writeFileSync,
} from "node:fs";
import { join } from "node:path";

const BIN = process.env.BIN_DIR;
const TMP = process.env.SDK_TMP;
function ok(condition, label) {
  if (!condition) throw new Error(`ASSERT FAILED: ${label}`);
  console.log(`PASS ${label}`);
}
async function expectKind(fn, kind, label, check) {
  let error;
  try {
    await fn();
  } catch (e) {
    error = e;
  }
  if (!error) throw new Error(`ASSERT FAILED: ${label}: unexpectedly succeeded`);
  const got = error?.info?.kind;
  ok(got === kind, `${label} (kind=${got})`);
  if (check) check(error);
}

const installedPkg = JSON.parse(
  readFileSync(
    join(TMP, "consumer/node_modules/@bevy2d/editor-sdk/package.json"),
    "utf8",
  ),
);
ok(installedPkg.version === SDK_VERSION, `installed package.json version ${installedPkg.version} == SDK_VERSION`);
ok(
  typeof EditorSdk === "function" &&
    typeof createNodeCliTransport === "function" &&
    typeof createNodePersistentTransport === "function" &&
    typeof createNodeMcpTransport === "function",
  "four entrypoints import from installed package",
);

// CLI transport: real create/save/open session + discriminated error.
{
  const projectDir = join(TMP, "proj-cli");
  const transport = createNodeCliTransport({ cliPath: join(BIN, "editor-scene-cli") });
  try {
    const sdk = new EditorSdk({ projectDir, transport });
    await sdk.validateCompatibility();
    console.log("PASS cli validateCompatibility()");
    const created = await sdk.createScene({ path: "scenes/main.scene.json", sceneId: "main", name: "Main" });
    const doc = scene("main", "Main")
      .entity(entity("player", "Player").component(transform2D(vec2(100, 200))))
      .build();
    const saved = await sdk.saveScene({ path: "scenes/main.scene.json", document: doc, expectedRevision: created.revision });
    const reopened = await sdk.openScene("scenes/main.scene.json");
    ok(reopened.revision === saved.revision, "cli save/open revision round-trips");
    ok(reopened.scene.entities.some((e) => e.id === "player"), "cli reopened scene contains player entity");
    await expectKind(
      () => sdk.openScene("scenes/nope.scene.json"),
      "not_found",
      "cli missing scene rejects as not_found (errors are not success)",
    );
  } finally {
    await transport.dispose();
  }
}

// Persistent transport: real session against editor-sdk-server.
{
  const projectDir = join(TMP, "proj-persistent");
  const transport = createNodePersistentTransport({
    serverPath: join(BIN, "editor-sdk-server"),
    projectDir,
  });
  try {
    const sdk = new EditorSdk({ projectDir, transport });
    await sdk.validateCompatibility();
    console.log("PASS persistent validateCompatibility()");
    await sdk.createScene({ path: "scenes/p.scene.json", sceneId: "p", name: "P" });
    const listed = await sdk.listScenes("scenes/");
    ok(listed.entries.some((e) => e.path === "scenes/p.scene.json"), "persistent create+list round-trips");
  } finally {
    await transport.dispose();
  }
}

// MCP transport: handshake gate + real tool calls.
{
  const projectDir = join(TMP, "proj-mcp");
  const transport = createNodeMcpTransport({
    serverPath: join(BIN, "editor-mcp-server"),
    projectDir,
  });
  try {
    const sdk = new EditorSdk({ projectDir, transport });
    await sdk.validateCompatibility();
    console.log("PASS mcp validateCompatibility() (initialize handshake)");
    const inventory = await sdk.capabilities();
    ok(
      Array.isArray(inventory.capabilities) && inventory.capabilities.length > 0,
      `mcp capabilities non-empty (${inventory.capabilities?.length})`,
    );
    const created = await sdk.createScene({ path: "scenes/m.scene.json", sceneId: "m", name: "M" });
    ok(typeof created.revision === "string" && created.revision.length === 64, "mcp createScene returns sha256 revision");
  } finally {
    await transport.dispose();
  }
}
CONSUMER_EOF

cat >> "$TMP/consumer/consumer.mjs" <<'CONSUMER_EOF2'

// Mismatch: fake binaries reporting version 9.9.9 must be rejected
// by name on every Node transport, before any operation runs.
mkdirSync(join(TMP, "fakebin"), { recursive: true });
function writeFake(name, body) {
  const p = join(TMP, "fakebin", name);
  writeFileSync(p, body);
  chmodSync(p, 0o755);
  return p;
}
function namedMismatch(error, fakePath) {
  ok(error.info.actualVersion === "9.9.9", `mismatch actualVersion named (9.9.9)`);
  ok(error.info.expectedVersion === SDK_VERSION, `mismatch expectedVersion named (${SDK_VERSION})`);
  ok(error.info.binaryPath === fakePath, "mismatch binaryPath named");
  ok(
    error.message.includes("9.9.9") && error.message.includes(SDK_VERSION) && error.message.includes(fakePath),
    "mismatch message names both versions and binary path",
  );
}

{
  const fakeCli = writeFake("editor-scene-cli", '#!/bin/sh\necho "editor-scene-cli 9.9.9"\n');
  const transport = createNodeCliTransport({ cliPath: fakeCli });
  try {
    const sdk = new EditorSdk({ projectDir: join(TMP, "proj-bad-cli"), transport });
    await expectKind(
      () => sdk.createScene({ path: "scenes/main.scene.json", sceneId: "main" }),
      "incompatible_version",
      "cli mismatch rejected before first operation",
      (e) => namedMismatch(e, fakeCli),
    );
    ok(!existsSync(join(TMP, "proj-bad-cli/scenes/main.scene.json")), "cli mismatch wrote no scene");
  } finally {
    await transport.dispose();
  }
}

{
  const fakeServer = writeFake("editor-sdk-server", '#!/bin/sh\necho "editor-sdk-server 9.9.9"\n');
  const transport = createNodePersistentTransport({
    serverPath: fakeServer,
    projectDir: join(TMP, "proj-bad-persistent"),
  });
  try {
    const sdk = new EditorSdk({ projectDir: join(TMP, "proj-bad-persistent"), transport });
    await expectKind(
      () => sdk.createScene({ path: "scenes/main.scene.json", sceneId: "main" }),
      "incompatible_version",
      "persistent mismatch rejected before server spawn",
      (e) => namedMismatch(e, fakeServer),
    );
  } finally {
    await transport.dispose();
  }
}

{
  const fakeMcp = writeFake(
    "editor-mcp-server",
    [
      "#!/usr/bin/env node",
      'import { createInterface } from "node:readline";',
      "const rl = createInterface({ input: process.stdin });",
      "for await (const line of rl) {",
      "  let req; try { req = JSON.parse(line); } catch { continue; }",
      '  if (req.method === "initialize") {',
      '    console.log(JSON.stringify({ jsonrpc: "2.0", id: req.id, result: { protocolVersion: "2024-11-05", capabilities: { tools: {} }, serverInfo: { name: "editor-mcp-server", version: "9.9.9" } } }));',
      "  }",
      "}",
      "",
    ].join("\n"),
  );
  const transport = createNodeMcpTransport({
    serverPath: fakeMcp,
    projectDir: join(TMP, "proj-bad-mcp"),
  });
  try {
    const sdk = new EditorSdk({ projectDir: join(TMP, "proj-bad-mcp"), transport });
    await expectKind(
      () => sdk.capabilities(),
      "incompatible_version",
      "mcp mismatch rejected at initialize handshake",
      (e) => namedMismatch(e, fakeMcp),
    );
  } finally {
    await transport.dispose();
  }
}

console.log("SDK CONSUMER PASS");
CONSUMER_EOF2

if (cd "$TMP/consumer" && BIN_DIR="$BIN" SDK_TMP="$TMP" timeout 180 node consumer.mjs >"$TMP/consumer.log" 2>&1); then
  cat "$TMP/consumer.log"
  ok "consumer-program all transports + mismatches"
else
  cat "$TMP/consumer.log"
  bad "consumer-program" "see log above"
fi

# No leaked server children under the extracted candidate or fakes.
leaked=0
for _ in $(seq 1 20); do
  if pgrep -f "$TMP/$NATIVE_ROOT" >/dev/null 2>&1 || pgrep -f "$TMP/fakebin" >/dev/null 2>&1; then
    leaked=1
    sleep 0.25
  else
    leaked=0
    break
  fi
done
[ "$leaked" -eq 0 ] \
  && ok "no-leaked-server-children after dispose" \
  || bad "no-leaked-server-children" "$(pgrep -af "$TMP/$NATIVE_ROOT" || true)"

echo "SDK PACKAGED CONSUMER PASS=$PASS FAIL=$FAIL"
[ "$FAIL" -eq 0 ]
