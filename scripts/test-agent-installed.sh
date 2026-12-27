#!/usr/bin/env bash
# Installed-agent connection proof (TASK-528, DIST-09).
#
# Proves an agent connects to the TASK-526 *installed* application
# without hand-edited paths/ports/JSON: the install receipt is the
# single discovery source for (a) the generated per-project MCP
# fragment (`bevy2d agent-config`, read-only by default, stdout
# only), (b) a minimal stdio MCP client driving the fragment's
# exact command/args (initialize names version+protocol, scene read
# matches the installed CLI, read-only write is permission_denied
# and writes nothing), (c) a packaged-SDK consumer outside the
# checkout resolving binaries via `discoverInstalledEditor()` and
# completing real MCP+CLI reads, (d) Code Mode fail-closed without
# an explicit OpenSandbox provider, and (e) named diagnostics for
# no-install / wrong-project / version-mismatch — each distinguished,
# never an opaque spawn/protocol failure.
#
# Usage: scripts/test-agent-installed.sh [candidate-dir]
# Default candidate: the TASK-521 baseline candidate (same as
# scripts/test-install-user.sh). Everything runs in a temp HOME/XDG
# profile; MCP/Code Mode here are stdio/local, so NO TCP port is
# bound at all and the shared dev port 5173 is never touched.
# GUI WebMCP in a real browser: NOT_RUN (documented in
# docs/agentic-delivery.md; the adapter guard is same-origin only).
set -u

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CANDIDATE="${1:-$REPO_ROOT/dist/candidates/0.110.13-74f59f605983-x86_64-unknown-linux-gnu}"
PASS=0; FAIL=0; WORK=""
report() { # $1=PASS|FAIL $2=name $3=detail
  echo "TEST $2 $1 $3"
  if [ "$1" = "PASS" ]; then PASS=$((PASS + 1)); else FAIL=$((FAIL + 1)); fi
}
check() { # $1=name $2=expected-substring $3=actual-text
  case "$3" in
    *"$2"*) report PASS "$1" "$2" ;;
    *) report FAIL "$1" "expected substring [$2] not in: $(printf '%s' "$3" | head -c 400)" ;;
  esac
}
cleanup() {
  [ -n "$WORK" ] || return 0
  if [ "$FAIL" -eq 0 ]; then rm -rf "$WORK"; else echo "TEST workdir kept for debugging: $WORK"; fi
}
trap cleanup EXIT

[ -f "$CANDIDATE/CANDIDATE-MANIFEST.json" ] || { echo "TEST setup FAIL candidate not found: $CANDIDATE" >&2; exit 2; }
NODE_BIN="$(command -v node || true)"
[ -n "$NODE_BIN" ] || { echo "TEST setup FAIL node required" >&2; exit 2; }
NODE_DIR="$(dirname "$NODE_BIN")"
[ -x "$REPO_ROOT/frontend/node_modules/.bin/tsc" ] || { echo "TEST setup FAIL frontend typescript missing" >&2; exit 2; }
WORK="$(mktemp -d /tmp/bevy528-agent.XXXXXX)"
HOME_T="$WORK/home"
DATA_HOME_T="$HOME_T/.local/share"
BIN_HOME_T="$HOME_T/.local/bin"
APP_DIR_T="$DATA_HOME_T/bevy2d-editor"
RECEIPT_T="$APP_DIR_T/receipt.json"
PROJ="$WORK/proj"; mkdir -p "$HOME_T" "$PROJ"
# Sentinel fake agent-host config dir: the generator must never touch it.
AGENT_CFG="$HOME_T/.config/fake-agent"; mkdir -p "$AGENT_CFG"
printf '{"mcpServers":{}}\n' > "$AGENT_CFG/config.json"
echo "TEST setup candidate=$CANDIDATE work=$WORK"

run_env() { env -i HOME="$HOME_T" USER="$(id -un)" PATH="$BIN_HOME_T:/usr/bin:/bin:$NODE_DIR" XDG_DATA_HOME="$DATA_HOME_T" XDG_BIN_HOME="$BIN_HOME_T" "$@"; }

# --- 0. pack the SDK once (installed entrypoint included?) ---
mkdir -p "$WORK/pack"
if (cd "$REPO_ROOT/frontend/src/sdk" && PATH="$REPO_ROOT/frontend/node_modules/.bin:$PATH" \
      npm pack --pack-destination "$WORK/pack" --cache "$WORK/npm-cache" >"$WORK/pack.log" 2>&1); then
  TGZ="$(echo "$WORK"/pack/*.tgz)"
  report PASS sdk-pack "$(basename "$TGZ")"
else
  report FAIL sdk-pack "$(tail -n 5 "$WORK/pack.log")"
  echo "TEST-AGENT-INSTALLED result=FAIL pass=$PASS fail=$FAIL (cannot continue without tarball)"
  exit 1
fi
for entry in package/dist/installed.js package/dist/installed.d.ts package/dist/mcp-transport.js; do
  if tar -tzf "$TGZ" | grep -qx "$entry"; then report PASS "tgz-entry-$entry" "$entry"; else report FAIL "tgz-entry-$entry" "missing"; fi
done
mkdir -p "$WORK/consumer"
(cd "$WORK/consumer" && npm init -y >/dev/null 2>&1 \
  && npm install --no-audit --no-fund --ignore-scripts --cache "$WORK/npm-cache" "$TGZ" >"$WORK/install-sdk.log" 2>&1) \
  && report PASS sdk-consumer-install "from tarball outside checkout" \
  || report FAIL sdk-consumer-install "$(tail -n 5 "$WORK/install-sdk.log")"

# --- 1. no installation anywhere: named diagnostics, nothing spawned ---
NOINST_GEN_OUT="$(BEVY2D_APP_DIR="$APP_DIR_T" bash "$REPO_ROOT/scripts/bevy2d-launcher.sh" agent-config --project-dir "$PROJ" 2>&1)"; NOINST_GEN_RC=$?
echo "$NOINST_GEN_OUT"
if [ "$NOINST_GEN_RC" -eq 2 ]; then report PASS no-install-fragment-exit "exit=2"; else report FAIL no-install-fragment-exit "exit=$NOINST_GEN_RC"; fi
check no-install-fragment-names-receipt "$APP_DIR_T (falta receipt.json)" "$NOINST_GEN_OUT"
check no-install-fragment-names-cause "no hay instalacion" "$NOINST_GEN_OUT"

cat > "$WORK/consumer/agent-consumer.mjs" <<'CONSUMER_EOF'
import { EditorSdk, SDK_VERSION } from "@bevy2d/editor-sdk";
import { createNodeCliTransport } from "@bevy2d/editor-sdk/cli-transport.js";
import { createNodeMcpTransport } from "@bevy2d/editor-sdk/mcp-transport.js";
import { discoverInstalledEditor, installedMcpFragment } from "@bevy2d/editor-sdk/installed.js";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const mode = process.argv[2];
const TMP = process.env.AGENT_TMP;
const PROJ = process.env.AGENT_PROJ;
function ok(cond, label) {
  if (!cond) throw new Error(`ASSERT FAILED: ${label}`);
  console.log(`PASS ${label}`);
}

if (mode === "no-install") {
  let error;
  try {
    await discoverInstalledEditor({
      env: { ...process.env, XDG_DATA_HOME: join(TMP, "absent-xdg") },
    });
  } catch (e) { error = e; }
  ok(error, "no-install discovery rejects");
  ok(error?.info?.kind === "not_installed", `no-install kind=not_installed (got ${error?.info?.kind})`);
  ok(error?.info?.reason === "missing_receipt", `no-install reason=missing_receipt (got ${error?.info?.reason})`);
  ok(error?.info?.receiptPath?.includes("absent-xdg/bevy2d-editor/receipt.json"), "no-install message names expected receipt path");
  ok(error?.message?.includes("install-user.sh"), "no-install message names remedy (install-user.sh)");
  console.log(`INFO no-install message: ${error.message}`);
} else if (mode === "connected") {
  const installed = await discoverInstalledEditor();
  console.log(`INFO discovered version=${installed.version} candidate=${installed.candidateId} receipt=${installed.receiptPath}`);
  ok(installed.version === SDK_VERSION, `discovered receipt version == SDK_VERSION (${SDK_VERSION})`);
  ok(installed.binaries["editor-mcp-server"].endsWith("/editor-mcp-server"), "discovered editor-mcp-server absolute path");

  // SDK fragment builder == launcher fragment (same project, read-only).
  const launcherFragment = JSON.parse(readFileSync(join(TMP, "fragment.json"), "utf8"));
  const sdkFragment = installedMcpFragment(installed, { projectDir: PROJ });
  ok(
    JSON.stringify(sdkFragment) === JSON.stringify(launcherFragment),
    "SDK installedMcpFragment == bevy2d agent-config fragment",
  );

  // Version gate reused (TASK-527): a wrong expectation is named, pre-spawn.
  let mismatch;
  try { await discoverInstalledEditor({ expectedVersion: "9.9.9" }); } catch (e) { mismatch = e; }
  ok(mismatch?.info?.kind === "incompatible_version", "receipt mismatch rejects as incompatible_version");
  ok(mismatch?.info?.expectedVersion === "9.9.9" && mismatch?.info?.actualVersion === SDK_VERSION, "mismatch names both versions");

  // Real reads over both discovered transports; scene read must agree.
  const cliTransport = createNodeCliTransport({ cliPath: installed.binaries["editor-scene-cli"] });
  try {
    const cli = new EditorSdk({ projectDir: PROJ, transport: cliTransport });
    const viaCli = await cli.getScene("scenes/main.scene.json");
    console.log(`INFO cli getScene revision=${viaCli.revision} name=${viaCli.name}`);
    const mcpTransport = createNodeMcpTransport({
      serverPath: installed.binaries["editor-mcp-server"],
      projectDir: PROJ,
    });
    try {
      const mcp = new EditorSdk({ projectDir: PROJ, transport: mcpTransport });
      await mcp.validateCompatibility();
      const inventory = await mcp.capabilities();
      ok(inventory.capabilities.length > 0, `mcp capabilities non-empty (${inventory.capabilities.length})`);
      const viaMcp = await mcp.getScene("scenes/main.scene.json");
      ok(viaMcp.revision === viaCli.revision, "MCP scene read revision == CLI scene read revision");
      ok(viaMcp.name === viaCli.name, "MCP scene read name == CLI scene read name");
    } finally { await mcpTransport.dispose(); }
  } finally { await cliTransport.dispose(); }
} else {
  throw new Error(`unknown mode ${mode}`);
}
console.log("AGENT CONSUMER PASS");
CONSUMER_EOF

NOINST_SDK_OUT="$(cd "$WORK/consumer" && AGENT_TMP="$WORK" AGENT_PROJ="$PROJ" XDG_DATA_HOME="$WORK/absent-xdg" timeout 60 node agent-consumer.mjs no-install 2>&1)"; NOINST_SDK_RC=$?
echo "$NOINST_SDK_OUT"
if [ "$NOINST_SDK_RC" -eq 0 ]; then report PASS no-install-sdk-exit "exit=0"; else report FAIL no-install-sdk-exit "exit=$NOINST_SDK_RC"; fi
check no-install-sdk-kind "kind=not_installed" "$NOINST_SDK_OUT"
check no-install-sdk-reason "reason=missing_receipt" "$NOINST_SDK_OUT"

# --- 2. install the application (TASK-526 journey, temp HOME/XDG) ---
INSTALL_OUT="$(run_env bash "$REPO_ROOT/scripts/install-user.sh" "$CANDIDATE" --no-desktop 2>&1)"; INSTALL_RC=$?
echo "$INSTALL_OUT" | tail -n 3
if [ "$INSTALL_RC" -eq 0 ]; then report PASS install-exit "exit=0"; else report FAIL install-exit "exit=$INSTALL_RC out=$INSTALL_OUT"; fi
[ -f "$RECEIPT_T" ] || { echo "TEST setup FAIL receipt missing after install" >&2; exit 2; }
RECEIPT_VERSION="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["version"])' "$RECEIPT_T")"
MCP_BIN="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["paths"]["links"]["editor-mcp-server"])' "$RECEIPT_T")"
CLI_BIN="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["paths"]["links"]["editor-scene-cli"])' "$RECEIPT_T")"
CODEMODE_BIN="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["paths"]["links"]["editor-code-mode"])' "$RECEIPT_T")"
echo "TEST setup receipt version=$RECEIPT_VERSION mcp=$MCP_BIN"

# Harness fixture: one real scene, created through the installed CLI.
CLI_CREATE_OUT="$("$CLI_BIN" create --project-dir "$PROJ" --path scenes/main.scene.json --scene-id main --name Main 2>&1)"; CLI_CREATE_RC=$?
if [ "$CLI_CREATE_RC" -eq 0 ]; then report PASS fixture-cli-create "exit=0"; else report FAIL fixture-cli-create "exit=$CLI_CREATE_RC out=$CLI_CREATE_OUT"; fi
CLI_REVISION="$(printf '%s' "$CLI_CREATE_OUT" | python3 -c 'import json,sys; print(json.load(sys.stdin)["revision"])')"

# --- 3. fragment generation: exact paths, read-only default, stdout only ---
FRAGMENT_OUT="$(run_env bevy2d agent-config --project-dir "$PROJ")"; FRAGMENT_RC=$?
echo "$FRAGMENT_OUT"
printf '%s\n' "$FRAGMENT_OUT" > "$WORK/fragment.json"
if [ "$FRAGMENT_RC" -eq 0 ]; then report PASS fragment-exit "exit=0"; else report FAIL fragment-exit "exit=$FRAGMENT_RC"; fi
FRAGMENT_SHAPE="$(python3 - "$WORK/fragment.json" "$MCP_BIN" "$PROJ" <<'PY'
import json, sys
frag = json.load(open(sys.argv[1]))
entry = frag["mcpServers"]["bevy-editor"]
ok = (list(frag.keys()) == ["mcpServers"] and list(entry.keys()) == ["command", "args"]
      and entry["command"] == sys.argv[2]
      and entry["args"] == ["--project-dir", sys.argv[3], "--read-only"])
print("OK" if ok else f"SHAPE-MISMATCH {json.dumps(frag)}")
PY
)"
check fragment-shape-readonly "OK" "$FRAGMENT_SHAPE"
WRITE_FRAG_OUT="$(run_env bevy2d agent-config --project-dir "$PROJ" --write 2>&1)"
if printf '%s' "$WRITE_FRAG_OUT" | grep -q -- '--read-only'; then
  report FAIL fragment-write-omits-readonly "--read-only still present with --write"
else
  report PASS fragment-write-omits-readonly "no --read-only with explicit --write"
fi
BADPROJ_OUT="$(run_env bevy2d agent-config --project-dir "$WORK/no-such-project" 2>&1)"; BADPROJ_RC=$?
echo "$BADPROJ_OUT"
if [ "$BADPROJ_RC" -eq 2 ]; then report PASS fragment-bad-project-exit "exit=2"; else report FAIL fragment-bad-project-exit "exit=$BADPROJ_RC"; fi
check fragment-bad-project-names-cause "proyecto no autorizado" "$BADPROJ_OUT"
check agent-host-config-untouched '{"mcpServers":{}}' "$(cat "$AGENT_CFG/config.json")"
AGENT_CFG_FILES="$(find "$AGENT_CFG" -type f | wc -l)"
check agent-host-config-no-new-files "1" "$AGENT_CFG_FILES"

# --- 4. minimal MCP host: drive the fragment exactly as generated ---
MCP_CLIENT_OUT="$(python3 - "$WORK/fragment.json" "$RECEIPT_VERSION" "$CLI_REVISION" "$PROJ" <<'PY'
import json, subprocess, sys
frag_path, want_version, want_revision, proj = sys.argv[1:5]
entry = json.load(open(frag_path))["mcpServers"]["bevy-editor"]
p = subprocess.Popen([entry["command"]] + entry["args"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
def send(obj):
    p.stdin.write(json.dumps(obj) + "\n"); p.stdin.flush()
def read_id(want):
    while True:
        line = p.stdout.readline()
        if not line: raise SystemExit("EOF from MCP server")
        msg = json.loads(line)
        if msg.get("id") == want: return msg
def ok(cond, label):
    print(f"{'PASS' if cond else 'FAIL'} {label}", flush=True)
    if not cond: raise SystemExit(f"ASSERT FAILED: {label}")
try:
    send({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"task528-minimal-host","version":"0"}}})
    init = read_id(1)["result"]
    ok(init["serverInfo"]["version"] == want_version, f"get_info version == receipt ({want_version})")
    ok(init["protocolVersion"] == "2024-11-05", "get_info protocolVersion == 2024-11-05")
    send({"jsonrpc":"2.0","method":"notifications/initialized"})
    send({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"capabilities.list","arguments":{}}})
    caps = read_id(2)["result"]["structuredContent"]["capabilities"]
    ok(len(caps) > 0, f"capabilities.list non-empty ({len(caps)})")
    send({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"scene.get","arguments":{"path":"scenes/main.scene.json"}}})
    got = read_id(3)["result"]["structuredContent"]
    ok(got["revision"] == want_revision, "scene.get revision == CLI revision")
    ok(got["name"] == "Main", "scene.get name == CLI name")
    send({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"scene.create","arguments":{"path":"scenes/evil.scene.json","scene_id":"evil"}}})
    denied = read_id(4)["result"]
    ok(denied["isError"] is True, "read-only write isError")
    ok(denied["structuredContent"]["error"]["code"] == "permission_denied", "read-only write code=permission_denied")
finally:
    try: p.stdin.close()
    except Exception: pass
    p.wait(timeout=15)
print(f"INFO server exit={p.returncode}")
PY
)"; MCP_CLIENT_RC=$?
echo "$MCP_CLIENT_OUT"
if [ "$MCP_CLIENT_RC" -eq 0 ]; then report PASS fragment-mcp-client "exit=0"; else report FAIL fragment-mcp-client "exit=$MCP_CLIENT_RC"; fi
check fragment-mcp-version "PASS get_info version == receipt" "$MCP_CLIENT_OUT"
check fragment-mcp-protocol "PASS get_info protocolVersion" "$MCP_CLIENT_OUT"
check fragment-mcp-scene-matches-cli "PASS scene.get revision == CLI revision" "$MCP_CLIENT_OUT"
check fragment-mcp-readonly-denied "PASS read-only write code=permission_denied" "$MCP_CLIENT_OUT"
if [ ! -e "$PROJ/scenes/evil.scene.json" ]; then report PASS fragment-readonly-wrote-nothing "no evil.scene.json"; else report FAIL fragment-readonly-wrote-nothing "evil.scene.json exists"; fi

# --- 5. packaged-SDK consumer discovers the install and reads scenes ---
CONSUMER_OUT="$(cd "$WORK/consumer" && AGENT_TMP="$WORK" AGENT_PROJ="$PROJ" HOME="$HOME_T" XDG_DATA_HOME="$DATA_HOME_T" XDG_BIN_HOME="$BIN_HOME_T" timeout 120 node agent-consumer.mjs connected 2>&1)"; CONSUMER_RC=$?
echo "$CONSUMER_OUT"
if [ "$CONSUMER_RC" -eq 0 ]; then report PASS sdk-consumer-connected-exit "exit=0"; else report FAIL sdk-consumer-connected-exit "exit=$CONSUMER_RC"; fi
check sdk-consumer-discovered "INFO discovered version=$RECEIPT_VERSION" "$CONSUMER_OUT"
check sdk-fragment-equals-launcher "PASS SDK installedMcpFragment == bevy2d agent-config fragment" "$CONSUMER_OUT"
check sdk-mismatch-named "PASS mismatch names both versions" "$CONSUMER_OUT"
check sdk-mcp-cli-scene-agree "PASS MCP scene read revision == CLI scene read revision" "$CONSUMER_OUT"

# --- 6. Code Mode stays fail-closed without an explicit provider ---
printf 'await mcp.inspect({path:"scenes/main.scene.json"});\n' > "$WORK/program.mjs"
CODEMODE_OUT="$(run_env "$CODEMODE_BIN" --project-dir "$PROJ" --program "$WORK/program.mjs" 2>&1)"; CODEMODE_RC=$?
echo "$CODEMODE_OUT" | head -c 400; echo
if [ "$CODEMODE_RC" -eq 9 ]; then report PASS codemode-failclosed-exit "exit=9"; else report FAIL codemode-failclosed-exit "exit=$CODEMODE_RC"; fi
CODEMODE_SHAPE="$(printf '%s' "$CODEMODE_OUT" | python3 -c 'import json,sys; e=json.load(sys.stdin); print("OK" if e.get("outcome")=="provider_unavailable" and e.get("mcp_calls")==0 else "SHAPE")' 2>/dev/null || echo PARSEFAIL)"
check codemode-provider-unavailable "OK" "$CODEMODE_SHAPE"

# --- 7. doctor: healthy PASS, tampered receipt version FAILs by name ---
DOCTOR_OUT="$(run_env bevy2d doctor 2>&1)"; DOCTOR_RC=$?
echo "$DOCTOR_OUT"
if [ "$DOCTOR_RC" -eq 0 ]; then report PASS doctor-exit "exit=0"; else report FAIL doctor-exit "exit=$DOCTOR_RC"; fi
check doctor-agent-version-pass "DOCTOR agent-binary-version PASS" "$DOCTOR_OUT"
cp "$RECEIPT_T" "$WORK/receipt.bak"
python3 - "$RECEIPT_T" <<'PY'
import json, sys
p = sys.argv[1]
r = json.load(open(p)); r["version"] = "9.9.9"
json.dump(r, open(p, "w"), indent=2, sort_keys=True)
PY
DOCTOR_BAD_OUT="$(run_env bevy2d doctor 2>&1)"; DOCTOR_BAD_RC=$?
echo "$DOCTOR_BAD_OUT" | grep -E "agent-binary-version|DOCTOR result" || true
mv "$WORK/receipt.bak" "$RECEIPT_T"
if [ "$DOCTOR_BAD_RC" -ne 0 ]; then report PASS doctor-mismatch-exit "exit=$DOCTOR_BAD_RC"; else report FAIL doctor-mismatch-exit "exit=0"; fi
check doctor-mismatch-names-cause "DOCTOR agent-binary-version FAIL" "$DOCTOR_BAD_OUT"
check doctor-mismatch-names-versions "9.9.9" "$DOCTOR_BAD_OUT"
DOCTOR_OK_AGAIN="$(run_env bevy2d doctor 2>&1)"
check doctor-restored-pass "DOCTOR result=PASS" "$DOCTOR_OK_AGAIN"

# --- 8. no leaked MCP/SDK server children under the temp profile ---
leaked=0
for _ in $(seq 1 20); do
  if pgrep -f "$WORK/home/.local/share/bevy2d-editor" >/dev/null 2>&1; then leaked=1; sleep 0.25; else leaked=0; break; fi
done
if [ "$leaked" -eq 0 ]; then report PASS no-leaked-servers "none under $WORK"; else report FAIL no-leaked-servers "$(pgrep -af "$WORK/home/.local/share/bevy2d-editor" || true)"; fi

echo "TEST-AGENT-INSTALLED result=$([ "$FAIL" -eq 0 ] && echo PASS || echo FAIL) pass=$PASS fail=$FAIL candidate=$(basename "$CANDIDATE") receipt_version=$RECEIPT_VERSION"
[ "$FAIL" -eq 0 ]
