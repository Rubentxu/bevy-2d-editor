#!/usr/bin/env bash
# Explicit update + rollback proof (TASK-530 / DIST-11):
#   no-install update/rollback named -> install A -> promote A locally
#   (TASK-525 beta, real certification on disk) -> update to the
#   promoted pin (idempotent, channel recorded) -> explicit update
#   A->B via installed `bevy2d update` (previous retained, doctor
#   PASS) -> active-session update/rollback refused -> rollback to A
#   (same certified bytes, doctor PASS) -> hash-consistent candidate
#   whose editor-scene-cli reports a wrong --version is rejected by
#   the doctor gate with automatic rollback -> promoted dir with a
#   broken RELEASE-MANIFEST binding rejected before switching ->
#   external-manager receipt is diagnosis-only -> uninstall removes
#   every generation. Nothing outside APP_DIR/bin-home changes (the
#   OPFS project of TASK-523 is never touched: sentinel + snapshot).
#
# Usage: scripts/test-update-rollback.sh [candidate-a [candidate-b]]
# Ports: a free 531xx port only; 5173 never touched. No network.
set -u

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CANDIDATE_A="${1:-$REPO_ROOT/dist/candidates/0.110.13-74f59f605983-x86_64-unknown-linux-gnu}"
CANDIDATE_B="${2:-$REPO_ROOT/dist/candidates/0.110.13-baf63ec98603-x86_64-unknown-linux-gnu}"
PASS=0; FAIL=0; SERVER_PID=""; WORK=""
report() { echo "TEST $2 $1 $3"; if [ "$1" = "PASS" ]; then PASS=$((PASS + 1)); else FAIL=$((FAIL + 1)); fi; }
check() { case "$3" in *"$2"*) report PASS "$1" "$2" ;; *) report FAIL "$1" "expected substring [$2] not in: $(printf '%s' "$3" | head -c 300)" ;; esac; }
stop_server() {
  # The backgrounded run_env subshell is NOT the node pid (node gets
  # reparented when the subshell dies), so find the server by its
  # cmdline needle, TERM it, then KILL only those verified pids.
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

[ -f "$CANDIDATE_A/CANDIDATE-MANIFEST.json" ] || { echo "TEST setup FAIL candidate A not found: $CANDIDATE_A" >&2; exit 2; }
[ -f "$CANDIDATE_B/CANDIDATE-MANIFEST.json" ] || { echo "TEST setup FAIL candidate B not found: $CANDIDATE_B" >&2; exit 2; }
NODE_BIN="$(command -v node || true)"
[ -n "$NODE_BIN" ] || { echo "TEST setup FAIL node required" >&2; exit 2; }
NODE_DIR="$(dirname "$NODE_BIN")"
WORK="$(mktemp -d)"
HOME_T="$WORK/home"; DATA_HOME_T="$HOME_T/.local/share"; BIN_HOME_T="$HOME_T/.local/bin"
APP_DIR_T="$DATA_HOME_T/bevy2d-editor"
mkdir -p "$HOME_T"
PORT=""
for P in $(seq 53100 53199); do
  if python3 -c 'import socket,sys; s=socket.socket(); s.bind(("127.0.0.1", int(sys.argv[1]))); s.close()' "$P" 2>/dev/null; then PORT=$P; break; fi
done
[ -n "$PORT" ] || { echo "TEST setup FAIL no free 531xx port" >&2; exit 2; }
echo "TEST setup candidateA=$CANDIDATE_A port=$PORT work=$WORK"
run_env() { env -i HOME="$HOME_T" USER="$(id -un)" PATH="$BIN_HOME_T:/usr/bin:/bin:$NODE_DIR" XDG_DATA_HOME="$DATA_HOME_T" XDG_BIN_HOME="$BIN_HOME_T" "$@"; }
receipt_field() { python3 -c 'import json,sys; r=json.load(open(sys.argv[1])); print(eval(sys.argv[2]))' "$APP_DIR_T/receipt.json" "$1" 2>/dev/null || echo "<missing>"; }
A_ID="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["candidate_id"])' "$CANDIDATE_A/CANDIDATE-MANIFEST.json")"
B_ID="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["candidate_id"])' "$CANDIDATE_B/CANDIDATE-MANIFEST.json")"

# --- setup: promote A locally (TASK-525 beta; real cert on disk) ---
PROMOTED_A="$WORK/releases/beta/$A_ID"
PROMOTE_OUT="$(bash "$REPO_ROOT/scripts/promote-release.sh" "$CANDIDATE_A" --channel beta --out-root "$WORK/releases" 2>&1)"; PROMOTE_RC=$?
echo "$PROMOTE_OUT" | tail -n 3
[ "$PROMOTE_RC" -eq 0 ] && [ -f "$PROMOTED_A/RELEASE-MANIFEST.json" ] && report PASS setup-promote-a "PROMOTED beta $A_ID" || report FAIL setup-promote-a "rc=$PROMOTE_RC out=$PROMOTE_OUT"

# --- setup: doctor-fail fixture C (hash-consistent, wrong --version) ---
FIXTURE_C="$WORK/candidate-doctor-fail"
python3 - "$CANDIDATE_B" "$FIXTURE_C" <<'PY'
import hashlib, json, os, shutil, sys, tarfile
src, dst = sys.argv[1], sys.argv[2]
man = json.load(open(os.path.join(src, "CANDIDATE-MANIFEST.json"), encoding="utf-8"))
os.makedirs(dst)
arts = {a["role"]: a for a in man["artifacts"]}
# web tarball: copied unchanged (same bytes, new manifest entry below)
shutil.copyfile(os.path.join(src, arts["web-bundle"]["file"]), os.path.join(dst, arts["web-bundle"]["file"]))
# native tarball: rebuilt with editor-scene-cli reporting version 0.0.0
tmp = dst + "-extract"; os.makedirs(tmp)
with tarfile.open(os.path.join(src, arts["native-package"]["file"]), "r:gz") as tf:
    tf.extractall(tmp)
tops = [d for d in os.listdir(tmp) if os.path.isdir(os.path.join(tmp, d))]
assert len(tops) == 1, tops
top = os.path.join(tmp, tops[0])
fake = os.path.join(top, "bin", "editor-scene-cli")
with open(fake, "w", encoding="utf-8") as fh:
    fh.write('#!/bin/sh\necho "editor-scene-cli 0.0.0"\n')
os.chmod(fake, 0o755)
native_name = arts["native-package"]["file"]
with tarfile.open(os.path.join(dst, native_name), "w:gz") as tf:
    tf.add(top, arcname=tops[0])
shutil.rmtree(tmp)

def sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest(), os.path.getsize(path)

fake_sha, fake_bytes = sha(fake) if os.path.exists(fake) else (None, None)
# (fake file was inside tmp, already removed: recompute from dst tarball member)
with tarfile.open(os.path.join(dst, native_name), "r:gz") as tf:
    member = next(m for m in tf.getmembers() if m.name.endswith("/bin/editor-scene-cli"))
    data = tf.extractfile(member).read()
fake_sha, fake_bytes = hashlib.sha256(data).hexdigest(), len(data)
new_man = dict(man)
new_man["candidate_id"] = "0.110.13-deadbeef5300-x86_64-unknown-linux-gnu"
new_man["candidate_id_web"] = "0.110.13-deadbeef5300-web"
new_man["commit"] = "deadbeef5300" + "0" * 28
new_arts = []
for a in man["artifacts"]:
    a = dict(a)
    d, s = sha(os.path.join(dst, a["file"]))
    a["sha256"], a["bytes"] = d, s
    new_arts.append(a)
new_man["artifacts"] = new_arts
new_man["binaries"] = [
    (dict(b, sha256=fake_sha, bytes=fake_bytes) if b["name"] == "editor-scene-cli" else dict(b))
    for b in man["binaries"]]
with open(os.path.join(dst, "CANDIDATE-MANIFEST.json"), "w", encoding="utf-8") as fh:
    json.dump(new_man, fh, indent=2)
with open(os.path.join(dst, "SHA256SUMS"), "w", encoding="utf-8") as fh:
    for a in new_arts:
        fh.write(f"{a['sha256']}  {a['file']}\n")
print(f"fixture C built candidate={new_man['candidate_id']} fake_scene_cli_sha={fake_sha}")
PY
[ -f "$FIXTURE_C/CANDIDATE-MANIFEST.json" ] && report PASS setup-fixture-c "$FIXTURE_C" || report FAIL setup-fixture-c "no fixture at $FIXTURE_C"
C_ID="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["candidate_id"])' "$FIXTURE_C/CANDIDATE-MANIFEST.json")"

# --- setup: tampered promoted dir (RELEASE-MANIFEST binding broken) ---
TAMPERED_PROMOTED="$WORK/promoted-tampered"
cp -R "$PROMOTED_A" "$TAMPERED_PROMOTED"
python3 - "$TAMPERED_PROMOTED/RELEASE-MANIFEST.json" <<'PY'
import json, sys
p = sys.argv[1]
r = json.load(open(p, encoding="utf-8"))
r["candidate_id"] = "0.0.0-tampered0000-x86_64-unknown-linux-gnu"
json.dump(r, open(p, "w", encoding="utf-8"), indent=2)
PY

# --- 0. update/rollback without a prior install: named, no-op ---
NOINST_UPDATE="$(run_env BEVY2D_APP_DIR="$APP_DIR_T" bash "$REPO_ROOT/scripts/bevy2d-launcher.sh" update "$PROMOTED_A" 2>&1)"; NOINST_RC=$?
[ "$NOINST_RC" -ne 0 ] && report PASS update-no-install-exit "exit=$NOINST_RC" || report FAIL update-no-install-exit "exit=0 out=$NOINST_UPDATE"
check update-no-install-named "sin instalacion previa" "$NOINST_UPDATE"
NOINST_ROLLBACK="$(run_env BEVY2D_APP_DIR="$APP_DIR_T" bash "$REPO_ROOT/scripts/bevy2d-launcher.sh" rollback 2>&1)"; NOINST_ROLLBACK_RC=$?
[ "$NOINST_ROLLBACK_RC" -ne 0 ] && report PASS rollback-no-install-exit "exit=$NOINST_ROLLBACK_RC" || report FAIL rollback-no-install-exit "exit=0 out=$NOINST_ROLLBACK_OUT"
check rollback-no-install-named "no hay instalacion" "$NOINST_ROLLBACK"

# --- 1. install A; rollback with nothing retained is named ---
INSTALL_A_OUT="$(run_env bash "$REPO_ROOT/scripts/install-user.sh" "$CANDIDATE_A" 2>&1)"; INSTALL_A_RC=$?
echo "$INSTALL_A_OUT" | tail -n 4
[ "$INSTALL_A_RC" -eq 0 ] && report PASS install-a-exit "exit=0" || report FAIL install-a-exit "exit=$INSTALL_A_RC out=$INSTALL_A_OUT"
check install-a-candidate "$A_ID" "$(receipt_field "r['candidate_id']")"
check install-a-manager "bevy2d-installer" "$(receipt_field "r.get('manager')")"
check install-a-single-version "1" "$(find "$APP_DIR_T/versions" -mindepth 1 -maxdepth 1 | wc -l)"
[ ! -e "$APP_DIR_T/previous.json" ] && report PASS install-a-no-previous "previous.json absent" || report FAIL install-a-no-previous "previous.json present"
A_DOCTOR="$(run_env bevy2d doctor 2>&1)"; echo "$A_DOCTOR"
check install-a-doctor "DOCTOR result=PASS" "$A_DOCTOR"
check install-a-doctor-prev-none "sin version anterior retenida" "$A_DOCTOR"
A_BINS_SHA="$(receipt_field "' '.join(b['sha256'] for b in r['binaries'])")"
NO_PREV_OUT="$(run_env bevy2d rollback 2>&1)"; NO_PREV_RC=$?
[ "$NO_PREV_RC" -ne 0 ] && report PASS rollback-nothing-exit "exit=$NO_PREV_RC" || report FAIL rollback-nothing-exit "exit=0 out=$NO_PREV_OUT"
check rollback-nothing-named "sin version anterior retenida" "$NO_PREV_OUT"
check rollback-nothing-keeps-a "$A_ID" "$(receipt_field "r['candidate_id']")"

# Sentinel outside the install tree (stands in for user data the
# update must never touch; the real project lives in browser OPFS).
mkdir -p "$WORK/outside-project"
printf 'user project bytes - do not touch\n' > "$WORK/outside-project/project.txt"
OUTSIDE_BEFORE="$(find "$HOME_T" -type f -not -path "$APP_DIR_T/*" -not -path "$BIN_HOME_T/*" -not -path "$DATA_HOME_T/applications/*" -exec sha256sum {} + 2>/dev/null | sort)"

# --- 2a. update to the promoted pin of the SAME candidate: idempotent,
# channel + release-manifest digest recorded in the receipt ---
UPDATE_PROMOTED_OUT="$(run_env bevy2d update "$PROMOTED_A" 2>&1)"; UPDATE_PROMOTED_RC=$?
echo "$UPDATE_PROMOTED_OUT" | tail -n 6
[ "$UPDATE_PROMOTED_RC" -eq 0 ] && report PASS update-promoted-exit "exit=0" || report FAIL update-promoted-exit "exit=$UPDATE_PROMOTED_RC out=$UPDATE_PROMOTED_OUT"
check update-promoted-channel "beta" "$(receipt_field "r.get('channel')")"
check update-promoted-relsha "$(sha256sum "$PROMOTED_A/RELEASE-MANIFEST.json" | awk '{print $1}')" "$(receipt_field "(r.get('release_manifest') or {}).get('sha256')")"
check update-promoted-still-a "$A_ID" "$(receipt_field "r['candidate_id']")"
check update-promoted-doctor "DOCTOR result=PASS" "$(run_env bevy2d doctor 2>&1)"

# --- 2b. explicit update A -> B through the installed launcher ---
UPDATE_B_OUT="$(run_env bevy2d update "$CANDIDATE_B" 2>&1)"; UPDATE_B_RC=$?
echo "$UPDATE_B_OUT" | tail -n 8
[ "$UPDATE_B_RC" -eq 0 ] && report PASS update-b-exit "exit=0" || report FAIL update-b-exit "exit=$UPDATE_B_RC out=$UPDATE_B_OUT"
check update-b-switch-note "actualizando desde $A_ID a $B_ID" "$UPDATE_B_OUT"
check update-b-gate-pass "doctor gate PASS" "$UPDATE_B_OUT"
check update-b-receipt "$B_ID" "$(receipt_field "r['candidate_id']")"
check update-b-previous-field "$A_ID" "$(receipt_field "r.get('previous_candidate_id')")"
check update-b-previous-receipt "$A_ID" "$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("candidate_id",""))' "$APP_DIR_T/previous.json" 2>/dev/null)"
check update-b-two-versions "2" "$(find "$APP_DIR_T/versions" -mindepth 1 -maxdepth 1 | wc -l)"
[ -f "$APP_DIR_T/versions/$A_ID/web/index.html" ] && report PASS update-b-a-payload-kept "$APP_DIR_T/versions/$A_ID" || report FAIL update-b-a-payload-kept "A payload missing"
check update-b-current "versions/$B_ID" "$(readlink "$APP_DIR_T/current")"
B_DOCTOR="$(run_env bevy2d doctor 2>&1)"; echo "$B_DOCTOR"
check update-b-doctor "DOCTOR result=PASS" "$B_DOCTOR"
check update-b-doctor-prev "previous=$A_ID payload conservado" "$B_DOCTOR"
check update-b-version-previous "$A_ID" "$(run_env bevy2d version 2>&1)"

# --- 3. active session: update and rollback refused while serving ---
run_env bevy2d open --port "$PORT" --no-browser >"$WORK/open.log" 2>&1 &
SERVER_PID=$!
SERVED=0
for _ in $(seq 1 50); do
  if curl -fsS -o /dev/null "http://127.0.0.1:$PORT/" 2>/dev/null; then SERVED=1; break; fi
  sleep 0.2
done
[ "$SERVED" -eq 1 ] && report PASS session-serves-b "GET / 200 on $PORT" || report FAIL session-serves-b "no response; log: $(cat "$WORK/open.log")"
ACTIVE_UPDATE_OUT="$(run_env bevy2d update "$PROMOTED_A" 2>&1)"; ACTIVE_UPDATE_RC=$?
[ "$ACTIVE_UPDATE_RC" -ne 0 ] && report PASS active-update-refused "exit=$ACTIVE_UPDATE_RC" || report FAIL active-update-refused "exit=0 out=$ACTIVE_UPDATE_OUT"
check active-update-named "sesion activa" "$ACTIVE_UPDATE_OUT"
check active-update-keeps-b "$B_ID" "$(receipt_field "r['candidate_id']")"
ACTIVE_ROLLBACK_OUT="$(run_env bevy2d rollback 2>&1)"; ACTIVE_ROLLBACK_RC=$?
[ "$ACTIVE_ROLLBACK_RC" -ne 0 ] && report PASS active-rollback-refused "exit=$ACTIVE_ROLLBACK_RC" || report FAIL active-rollback-refused "exit=0 out=$ACTIVE_ROLLBACK_OUT"
check active-rollback-named "sesion activa" "$ACTIVE_ROLLBACK_OUT"
check active-session-still-serves "200" "$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PORT/")"
stop_server

# --- 4. rollback B -> A: retained payload, certified bytes identical ---
ROLLBACK_OUT="$(run_env bevy2d rollback 2>&1)"; ROLLBACK_RC=$?
echo "$ROLLBACK_OUT"
[ "$ROLLBACK_RC" -eq 0 ] && report PASS rollback-exit "exit=0" || report FAIL rollback-exit "exit=$ROLLBACK_RC out=$ROLLBACK_OUT"
check rollback-active-note "rollback: version=$A_ID activa (desde $B_ID)" "$ROLLBACK_OUT"
check rollback-receipt "$A_ID" "$(receipt_field "r['candidate_id']")"
check rollback-current "versions/$A_ID" "$(readlink "$APP_DIR_T/current")"
check rollback-same-bytes "$A_BINS_SHA" "$(receipt_field "' '.join(b['sha256'] for b in r['binaries'])")"
check rollback-doctor "DOCTOR result=PASS" "$(run_env bevy2d doctor 2>&1)"
check rollback-previous-now-b "$B_ID" "$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("candidate_id",""))' "$APP_DIR_T/previous.json" 2>/dev/null)"
check rollback-bin-link-a "$APP_DIR_T/versions/$A_ID/launcher/bevy2d" "$(readlink -f "$BIN_HOME_T/bevy2d")"

# --- 5. doctor-failing candidate: gate rejects + auto-rollback to A ---
UPDATE_C_OUT="$(run_env bevy2d update "$FIXTURE_C" 2>&1)"; UPDATE_C_RC=$?
echo "$UPDATE_C_OUT" | tail -n 12
[ "$UPDATE_C_RC" -ne 0 ] && report PASS doctorfail-update-refused "exit=$UPDATE_C_RC" || report FAIL doctorfail-update-refused "exit=0 out=$UPDATE_C_OUT"
check doctorfail-gate-named "DOCTOR GATE FAIL" "$UPDATE_C_OUT"
check doctorfail-agent-named "agent-binary-version" "$UPDATE_C_OUT"
check doctorfail-auto-rollback "ROLLBACK aplicado" "$UPDATE_C_OUT"
check doctorfail-receipt-still-a "$A_ID" "$(receipt_field "r['candidate_id']")"
check doctorfail-current-still-a "versions/$A_ID" "$(readlink "$APP_DIR_T/current")"
check doctorfail-doctor "DOCTOR result=PASS" "$(run_env bevy2d doctor 2>&1)"
[ ! -e "$APP_DIR_T/versions/$C_ID" ] && report PASS doctorfail-payload-removed "versions/$C_ID" || report FAIL doctorfail-payload-removed "C payload left behind"
[ ! -e "$APP_DIR_T/previous.json" ] && report PASS doctorfail-previous-consumed "previous.json absent" || report FAIL doctorfail-previous-consumed "previous.json left"
(cd "$FIXTURE_C" && sha256sum -c SHA256SUMS >/dev/null 2>&1) && report PASS doctorfail-source-untouched "$FIXTURE_C" || report FAIL doctorfail-source-untouched "fixture mutated"

# --- 6. promoted dir with broken RELEASE-MANIFEST binding: rejected
# before switching (candidate bytes themselves are untouched) ---
TAMPERED_OUT="$(run_env bevy2d update "$TAMPERED_PROMOTED" 2>&1)"; TAMPERED_RC=$?
echo "$TAMPERED_OUT" | tail -n 4
[ "$TAMPERED_RC" -ne 0 ] && report PASS tampered-promoted-refused "exit=$TAMPERED_RC" || report FAIL tampered-promoted-refused "exit=0 out=$TAMPERED_OUT"
check tampered-promoted-named "binding candidate_id" "$TAMPERED_OUT"
check tampered-promoted-keeps-a "$A_ID" "$(receipt_field "r['candidate_id']")"
check tampered-promoted-current "versions/$A_ID" "$(readlink "$APP_DIR_T/current")"

# --- 7. external manager in receipt: diagnosis-only (AC#3) ---
python3 - "$APP_DIR_T/receipt.json" <<'PY'
import json, sys
p = sys.argv[1]
r = json.load(open(p, encoding="utf-8"))
r["manager"] = "homebrew"
json.dump(r, open(p, "w", encoding="utf-8"), indent=2)
PY
EXT_UPDATE_OUT="$(run_env bevy2d update "$CANDIDATE_B" 2>&1)"; EXT_UPDATE_RC=$?
[ "$EXT_UPDATE_RC" -ne 0 ] && report PASS external-update-refused "exit=$EXT_UPDATE_RC" || report FAIL external-update-refused "exit=0 out=$EXT_UPDATE_OUT"
check external-update-named "gestor externo" "$EXT_UPDATE_OUT"
EXT_ROLLBACK_OUT="$(run_env bevy2d rollback 2>&1)"; EXT_ROLLBACK_RC=$?
[ "$EXT_ROLLBACK_RC" -ne 0 ] && report PASS external-rollback-refused "exit=$EXT_ROLLBACK_RC" || report FAIL external-rollback-refused "exit=0 out=$EXT_ROLLBACK_OUT"
check external-rollback-named "gestor externo" "$EXT_ROLLBACK_OUT"
check external-keeps-a "$A_ID" "$(receipt_field "r['candidate_id']")"
EXT_DOCTOR="$(run_env bevy2d doctor 2>&1)"
check external-doctor-named "DOCTOR manager FAIL" "$EXT_DOCTOR"
check external-doctor-refers "solo diagnostica" "$EXT_DOCTOR"
python3 - "$APP_DIR_T/receipt.json" <<'PY'
import json, sys
p = sys.argv[1]
r = json.load(open(p, encoding="utf-8"))
r["manager"] = "bevy2d-installer"
json.dump(r, open(p, "w", encoding="utf-8"), indent=2)
PY
check external-restored-doctor "DOCTOR result=PASS" "$(run_env bevy2d doctor 2>&1)"

# --- 8. update works again after restore; uninstall removes all ---
UPDATE_AGAIN_OUT="$(run_env bevy2d update "$CANDIDATE_B" 2>&1)"; UPDATE_AGAIN_RC=$?
[ "$UPDATE_AGAIN_RC" -eq 0 ] && report PASS update-again-exit "exit=0" || report FAIL update-again-exit "exit=$UPDATE_AGAIN_RC out=$UPDATE_AGAIN_OUT"
check update-again-receipt "$B_ID" "$(receipt_field "r['candidate_id']")"
OUTSIDE_AFTER="$(find "$HOME_T" -type f -not -path "$APP_DIR_T/*" -not -path "$BIN_HOME_T/*" -not -path "$DATA_HOME_T/applications/*" -exec sha256sum {} + 2>/dev/null | sort)"
[ "$OUTSIDE_BEFORE" = "$OUTSIDE_AFTER" ] && report PASS outside-tree-untouched "no writes outside APP_DIR/bin-home (OPFS project untouched)" || report FAIL outside-tree-untouched "changed: $OUTSIDE_AFTER"
UNINSTALL_OUT="$(run_env bevy2d uninstall 2>&1)"; UNINSTALL_RC=$?
echo "$UNINSTALL_OUT" | tail -n 3
[ "$UNINSTALL_RC" -eq 0 ] && report PASS uninstall-exit "exit=0" || report FAIL uninstall-exit "exit=$UNINSTALL_RC out=$UNINSTALL_OUT"
[ ! -e "$APP_DIR_T" ] && report PASS uninstall-appdir-gone "$APP_DIR_T (incl. previous.json + install-user.sh)" || report FAIL uninstall-appdir-gone "left: $(ls -1 "$APP_DIR_T" 2>/dev/null)"

 echo "TEST-UPDATE-ROLLBACK result=$([ "$FAIL" -eq 0 ] && echo PASS || echo FAIL) pass=$PASS fail=$FAIL candidateA=$A_ID candidateB=$B_ID port=$PORT"
[ "$FAIL" -eq 0 ]
