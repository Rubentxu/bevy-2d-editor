#!/usr/bin/env bash
# Clean-install consumer proof (TASK-604, L17-07): the distribution
# gained editor-build-cli + the campaign-compatible play-window
# template from ONE shared component list
# (scripts/distribution-components.sh, consumed by package-release.sh,
# install-user.sh and the installed bevy2d launcher — parity of the
# three copies is asserted first).
#
# Journey proven here, all inside a temp HOME with a minimal PATH
# (no cargo/rustc, cwd outside the checkout, no repo scripts after
# install):
#   package (real staged bytes) -> manifest declares every component
#   with version/role/sha256/bytes + player_template fingerprint ->
#   install-user -> doctor PASS (incl. distribution-components) ->
#   template precedence (--template > BEVY2D_PLAYER_TEMPLATE >
#   play-window next to the installed editor-build-cli) -> plan/build
#   bare via `bevy2d` with the REAL template (built player is
#   byte-identical to the manifest fingerprint) -> play/status/stop
#   cycle -> export/verify -> direct editor-build-cli build (env tier)
#   -> update to a second candidate + rollback, with campaign saves
#   ($XDG_DATA_HOME/bevy-2d-editor/<game>/progreso.json) and built-game
#   files byte-preserved -> a manifest lacking the new components
#   installs with the gap declared precisely (AC#1 fallback branch).
#
# Prerequisites (packaging builds nothing itself): release binaries
# for every payload component in target/release/ and
# frontend/dist/index.html. Build once, sequentially (never parallel
# suites copying binaries — "Text file busy"):
#   bld rust cargo build --release -p editor-application \
#     -p editor-bevy -p examples-bevy-harness -p ai-proxy
# The test (re)creates and on exit removes the HEAD candidate dir
# under dist/candidates/ (gitignored scratch; dirty trees package as
# dirty-declared). A play session started with a fake sleep template
# is always stopped (verified pid) on exit.
#
# Usage: scripts/test-clean-install-consumer-604.sh
set -u

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PASS=0; FAIL=0; CONDITION=0; WORK=""; CANDIDATE=""; PLAY_PID=""
report() { # $1=PASS|FAIL|CONDITION $2=name $3=detail
  case "$1" in
    PASS) PASS=$((PASS + 1)) ;;
    FAIL) FAIL=$((FAIL + 1)) ;;
    CONDITION) CONDITION=$((CONDITION + 1)) ;;
  esac
  echo "TEST $2 $1 $3"
}
check() { # $1=name $2=expected-substring $3=actual-text
  case "$3" in
    *"$2"*) report PASS "$1" "$2" ;;
    *) report FAIL "$1" "expected substring [$2] not in: $(printf '%s' "$3" | head -c 300)" ;;
  esac
}
json_field() { # $1=file $2=python-expr-on-d
  python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print(eval(sys.argv[2]))' "$1" "$2" 2>/dev/null || echo "<missing>"
}
stop_play_if_any() {
  [ -n "$PLAY_PID" ] || return 0
  # Kill only the pid the ops store reported, and only while its
  # cmdline still names this test's fake built game.
  if [ -r "/proc/$PLAY_PID/cmdline" ] && tr '\0' ' ' < "/proc/$PLAY_PID/cmdline" | grep -q "$WORK/game-fake"; then
    kill "$PLAY_PID" 2>/dev/null
    for _ in 1 2 3 4 5 6 7 8 9 10; do
      [ -d "/proc/$PLAY_PID" ] || break
      sleep 0.1
    done
    [ -d "/proc/$PLAY_PID" ] && kill -9 "$PLAY_PID" 2>/dev/null
  fi
  PLAY_PID=""
}
cleanup() {
  stop_play_if_any
  [ -n "$CANDIDATE" ] && [ -d "$CANDIDATE" ] && rm -rf "$CANDIDATE"
  [ -n "$WORK" ] || return 0
  if [ "$FAIL" -eq 0 ]; then rm -rf "$WORK"; else echo "TEST workdir kept for debugging: $WORK"; fi
}
trap cleanup EXIT

# --- 0. shared-list parity: file vs the three built-in fallbacks ---
PARITY="$(python3 - "$REPO_ROOT" <<'PY'
import os, re, sys
root = sys.argv[1]
def payload_list(text):
    m = re.search(r'DIST_PAYLOAD_BINARIES=\((.*?)\)', text, re.S)
    body = m.group(1) if m else ""
    m2 = re.search(r'DIST_TOOLS=\((.*?)\)', text, re.S)
    tools = m2.group(1).split() if m2 else []
    if "DIST_TEMPLATE_BINS" in body and "${DIST_TOOLS" in body:
        return tools + ["play-window"]
    return body.split()
src = open(os.path.join(root, "scripts/distribution-components.sh")).read()
want = payload_list(src)
problems = []
for name in ["scripts/package-release.sh", "scripts/install-user.sh", "scripts/bevy2d-launcher.sh"]:
    got = payload_list(open(os.path.join(root, name)).read())
    if got != want:
        problems.append(f"{name}: {got} != {want}")
print("OK" if not problems else "; ".join(problems))
print(" ".join(want))
PY
)"
check list-parity "OK" "$(printf '%s' "$PARITY" | head -n 1)"
SHARED_BINS="$(printf '%s' "$PARITY" | tail -n 1)"
echo "TEST setup shared-components: $SHARED_BINS"

# --- prerequisites: staged build outputs package-release.sh consumes ---
for b in $SHARED_BINS; do
  [ -x "$REPO_ROOT/target/release/$b" ] || { echo "TEST setup FAIL missing release binary target/release/$b (build sequentially first: bld rust cargo build --release -p editor-application -p editor-bevy -p examples-bevy-harness -p ai-proxy)" >&2; exit 2; }
done
[ -f "$REPO_ROOT/frontend/dist/index.html" ] || { echo "TEST setup FAIL frontend/dist/index.html missing (build the web bundle first)" >&2; exit 2; }
NODE_BIN="$(command -v node || true)"
[ -n "$NODE_BIN" ] || { echo "TEST setup FAIL node required for bevy2d doctor (node check)" >&2; exit 2; }
NODE_DIR="$(dirname "$NODE_BIN")"

WORK="$(mktemp -d)"
HOME_T="$WORK/home"; DATA_T="$HOME_T/.local/share"; BIN_T="$HOME_T/.local/bin"
APP_DIR_T="$DATA_T/bevy2d-editor"
mkdir -p "$HOME_T" "$WORK/proj/scenes" "$WORK/proj/resources" "$WORK/elsewhere"
printf '{"version":"0.1","name":"Probe Game","scenes":["main"],"active_scene":"main"}' > "$WORK/proj/project.json"
printf '{"version":"0.1","scene_id":"main","name":"Main","entities":[{"id":"p","local_id":"p","name":"Player","components":[{"type_id":"editor.Transform2D","values":{"x":0,"y":0}},{"type_id":"editor.Sprite2D","values":{"asset":"hero.png"}}]}]}\n' > "$WORK/proj/scenes/main.scene.json"
printf 'png-bytes' > "$WORK/proj/resources/hero.png"
# Isolated env: temp HOME, minimal PATH (installed bin + system dirs +
# node for doctor's node check). No cargo/rustc/just, no checkout.
run_env() { env -i HOME="$HOME_T" USER="$(id -un)" PATH="$BIN_T:/usr/bin:/bin:$NODE_DIR" XDG_DATA_HOME="$DATA_T" XDG_BIN_HOME="$BIN_T" "$@"; }
run_env bash -c 'command -v cargo >/dev/null 2>&1 || command -v rustc >/dev/null 2>&1' \
  && report FAIL minimal-path "cargo/rustc leaked into the minimal PATH" \
  || report PASS minimal-path "no cargo/rustc on PATH"
echo "TEST setup work=$WORK"

# --- 1. package the real candidate; manifest declares everything ---
(cd "$REPO_ROOT" && RELEASE_ALLOW_DIRTY=1 RELEASE_FORCE_CANDIDATE=1 bash scripts/package-release.sh) > "$WORK/package.log" 2>&1
PKG_RC=$?
CANDIDATE="$(grep '^CANDIDATE_DIR=' "$WORK/package.log" | tail -n 1 | cut -d= -f2-)"
case "$CANDIDATE" in /*) ;; *) CANDIDATE="$REPO_ROOT/$CANDIDATE" ;; esac
if [ "$PKG_RC" -eq 0 ] && [ -f "$CANDIDATE/CANDIDATE-MANIFEST.json" ]; then
  report PASS package-exit "candidate=$CANDIDATE"
else
  report FAIL package-exit "rc=$PKG_RC $(tail -n 3 "$WORK/package.log")"
  echo "TEST CONSUMER-604 PASS=$PASS FAIL=$FAIL CONDITION=$CONDITION (aborting: no candidate)"
  exit 1
fi
check package-campaign-probe "campaign_probe=pass" "$(grep 'player_template=' "$WORK/package.log" | head -n 1)"
MANIFEST_CHECK="$(python3 - "$CANDIDATE" "$SHARED_BINS" <<'PY'
import hashlib, json, os, sys, tarfile
cand, shared = sys.argv[1], sys.argv[2].split()
m = json.load(open(os.path.join(cand, "CANDIDATE-MANIFEST.json")))
problems = []
names = [b["name"] for b in m["binaries"]]
if sorted(names) != sorted(shared):
    problems.append(f"binaries {names} != shared {shared}")
for b in m["binaries"]:
    if b.get("version") != m["version"]:
        problems.append(f"{b['name']} version {b.get('version')} != {m['version']}")
    want_role = "template" if b["name"] == "play-window" else "tool"
    if b.get("role") != want_role:
        problems.append(f"{b['name']} role {b.get('role')} != {want_role}")
tpl = m.get("player_template") or {}
row = next((b for b in m["binaries"] if b["name"] == "play-window"), {})
if tpl.get("sha256") != row.get("sha256") or tpl.get("bytes") != row.get("bytes"):
    problems.append(f"player_template {tpl.get('sha256')}/{tpl.get('bytes')} != binaries row {row.get('sha256')}/{row.get('bytes')}")
if tpl.get("campaign_compatible") is not True:
    problems.append(f"campaign_compatible={tpl.get('campaign_compatible')} probe={tpl.get('campaign_probe')}")
comp = m.get("distribution_components") or {}
if sorted(comp.get("tools", [])) != sorted(n for n in shared if n != "play-window") or comp.get("template_bins") != ["play-window"]:
    problems.append(f"distribution_components mismatch: {comp}")
# Every declared fingerprint must match the staged tarball bytes.
nat = next(a for a in m["artifacts"] if a["role"] == "native-package")
declared = {b["name"]: b for b in m["binaries"]}
with tarfile.open(os.path.join(cand, nat["file"]), "r:gz") as tf:
    for member in tf.getmembers():
        base = os.path.basename(member.name)
        if base in declared and member.isfile():
            data = tf.extractfile(member).read()
            got = hashlib.sha256(data).hexdigest()
            if got != declared[base]["sha256"] or len(data) != declared[base]["bytes"]:
                problems.append(f"tarball {base} sha/bytes mismatch vs manifest")
print("OK" if not problems else "; ".join(problems))
print(row.get("sha256", ""))
PY
)"
check manifest-components "OK" "$(printf '%s' "$MANIFEST_CHECK" | head -n 1)"
MANIFEST_TEMPLATE_SHA="$(printf '%s' "$MANIFEST_CHECK" | tail -n 1)"
echo "TEST setup manifest-template-sha256=$MANIFEST_TEMPLATE_SHA"

# --- 2. clean install (temp HOME, minimal PATH, cwd outside repo) ---
cd "$WORK/elsewhere" || exit 2
INSTALL_OUT="$(run_env bash "$REPO_ROOT/scripts/install-user.sh" "$CANDIDATE" 2>&1)"; INSTALL_RC=$?
echo "$INSTALL_OUT" | tail -n 3
[ "$INSTALL_RC" -eq 0 ] && report PASS install-exit "exit=0" || report FAIL install-exit "exit=$INSTALL_RC"
PAYLOAD_BIN="$APP_DIR_T/current/native/bin"
[ -x "$PAYLOAD_BIN/editor-build-cli" ] && [ -x "$PAYLOAD_BIN/play-window" ] \
  && report PASS payload-components "editor-build-cli + play-window executable in payload bin/" \
  || report FAIL payload-components "payload bin/ lacks editor-build-cli/play-window: $(ls "$PAYLOAD_BIN" 2>/dev/null | tr '\n' ' ')"
[ -f "$APP_DIR_T/current/distribution-components.sh" ] \
  && report PASS payload-shared-list "distribution-components.sh vendored in payload" \
  || report FAIL payload-shared-list "vendored list missing at $APP_DIR_T/current/distribution-components.sh"
check payload-template-campaign "--campaign" "$(timeout 15 "$PAYLOAD_BIN/play-window" --help 2>/dev/null || true)"
RECEIPT_OK="$(python3 - "$APP_DIR_T/receipt.json" "$SHARED_BINS" <<'PY'
import json, sys
r = json.load(open(sys.argv[1]))
want = sys.argv[2].split()
names = [b["name"] for b in r.get("binaries", [])]
ok = sorted(names) == sorted(want) and not r.get("missing_components") \
    and all(b.get("version") == r.get("version") for b in r.get("binaries", []))
print("OK" if ok else f"receipt mismatch: names={names} missing={r.get('missing_components')}")
PY
)"
check receipt-components "OK" "$RECEIPT_OK"
DOCTOR_OUT="$(run_env bevy2d doctor 2>&1)"; DOCTOR_RC=$?
check doctor-result "DOCTOR result=PASS" "$DOCTOR_OUT"
check doctor-distribution "DOCTOR distribution-components PASS" "$DOCTOR_OUT"
[ "$DOCTOR_RC" -eq 0 ] && report PASS doctor-exit "exit=0" || report FAIL doctor-exit "exit=$DOCTOR_RC"

# --- 3. template precedence: explicit > env > sibling next to cli ---
# (a) Bogus env, no explicit: the env tier wins over the sibling, so
#     plan blocks instead of silently using the shipped template.
run_env env BEVY2D_PLAYER_TEMPLATE=/nonexistent/play-window bevy2d plan --project-dir "$WORK/proj" > "$WORK/prec-env-bogus.json" 2>/dev/null; PREC_RC=$?
[ "$PREC_RC" -ne 0 ] && [ "$(json_field "$WORK/prec-env-bogus.json" 'd.get("phase")')" = "blocked" ] \
  && report PASS precedence-env-over-sibling "bogus BEVY2D_PLAYER_TEMPLATE blocked plan (exit=$PREC_RC) despite shipped sibling" \
  || report FAIL precedence-env-over-sibling "exit=$PREC_RC phase=$(json_field "$WORK/prec-env-bogus.json" 'd.get("phase")')"
# (b) Explicit --template wins over a bogus env.
run_env env BEVY2D_PLAYER_TEMPLATE=/nonexistent/play-window bevy2d plan --project-dir "$WORK/proj" --template "$PAYLOAD_BIN/play-window" > "$WORK/prec-explicit.json" 2>/dev/null; PREC_RC=$?
[ "$PREC_RC" -eq 0 ] && [ "$(json_field "$WORK/prec-explicit.json" 'd.get("phase")')" = "planned" ] \
  && report PASS precedence-explicit-over-env "explicit --template planned despite bogus env" \
  || report FAIL precedence-explicit-over-env "exit=$PREC_RC phase=$(json_field "$WORK/prec-explicit.json" 'd.get("phase")')"
# (c) Good env, no explicit: env tier is used (no sibling injection note).
run_env env BEVY2D_PLAYER_TEMPLATE="$PAYLOAD_BIN/play-window" bevy2d plan --project-dir "$WORK/proj" > "$WORK/prec-env-good.json" 2>"$WORK/prec-env-good.err"; PREC_RC=$?
[ "$PREC_RC" -eq 0 ] && [ "$(json_field "$WORK/prec-env-good.json" 'd.get("phase")')" = "planned" ] && ! grep -q "junto a editor-build-cli" "$WORK/prec-env-good.err" \
  && report PASS precedence-env-tier "BEVY2D_PLAYER_TEMPLATE planned without sibling injection" \
  || report FAIL precedence-env-tier "exit=$PREC_RC phase=$(json_field "$WORK/prec-env-good.json" 'd.get("phase")') err=$(cat "$WORK/prec-env-good.err")"
# (d) Bare: sibling next to the installed editor-build-cli is injected.
run_env bevy2d plan --project-dir "$WORK/proj" > "$WORK/plan.json" 2>"$WORK/plan.err"; PLAN_RC=$?
[ "$PLAN_RC" -eq 0 ] && [ "$(json_field "$WORK/plan.json" 'd.get("phase")')" = "planned" ] \
  && report PASS plan-bare "bevy2d plan bare exit=0 phase=planned" \
  || report FAIL plan-bare "exit=$PLAN_RC phase=$(json_field "$WORK/plan.json" 'd.get("phase")')"
check plan-sibling-note "plantilla junto a editor-build-cli:" "$(cat "$WORK/plan.err")"
check plan-sibling-path "/native/bin/play-window" "$(cat "$WORK/plan.err")"
FP="$(json_field "$WORK/plan.json" 'd["identity"]["fingerprint"]')"
case "$FP" in ????????*) report PASS plan-fingerprint "fingerprint=$FP" ;; *) report FAIL plan-fingerprint "fingerprint=[$FP]" ;; esac

# --- 4. build bare with the REAL template; player == manifest bytes ---
run_env bevy2d build --project-dir "$WORK/proj" --out "$WORK/game" --expected-revision "$FP" > "$WORK/build.json" 2>"$WORK/build.err"; BUILD_RC=$?
[ "$BUILD_RC" -eq 0 ] && [ "$(json_field "$WORK/build.json" 'd.get("phase")')" = "built" ] \
  && report PASS build-bare "bevy2d build bare exit=0 phase=built" \
  || report FAIL build-bare "exit=$BUILD_RC phase=$(json_field "$WORK/build.json" 'd.get("phase")') err=$(cat "$WORK/build.err")"
PLAYER_SHA="$(sha256sum "$WORK/game/player" 2>/dev/null | awk '{print $1}')"
[ "$PLAYER_SHA" = "$MANIFEST_TEMPLATE_SHA" ] && [ -n "$PLAYER_SHA" ] \
  && report PASS built-player-fingerprint "built player sha256 == manifest player_template" \
  || report FAIL built-player-fingerprint "player=$PLAYER_SHA manifest=$MANIFEST_TEMPLATE_SHA"
BUILDINFO_TPL_SHA="$(json_field "$WORK/game/BUILD-INFO.json" 'd["template"]["sha256"]')"
[ "$BUILDINFO_TPL_SHA" = "$MANIFEST_TEMPLATE_SHA" ] \
  && report PASS build-info-template "BUILD-INFO.json template.sha256 == manifest" \
  || report FAIL build-info-template "BUILD-INFO template=$BUILDINFO_TPL_SHA manifest=$MANIFEST_TEMPLATE_SHA"
GAME_EXE="$(json_field "$WORK/build.json" 'd.get("executable")')"
[ -x "$WORK/game/$GAME_EXE" ] \
  && report PASS built-launcher-executable "game/$GAME_EXE executable next to player" \
  || report FAIL built-launcher-executable "executable=[$GAME_EXE] not executable in $WORK/game"
# The built real player runs the built scene data headlessly (startup
# line names the project); windowed play needs a display (NOT_RUN).
PLAYER_HEADLESS_OUT="$(timeout 20 "$WORK/game/player" --scene "$WORK/game/data/scenes/main.scene.json" --project "$WORK/game/data" --headless --inputs "." 2>&1 || true)"
check built-player-headless 'project="Probe Game"' "$PLAYER_HEADLESS_OUT"
report CONDITION play-window-real-display "NOT_RUN windowed play of the real template: no DISPLAY in this environment (headless scene run above + --campaign help are the campaign-compat evidence)"

# --- 5. play/status/stop cycle (fake sleep player: ops machinery) ---
printf '#!/bin/sh\nif [ "$1" = "--help" ]; then echo "play-window fake"; exit 0; fi\nexec sleep 30\n' > "$WORK/fake-play-window"
chmod +x "$WORK/fake-play-window"
run_env bevy2d build --project-dir "$WORK/proj" --out "$WORK/game-fake" --template "$WORK/fake-play-window" > "$WORK/buildfake.json" 2>/dev/null; BF_RC=$?
[ "$BF_RC" -eq 0 ] && [ "$(json_field "$WORK/buildfake.json" 'd.get("phase")')" = "built" ] \
  && report PASS build-fake-template "explicit fake template built (ops fixtures only)" \
  || report FAIL build-fake-template "exit=$BF_RC phase=$(json_field "$WORK/buildfake.json" 'd.get("phase")')"
run_env bevy2d play --project-dir "$WORK/proj" --build-dir "$WORK/game-fake" > "$WORK/play.json" 2>/dev/null; PLAY_RC=$?
PLAY_PID="$(json_field "$WORK/play.json" 'd.get("identity", {}).get("pid") or ""')"
OP_ID="$(json_field "$WORK/play.json" 'd.get("identity", {}).get("operation_id") or ""')"
[ "$PLAY_RC" -eq 0 ] && [ "$(json_field "$WORK/play.json" 'd.get("phase")')" = "running" ] && [ -n "$PLAY_PID" ] \
  && report PASS play-op "bevy2d play phase=running pid=$PLAY_PID" \
  || report FAIL play-op "exit=$PLAY_RC phase=$(json_field "$WORK/play.json" 'd.get("phase")')"
run_env bevy2d status --project-dir "$WORK/proj" > "$WORK/status.json" 2>/dev/null; STATUS_RC=$?
[ "$STATUS_RC" -eq 0 ] && [ "$(json_field "$WORK/status.json" 'd.get("phase")')" = "running" ] && [ "$(json_field "$WORK/status.json" 'd.get("identity", {}).get("operation_id")')" = "$OP_ID" ] \
  && report PASS status-op "bevy2d status running, same operation_id" \
  || report FAIL status-op "exit=$STATUS_RC phase=$(json_field "$WORK/status.json" 'd.get("phase")')"
run_env bevy2d stop --project-dir "$WORK/proj" > "$WORK/stop.json" 2>/dev/null; STOP_RC=$?
[ "$STOP_RC" -eq 0 ] && [ "$(json_field "$WORK/stop.json" 'd.get("phase")')" = "stopped" ] \
  && report PASS stop-op "bevy2d stop phase=stopped" \
  || report FAIL stop-op "exit=$STOP_RC phase=$(json_field "$WORK/stop.json" 'd.get("phase")')"
PID_DEAD="$(python3 - "$PLAY_PID" <<'PY'
import os, sys
pid = sys.argv[1]
if not pid:
    print("no-pid"); sys.exit()
try:
    stat = open(f"/proc/{pid}/stat").read()
except OSError:
    print("dead"); sys.exit()
print("dead" if stat.rsplit(")", 1)[-1].split()[0] == "Z" else "alive")
PY
)"
[ "$PID_DEAD" = "dead" ] \
  && report PASS stop-kills-player "played pid $PLAY_PID dead after stop (no orphan)" \
  || report FAIL stop-kills-player "played pid $PLAY_PID still $PID_DEAD after stop"
PLAY_PID=""

# --- 6. export + verify the REAL built folder; direct cli surfaces ---
run_env bevy2d export --build-dir "$WORK/game" --out "$WORK/game.tar.gz" > "$WORK/export.json" 2>/dev/null; EXP_RC=$?
[ "$EXP_RC" -eq 0 ] && [ "$(json_field "$WORK/export.json" 'd.get("phase")')" = "exported" ] && [ -f "$WORK/game.tar.gz" ] \
  && report PASS export-op "bevy2d export phase=exported" \
  || report FAIL export-op "exit=$EXP_RC phase=$(json_field "$WORK/export.json" 'd.get("phase")')"
run_env bevy2d verify --tar "$WORK/game.tar.gz" > "$WORK/verify.json" 2>/dev/null; VER_RC=$?
[ "$VER_RC" -eq 0 ] && [ "$(json_field "$WORK/verify.json" 'd.get("phase")')" = "verified" ] \
  && report PASS verify-op "bevy2d verify phase=verified" \
  || report FAIL verify-op "exit=$VER_RC phase=$(json_field "$WORK/verify.json" 'd.get("phase")')"
run_env editor-build-cli verify --tar "$WORK/game.tar.gz" > "$WORK/verify-direct.json" 2>/dev/null; VD_RC=$?
[ "$VD_RC" -eq 0 ] && [ "$(json_field "$WORK/verify-direct.json" 'd.get("phase")')" = "verified" ] \
  && report PASS direct-verify "installed editor-build-cli verify (direct) phase=verified" \
  || report FAIL direct-verify "exit=$VD_RC phase=$(json_field "$WORK/verify-direct.json" 'd.get("phase")')"
run_env env BEVY2D_PLAYER_TEMPLATE="$PAYLOAD_BIN/play-window" editor-build-cli build --project-dir "$WORK/proj" --out "$WORK/game-direct" > "$WORK/directbuild.json" 2>/dev/null; DB_RC=$?
[ "$DB_RC" -eq 0 ] && [ "$(json_field "$WORK/directbuild.json" 'd.get("phase")')" = "built" ] \
  && report PASS direct-build-env "direct editor-build-cli build via BEVY2D_PLAYER_TEMPLATE phase=built" \
  || report FAIL direct-build-env "exit=$DB_RC phase=$(json_field "$WORK/directbuild.json" 'd.get("phase")')"
run_env editor-build-cli plan --project-dir "$WORK/proj" --template "$PAYLOAD_BIN/play-window" > "$WORK/directplan.json" 2>/dev/null; DP_RC=$?
[ "$DP_RC" -eq 0 ] && [ "$(json_field "$WORK/directplan.json" 'd.get("phase")')" = "planned" ] \
  && report PASS direct-plan-explicit "direct editor-build-cli plan --template <sibling> phase=planned" \
  || report FAIL direct-plan-explicit "exit=$DP_RC phase=$(json_field "$WORK/directplan.json" 'd.get("phase")')"
# Direct plan with NO --template and NO env cannot resolve the sibling:
# execute_plan (game_build_cli.rs) never consults env/sibling search —
# that tier lives in crates/** (TASK-618 reserve), so it is a named
# CONDITION here, covered for users by `bevy2d plan` above.
run_env editor-build-cli plan --project-dir "$WORK/proj" > "$WORK/directbare.json" 2>/dev/null; DBARE_RC=$?
DIRECT_CODE="$(json_field "$WORK/directbare.json" '(d.get("plan") or {}).get("diagnostics", [{}])[0].get("code") or ""')"
report CONDITION direct-plan-bare "direct editor-build-cli plan bare exit=$DBARE_RC diagnostic=$DIRECT_CODE (sibling/env search for plan belongs in game_build_cli.rs execute_plan, crates/** TASK-618 reserve; launcher plan covers it)"

# --- 7. update + rollback preserve campaign saves and built games ---
CANDIDATE_B="$WORK/candidate-b"
python3 - "$CANDIDATE" "$CANDIDATE_B" <<'PY'
import json, os, shutil, sys
src, dst = sys.argv[1], sys.argv[2]
man = json.load(open(os.path.join(src, "CANDIDATE-MANIFEST.json")))
os.makedirs(dst)
for a in man["artifacts"]:
    shutil.copyfile(os.path.join(src, a["file"]), os.path.join(dst, a["file"]))
shutil.copyfile(os.path.join(src, "SHA256SUMS"), os.path.join(dst, "SHA256SUMS"))
man["candidate_id"] = "0.110.13-deadbeef6040-x86_64-unknown-linux-gnu"
man["candidate_id_web"] = "0.110.13-deadbeef6040-web"
man["commit"] = "deadbeef6040" + "0" * 28
json.dump(man, open(os.path.join(dst, "CANDIDATE-MANIFEST.json"), "w"), indent=2)
print(man["candidate_id"])
PY
A_ID="$(json_field "$CANDIDATE/CANDIDATE-MANIFEST.json" 'd["candidate_id"]')"
SAVE_DIR="$DATA_T/bevy-2d-editor/probe-game"
mkdir -p "$SAVE_DIR" "$WORK/game/saves"
printf '{"partida":"sentinel-604"}\n' > "$SAVE_DIR/progreso.json"
printf 'built-game-extra\n' > "$WORK/game/saves/slot.sav"
SAVES_BEFORE="$(sha256sum "$SAVE_DIR/progreso.json" "$WORK/game/saves/slot.sav" | awk '{print $1}' | tr '\n' ' ')"
run_env bevy2d update "$CANDIDATE_B" > "$WORK/update.log" 2>&1; UPD_RC=$?
B_ID="$(json_field "$APP_DIR_T/receipt.json" 'd.get("candidate_id")')"
[ "$UPD_RC" -eq 0 ] && [ "$B_ID" = "0.110.13-deadbeef6040-x86_64-unknown-linux-gnu" ] \
  && report PASS update-to-b "bevy2d update exit=0 receipt candidate=B" \
  || report FAIL update-to-b "exit=$UPD_RC receipt=[$B_ID] log=$(tail -n 3 "$WORK/update.log")"
check update-doctor "DOCTOR result=PASS" "$(run_env bevy2d doctor 2>&1)"
run_env bevy2d rollback > "$WORK/rollback.log" 2>&1; RB_RC=$?
RB_ID="$(json_field "$APP_DIR_T/receipt.json" 'd.get("candidate_id")')"
[ "$RB_RC" -eq 0 ] && [ "$RB_ID" = "$A_ID" ] \
  && report PASS rollback-to-a "bevy2d rollback exit=0 receipt candidate=A again" \
  || report FAIL rollback-to-a "exit=$RB_RC receipt=[$RB_ID] want=[$A_ID] log=$(tail -n 3 "$WORK/rollback.log")"
check rollback-doctor "DOCTOR result=PASS" "$(run_env bevy2d doctor 2>&1)"
[ -x "$APP_DIR_T/versions/$A_ID/native/bin/editor-build-cli" ] \
  && report PASS rollback-payload-retained "generation A payload (incl. editor-build-cli) retained on disk" \
  || report FAIL rollback-payload-retained "versions/$A_ID payload missing editor-build-cli"
SAVES_AFTER="$(sha256sum "$SAVE_DIR/progreso.json" "$WORK/game/saves/slot.sav" 2>/dev/null | awk '{print $1}' | tr '\n' ' ')"
[ "$SAVES_BEFORE" = "$SAVES_AFTER" ] && [ -n "$SAVES_AFTER" ] \
  && report PASS saves-preserved "campaign save + built-game file sha256 unchanged across update+rollback" \
  || report FAIL saves-preserved "before=[$SAVES_BEFORE] after=[$SAVES_AFTER]"

# --- 8. candidate lacking the new components: gap declared (AC#1b) ---
CANDIDATE_OLD="$WORK/candidate-old-manifest"
python3 - "$CANDIDATE" "$CANDIDATE_OLD" <<'PY'
import hashlib, io, json, os, shutil, sys, tarfile
src, dst = sys.argv[1], sys.argv[2]
man = json.load(open(os.path.join(src, "CANDIDATE-MANIFEST.json")))
os.makedirs(dst)
arts = {a["role"]: a for a in man["artifacts"]}
# Web tarball: copied unchanged.
shutil.copyfile(os.path.join(src, arts["web-bundle"]["file"]), os.path.join(dst, arts["web-bundle"]["file"]))
# Native tarball: rebuilt WITHOUT bin/editor-build-cli and
# bin/play-window, like a real pre-TASK-604 candidate.
drop = ("editor-build-cli", "play-window")
nat_name = arts["native-package"]["file"]
with tarfile.open(os.path.join(src, nat_name), "r:gz") as tf_in, \
        tarfile.open(os.path.join(dst, nat_name), "w:gz") as tf_out:
    for m in tf_in.getmembers():
        if os.path.basename(m.name) in drop:
            continue
        if m.isfile():
            tf_out.addfile(m, io.BytesIO(tf_in.extractfile(m).read()))
        else:
            tf_out.addfile(m)
def sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest(), os.path.getsize(path)
new_arts = []
for a in man["artifacts"]:
    a = dict(a)
    d, s = sha(os.path.join(dst, a["file"]))
    a["sha256"], a["bytes"] = d, s
    new_arts.append(a)
man["artifacts"] = new_arts
man["binaries"] = [b for b in man["binaries"] if b["name"] not in drop]
man["candidate_id"] = "0.110.13-deadbeef6041-x86_64-unknown-linux-gnu"
man["candidate_id_web"] = "0.110.13-deadbeef6041-web"
man["commit"] = "deadbeef6041" + "0" * 28
json.dump(man, open(os.path.join(dst, "CANDIDATE-MANIFEST.json"), "w"), indent=2)
with open(os.path.join(dst, "SHA256SUMS"), "w") as fh:
    for a in new_arts:
        fh.write(f"{a['sha256']}  {a['file']}\n")
print("old-candidate fixture built (native tarball without new components)")
PY
HOME2_T="$WORK/home-old"; DATA2_T="$HOME2_T/.local/share"; BIN2_T="$HOME2_T/.local/bin"
mkdir -p "$HOME2_T" "$BIN2_T"
run_env2() { env -i HOME="$HOME2_T" USER="$(id -un)" PATH="$BIN2_T:/usr/bin:/bin:$NODE_DIR" XDG_DATA_HOME="$DATA2_T" XDG_BIN_HOME="$BIN2_T" "$@"; }
OLD_INSTALL_OUT="$(run_env2 bash "$REPO_ROOT/scripts/install-user.sh" "$CANDIDATE_OLD" 2>&1)"; OLD_RC=$?
[ "$OLD_RC" -eq 0 ] \
  && report PASS old-candidate-installs "pre-604 candidate installs (declared gap, not refused)" \
  || report FAIL old-candidate-installs "exit=$OLD_RC $(printf '%s' "$OLD_INSTALL_OUT" | tail -n 3)"
check old-candidate-note "editor-build-cli play-window" "$OLD_INSTALL_OUT"
check old-candidate-note-howto "como obtenerlos" "$OLD_INSTALL_OUT"
OLD_RECEIPT="$DATA2_T/bevy2d-editor/receipt.json"
OLD_MISSING="$(json_field "$OLD_RECEIPT" 'd.get("missing_components")')"
check old-receipt-missing "editor-build-cli" "$OLD_MISSING"
OLD_DOCTOR="$(run_env2 bevy2d doctor 2>&1)"
check old-doctor-names-gap "DOCTOR distribution-components SKIP faltan componentes de distribucion: editor-build-cli play-window" "$OLD_DOCTOR"
check old-doctor-result "DOCTOR result=PASS" "$OLD_DOCTOR"
check old-doctor-howto "como obtenerlos" "$OLD_DOCTOR"
OLD_BUILD_OUT="$(run_env2 bevy2d build --project-dir "$WORK/proj" --out "$WORK/game-old" 2>&1)"; OLD_BUILD_RC=$?
[ "$OLD_BUILD_RC" -eq 2 ] \
  && report PASS old-build-precise "bevy2d build on gap payload exits 2 naming the missing component" \
  || report FAIL old-build-precise "exit=$OLD_BUILD_RC out=$(printf '%s' "$OLD_BUILD_OUT" | head -c 200)"
check old-build-names-component "componente que falta: editor-build-cli" "$OLD_BUILD_OUT"

echo "TEST CONSUMER-604 PASS=$PASS FAIL=$FAIL CONDITION=$CONDITION"
[ "$FAIL" -eq 0 ]
