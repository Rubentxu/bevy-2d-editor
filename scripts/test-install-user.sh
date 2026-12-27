#!/usr/bin/env bash
# End-to-end proof of the unprivileged user install journey (TASK-526):
# tampered candidate refused -> install into a temp HOME/XDG profile
# (no Rust toolchain on PATH) -> receipt identity from the candidate
# manifest -> bevy2d version --json / doctor -> bevy2d open serves the
# installed bundle on loopback (busy port refused, origin unchanged)
# -> idempotent reinstall -> clean uninstall preserving foreign files.
#
# Usage: scripts/test-install-user.sh [candidate-dir [other-candidate-dir]]
# Default candidate: the TASK-521 baseline candidate; the optional
# second candidate exercises the upgrade switch (TASK-530: the
# previous payload is RETAINED for rollback, not pruned).
# Ports: a free 531xx port only; the shared dev port 5173 never touched.
# The server started here is tracked by PID and killed on exit.
set -u

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CANDIDATE="${1:-$REPO_ROOT/dist/candidates/0.110.13-74f59f605983-x86_64-unknown-linux-gnu}"
CANDIDATE_B="${2:-$REPO_ROOT/dist/candidates/0.110.13-baf63ec98603-x86_64-unknown-linux-gnu}"
PASS=0; FAIL=0; SERVER_PID=""; WORK=""
report() { # $1=PASS|FAIL $2=name $3=detail
  echo "TEST $2 $1 $3"
  if [ "$1" = "PASS" ]; then PASS=$((PASS + 1)); else FAIL=$((FAIL + 1)); fi
}
check() { # $1=name $2=expected-substring $3=actual-text
  case "$3" in
    *"$2"*) report PASS "$1" "$2" ;;
    *) report FAIL "$1" "expected substring [$2] not in: $(printf '%s' "$3" | head -c 300)" ;;
  esac
}
stop_server() {
  # The backgrounded run_env subshell is NOT the node pid (node is
  # reparented when the subshell dies; TASK-530 session guard would
  # rightly refuse later installs). Find it by cmdline needle.
  local pids pid tries
  pids="$(APP_DIR_GUARD="$APP_DIR_T" python3 - <<'PY'
import os
needle = os.environ["APP_DIR_GUARD"] + "/current/serve-bundle.mjs"
out = []
for pid in [p for p in os.listdir("/proc") if p.isdigit()]:
    try:
        with open(f"/proc/{pid}/cmdline", "rb") as fh:
            cmd = fh.read().decode("utf-8", "replace")
    except OSError:
        continue
    if needle in cmd:
        out.append(pid)
print(" ".join(out))
PY
)"
  for pid in $pids; do kill "$pid" 2>/dev/null; done
  [ -n "$SERVER_PID" ] && kill "$SERVER_PID" 2>/dev/null
  tries=0
  while [ $tries -lt 20 ]; do
    local alive=0
    for pid in $pids; do [ -d "/proc/$pid" ] && alive=1; done
    [ "$alive" -eq 0 ] && break
    [ $tries -eq 9 ] && for pid in $pids; do [ -d "/proc/$pid" ] && kill -9 "$pid" 2>/dev/null; done
    sleep 0.1; tries=$((tries + 1))
  done
  [ -n "$SERVER_PID" ] && wait "$SERVER_PID" 2>/dev/null
  SERVER_PID=""
}
cleanup() {
  stop_server
  [ -n "$WORK" ] || return 0
  if [ "$FAIL" -eq 0 ]; then rm -rf "$WORK"; else echo "TEST workdir kept for debugging: $WORK"; fi
}
trap cleanup EXIT

[ -f "$CANDIDATE/CANDIDATE-MANIFEST.json" ] || { echo "TEST setup FAIL candidate not found: $CANDIDATE" >&2; exit 2; }
NODE_BIN="$(command -v node || true)"
[ -n "$NODE_BIN" ] || { echo "TEST setup FAIL node required for bevy2d open" >&2; exit 2; }
NODE_DIR="$(dirname "$NODE_BIN")"
WORK="$(mktemp -d)"
HOME_T="$WORK/home"
DATA_HOME_T="$HOME_T/.local/share"
BIN_HOME_T="$HOME_T/.local/bin"
APP_DIR_T="$DATA_HOME_T/bevy2d-editor"
mkdir -p "$HOME_T"
# Foreign file sharing the bin dir: must survive install+uninstall.
mkdir -p "$BIN_HOME_T"; printf '#!/bin/sh\necho mine\n' > "$BIN_HOME_T/my-own-tool"; chmod +x "$BIN_HOME_T/my-own-tool"

PORT=""
for P in $(seq 53100 53199); do
  if python3 -c 'import socket,sys; s=socket.socket(); s.bind(("127.0.0.1", int(sys.argv[1]))); s.close()' "$P" 2>/dev/null; then PORT=$P; break; fi
done
[ -n "$PORT" ] || { echo "TEST setup FAIL no free 531xx port" >&2; exit 2; }
echo "TEST setup candidate=$CANDIDATE port=$PORT work=$WORK"

# Isolated environment: no cargo/rustc/just on PATH, temp HOME/XDG.
run_env() { env -i HOME="$HOME_T" USER="$(id -un)" PATH="$BIN_HOME_T:/usr/bin:/bin:$NODE_DIR" XDG_DATA_HOME="$DATA_HOME_T" XDG_BIN_HOME="$BIN_HOME_T" "$@"; }

# --- 0. tampered candidate refused before anything is installed ---
FAKE="$WORK/fake-candidate"; mkdir -p "$FAKE"
printf 'not a tarball\n' > "$FAKE/bevy2d-editor-0.0.0-native-x86_64-unknown-linux-gnu.tar.gz"
printf 'not a tarball\n' > "$FAKE/bevy2d-editor-0.0.0-web.tar.gz"
printf '0000000000000000000000000000000000000000000000000000000000000000  bevy2d-editor-0.0.0-web.tar.gz\n' > "$FAKE/SHA256SUMS"
python3 - "$FAKE" <<'PY'
import json, sys, os
cand = sys.argv[1]
manifest = {
  "candidate_id": "0.0.0-deadbeef0000-x86_64-unknown-linux-gnu",
  "candidate_id_web": "0.0.0-deadbeef0000-web",
  "version": "0.0.0", "commit": "deadbeef", "tree": "cafe", "tree_state": "clean",
  "planned_tag": "v0.0.0",
  "artifacts": [
    {"role": "native-package", "file": "bevy2d-editor-0.0.0-native-x86_64-unknown-linux-gnu.tar.gz", "sha256": "00", "bytes": 1, "target_real": "x86_64-unknown-linux-gnu"},
    {"role": "web-bundle", "file": "bevy2d-editor-0.0.0-web.tar.gz", "sha256": "00", "bytes": 1, "target_real": "wasm32-unknown-unknown"}],
  "binaries": []}
with open(os.path.join(cand, "CANDIDATE-MANIFEST.json"), "w") as fh:
    json.dump(manifest, fh)
PY
FAKE_OUT="$(run_env bash "$REPO_ROOT/scripts/install-user.sh" "$FAKE" 2>&1)"; FAKE_RC=$?
if [ "$FAKE_RC" -ne 0 ]; then report PASS tampered-refused "exit=$FAKE_RC"; else report FAIL tampered-refused "exit=0 out=$FAKE_OUT"; fi
check tampered-nothing-installed "0" "$(find "$APP_DIR_T/versions" -mindepth 1 -maxdepth 1 2>/dev/null | wc -l)"

# --- 1. first install (no dev toolchain on PATH) ---
INSTALL_OUT="$(run_env bash "$REPO_ROOT/scripts/install-user.sh" "$CANDIDATE" 2>&1)"; INSTALL_RC=$?
echo "$INSTALL_OUT"
if [ "$INSTALL_RC" -eq 0 ]; then report PASS install-exit "exit=0"; else report FAIL install-exit "exit=$INSTALL_RC"; fi
MANIFEST_IDENTITY="$(python3 - "$CANDIDATE/CANDIDATE-MANIFEST.json" <<'PY'
import json, sys
with open(sys.argv[1]) as fh: m = json.load(fh)
nat = [a for a in m["artifacts"] if a["role"] == "native-package"][0]
print("\t".join([m["version"], m["commit"], m["candidate_id"], nat["target_real"], nat["sha256"]]))
PY
)"
IFS="$(printf '\t')" read -r M_VERSION M_COMMIT M_CANDIDATE M_TARGET M_SHA <<EOF2
$MANIFEST_IDENTITY
EOF2
RECEIPT_CHECK="$(python3 - "$APP_DIR_T/receipt.json" "$M_VERSION" "$M_COMMIT" "$M_CANDIDATE" "$M_TARGET" "$M_SHA" <<'PY'
import json, sys
with open(sys.argv[1]) as fh: r = json.load(fh)
version, commit, candidate, target, sha = sys.argv[2:7]
nat = [a for a in r["artifacts"] if a["role"] == "native-package"][0]
ok = (r["version"] == version and r["commit"] == commit and r["candidate_id"] == candidate
      and r["target"] == target and nat["sha256"] == sha
      and r["owner"]["user"] and r["paths"]["bin_home"] and len(r["binaries"]) == 8)
print("OK" if ok else f"MISMATCH receipt={r.get('version')} {r.get('commit')} {r.get('candidate_id')} {r.get('target')} {nat['sha256']}")
PY
)"
check receipt-identity "OK" "$RECEIPT_CHECK"
LINK_COUNT=0
for name in ai-proxy editor-code-mode editor-doctor-cli editor-mcp-server editor-playtest-cli editor-scene-cli editor-sdk-server play-scene bevy2d; do
  if [ -L "$BIN_HOME_T/$name" ]; then LINK_COUNT=$((LINK_COUNT + 1)); fi
done
check bin-links "9" "$LINK_COUNT"
check foreign-file-kept-on-install "mine" "$(run_env my-own-tool)"

# --- 2. version + doctor + one native binary through the installed links ---
VERSION_OUT="$(run_env bevy2d version 2>&1)"
check version-plain "$M_VERSION" "$VERSION_OUT"
check version-plain-commit "$M_COMMIT" "$VERSION_OUT"
VERSION_JSON="$(run_env bevy2d version --json 2>&1)"
check version-json "$M_CANDIDATE" "$VERSION_JSON"
DOCTOR_OUT="$(run_env bevy2d doctor 2>&1)"; DOCTOR_RC=$?
echo "$DOCTOR_OUT"
if [ "$DOCTOR_RC" -eq 0 ]; then report PASS doctor-exit "exit=0"; else report FAIL doctor-exit "exit=$DOCTOR_RC"; fi
check doctor-result "DOCTOR result=PASS" "$DOCTOR_OUT"
SCENE_VERSION="$(run_env editor-scene-cli --version 2>&1)"
check scene-cli-version "$M_VERSION" "$SCENE_VERSION"

# --- 3. open: serves installed bundle; busy port refused, origin unchanged ---
run_env bevy2d open --port "$PORT" --no-browser >"$WORK/open.log" 2>&1 &
SERVER_PID=$!
SERVED=0
for _ in $(seq 1 50); do
  if curl -fsS -o /dev/null "http://127.0.0.1:$PORT/" 2>/dev/null; then SERVED=1; break; fi
  sleep 0.2
done
cat "$WORK/open.log"
if [ "$SERVED" -eq 1 ]; then report PASS open-serves "GET / 200 on 127.0.0.1:$PORT"; else report FAIL open-serves "no response on 127.0.0.1:$PORT"; fi
WASM_REL="$(find "$APP_DIR_T/current/web/assets" -maxdepth 1 -name '*.wasm' -printf '%f\n' 2>/dev/null | head -n 1)"
WASM_HEADERS="$(curl -fsSI "http://127.0.0.1:$PORT/assets/$WASM_REL" 2>&1)"
check open-wasm-mime "application/wasm" "$WASM_HEADERS"
MISSING_CODE="$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PORT/gallery/nope.json")"
check open-missing-404 "404" "$MISSING_CODE"
BUSY_OUT="$(run_env bevy2d open --port "$PORT" --no-browser 2>&1)"; BUSY_RC=$?
echo "$BUSY_OUT"
if [ "$BUSY_RC" -eq 3 ]; then report PASS open-busy-exit "exit=3"; else report FAIL open-busy-exit "exit=$BUSY_RC out=$BUSY_OUT"; fi
check open-busy-message "ocupado" "$BUSY_OUT"
STILL_CODE="$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PORT/")"
check open-origin-unchanged "200" "$STILL_CODE"
stop_server

# --- 4. idempotent reinstall over itself ---
REINSTALL_OUT="$(run_env bash "$REPO_ROOT/scripts/install-user.sh" "$CANDIDATE" 2>&1)"; REINSTALL_RC=$?
echo "$REINSTALL_OUT"
if [ "$REINSTALL_RC" -eq 0 ]; then report PASS reinstall-exit "exit=0"; else report FAIL reinstall-exit "exit=$REINSTALL_RC"; fi
check reinstall-idempotent-note "idempotente" "$REINSTALL_OUT"
VERSION_COUNT="$(find "$APP_DIR_T/versions" -mindepth 1 -maxdepth 1 | wc -l)"
check reinstall-single-version "1" "$VERSION_COUNT"
REINSTALL_DOCTOR="$(run_env bevy2d doctor 2>&1)"
check reinstall-doctor "DOCTOR result=PASS" "$REINSTALL_DOCTOR"

# --- 4b. upgrade: installing another candidate switches and RETAINS
# the previous generation for rollback (TASK-530; full update/
# rollback matrix in scripts/test-update-rollback.sh) ---
if [ -f "$CANDIDATE_B/CANDIDATE-MANIFEST.json" ]; then
  B_CANDIDATE="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["candidate_id"])' "$CANDIDATE_B/CANDIDATE-MANIFEST.json")"
  UPGRADE_OUT="$(run_env bash "$REPO_ROOT/scripts/install-user.sh" "$CANDIDATE_B" 2>&1)"; UPGRADE_RC=$?
  echo "$UPGRADE_OUT"
  if [ "$UPGRADE_RC" -eq 0 ]; then report PASS upgrade-exit "exit=0"; else report FAIL upgrade-exit "exit=$UPGRADE_RC"; fi
  check upgrade-switch-note "actualizando desde" "$UPGRADE_OUT"
  B_VERSION="$(run_env bevy2d version --json 2>&1)"
  check upgrade-receipt-switched "$B_CANDIDATE" "$B_VERSION"
  check upgrade-keeps-previous "2" "$(find "$APP_DIR_T/versions" -mindepth 1 -maxdepth 1 | wc -l)"
  check upgrade-previous-receipt "$M_CANDIDATE" "$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("candidate_id",""))' "$APP_DIR_T/previous.json" 2>/dev/null)"
  UPGRADE_DOCTOR="$(run_env bevy2d doctor 2>&1)"
  check upgrade-doctor "DOCTOR result=PASS" "$UPGRADE_DOCTOR"
else
  echo "TEST upgrade SKIP no second candidate at $CANDIDATE_B"
fi

# --- 5. clean uninstall (installed copy), foreign file preserved, twice ok ---
UNINSTALL_OUT="$(run_env bevy2d uninstall 2>&1)"; UNINSTALL_RC=$?
echo "$UNINSTALL_OUT"
if [ "$UNINSTALL_RC" -eq 0 ]; then report PASS uninstall-exit "exit=0"; else report FAIL uninstall-exit "exit=$UNINSTALL_RC"; fi
if [ ! -e "$APP_DIR_T" ]; then report PASS uninstall-appdir-gone "$APP_DIR_T"; else report FAIL uninstall-appdir-gone "still present: $(ls -1 "$APP_DIR_T" 2>/dev/null)"; fi
LEFT_LINKS=""
for name in ai-proxy editor-code-mode editor-doctor-cli editor-mcp-server editor-playtest-cli editor-scene-cli editor-sdk-server play-scene bevy2d; do
  if [ -e "$BIN_HOME_T/$name" ] || [ -L "$BIN_HOME_T/$name" ]; then LEFT_LINKS="$LEFT_LINKS $name"; fi
done
if [ -z "$(printf '%s' "$LEFT_LINKS" | tr -d ' ')" ]; then report PASS uninstall-links-empty "no bevy2d links left"; else report FAIL uninstall-links-empty "left:$LEFT_LINKS"; fi
check foreign-file-kept-on-uninstall "mine" "$(run_env my-own-tool)"
if [ ! -e "$DATA_HOME_T/applications/bevy2d-editor.desktop" ]; then report PASS uninstall-desktop-gone "desktop removed"; else report FAIL uninstall-desktop-gone "desktop still present"; fi
SECOND_OUT="$(run_env bash "$REPO_ROOT/scripts/uninstall-user.sh" 2>&1)"; SECOND_RC=$?
if [ "$SECOND_RC" -eq 0 ]; then report PASS uninstall-again-exit "exit=0"; else report FAIL uninstall-again-exit "exit=$SECOND_RC out=$SECOND_OUT"; fi
check uninstall-again-note "nada instalado" "$SECOND_OUT"

echo "TEST-INSTALL-USER result=$([ "$FAIL" -eq 0 ] && echo PASS || echo FAIL) pass=$PASS fail=$FAIL candidate=$M_CANDIDATE port=$PORT"
[ "$FAIL" -eq 0 ]