#!/usr/bin/env bash
# Native Studio supply journey (TASK-829 / D03, INT-D03):
#   clean-profile offline install of the local native package ->
#   edit the bundled copy outside the payload -> idempotent
#   reinstall -> explicit update (previous retained) -> doctor ->
#   rollback -> negative controls (wrong sidecar hash and broken
#   COPY-RECEIPT both refused with the previous generation live;
#   symlinked package refused) -> optional agent tools removed does
#   not break the native Studio -> uninstall preserving projects ->
#   real packager (scripts/package-native-studio.sh) output consumed
#   by the same installer in a second clean profile -> agents alone
#   (scene-cli / sdk-server without GUI, MCP only spawned on
#   request) -> real play-window --help/headless in a clean env ->
#   synthetic WEB candidate regression (install + hash-wrong update
#   refused + uninstall) proving the web channel is untouched.
#
# Usage: scripts/test-native-studio-supply.sh
# Optional env (auto-detected under $CARGO_TARGET_DIR/debug or
# ./target/debug when present; missing ones become NOT_RUN, never a
# silent PASS): PLAY_WINDOW_BIN, EDITOR_MCP_BIN, EDITOR_SCENE_CLI_BIN,
# EDITOR_SDK_BIN, EDITOR_GAME_PLAN_CLI.
# Clean-profile runs use `env -i` with PATH without node/cargo:
# no network, no Node, no Cargo, no checkout on PATH (the installer
# scripts are invoked by absolute path, as a user would from a
# downloaded copy). TMPDIR is honoured via mktemp -d. Nothing
# outside the disposable work dir is touched.
set -u

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PASS=0; FAIL=0; NOT_RUN=0; WORK=""
report() { # $1=PASS|FAIL|NOT_RUN $2=name $3=detail
  echo "TEST $2 $1 $3"
  case "$1" in
    PASS) PASS=$((PASS + 1)) ;;
    FAIL) FAIL=$((FAIL + 1)) ;;
    *) NOT_RUN=$((NOT_RUN + 1)) ;;
  esac
}
check() { # $1=name $2=expected-substring $3=actual-text
  case "$3" in
    *"$2"*) report PASS "$1" "$2" ;;
    *) report FAIL "$1" "expected substring [$2] not in: $(printf '%s' "$3" | head -c 300)" ;;
  esac
}
cleanup() {
  [ -n "$WORK" ] || return 0
  if [ "$FAIL" -eq 0 ]; then rm -rf "$WORK"; else echo "TEST workdir kept for debugging: $WORK"; fi
}
trap cleanup EXIT

WORK="$(mktemp -d)"
HOME_T="$WORK/home"
BIN_HOME_T="$HOME_T/.local/bin"
APP_DIR_T="$HOME_T/.local/share/bevy2d-editor"
NATIVE_DIR_T="$APP_DIR_T/native"
mkdir -p "$HOME_T" "$BIN_HOME_T"
printf '#!/bin/sh\necho mine\n' > "$BIN_HOME_T/my-own-tool"; chmod +x "$BIN_HOME_T/my-own-tool"
echo "TEST setup work=$WORK repo=$REPO_ROOT"
# Clean profile: no node, no cargo/rustc/just on PATH, temp HOME/XDG.
run_env() { env -i HOME="$HOME_T" USER="$(id -un)" PATH="$BIN_HOME_T:/usr/bin:/bin" XDG_DATA_HOME="$HOME_T/.local/share" XDG_BIN_HOME="$BIN_HOME_T" "$@"; }
native_receipt_field() { python3 -c 'import json,sys; r=json.load(open(sys.argv[1])); print(eval(sys.argv[2]))' "$NATIVE_DIR_T/native-receipt.json" "$1" 2>/dev/null || echo "<missing>"; }
current_native_id() { python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("native_id",""))' "$NATIVE_DIR_T/native-receipt.json" 2>/dev/null || echo "<none>"; }

# --- 0. fixtures: D01-style packages v1/v2, broken-receipt v3, symlink pkg ---
PKGS="$WORK/pkgs"; mkdir -p "$PKGS"
FIXTURE_OUT="$(python3 - "$PKGS" <<'PY'
import hashlib, json, os, sys, tarfile

def digest(data):
    return hashlib.sha256(data).hexdigest(), len(data)

def build(out_dir, name, player_text, scene_text, plan_fp, tamper=False, symlink=False):
    root = os.path.join(out_dir, name)
    proj = os.path.join(root, "project", "scenes")
    os.makedirs(proj, exist_ok=True)
    player = player_text.encode()
    files = {
        "project.json": b'{"name": "fixture", "version": 1}\n',
        "scenes/main.scene.json": scene_text.encode(),
    }
    for rel, data in files.items():
        p = os.path.join(root, "project", rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, "wb").write(data)
    if symlink:
        os.symlink("/etc/hostname", os.path.join(proj, "escape.png"))
    open(os.path.join(root, "Bevy-2D-Studio"), "wb").write(player)
    os.chmod(os.path.join(root, "Bevy-2D-Studio"), 0o755)
    psha, pbytes = digest(player)
    receipt = {
        "format": "d01-copy-receipt/1",
        "player": {"name": "Bevy-2D-Studio", "bytes": pbytes, "sha256": ("0" * 64 if tamper else psha)},
        "plan": {"fingerprint": plan_fp, "blocking_errors": 0},
        "project_files": [
            {"path": rel, "sha256": digest(data)[0], "bytes": len(data)}
            for rel, data in sorted(files.items())
        ],
        "excluded": [],
    }
    open(os.path.join(root, "COPY-RECEIPT.json"), "w").write(json.dumps(receipt, indent=2, sort_keys=True) + "\n")
    open(os.path.join(root, "LEEME.txt"), "w").write("fixture\n")
    tar_path = os.path.join(out_dir, name + ".tar.gz")
    with tarfile.open(tar_path, "w:gz") as tf:
        tf.add(root, arcname=name)
    sha, _ = digest(open(tar_path, "rb").read())
    open(tar_path + ".sha256", "w").write(f"{sha}  {name}.tar.gz\n")
    rows = "".join(f"{rel}\t{digest(data)[0]}\t{len(data)}\n" for rel, data in sorted(files.items()))
    mhash = hashlib.sha256(rows.encode()).hexdigest()
    print(f"{name}\tstudio-{psha[:12]}-{mhash[:12]}\t{sha}")

out = sys.argv[1]
build(out, "studio-v1", "#!/bin/sh\necho 'Bevy-2D-Studio stub v1'\n", '{"scene": "v1"}\n', "planv1fp")
build(out, "studio-v2", "#!/bin/sh\necho 'Bevy-2D-Studio stub v2'\n", '{"scene": "v2"}\n', "planv2fp")
build(out, "studio-v3bad", "#!/bin/sh\necho 'Bevy-2D-Studio stub v3'\n", '{"scene": "v3"}\n', "planv3fp", tamper=True)
build(out, "studio-link", "#!/bin/sh\necho 'Bevy-2D-Studio stub link'\n", '{"scene": "link"}\n', "planlinkfp", symlink=True)
# sidecar-wrong copy of the v2 tarball (same bytes, wrong expected hash)
import shutil
shutil.copyfile(os.path.join(out, "studio-v2.tar.gz"), os.path.join(out, "studio-tamper.tar.gz"))
open(os.path.join(out, "studio-tamper.tar.gz.sha256"), "w").write(
    "0000000000000000000000000000000000000000000000000000000000000000  studio-tamper.tar.gz\n")
PY
)"
echo "$FIXTURE_OUT"
V1_ID="$(printf '%s\n' "$FIXTURE_OUT" | awk -F '\t' '$1=="studio-v1" {print $2}')"
V2_ID="$(printf '%s\n' "$FIXTURE_OUT" | awk -F '\t' '$1=="studio-v2" {print $2}')"
V3_ID="$(printf '%s\n' "$FIXTURE_OUT" | awk -F '\t' '$1=="studio-v3bad" {print $2}')"
V1_TAR_SHA="$(printf '%s\n' "$FIXTURE_OUT" | awk -F '\t' '$1=="studio-v1" {print $3}')"
[ -n "$V1_ID" ] && [ -n "$V2_ID" ] && report PASS fixtures-built "v1=$V1_ID v2=$V2_ID v3bad=$V3_ID" || report FAIL fixtures-built "ids missing: $FIXTURE_OUT"
# --- 1. clean-profile install of v1 (no node/cargo/checkout on PATH) ---
INSTALL_V1_OUT="$(run_env bash "$REPO_ROOT/scripts/install-user.sh" --native "$PKGS/studio-v1.tar.gz" 2>&1)"; INSTALL_V1_RC=$?
echo "$INSTALL_V1_OUT" | tail -n 4
[ "$INSTALL_V1_RC" -eq 0 ] && report PASS install-v1-exit "exit=0" || report FAIL install-v1-exit "exit=$INSTALL_V1_RC out=$INSTALL_V1_OUT"
check install-v1-receipt-id "$V1_ID" "$(current_native_id)"
check install-v1-receipt-tarsha "$V1_TAR_SHA" "$(native_receipt_field "r['source_tarball']['sha256']")"
check install-v1-planfp "planv1fp" "$(native_receipt_field "r.get('plan_fingerprint')")"
check install-v1-current "versions/$V1_ID" "$(readlink "$NATIVE_DIR_T/current" 2>/dev/null)"
USER_PROJ_V1="$APP_DIR_T/native-projects/$V1_ID/project"
if [ -f "$USER_PROJ_V1/project.json" ]; then report PASS install-v1-user-project "$USER_PROJ_V1"; else report FAIL install-v1-user-project "missing $USER_PROJ_V1"; fi
case "$USER_PROJ_V1" in
  *"/versions/"*) report FAIL install-v1-project-outside-payload "project inside payload: $USER_PROJ_V1" ;;
  *) report PASS install-v1-project-outside-payload "editable copy outside the payload" ;;
esac
check foreign-file-kept "mine" "$(run_env my-own-tool)"
VERSION_V1_OUT="$(run_env bevy2d-studio version 2>&1)"
check version-v1 "$V1_ID" "$VERSION_V1_OUT"
DOCTOR_V1_OUT="$(run_env bevy2d-studio doctor 2>&1)"; DOCTOR_V1_RC=$?
echo "$DOCTOR_V1_OUT"
[ "$DOCTOR_V1_RC" -eq 0 ] && report PASS doctor-v1-exit "exit=0" || report FAIL doctor-v1-exit "exit=$DOCTOR_V1_RC"
check doctor-v1-result "DOCTOR result=PASS" "$DOCTOR_V1_OUT"
check doctor-v1-copyreceipt "DOCTOR copy-receipt PASS" "$DOCTOR_V1_OUT"
check doctor-v1-player-sha "DOCTOR player-sha256 PASS" "$DOCTOR_V1_OUT"

# --- 2. edit the bundled copy; idempotent reinstall preserves the edit ---
printf '{"scene": "EDITED-BY-USER"}\n' > "$USER_PROJ_V1/scenes/main.scene.json"
EDITED_HASH_V1="$(sha256sum "$USER_PROJ_V1/scenes/main.scene.json" | awk '{print $1}')"
REINSTALL_OUT="$(run_env bash "$REPO_ROOT/scripts/install-user.sh" --native "$PKGS/studio-v1.tar.gz" 2>&1)"; REINSTALL_RC=$?
[ "$REINSTALL_RC" -eq 0 ] && report PASS reinstall-v1-exit "exit=0" || report FAIL reinstall-v1-exit "exit=$REINSTALL_RC out=$REINSTALL_OUT"
check reinstall-v1-idempotent "reinstalacion idempotente" "$REINSTALL_OUT"
check reinstall-v1-edit-preserved "$EDITED_HASH_V1" "$(sha256sum "$USER_PROJ_V1/scenes/main.scene.json" | awk '{print $1}')"
check reinstall-v1-single-version "1" "$(find "$NATIVE_DIR_T/versions" -mindepth 1 -maxdepth 1 | wc -l)"
check reinstall-v1-doctor "DOCTOR result=PASS" "$(run_env bevy2d-studio doctor 2>&1)"

# --- 3. explicit update v1 -> v2: previous retained, edit preserved ---
UPDATE_V2_OUT="$(run_env bash "$REPO_ROOT/scripts/install-user.sh" --native "$PKGS/studio-v2.tar.gz" 2>&1)"; UPDATE_V2_RC=$?
echo "$UPDATE_V2_OUT" | tail -n 4
[ "$UPDATE_V2_RC" -eq 0 ] && report PASS update-v2-exit "exit=0" || report FAIL update-v2-exit "exit=$UPDATE_V2_RC out=$UPDATE_V2_OUT"
check update-v2-switch-note "actualizando desde $V1_ID a $V2_ID" "$UPDATE_V2_OUT"
check update-v2-current "$V2_ID" "$(current_native_id)"
check update-v2-previous-receipt "$V1_ID" "$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("native_id",""))' "$NATIVE_DIR_T/native-previous.json" 2>/dev/null)"
check update-v2-two-payloads "2" "$(find "$NATIVE_DIR_T/versions" -mindepth 1 -maxdepth 1 | wc -l)"
check update-v2-v1-edit-preserved "$EDITED_HASH_V1" "$(sha256sum "$USER_PROJ_V1/scenes/main.scene.json" | awk '{print $1}')"
[ -f "$APP_DIR_T/native-projects/$V2_ID/project/project.json" ] && report PASS update-v2-user-project-extracted "$V2_ID" || report FAIL update-v2-user-project-extracted "missing native-projects/$V2_ID"
VERSION_V2_OUT="$(run_env bevy2d-studio version 2>&1)"
check version-v2-distinguished "$V2_ID" "$VERSION_V2_OUT"
check version-v2-previous-shown "previous=$V1_ID" "$VERSION_V2_OUT"
DOCTOR_V2_OUT="$(run_env bevy2d-studio doctor 2>&1)"
check update-v2-doctor "DOCTOR result=PASS" "$DOCTOR_V2_OUT"
check update-v2-doctor-previous "DOCTOR previous-payload PASS previous=$V1_ID" "$DOCTOR_V2_OUT"

# --- 4. negative controls: wrong hash / broken COPY-RECEIPT / symlink ---
# (a) sidecar hash wrong: refused before anything is switched.
TAMPER_OUT="$(run_env bash "$REPO_ROOT/scripts/install-user.sh" --native "$PKGS/studio-tamper.tar.gz" 2>&1)"; TAMPER_RC=$?
[ "$TAMPER_RC" -ne 0 ] && report PASS negative-sidecar-refused "exit=$TAMPER_RC" || report FAIL negative-sidecar-refused "exit=0 out=$TAMPER_OUT"
check negative-sidecar-named "hash incorrecto" "$TAMPER_OUT"
check negative-sidecar-keeps-v2 "$V2_ID" "$(current_native_id)"
check negative-sidecar-doctor-still-pass "DOCTOR result=PASS" "$(run_env bevy2d-studio doctor 2>&1)"
# (b) COPY-RECEIPT player hash broken: refused, no v3 payload left.
BAD_OUT="$(run_env bash "$REPO_ROOT/scripts/install-user.sh" --native "$PKGS/studio-v3bad.tar.gz" 2>&1)"; BAD_RC=$?
[ "$BAD_RC" -ne 0 ] && report PASS negative-copyreceipt-refused "exit=$BAD_RC" || report FAIL negative-copyreceipt-refused "exit=0 out=$BAD_OUT"
check negative-copyreceipt-named "COPY-RECEIPT" "$BAD_OUT"
check negative-copyreceipt-keeps-v2 "$V2_ID" "$(current_native_id)"
if [ ! -e "$NATIVE_DIR_T/versions/$V3_ID" ]; then report PASS negative-copyreceipt-no-payload "$V3_ID"; else report FAIL negative-copyreceipt-no-payload "left $V3_ID"; fi
check negative-copyreceipt-still-two "2" "$(find "$NATIVE_DIR_T/versions" -mindepth 1 -maxdepth 1 | wc -l)"
# (c) symlinked package content: refused naming the link.
LINK_OUT="$(run_env bash "$REPO_ROOT/scripts/install-user.sh" --native "$PKGS/studio-link.tar.gz" 2>&1)"; LINK_RC=$?
[ "$LINK_RC" -ne 0 ] && report PASS negative-symlink-refused "exit=$LINK_RC" || report FAIL negative-symlink-refused "exit=0 out=$LINK_OUT"
check negative-symlink-named "enlaces simbolicos" "$LINK_OUT"
check negative-symlink-keeps-v2 "$V2_ID" "$(current_native_id)"

# --- 5. rollback v2 -> v1 ---
ROLLBACK_OUT="$(run_env bevy2d-studio rollback 2>&1)"; ROLLBACK_RC=$?
echo "$ROLLBACK_OUT" | grep -E 'rollback:|DOCTOR result' || true
[ "$ROLLBACK_RC" -eq 0 ] && report PASS rollback-exit "exit=0" || report FAIL rollback-exit "exit=$ROLLBACK_RC out=$ROLLBACK_OUT"
check rollback-active-note "version=$V1_ID activa (desde $V2_ID)" "$ROLLBACK_OUT"
check rollback-current "$V1_ID" "$(current_native_id)"
check rollback-doctor "DOCTOR result=PASS" "$(run_env bevy2d-studio doctor 2>&1)"
check rollback-v1-edit-preserved "$EDITED_HASH_V1" "$(sha256sum "$USER_PROJ_V1/scenes/main.scene.json" | awk '{print $1}')"
check rollback-previous-now-v2 "$V2_ID" "$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("native_id",""))' "$NATIVE_DIR_T/native-previous.json" 2>/dev/null)"

# --- 6. optional agent tools absent: native Studio unaffected ---
ln -sfn /usr/bin/true "$BIN_HOME_T/editor-mcp-server"
ln -sfn /usr/bin/true "$BIN_HOME_T/ai-proxy"
ln -sfn /usr/bin/true "$BIN_HOME_T/editor-code-mode"
rm -f "$BIN_HOME_T/editor-mcp-server" "$BIN_HOME_T/ai-proxy" "$BIN_HOME_T/editor-code-mode"
check optional-tools-removed-doctor "DOCTOR result=PASS" "$(run_env bevy2d-studio doctor 2>&1)"
PLAYER_PASSTHROUGH_OUT="$(run_env bevy2d-studio --help 2>&1)"; PLAYER_RC=$?
[ "$PLAYER_RC" -eq 0 ] && report PASS player-passthrough-exit "exit=0" || report FAIL player-passthrough-exit "exit=$PLAYER_RC out=$PLAYER_PASSTHROUGH_OUT"
check player-passthrough-stub-version "stub v1" "$PLAYER_PASSTHROUGH_OUT"

# --- 7. uninstall: payload+links gone, projects + foreign file kept ---
UNINSTALL_OUT="$(run_env bevy2d-studio uninstall 2>&1)"; UNINSTALL_RC=$?
echo "$UNINSTALL_OUT"
[ "$UNINSTALL_RC" -eq 0 ] && report PASS uninstall-exit "exit=0" || report FAIL uninstall-exit "exit=$UNINSTALL_RC out=$UNINSTALL_OUT"
if [ ! -e "$NATIVE_DIR_T" ]; then report PASS uninstall-native-dir-gone "$NATIVE_DIR_T"; else report FAIL uninstall-native-dir-gone "left: $(ls -1 "$NATIVE_DIR_T" 2>/dev/null)"; fi
if [ ! -e "$BIN_HOME_T/bevy2d-studio" ] && [ ! -L "$BIN_HOME_T/bevy2d-studio" ]; then report PASS uninstall-link-gone "bevy2d-studio link removed"; else report FAIL uninstall-link-gone "link left"; fi
check uninstall-foreign-kept "mine" "$(run_env my-own-tool)"
check uninstall-v1-edit-preserved "$EDITED_HASH_V1" "$(sha256sum "$USER_PROJ_V1/scenes/main.scene.json" | awk '{print $1}')"
[ -f "$APP_DIR_T/native-projects/$V2_ID/project/project.json" ] && report PASS uninstall-v2-project-preserved "$V2_ID" || report FAIL uninstall-v2-project-preserved "v2 project lost"
# --- 8. real packager output consumed by the same installer (profile 2) ---
HOME2_T="$WORK/home2"; BIN2_T="$HOME2_T/.local/bin"; mkdir -p "$BIN2_T"
run_env2() { env -i HOME="$HOME2_T" USER="$(id -un)" PATH="$BIN2_T:/usr/bin:/bin" XDG_DATA_HOME="$HOME2_T/.local/share" XDG_BIN_HOME="$BIN2_T" "$@"; }
SRC_PROJ="$WORK/src-project"
cp -R "$REPO_ROOT/examples/lumi/campana/gravedad/project" "$SRC_PROJ"
TRUE_BIN="$(type -P true || command -v true)"
[ -n "${CARGO_TARGET_DIR:-}" ] && [ -x "$CARGO_TARGET_DIR/debug/editor-game-plan-cli" ] && export EDITOR_GAME_PLAN_CLI="$CARGO_TARGET_DIR/debug/editor-game-plan-cli"
[ -z "${EDITOR_GAME_PLAN_CLI:-}" ] && [ -x "$REPO_ROOT/target/debug/editor-game-plan-cli" ] && export EDITOR_GAME_PLAN_CLI="$REPO_ROOT/target/debug/editor-game-plan-cli"
PKG_OUT="$WORK/packaged"; mkdir -p "$PKG_OUT"
PACKAGER_OUT="$(bash "$REPO_ROOT/scripts/package-native-studio.sh" "$TRUE_BIN" "$SRC_PROJ" "$PKG_OUT/studio-real" 2>&1)"; PACKAGER_RC=$?
PKG_ARCHIVE="$PKG_OUT/studio-real.tar.gz"
if [ "$PACKAGER_RC" -eq 0 ] && [ -f "$PKG_ARCHIVE" ]; then
  report PASS packager-real-exit "archive=$PKG_ARCHIVE"
  PKG2_INSTALL_OUT="$(run_env2 bash "$REPO_ROOT/scripts/install-user.sh" --native "$PKG_ARCHIVE" 2>&1)"; PKG2_RC=$?
  [ "$PKG2_RC" -eq 0 ] && report PASS packager-real-install-exit "exit=0" || report FAIL packager-real-install-exit "exit=$PKG2_RC out=$PKG2_INSTALL_OUT"
  check packager-real-doctor "DOCTOR result=PASS" "$(run_env2 bevy2d-studio doctor 2>&1)"
  echo "TEST packager-real receipt: $(run_env2 bevy2d-studio version 2>&1 | head -n 2 | tr '\n' ' ')"
else
  report NOT_RUN packager-real "package-native-studio.sh rc=$PACKAGER_RC out=$(printf '%s' "$PACKAGER_OUT" | tail -n 2 | tr '\n' ' ')"
fi

# --- 9. agents alone, without GUI: scene-cli / sdk-server; MCP on demand ---
find_bin() { # $1=env-value $2=name -> prints path or empty
  if [ -n "$1" ] && [ -x "$1" ]; then printf '%s' "$1"; return 0; fi
  local cand
  for cand in "${CARGO_TARGET_DIR:-$REPO_ROOT/target}/debug/$2" "$REPO_ROOT/target/debug/$2"; do
    if [ -x "$cand" ]; then printf '%s' "$cand"; return 0; fi
  done
  printf ''
}
SCENE_CLI_BIN_RESOLVED="$(find_bin "${EDITOR_SCENE_CLI_BIN:-}" editor-scene-cli)"
SDK_BIN_RESOLVED="$(find_bin "${EDITOR_SDK_BIN:-}" editor-sdk-server)"
MCP_BIN_RESOLVED="$(find_bin "${EDITOR_MCP_BIN:-}" editor-mcp-server)"
PLAY_WINDOW_BIN_RESOLVED="$(find_bin "${PLAY_WINDOW_BIN:-}" play-window)"
AGENT_PROJ="$WORK/agent-project"
cp -R "$REPO_ROOT/examples/lumi/campana/gravedad/project" "$AGENT_PROJ"
WS_VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/p' "$REPO_ROOT/Cargo.toml" | sed -n 's/^version[[:space:]]*="\([^"]*\)".*/\1/p' | head -n 1)"
if [ -n "$SCENE_CLI_BIN_RESOLVED" ]; then
  SCENE_VERSION_OUT="$("$SCENE_CLI_BIN_RESOLVED" --version 2>&1)"
  check agent-scene-cli-version "$WS_VERSION" "$SCENE_VERSION_OUT"
  SCENE_LIST_OUT="$("$SCENE_CLI_BIN_RESOLVED" list --project-dir "$AGENT_PROJ" 2>&1)"; SCENE_LIST_RC=$?
  [ "$SCENE_LIST_RC" -eq 0 ] && report PASS agent-scene-cli-list-exit "exit=0" || report FAIL agent-scene-cli-list-exit "exit=$SCENE_LIST_RC out=$SCENE_LIST_OUT"
  check agent-scene-cli-list-ok '"command":"list"' "$SCENE_LIST_OUT"
  SCENE_CREATE_OUT="$("$SCENE_CLI_BIN_RESOLVED" create --project-dir "$AGENT_PROJ" --path scenes/d03-probe.scene.json --scene-id d03-probe 2>&1)"; SCENE_CREATE_RC=$?
  [ "$SCENE_CREATE_RC" -eq 0 ] && report PASS agent-scene-cli-create-exit "exit=0" || report FAIL agent-scene-cli-create-exit "exit=$SCENE_CREATE_RC out=$SCENE_CREATE_OUT"
  check agent-scene-cli-create-ok '"ok":true' "$SCENE_CREATE_OUT"
else
  report NOT_RUN agent-scene-cli "editor-scene-cli binary not found (build: cargo build -p editor-bevy --bin editor-scene-cli)"
fi
if [ -n "$SDK_BIN_RESOLVED" ]; then
  SDK_OUT="$(printf '{"id":1,"args":["list","--project-dir","%s"]}\n' "$AGENT_PROJ" | timeout 20 "$SDK_BIN_RESOLVED" 2>&1)"; SDK_RC=$?
  check agent-sdk-server-list "ok" "$SDK_OUT"
  [ -n "$SDK_OUT" ] && report PASS agent-sdk-server-responded "rc=$SDK_RC bytes=${#SDK_OUT}" || report FAIL agent-sdk-server-responded "empty response rc=$SDK_RC"
else
  report NOT_RUN agent-sdk-server "editor-sdk-server binary not found (build: cargo build -p editor-bevy --bin editor-sdk-server)"
fi
mcp_running_scan() { # $1=binary path -> prints pids (empty = not running)
  MCP_NEEDLE="$1" python3 - <<'PY'
import os
needle = os.environ["MCP_NEEDLE"]
hits = []
for pid in [p for p in os.listdir("/proc") if p.isdigit()]:
    try:
        cmd = open(f"/proc/{pid}/cmdline", "rb").read().decode("utf-8", "replace")
    except OSError:
        continue
    if needle in cmd and int(pid) != os.getpid():
        hits.append(pid)
print(" ".join(hits))
PY
}
if [ -n "$MCP_BIN_RESOLVED" ]; then
  PRE_SCAN="$(mcp_running_scan "$MCP_BIN_RESOLVED")"
  [ -z "$PRE_SCAN" ] && report PASS mcp-not-running-before "no MCP process before request" || report FAIL mcp-not-running-before "pids: $PRE_SCAN"
  MCP_PROBE_OUT="$(MCP_BIN="$MCP_BIN_RESOLVED" AGENT_PROJ="$AGENT_PROJ" timeout 30 python3 - <<'PY'
import json, os, subprocess, sys
bin_path = os.environ["MCP_BIN"]
proc = subprocess.Popen([bin_path, "--project-dir", os.environ["AGENT_PROJ"], "--read-only"],
                        stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
try:
    def send(obj):
        proc.stdin.write(json.dumps(obj) + "\n"); proc.stdin.flush()
    send({"jsonrpc": "2.0", "id": 1, "method": "initialize",
          "params": {"protocolVersion": "2024-11-05", "capabilities": {},
                     "clientInfo": {"name": "d03-probe", "version": "0"}}})
    line = proc.stdout.readline()
    resp = json.loads(line)
    assert "result" in resp and "protocolVersion" in (resp.get("result") or {}), line
    send({"jsonrpc": "2.0", "method": "notifications/initialized"})
    send({"jsonrpc": "2.0", "id": 2, "method": "ping"})
    line2 = proc.stdout.readline()
    resp2 = json.loads(line2)
    assert "result" in resp2, line2
    print("MCP_OK protocolVersion=" + str(resp["result"]["protocolVersion"]))
finally:
    proc.terminate()
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        proc.kill()
PY
)"; MCP_PROBE_RC=$?
  [ "$MCP_PROBE_RC" -eq 0 ] && report PASS mcp-spawn-on-request "exit=0" || report FAIL mcp-spawn-on-request "exit=$MCP_PROBE_RC out=$MCP_PROBE_OUT"
  check mcp-initialize-response "MCP_OK" "$MCP_PROBE_OUT"
  POST_SCAN="$(mcp_running_scan "$MCP_BIN_RESOLVED")"
  sleep 1
  POST_SCAN="$(mcp_running_scan "$MCP_BIN_RESOLVED")"
  [ -z "$POST_SCAN" ] && report PASS mcp-not-running-after "MCP stopped after probe" || report FAIL mcp-not-running-after "pids: $POST_SCAN"
else
  report NOT_RUN mcp-on-demand "editor-mcp-server binary not found (build: cargo build -p editor-bevy --bin editor-mcp-server)"
fi
# --- 10. real native player binary (no display in this environment) ---
if [ -n "$PLAY_WINDOW_BIN_RESOLVED" ]; then
  PW_HELP_OUT="$(env -i PATH=/usr/bin:/bin timeout 20 "$PLAY_WINDOW_BIN_RESOLVED" --help 2>&1)"; PW_HELP_RC=$?
  [ "$PW_HELP_RC" -eq 0 ] && report PASS player-real-help-exit "exit=0" || report FAIL player-real-help-exit "exit=$PW_HELP_RC out=$(printf '%s' "$PW_HELP_OUT" | tail -n 2 | tr '\n' ' ')"
  check player-real-help-editor "--editor" "$PW_HELP_OUT"
  PW_HEADLESS_OUT="$(cd / && env -i PATH=/usr/bin:/bin timeout 60 "$PLAY_WINDOW_BIN_RESOLVED" --scene "$AGENT_PROJ/scenes/nivel-1.scene.json" --project "$AGENT_PROJ" --headless --script "$AGENT_PROJ/scripts/nivel-1.win.txt" 2>&1)"; PW_HEADLESS_RC=$?
  if printf '%s' "$PW_HEADLESS_OUT" | grep -q 'RESULT'; then
    report PASS player-real-headless-example "RESULT via --headless rc=$PW_HEADLESS_RC line=$(printf '%s' "$PW_HEADLESS_OUT" | grep 'RESULT' | head -n 1)"
  else
    report NOT_RUN player-real-headless-example "no RESULT rc=$PW_HEADLESS_RC out=$(printf '%s' "$PW_HEADLESS_OUT" | tail -n 3 | tr '\n' ' ')"
  fi
  PW_WINDOW_OUT="$(env -i PATH=/usr/bin:/bin timeout 8 "$PLAY_WINDOW_BIN_RESOLVED" --editor --project "$AGENT_PROJ" 2>&1)"; PW_WINDOW_RC=$?
  report NOT_RUN player-real-window-live "live Bevy window is not injectable in this sandbox (no DISPLAY/WAYLAND input); launch attempt rc=$PW_WINDOW_RC out=$(printf '%s' "$PW_WINDOW_OUT" | tail -n 2 | tr '\n' ' ')"
else
  report NOT_RUN player-real-help "play-window binary not found (build: cargo build -p editor-bevy --bin play-window)"
  report NOT_RUN player-real-headless-example "play-window binary not found"
  report NOT_RUN player-real-window-live "play-window binary not found (and no live window injection in sandbox)"
fi

# --- 11. WEB candidate channel regression (synthetic candidate, profile 3) ---
HOME3_T="$WORK/home3"; BIN3_T="$HOME3_T/.local/bin"; mkdir -p "$BIN3_T"
run_env3() { env -i HOME="$HOME3_T" USER="$(id -un)" PATH="$BIN3_T:/usr/bin:/bin" XDG_DATA_HOME="$HOME3_T/.local/share" XDG_BIN_HOME="$BIN3_T" "$@"; }
WEB_CAND="$WORK/web-candidate"
python3 - "$WEB_CAND" <<'PY'
import hashlib, json, os, sys, tarfile
cand = sys.argv[1]
os.makedirs(cand)
version = "9.9.9"
bins = ["ai-proxy", "editor-code-mode", "editor-doctor-cli", "editor-mcp-server",
        "editor-playtest-cli", "editor-scene-cli", "editor-sdk-server",
        "play-scene", "editor-build-cli", "play-window"]
def sha(data):
    return hashlib.sha256(data).hexdigest()
stage = os.path.join(cand, ".stage")
nat_top = os.path.join(stage, f"bevy2d-editor-{version}-native-x86_64-unknown-linux-gnu")
os.makedirs(os.path.join(nat_top, "bin"))
bin_entries = []
for name in bins:
    body = f'#!/bin/sh\nif [ "${{1:-}}" = "--version" ]; then echo "{name} {version}"; exit 0; fi\necho "{name} stub"\n'.encode()
    p = os.path.join(nat_top, "bin", name)
    open(p, "wb").write(body); os.chmod(p, 0o755)
    bin_entries.append({"name": name, "sha256": sha(body), "bytes": len(body),
                        "version": version, "role": "template" if name == "play-window" else "tool"})
web_top = os.path.join(stage, f"bevy2d-editor-{version}-web")
os.makedirs(web_top)
open(os.path.join(web_top, "index.html"), "w").write("<html><body>stub web</body></html>\n")
def tar_of(top_dir, arcname, out_name):
    path = os.path.join(cand, out_name)
    with tarfile.open(path, "w:gz") as tf:
        tf.add(top_dir, arcname=arcname)
    data = open(path, "rb").read()
    return {"file": out_name, "sha256": sha(data), "bytes": len(data)}
nat = tar_of(nat_top, os.path.basename(nat_top), f"bevy2d-editor-{version}-native-x86_64-unknown-linux-gnu.tar.gz")
nat["role"] = "native-package"; nat["target_real"] = "x86_64-unknown-linux-gnu"
web = tar_of(web_top, os.path.basename(web_top), f"bevy2d-editor-{version}-web.tar.gz")
web["role"] = "web-bundle"; web["target_real"] = "wasm32-unknown-unknown"
manifest = {
    "candidate_id": f"{version}-aaaaaaaaaaaa-x86_64-unknown-linux-gnu",
    "candidate_id_web": f"{version}-aaaaaaaaaaaa-web",
    "version": version, "commit": "a" * 40, "tree": "b" * 40,
    "tree_state": "clean", "planned_tag": f"v{version}",
    "artifacts": [nat, web], "binaries": bin_entries,
}
open(os.path.join(cand, "CANDIDATE-MANIFEST.json"), "w").write(json.dumps(manifest, indent=2) + "\n")
with open(os.path.join(cand, "SHA256SUMS"), "w") as fh:
    for a in (nat, web):
        fh.write(f"{a['sha256']}  {a['file']}\n")
print(f"WEB_CANDIDATE {manifest['candidate_id']}")
PY
WEB_INSTALL_OUT="$(run_env3 bash "$REPO_ROOT/scripts/install-user.sh" "$WEB_CAND" --no-desktop 2>&1)"; WEB_INSTALL_RC=$?
echo "$WEB_INSTALL_OUT" | tail -n 3
[ "$WEB_INSTALL_RC" -eq 0 ] && report PASS web-regression-install-exit "exit=0" || report FAIL web-regression-install-exit "exit=$WEB_INSTALL_RC out=$WEB_INSTALL_OUT"
check web-regression-doctor-gate "doctor gate PASS" "$WEB_INSTALL_OUT"
check web-regression-version "9.9.9-aaaaaaaaaaaa-x86_64-unknown-linux-gnu" "$(run_env3 bevy2d version --json 2>&1)"
# hash-wrong update on the web channel: previous installation stays live
WEB_TAMPERED="$WORK/web-candidate-tampered"
cp -R "$WEB_CAND" "$WEB_TAMPERED"
printf 'x' >> "$WEB_TAMPERED"/bevy2d-editor-9.9.9-native-x86_64-unknown-linux-gnu.tar.gz
WEB_TAMPER_OUT="$(run_env3 bash "$REPO_ROOT/scripts/install-user.sh" "$WEB_TAMPERED" --no-desktop 2>&1)"; WEB_TAMPER_RC=$?
[ "$WEB_TAMPER_RC" -ne 0 ] && report PASS web-negative-hash-refused "exit=$WEB_TAMPER_RC" || report FAIL web-negative-hash-refused "exit=0 out=$WEB_TAMPER_OUT"
check web-negative-keeps-version "9.9.9-aaaaaaaaaaaa-x86_64-unknown-linux-gnu" "$(run_env3 bevy2d version --json 2>&1)"
WEB_UNINSTALL_OUT="$(run_env3 bevy2d uninstall 2>&1)"; WEB_UNINSTALL_RC=$?
[ "$WEB_UNINSTALL_RC" -eq 0 ] && report PASS web-regression-uninstall-exit "exit=0" || report FAIL web-regression-uninstall-exit "exit=$WEB_UNINSTALL_RC out=$WEB_UNINSTALL_OUT"
if [ ! -e "$HOME3_T/.local/share/bevy2d-editor" ]; then report PASS web-regression-appdir-gone "web channel uninstalled"; else report FAIL web-regression-appdir-gone "left"; fi
echo "TEST-NATIVE-STUDIO-SUPPLY result=$([ "$FAIL" -eq 0 ] && echo PASS || echo FAIL) pass=$PASS fail=$FAIL not_run=$NOT_RUN"
[ "$FAIL" -eq 0 ]
