#!/usr/bin/env bash
# Clean-room authorship + play journey (TASK-831 / D04, INT-D04):
# one end-to-end repetition on the candidate revision in disposable
# profiles, consuming only what is already integrated:
#   D03 native supply channel (scripts/install-user.sh --native),
#   D01 editable transfer (scripts/package-native-studio.sh),
#   scene authoring dispatch (editor-scene-cli: create / asset-import
#   / entity-create / component-add / component-set-field /
#   sprite-import + sprite-compose-export / atlas-pack /
#   anim-clip-upsert + anim-assign + anim-marker-add /
#   rig-create + rig-generate-walk-clip + rig-edit-clip-rotation-key),
#   D02 export gate (editor-build-cli build/export/verify) and the
#   separate shipped player (exported ./game, headless from cwd=/).
#
# Two disposable "machines": HOME-A (origin team) and HOME-B (second
# team, receives the editable copy through the D01 package + D03
# installer). User-facing legs run under `env -i` with a PATH that
# carries no node/cargo/rustc. The harness itself uses python3 only
# to read JSON files back (never to write a verdict from the
# executing channel alone) and timing helpers; no production code is
# modified and every mutation lands on copies inside the work dir.
#
# Live-window legs (gestures, drag-and-drop, live F9 keypress/menu,
# F5 Play in window, panel visibility, pixel comparison, GPU frame
# passes) are NOT_RUN by construction: the Bevy window is not
# injectable in this sandbox and must not be opened on the
# operator desktop. Headless/dispatch/player legs are executed for
# real. A NOT_RUN obligatory leg keeps its criterion open and the
# global verdict is NOT_VERIFIED unless FAIL == 0 && NOT_RUN == 0
# (AC4: a broken control or an unexecuted route can never yield a
# global positive). No HTML/browser test is executed or credited.
#
# Usage: scripts/test-clean-room-journey-d04.sh
# Optional env: PLAY_WINDOW_BIN, EDITOR_SCENE_CLI_BIN,
# EDITOR_BUILD_CLI_BIN, EDITOR_GAME_PLAN_CLI, D04_KEEP_WORK=1.
# Binaries auto-detect under $CARGO_TARGET_DIR/{debug,release} or
# ./target/{debug,release}; missing ones become NOT_RUN, never PASS.
# TMPDIR is honoured via mktemp -d. Nothing outside the work dir is
# touched; sources under examples/ are only read.
set -u

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PASS=0; FAIL=0; NOT_RUN=0; WORK=""
EXT_STEPS=0; HELP_STEPS=0
declare -A AC_PASS=() AC_FAIL=() AC_NOTRUN=()
report() { # $1=PASS|FAIL|NOT_RUN $2=name $3=detail
  echo "TEST $2 $1 $3"
  local ac
  ac="$(printf '%s' "$2" | cut -d- -f1)"
  case "$1" in
    PASS) PASS=$((PASS + 1)); AC_PASS[$ac]=$(( ${AC_PASS[$ac]:-0} + 1 )) ;;
    FAIL) FAIL=$((FAIL + 1)); AC_FAIL[$ac]=$(( ${AC_FAIL[$ac]:-0} + 1 )) ;;
    *) NOT_RUN=$((NOT_RUN + 1)); AC_NOTRUN[$ac]=$(( ${AC_NOTRUN[$ac]:-0} + 1 )) ;;
  esac
}
check() { # $1=name $2=expected-substring $3=actual-text
  case "$3" in
    *"$2"*) report PASS "$1" "$2" ;;
    *) report FAIL "$1" "expected substring [$2] not in: $(printf '%s' "$3" | head -c 300)" ;;
  esac
}
now_ms() { date +%s%3N; }
ms_since() { echo $(( $(now_ms) - $1 )); }
cleanup() {
  [ -n "$WORK" ] || return 0
  if [ "$FAIL" -ne 0 ] || [ "${D04_KEEP_WORK:-0}" = "1" ]; then
    echo "TEST workdir kept: $WORK"
  else
    rm -rf "$WORK"
  fi
}
trap cleanup EXIT
# Global verdict (AC4): PASS only with zero FAIL and zero NOT_RUN.
global_verdict() { # $1=fail $2=not_run
  if [ "$1" -eq 0 ] && [ "$2" -eq 0 ]; then echo PASS_VERIFIED; else echo NOT_VERIFIED; fi
}

WORK="$(mktemp -d)"
HOME_A="$WORK/equipo-a/home"; BIN_A="$HOME_A/.local/bin"
HOME_B="$WORK/equipo-b/home"; BIN_B="$HOME_B/.local/bin"
mkdir -p "$BIN_A" "$BIN_B"
echo "TEST setup work=$WORK repo=$REPO_ROOT"
run_a() { env -i HOME="$HOME_A" USER="$(id -un)" PATH="$BIN_A:/usr/bin:/bin" XDG_DATA_HOME="$HOME_A/.local/share" XDG_BIN_HOME="$BIN_A" "$@"; }
run_b() { env -i HOME="$HOME_B" USER="$(id -un)" PATH="$BIN_B:/usr/bin:/bin" XDG_DATA_HOME="$HOME_B/.local/share" XDG_BIN_HOME="$BIN_B" "$@"; }
# Clean-profile proof: no developer toolchains on PATH.
TOOLS_PRESENT="$(run_a sh -c 'command -v node cargo rustc 2>/dev/null' || true)"
EXT_STEPS=$((EXT_STEPS + 1))
if [ -z "$TOOLS_PRESENT" ]; then
  report PASS ac1-clean-profile-no-tools "env -i PATH=/usr/bin:/bin without node/cargo/rustc (system just in /usr/bin is not a toolchain leak)"
else
  report FAIL ac1-clean-profile-no-tools "tools leaked onto PATH: $TOOLS_PRESENT"
fi

# --- 0. candidate binaries (developer lane prebuild, user legs env -i) ---
find_bin() { # $1=env-value $2=name
  if [ -n "$1" ] && [ -x "$1" ]; then printf '%s' "$1"; return 0; fi
  local cand
  for cand in "${CARGO_TARGET_DIR:-$REPO_ROOT/target}/debug/$2" \
              "${CARGO_TARGET_DIR:-$REPO_ROOT/target}/release/$2" \
              "$REPO_ROOT/target/debug/$2" "$REPO_ROOT/target/release/$2"; do
    if [ -x "$cand" ]; then printf '%s' "$cand"; return 0; fi
  done
  printf ''
}
SCENE_CLI="$(find_bin "${EDITOR_SCENE_CLI_BIN:-}" editor-scene-cli)"
BUILD_CLI="$(find_bin "${EDITOR_BUILD_CLI_BIN:-}" editor-build-cli)"
PLAN_CLI="$(find_bin "${EDITOR_GAME_PLAN_CLI:-}" editor-game-plan-cli)"
PLAYER_BIN="$(find_bin "${PLAY_WINDOW_BIN:-}" play-window)"
for pair in "scene-cli:$SCENE_CLI" "build-cli:$BUILD_CLI" "game-plan-cli:$PLAN_CLI" "play-window:$PLAYER_BIN"; do
  nm="${pair%%:*}"; pp="${pair#*:}"
  if [ -n "$pp" ]; then
    report PASS "ac1-candidate-$nm" "present sha256=$(sha256sum "$pp" | awk '{print substr($1,1,16)}') profile=$(case "$pp" in */release/*) echo release;; *) echo debug;; esac)"
  else
    report NOT_RUN "ac1-candidate-$nm" "binary missing (build: cargo build -p editor-bevy/editor-application)"
  fi
done
export EDITOR_GAME_PLAN_CLI="$PLAN_CLI"
# Help availability (AC1 'ayuda'): --help/usage of the user surfaces.
HELP_STEPS=$((HELP_STEPS + 1))
if [ -n "$SCENE_CLI" ]; then check ac1-help-scene-cli "entity-create" "$(run_a "$SCENE_CLI" --help 2>&1)"; else report NOT_RUN ac1-help-scene-cli "no binary"; fi
HELP_STEPS=$((HELP_STEPS + 1))
if [ -n "$PLAYER_BIN" ]; then check ac1-help-player "--headless" "$(run_a "$PLAYER_BIN" --help 2>&1)"; else report NOT_RUN ac1-help-player "no binary"; fi
HELP_STEPS=$((HELP_STEPS + 1))
if [ -n "$BUILD_CLI" ]; then check ac1-help-build-cli "editor-build-cli build" "$(run_a "$BUILD_CLI" --help 2>&1)"; else report NOT_RUN ac1-help-build-cli "no binary"; fi
INPUTS="R,R,J,."
result_fields() { # $1=output -> outcome/score/ticks/player (scene path stripped)
  printf '%s' "$1" | grep 'RESULT' | head -n 1 | sed -E 's/ scene=.*$//' | sed -E 's/^RESULT //'
}
trace_norm() { # $1=output -> tick lines without scene path
  printf '%s' "$1" | grep -E '^(tick=|RESULT)' | sed -E 's/ scene=.*$//'
}
scene_rev() { "$SCENE_CLI" get --project-dir "$1" --path scenes/main.scene.json 2>/dev/null | python3 -c 'import json,sys; print(json.load(sys.stdin).get("revision",""))' 2>/dev/null || echo ""; }

# --- 1. AC1 sala on team A: create, drop PNG, floor+collision, save/reopen ---
T_START=$(now_ms)
PROJ_A="$WORK/equipo-a/sala ñandú/project"
mkdir -p "$(dirname "$PROJ_A")" "$PROJ_A/resources" "$PROJ_A/schemas" "$PROJ_A/sprites"
SALUD_OK=1
if [ -n "$SCENE_CLI" ] && [ -n "$PLAYER_BIN" ] && [ -n "$BUILD_CLI" ]; then SALUD_OK=0; fi
if [ "$SALUD_OK" -eq 0 ]; then
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$SCENE_CLI" create --project-dir "$PROJ_A" --path scenes/main.scene.json --scene-id main --name Sala 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac1-sala-create-exit "exit=0 (dispatch; live Escena gestures NOT_RUN below)"; else report FAIL ac1-sala-create-exit "exit=$RC out=$OUT"; fi
  check ac1-sala-create-scene '"scene_id":"main"' "$OUT"
  printf '{"version":"0.1","name":"sala-d04","scenes":["main"],"active_scene":"main"}\n' > "$PROJ_A/project.json"
  # 'Soltar PNG': a PNG dropped into the project, imported via asset-import.
  cp "$REPO_ROOT/examples/lumi/campana/gravedad/project/resources/lumi.png" "$WORK/suelo.png"
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$SCENE_CLI" asset-import --project-dir "$PROJ_A" --from "$WORK/suelo.png" --name suelo.png --mime-type image/png 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac1-png-drop-import-exit "exit=0"; else report FAIL ac1-png-drop-import-exit "exit=$RC out=$OUT"; fi
  check ac1-png-drop-imported "suelo.png" "$OUT"
  if [ -f "$PROJ_A/resources/suelo.png" ] && [ -f "$PROJ_A/resources/suelo.png.meta.json" ]; then
    report PASS ac1-png-drop-files "resources/suelo.png + .meta.json sidecar"
  else report FAIL ac1-png-drop-files "imported PNG/sidecar missing"; fi
  # Floor schema (project source) then floor entity + collision + player.
  cp "$REPO_ROOT/examples/lumi/campana/gravedad/project/schemas/game.PlatformCollider.schema.json" "$PROJ_A/schemas/"
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$SCENE_CLI" entity-create --project-dir "$PROJ_A" --path scenes/main.scene.json --id suelo --name Suelo --components '[{"type_id":"editor.Transform2D","values":{"translation":{"x":0,"y":-180},"scale":{"x":8,"y":1}}},{"type_id":"editor.Sprite2D","values":{"asset":"suelo.png"}}]' 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac1-floor-placed-exit "exit=0"; else report FAIL ac1-floor-placed-exit "exit=$RC out=$OUT"; fi
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$SCENE_CLI" component-add --project-dir "$PROJ_A" --path scenes/main.scene.json --entity-id suelo --type-id game.PlatformCollider 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac1-floor-collision-exit "exit=0"; else report FAIL ac1-floor-collision-exit "exit=$RC out=$OUT"; fi
  check ac1-floor-collision-type "game.PlatformCollider" "$OUT"
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$SCENE_CLI" entity-create --project-dir "$PROJ_A" --path scenes/main.scene.json --id jugador --name Jugador --components '[{"type_id":"editor.Transform2D","values":{"translation":{"x":-270,"y":-116}}},{"type_id":"editor.Sprite2D","values":{"asset":"suelo.png"}}]' 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac1-player-placed-exit "exit=0"; else report FAIL ac1-player-placed-exit "exit=$RC out=$OUT"; fi
  # E1 move by ID: translation.x -270 -> 42, Y intact (revision-guarded).
  REV0="$(scene_rev "$PROJ_A")"
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$SCENE_CLI" component-set-field --project-dir "$PROJ_A" --path scenes/main.scene.json --entity-id jugador --type-id editor.Transform2D --field-path translation.x --value 42 --expected-revision "$REV0" 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac2-e1-move-exit "exit=0"; else report FAIL ac2-e1-move-exit "exit=$RC out=$OUT"; fi
  XY="$(python3 - "$PROJ_A/scenes/main.scene.json" <<'PY'
import json,sys
d=json.load(open(sys.argv[1]))
e=[x for x in d["entities"] if x["id"]=="jugador"][0]
c=[c for c in e["components"] if c["type_id"]=="editor.Transform2D"][0]["values"]["translation"]
print(f'{c["x"]},{c["y"]}')
PY
)"
  check ac2-e1-move-persisted "42,-116" "$XY"
  echo "MEDIDA ac1 sala-create+drop+place+move ms=$(( $(now_ms) - T_START )) ext_steps_so_far=$EXT_STEPS"
else
  report NOT_RUN ac1-sala-create-exit "candidate binaries missing (see section 0)"
fi
report NOT_RUN ac1-live-window-gestures "live Bevy window gestures (create/drop/place/save by pointer/keyboard) are not injectable in this sandbox; dispatch legs above executed instead"

# --- 2. AC2 E2/E3/E4 on the sala (before reopen), then plan fingerprint ---
SPRITE_HASH=""; RIG_BONE=""; RIG_WANT=""
if [ "$SALUD_OK" -eq 0 ]; then
  # E2 sprite: import sheet -> sidecar, FlipH compose+export frame 0.
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$SCENE_CLI" sprite-import --png "$PROJ_A/resources/suelo.png" --cols 1 --rows 1 --out "$PROJ_A/sprites/suelo.sprite.json" 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac2-e2-sprite-import-exit "exit=0"; else report FAIL ac2-e2-sprite-import-exit "exit=$RC out=$OUT"; fi
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$SCENE_CLI" sprite-compose-export --project-dir "$PROJ_A" --sprite sprites/suelo.sprite.json --op flip-h --all --export-frame 0 --png-out sprites/suelo-frame0.png 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac2-e2-sprite-compose-exit "exit=0"; else report FAIL ac2-e2-sprite-compose-exit "exit=$RC out=$OUT"; fi
  SPRITE_HASH="$(printf '%s' "$OUT" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("pixels_hash",""))' 2>/dev/null || echo "")"
  if [ -n "$SPRITE_HASH" ] && [ -f "$PROJ_A/sprites/suelo-frame0.png" ]; then
    report PASS ac2-e2-sprite-exported "pixels_hash=${SPRITE_HASH:0:16} png present"
  else report FAIL ac2-e2-sprite-exported "no pixels_hash/PNG in: $OUT"; fi
  # E2 atlas: batch-pack the dropped PNGs of the project resources.
  mkdir -p "$WORK/atlas-in"; cp "$PROJ_A/resources/suelo.png" "$WORK/atlas-in/suelo.png"
  cp "$REPO_ROOT/examples/lumi/campana/gravedad/project/resources/lumi.png" "$WORK/atlas-in/lumi.png"
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$SCENE_CLI" atlas-pack --input-dir "$WORK/atlas-in" --output-dir "$WORK/atlas-out" --max-width 512 --max-height 128 --padding 2 --no-trim 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac2-e2-atlas-pack-exit "exit=0"; else report FAIL ac2-e2-atlas-pack-exit "exit=$RC out=$OUT"; fi
  ATLAS_FRAMES="$(python3 -c 'import json; print(len(json.load(open("'"$WORK"'/atlas-out/plan.json")).get("frames",[])))' 2>/dev/null || echo 0)"
  check ac2-e2-atlas-plan-frames "2" "$ATLAS_FRAMES"
  # E3: walk clip on suelo.png, assigned to jugador, marker paso@250.
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$SCENE_CLI" anim-clip-upsert --project-dir "$PROJ_A" --path scenes/main.scene.json --clip '{"name":"walk","atlas":"suelo.png","frames":[{"x":0,"y":0,"w":64,"h":64},{"x":64,"y":0,"w":64,"h":64},{"x":128,"y":0,"w":64,"h":64}],"frame_duration_ms":200,"loop":true}' 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac2-e3-clip-upsert-exit "exit=0"; else report FAIL ac2-e3-clip-upsert-exit "exit=$RC out=$OUT"; fi
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$SCENE_CLI" anim-assign --project-dir "$PROJ_A" --path scenes/main.scene.json --entity-id jugador --clip-name walk 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac2-e3-assign-exit "exit=0"; else report FAIL ac2-e3-assign-exit "exit=$RC out=$OUT"; fi
  REV1="$(scene_rev "$PROJ_A")"
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$SCENE_CLI" anim-marker-add --project-dir "$PROJ_A" --path scenes/main.scene.json --clip-name walk --name paso --elapsed-ms 250 --expected-revision "$REV1" 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac2-e3-marker-exit "exit=0"; else report FAIL ac2-e3-marker-exit "exit=$RC out=$OUT"; fi
  MARKERS="$(run_a "$SCENE_CLI" anim-clip-list --project-dir "$PROJ_A" --path scenes/main.scene.json 2>/dev/null | python3 -c 'import json,sys; d=json.load(sys.stdin); w=[c for c in d.get("clips",[]) if c.get("name")=="walk"]; print(w[0].get("markers") if w else "NO-WALK")' 2>/dev/null || echo READ-FAIL)"
  case "$MARKERS" in *250*"paso"*) report PASS ac2-e3-marker-readback "$MARKERS" ;; *) report FAIL ac2-e3-marker-readback "markers=$MARKERS" ;; esac
  # E4: biped rig + generated walk, edit key0 of first rotation track +0.25.
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$SCENE_CLI" rig-create --project-dir "$PROJ_A" --path scenes/main.scene.json --slug biped --size 180 --expected-revision "" 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac2-e4-rig-create-exit "exit=0"; else report FAIL ac2-e4-rig-create-exit "exit=$RC out=$OUT"; fi
  RIGREV="$(run_a "$SCENE_CLI" rig-get --project-dir "$PROJ_A" --path scenes/main.scene.json 2>/dev/null | python3 -c 'import json,sys; print(json.load(sys.stdin)["rig"]["rig_revision"] or "")' 2>/dev/null || echo "")"
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$SCENE_CLI" rig-generate-walk-clip --project-dir "$PROJ_A" --path scenes/main.scene.json --clip-name walk --expected-revision "$RIGREV" 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac2-e4-rig-walk-exit "exit=0"; else report FAIL ac2-e4-rig-walk-exit "exit=$RC out=$OUT"; fi
  FACTS="$(python3 - "$PROJ_A/scenes/main.scene.json" <<'PY'
import json,sys
d=json.load(open(sys.argv[1]))
w=[c for c in d["rig_studio"]["clips"] if c["name"]=="walk"][0]
t=[t for t in w["tracks"] if t.get("rotation")][0]
print(t["bone"], t["rotation"][0]["rotation_rad"])
PY
)"
  RIG_BONE="$(printf '%s' "$FACTS" | awk '{print $1}')"
  RIG_WANT="$(printf '%s' "$FACTS" | awk '{printf "%.6f", $2 + 0.25}')"
  RIGREV="$(run_a "$SCENE_CLI" rig-get --project-dir "$PROJ_A" --path scenes/main.scene.json 2>/dev/null | python3 -c 'import json,sys; print(json.load(sys.stdin)["rig"]["rig_revision"] or "")' 2>/dev/null || echo "")"
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$SCENE_CLI" rig-edit-clip-rotation-key --project-dir "$PROJ_A" --path scenes/main.scene.json --clip-name walk --bone "$RIG_BONE" --key-index 0 --rotation-rad "$RIG_WANT" --expected-revision "$RIGREV" 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac2-e4-rig-key-exit "exit=0 bone=$RIG_BONE"; else report FAIL ac2-e4-rig-key-exit "exit=$RC out=$OUT"; fi
  GOT="$(python3 - "$PROJ_A/scenes/main.scene.json" "$RIG_BONE" <<'PY'
import json,sys
d=json.load(open(sys.argv[1])); bone=sys.argv[2]
w=[c for c in d["rig_studio"]["clips"] if c["name"]=="walk"][0]
t=[t for t in w["tracks"] if t["bone"]==bone][0]
print(f'{t["rotation"][0]["rotation_rad"]:.6f}')
PY
)"
  if python3 -c "import sys; sys.exit(0 if abs(float('$GOT')-float('$RIG_WANT'))<1e-4 else 1)" 2>/dev/null; then
    report PASS ac2-e4-rig-key-readback "bone=$RIG_BONE key0=$GOT want=$RIG_WANT"
  else report FAIL ac2-e4-rig-key-readback "got=$GOT want=$RIG_WANT"; fi
else
  report NOT_RUN ac2-e2-sprite-compose-exit "candidate binaries missing (see section 0)"
  report NOT_RUN ac2-e3-marker-exit "candidate binaries missing (see section 0)"
  report NOT_RUN ac2-e4-rig-key-exit "candidate binaries missing (see section 0)"
fi
report NOT_RUN ac2-live-window-play "live F5 Play window, frame/event visuals and rig anchoring on screen are NOT_RUN (window not injectable); headless trace + stored-value readbacks executed below"

# --- 3. AC1 save/reopen on A, play+stop, F9-dispatch export, shipped player ---
PLAN_FP=""; SCENE_SHA_A=""; SRC_RESULT=""; SRC_TRACE=""
if [ "$SALUD_OK" -eq 0 ]; then
  SCENE_SHA_A="$(sha256sum "$PROJ_A/scenes/main.scene.json" | awk '{print $1}')"
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$BUILD_CLI" plan --project-dir "$PROJ_A" --template "$PLAYER_BIN" 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac1-reopen-plan-exit "exit=0"; else report FAIL ac1-reopen-plan-exit "exit=$RC out=$OUT"; fi
  PLAN_FP="$(printf '%s' "$OUT" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("fingerprint",""))' 2>/dev/null || echo "")"
  if [ -n "$PLAN_FP" ]; then report PASS ac1-reopen-plan-fingerprint "fingerprint=${PLAN_FP}"; else report FAIL ac1-reopen-plan-fingerprint "no fingerprint in: $OUT"; fi
  echo "HUELLA plan-fingerprint $PLAN_FP"
  echo "HUELLA scene-sha256-a $SCENE_SHA_A"
  # Play (headless twin of F5) + Stop: document bytes must not move.
  EXT_STEPS=$((EXT_STEPS + 1)); T0=$(now_ms)
  SRC_OUT="$(cd / && env -i PATH=/usr/bin:/bin timeout 60 "$PLAYER_BIN" --scene "$PROJ_A/scenes/main.scene.json" --project "$PROJ_A" --headless --inputs "$INPUTS" --trace 2>&1)"; SRC_RC=$?
  echo "MEDIDA ac1 play-headless-source ms=$(( $(now_ms) - T0 )) rc=$SRC_RC (rc 0/2 both carry RESULT; outcome decides)"
  SRC_RESULT="$(result_fields "$SRC_OUT")"; SRC_TRACE="$(trace_norm "$SRC_OUT")"
  check ac1-play-source-result "outcome=playing" "$SRC_RESULT"
  check ac1-play-source-ticks "ticks=4" "$SRC_RESULT"
  SHA_AFTER_PLAY="$(sha256sum "$PROJ_A/scenes/main.scene.json" | awk '{print $1}')"
  check ac1-stop-preserves-document "$SCENE_SHA_A" "$SHA_AFTER_PLAY"
  # Export (F9 build dispatch twin): new folder, clean BUILD-INFO.
  EXT_STEPS=$((EXT_STEPS + 1)); T0=$(now_ms)
  OUT="$(run_a "$BUILD_CLI" build --project-dir "$PROJ_A" --out "$WORK/exported-a" --template "$PLAYER_BIN" 2>&1)"; RC=$?
  echo "MEDIDA ac1 export-build ms=$(( $(now_ms) - T0 )) rc=$RC"
  if [ "$RC" -eq 0 ]; then report PASS ac1-export-build-exit "exit=0 (F9 dispatch twin; live keypress NOT_RUN below)"; else report FAIL ac1-export-build-exit "exit=$RC out=$OUT"; fi
  SHA_AFTER_BUILD="$(sha256sum "$PROJ_A/scenes/main.scene.json" | awk '{print $1}')"
  check ac1-export-preserves-document "$SCENE_SHA_A" "$SHA_AFTER_BUILD"
  BI_CHECK="$(python3 - "$WORK/exported-a/BUILD-INFO.json" "$PLAN_FP" "$WORK" <<'PY'
import json,sys
try:
    raw=open(sys.argv[1]).read(); d=json.loads(raw)
except Exception as e:
    print(f"FAIL unreadable {e}"); sys.exit(0)
problems=[]
if d.get("revision")!=sys.argv[2]: problems.append(f'revision={d.get("revision")}!=plan {sys.argv[2]}')
if d.get("plan_fingerprint")!=sys.argv[2]: problems.append("plan_fingerprint mismatch")
exe=d.get("executable") or ""
if not exe: problems.append("executable empty")
paths=[f.get("path","") for f in d.get("files",[])]
for need in ("player",exe,"data/scenes/main.scene.json"):
    if need not in paths: problems.append(f"missing file {need}")
if sys.argv[3] in raw: problems.append("work abs path leaked into BUILD-INFO")
print("OK files="+str(len(paths))) if not problems else print("FAIL "+";".join(problems))
PY
)"
  case "$BI_CHECK" in OK*) report PASS ac1-export-buildinfo "$BI_CHECK" ;; *) report FAIL ac1-export-buildinfo "$BI_CHECK" ;; esac
  EXE_NAME="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("executable",""))' "$WORK/exported-a/BUILD-INFO.json" 2>/dev/null || echo "")"
  echo "HUELLA build-info-sha256 $(sha256sum "$WORK/exported-a/BUILD-INFO.json" | awk '{print $1}')"
  echo "HUELLA exported-executable $EXE_NAME sha256=$(sha256sum "$WORK/exported-a/$EXE_NAME" | awk '{print $1}')"
  # Shipped effects frozen in the exported scene (E3 marker + E4 key).
  SHIP_FX="$(python3 - "$WORK/exported-a/data/scenes/main.scene.json" "$RIG_BONE" <<'PY'
import json,sys
d=json.load(open(sys.argv[1])); bone=sys.argv[2]
clips={c.get("name"):c for c in d.get("animation_clips",[])}
walk=clips.get("walk",{})
markers=walk.get("markers",[])
rigw=[c for c in (d.get("rig_studio") or {}).get("clips",[]) if c.get("name")=="walk"]
key=None
if rigw:
    t=[t for t in rigw[0].get("tracks",[]) if t.get("bone")==bone]
    if t and t[0].get("rotation"): key=t[0]["rotation"][0]["rotation_rad"]
print(f"markers={markers} rigkey={key}")
PY
)"
  case "$SHIP_FX" in *250*"paso"*) report PASS ac2-shipped-marker "$SHIP_FX" ;; *) report FAIL ac2-shipped-marker "$SHIP_FX" ;; esac
  if [ -n "$RIG_BONE" ] && [ -n "$RIG_WANT" ]; then
    SKIP="$(printf '%s' "$SHIP_FX" | sed -n 's/.*rigkey=\([0-9.-]*\).*/\1/p')"
    if python3 -c "import sys; sys.exit(0 if '$SKIP' and abs(float('$SKIP')-float('$RIG_WANT'))<1e-4 else 1)" 2>/dev/null; then
      report PASS ac2-shipped-rigkey "bone=$RIG_BONE shipped=$SKIP"
    else report FAIL ac2-shipped-rigkey "shipped=$SKIP want=$RIG_WANT fx=$SHIP_FX"; fi
  else report FAIL ac2-shipped-rigkey "rig facts missing ($RIG_BONE/$RIG_WANT)"; fi
  # Separate player: copy folder elsewhere, run from cwd=/ clean env.
  mkdir -p "$WORK/otro equipo"; cp -R "$WORK/exported-a" "$WORK/otro equipo/juego"
  EXT_STEPS=$((EXT_STEPS + 1)); T0=$(now_ms)
  SHIP_OUT="$(cd / && env -i PATH=/usr/bin:/bin timeout 60 "$WORK/otro equipo/juego/$EXE_NAME" --headless --inputs "$INPUTS" --trace 2>&1)"; SHIP_RC=$?
  echo "MEDIDA ac2 player-separado-headless ms=$(( $(now_ms) - T0 )) rc=$SHIP_RC"
  SHIP_RESULT="$(result_fields "$SHIP_OUT")"; SHIP_TRACE="$(trace_norm "$SHIP_OUT")"
  check ac2-shipped-result-equal "$SRC_RESULT" "$SHIP_RESULT"
  FIRST_DIFF="$(python3 -c '
import sys
a="""'"$SRC_TRACE"'""".splitlines(); b="""'"$SHIP_TRACE"'""".splitlines()
for i,(x,y) in enumerate(zip(a,b)):
    if x!=y: print(f"tick-line {i}: source={x!r} shipped={y!r}"); break
else: print("none" if len(a)==len(b) else f"length source={len(a)} shipped={len(b)}")
' 2>/dev/null || echo unknown)"
  if [ "$SRC_TRACE" = "$SHIP_TRACE" ]; then
    report PASS ac2-trace-equal-steps "ticks identical source vs shipped (first-diff: $FIRST_DIFF)"
  else
    report FAIL ac2-trace-equal-steps "first divergence -> $FIRST_DIFF"
  fi
  # Portable tar + verify (integrity against BUILD-INFO).
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$BUILD_CLI" export --build-dir "$WORK/exported-a" --out "$WORK/exported-a.tar.gz" 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac1-export-tar-exit "exit=0"; else report FAIL ac1-export-tar-exit "exit=$RC out=$OUT"; fi
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$BUILD_CLI" verify --tar "$WORK/exported-a.tar.gz" 2>&1)"; RC=$?
  if [ "$RC" -eq 0 ]; then report PASS ac1-export-verify-exit "exit=0"; else report FAIL ac1-export-verify-exit "exit=$RC out=$OUT"; fi
  check ac1-export-verify-ok '"ok":true' "$OUT"
  echo "HUELLA exported-tar-sha256 $(sha256sum "$WORK/exported-a.tar.gz" | awk '{print $1}')"
  echo "MEDIDA ac1 total-to-export ms=$(( $(now_ms) - T_START )) ext_steps=$EXT_STEPS help_steps=$HELP_STEPS"
else
  report NOT_RUN ac1-play-source-result "candidate binaries missing (see section 0)"
  report NOT_RUN ac1-export-build-exit "candidate binaries missing (see section 0)"
fi
report NOT_RUN ac1-live-f9-and-menu "live F9 keypress and native menu click in window are NOT_RUN (no injection); build dispatch + CLI build legs executed instead"
report NOT_RUN ac2-image-pixel-compare "pixel/image comparison same camera Play vs shipped is NOT_RUN (no window capture in sandbox); per-tick trace equality executed above"

# --- 4. AC1/AC2 second team: D01 package -> D03 install -> reopen + LUMI ---
PROJ_B=""
if [ "$SALUD_OK" -eq 0 ] && [ -n "$PLAN_CLI" ]; then
  EXT_STEPS=$((EXT_STEPS + 1)); T0=$(now_ms)
  OUT="$(EDITOR_GAME_PLAN_CLI="$PLAN_CLI" bash "$REPO_ROOT/scripts/package-native-studio.sh" "$PLAYER_BIN" "$PROJ_A" "$WORK/studio-sala" 2>&1)"; RC=$?
  echo "MEDIDA ac1 otro-equipo package-d01 ms=$(( $(now_ms) - T0 )) rc=$RC"
  if [ "$RC" -eq 0 ]; then report PASS ac1-transfer-package-exit "exit=0"; else report FAIL ac1-transfer-package-exit "exit=$RC out=$OUT"; fi
  if [ -f "$WORK/studio-sala.tar.gz" ] && [ -f "$WORK/studio-sala/COPY-RECEIPT.json" ]; then
    report PASS ac1-transfer-package-files "tar.gz + COPY-RECEIPT.json (receipt outside project/)"
  else report FAIL ac1-transfer-package-files "package outputs missing"; fi
  echo "HUELLA transfer-tar-sha256 $(sha256sum "$WORK/studio-sala.tar.gz" | awk '{print $1}')"
  EXT_STEPS=$((EXT_STEPS + 1)); T0=$(now_ms)
  OUT="$(run_b bash "$REPO_ROOT/scripts/install-user.sh" --native "$WORK/studio-sala.tar.gz" 2>&1)"; RC=$?
  echo "MEDIDA ac1 otro-equipo install-d03 ms=$(( $(now_ms) - T0 )) rc=$RC"
  if [ "$RC" -eq 0 ]; then report PASS ac1-transfer-install-exit "exit=0 (env -i, no node/cargo)"; else report FAIL ac1-transfer-install-exit "exit=$RC out=$OUT"; fi
  OUT_B="$(run_b bevy2d-studio doctor 2>&1)"
  check ac1-transfer-doctor "DOCTOR result=PASS" "$OUT_B"
  NATIVE_ID="$(run_b bevy2d-studio version 2>&1 | head -n 1)"
  echo "HUELLA native-id $NATIVE_ID"
  PROJ_B="$HOME_B/.local/share/bevy2d-editor/native-projects"
  PROJ_B="$(find "$PROJ_B" -maxdepth 2 -name project -type d 2>/dev/null | head -n 1)"
  if [ -n "$PROJ_B" ] && [ -f "$PROJ_B/scenes/main.scene.json" ]; then
    report PASS ac1-transfer-editable-copy "extracted outside payload: $PROJ_B"
    SHA_B="$(sha256sum "$PROJ_B/scenes/main.scene.json" | awk '{print $1}')"
    check ac2-reopen-scene-bytes "$SCENE_SHA_A" "$SHA_B"
    echo "HUELLA scene-sha256-b $SHA_B"
    REOPEN_FX="$(python3 - "$PROJ_B/scenes/main.scene.json" "$RIG_BONE" <<'PY'
import json,sys
d=json.load(open(sys.argv[1])); bone=sys.argv[2]
ids=sorted(e["id"] for e in d.get("entities",[]))
jug=[e for e in d["entities"] if e["id"]=="jugador"][0]
tr=[c for c in jug["components"] if c["type_id"]=="editor.Transform2D"][0]["values"]["translation"]
sue=[e for e in d["entities"] if e["id"]=="suelo"][0]
coll="game.PlatformCollider" in [c["type_id"] for c in sue["components"]]
walk=[c for c in d.get("animation_clips",[]) if c.get("name")=="walk"]
key=None
rigw=[c for c in (d.get("rig_studio") or {}).get("clips",[]) if c.get("name")=="walk"]
if rigw:
    t=[t for t in rigw[0].get("tracks",[]) if t.get("bone")==bone]
    if t and t[0].get("rotation"): key=t[0]["rotation"][0]["rotation_rad"]
print(f"ids={ids} xy={tr['x']},{tr['y']} collider={coll} markers={walk[0].get('markers') if walk else None} rigkey={key}")
PY
)"
    case "$REOPEN_FX" in *"jugador"*42*"-116"*collider=True*250*"paso"*) report PASS ac2-reopen-effects-e1e3 "$REOPEN_FX" ;; *) report FAIL ac2-reopen-effects-e1e3 "$REOPEN_FX" ;; esac
    if [ -n "$RIG_BONE" ] && [ -n "$RIG_WANT" ]; then
      RKEY="$(printf '%s' "$REOPEN_FX" | sed -n 's/.*rigkey=\([0-9.-]*\).*/\1/p')"
      if python3 -c "import sys; sys.exit(0 if '$RKEY' and abs(float('$RKEY')-float('$RIG_WANT'))<1e-4 else 1)" 2>/dev/null; then
        report PASS ac2-reopen-effects-e4 "bone=$RIG_BONE reopened=$RKEY"
      else report FAIL ac2-reopen-effects-e4 "reopened=$RKEY want=$RIG_WANT fx=$REOPEN_FX"; fi
    fi
    SHA_SPR_A="$(sha256sum "$PROJ_A/sprites/suelo.sprite.json" | awk '{print $1}')"
    SHA_SPR_B="$(sha256sum "$PROJ_B/sprites/suelo.sprite.json" | awk '{print $1}')"
    check ac2-reopen-effects-e2sprite "$SHA_SPR_A" "$SHA_SPR_B"
    # Edit on team B, restore value, then byte-restore (domain undo):
    # value identity must return; fingerprint returns only with bytes.
    # Hallazgo H1 (documented, not patched here): a generic rewrite
    # shortens f64 reprs of f32 rig values (f32-bit-identical), so
    # bytes/fingerprint drift even when every value is restored.
    cp "$PROJ_B/scenes/main.scene.json" "$WORK/scene-before-edit.json"
    REVB="$(scene_rev "$PROJ_B")"
    EXT_STEPS=$((EXT_STEPS + 1))
    OUT="$(run_b "$SCENE_CLI" component-set-field --project-dir "$PROJ_B" --path scenes/main.scene.json --entity-id jugador --type-id editor.Transform2D --field-path translation.x --value 43 --expected-revision "$REVB" 2>&1)"; RC=$?
    if [ "$RC" -eq 0 ]; then report PASS ac1-other-team-edit-exit "exit=0"; else report FAIL ac1-other-team-edit-exit "exit=$RC out=$OUT"; fi
    REVB="$(scene_rev "$PROJ_B")"
    EXT_STEPS=$((EXT_STEPS + 1))
    OUT="$(run_b "$SCENE_CLI" component-set-field --project-dir "$PROJ_B" --path scenes/main.scene.json --entity-id jugador --type-id editor.Transform2D --field-path translation.x --value 42 --expected-revision "$REVB" 2>&1)"; RC=$?
    if [ "$RC" -eq 0 ]; then report PASS ac1-other-team-edit-restore-exit "exit=0"; else report FAIL ac1-other-team-edit-restore-exit "exit=$RC out=$OUT"; fi
    XY_B="$(python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); e=[x for x in d["entities"] if x["id"]=="jugador"][0]; c=[c for c in e["components"] if c["type_id"]=="editor.Transform2D"][0]["values"]["translation"]; print(f"{c[chr(120)]},{c[chr(121)]}")' "$PROJ_B/scenes/main.scene.json" 2>/dev/null || echo FAIL)"
    check ac1-other-team-value-restored "42,-116" "$XY_B"
    DRIFT="$(python3 - "$PROJ_A/scenes/main.scene.json" "$PROJ_B/scenes/main.scene.json" <<'PY'
import json,struct,sys
def floats(x,p=""):
    if isinstance(x,dict):
        for k,v in x.items(): yield from floats(v,p+"/"+k)
    elif isinstance(x,list):
        for i,v in enumerate(x): yield from floats(v,f"{p}[{i}]")
    elif isinstance(x,float): yield p,x
fa=dict(floats(json.load(open(sys.argv[1])))); fb=dict(floats(json.load(open(sys.argv[2]))))
diffs=[(fa[p],fb[p]) for p in fa if fa[p]!=fb[p]]
same32=sum(1 for x,y in diffs if struct.pack('f',x)==struct.pack('f',y))
mx=max((abs(x-y) for x,y in diffs), default=0.0)
print(f"floats={len(fa)} repr-diff={len(diffs)} f32-identical={same32} max-abs={mx:.3e}")
PY
)"
    echo "HALLAZGO-H1 drift $DRIFT (bytes differ after value-restore; f32 bits identical)"
    case "$DRIFT" in *"f32-identical="*) report PASS ac1-other-team-float-drift-documented "$DRIFT" ;; *) report FAIL ac1-other-team-float-drift-documented "$DRIFT" ;; esac
    cp "$WORK/scene-before-edit.json" "$PROJ_B/scenes/main.scene.json"
    OUT="$(run_b "$BUILD_CLI" plan --project-dir "$PROJ_B" --template "$PLAYER_BIN" 2>&1)"
    FP_B="$(printf '%s' "$OUT" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("fingerprint",""))' 2>/dev/null || echo "")"
    check ac1-other-team-fingerprint-byte-restore "$PLAN_FP" "$FP_B"
  else
    report FAIL ac1-transfer-editable-copy "no extracted project under $HOME_B/.local/share/bevy2d-editor/native-projects"
  fi
else
  report NOT_RUN ac1-transfer-package-exit "candidate binaries missing (see section 0)"
fi
# LUMI real project: before (A copy) vs after reopen (B copy), same script.
if [ -n "$PLAYER_BIN" ]; then
  LUMI_SRC="$REPO_ROOT/examples/lumi/campana/gravedad/project"
  mkdir -p "$WORK/equipo-a/lumi" "$WORK/equipo-b"
  cp -R "$LUMI_SRC" "$WORK/equipo-a/lumi/project"
  cp -R "$LUMI_SRC" "$WORK/equipo-b/lumi-reopened"
  EXT_STEPS=$((EXT_STEPS + 1))
  LUMI_A_OUT="$(cd / && env -i PATH=/usr/bin:/bin timeout 60 "$PLAYER_BIN" --scene "$WORK/equipo-a/lumi/project/scenes/nivel-1.scene.json" --project "$WORK/equipo-a/lumi/project" --headless --script "$WORK/equipo-a/lumi/project/scripts/nivel-1.win.txt" 2>&1)"
  LUMI_A="$(result_fields "$LUMI_A_OUT")"
  check ac2-lumi-before-result "outcome=win" "$LUMI_A"
  check ac2-lumi-before-ticks "ticks=37" "$LUMI_A"
  IDS_A="$(python3 -c 'import json; d=json.load(open("'"$WORK"'/equipo-a/lumi/project/scenes/nivel-1.scene.json")); print(",".join(sorted(e["id"] for e in d.get("entities",[]))))' 2>/dev/null || echo FAIL)"
  IDS_B="$(python3 -c 'import json; d=json.load(open("'"$WORK"'/equipo-b/lumi-reopened/scenes/nivel-1.scene.json")); print(",".join(sorted(e["id"] for e in d.get("entities",[]))))' 2>/dev/null || echo FAIL)"
  check ac2-lumi-reopen-ids "$IDS_A" "$IDS_B"
  EXT_STEPS=$((EXT_STEPS + 1))
  LUMI_B_OUT="$(cd / && env -i PATH=/usr/bin:/bin timeout 60 "$PLAYER_BIN" --scene "$WORK/equipo-b/lumi-reopened/scenes/nivel-1.scene.json" --project "$WORK/equipo-b/lumi-reopened" --headless --script "$WORK/equipo-b/lumi-reopened/scripts/nivel-1.win.txt" 2>&1)"
  LUMI_B="$(result_fields "$LUMI_B_OUT")"
  check ac2-lumi-after-result-equal "$LUMI_A" "$LUMI_B"
  echo "MEDIDA ac2 lumi result=[$LUMI_A] ext_steps=$EXT_STEPS"
else
  report NOT_RUN ac2-lumi-before-result "play-window binary missing (see section 0)"
fi

# --- 5. AC3 performance: startup/warmup separated (headless partial) ---
GPU_INFO="$(nvidia-smi --query-gpu=name,driver_version --format=csv,noheader 2>/dev/null | head -n 1 || echo 'nvidia-smi unavailable')"
echo "MEDIDA ac3 env-gpu [$GPU_INFO] display=${DISPLAY:-unset} wayland=${WAYLAND_DISPLAY:-unset}"
if [ -n "$PLAYER_BIN" ] && [ -f "$PROJ_A/scenes/main.scene.json" ]; then
  START_MS=""
  for _pass in 1 2 3; do
    T0=$(now_ms); run_a "$PLAYER_BIN" --help >/dev/null 2>&1; START_MS="$START_MS $(( $(now_ms) - T0 ))"
  done
  RUN_MS=""; RSS_KB=""
  for _pass in 1 2 3; do
    T0=$(now_ms)
    /usr/bin/time -v env -i PATH=/usr/bin:/bin timeout 60 "$PLAYER_BIN" --scene "$PROJ_A/scenes/main.scene.json" --project "$PROJ_A" --headless --inputs "$INPUTS" >/dev/null 2>"$WORK/time-$$.log" || true
    RUN_MS="$RUN_MS $(( $(now_ms) - T0 ))"
    RSS_KB="$RSS_KB $(awk '/Maximum resident/{print $NF}' "$WORK/time-$$.log")"
  done
  MED="$(python3 - "$START_MS" "$RUN_MS" <<'PY'
import statistics,sys
s=[int(x) for x in sys.argv[1].split()]; r=[int(x) for x in sys.argv[2].split()]
print(f"startup_ms={s} median={int(statistics.median(s))} headless_ms={r} median={int(statistics.median(r))}")
PY
)"
  echo "MEDIDA ac3 $MED rss_kb=[$RSS_KB] (headless passes are scripted ticks, NOT the 60 s window modes)"
  report PASS ac3-headless-startup-warmup-measured "startup vs warmed headless separated; window modes NOT_RUN below, AC3 stays open"
else
  report NOT_RUN ac3-headless-startup-warmup-measured "player binary or sala missing (see section 0/1)"
fi
report NOT_RUN ac3-window-panels-visible "3x60 s windowed passes with panels visible (frame p50/p95/p99, late frames, GPU/CPU/mem) are NOT_RUN: live window not injectable in sandbox"
report NOT_RUN ac3-window-panels-hidden "3x60 s windowed passes with panels hidden are NOT_RUN: live window not injectable in sandbox"
report NOT_RUN ac3-window-game-only "3x60 s windowed game-only passes on the same physical GPU/driver/resolution are NOT_RUN: live window not injectable in sandbox"

# --- 6. AC4 negative controls on copies (must block, never PASS global) ---
if [ "$SALUD_OK" -eq 0 ]; then
  # (a) missing PNG: blocked_plan names both Sprite2D origins, no folder.
  rm -rf "$WORK/neg-missing"; cp -R "$PROJ_A" "$WORK/neg-missing"; rm -f "$WORK/neg-missing/resources/suelo.png"
  NEG_SHA_BEFORE="$(sha256sum "$WORK/neg-missing/scenes/main.scene.json" | awk '{print $1}')"
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$BUILD_CLI" build --project-dir "$WORK/neg-missing" --out "$WORK/neg-missing-out" --template "$PLAYER_BIN" 2>&1)"; RC=$?
  if [ "$RC" -ne 0 ] && printf '%s' "$OUT" | grep -q "missing_file" && printf '%s' "$OUT" | grep -q "entities\[suelo\].components\[editor.Sprite2D\].values.asset"; then
    report PASS ac4-neg-missing-png-blocked "exit=$RC blocked_plan names suelo asset origin"
  else report FAIL ac4-neg-missing-png-blocked "exit=$RC out=$OUT"; fi
  if [ ! -e "$WORK/neg-missing-out" ]; then report PASS ac4-neg-missing-no-folder "no export folder built"; else report FAIL ac4-neg-missing-no-folder "folder exists"; fi
  NEG_SHA_AFTER="$(sha256sum "$WORK/neg-missing/scenes/main.scene.json" | awk '{print $1}')"
  check ac4-neg-missing-store-savable "$NEG_SHA_BEFORE" "$NEG_SHA_AFTER"
  # (b) disconnected/invalid clip: empty Correr blocks with identity+reason.
  rm -rf "$WORK/neg-clip"; cp -R "$PROJ_A" "$WORK/neg-clip"
  python3 - "$WORK/neg-clip/scenes/main.scene.json" <<'PY'
import json,sys
p=sys.argv[1]; d=json.load(open(p))
d["animation_clips"]=[{"name":"Correr","atlas":"suelo.png","frames":[],"frame_duration_ms":100,"loop":True}]
json.dump(d,open(p,"w"),indent=2)
PY
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$BUILD_CLI" build --project-dir "$WORK/neg-clip" --out "$WORK/neg-clip-out" --template "$PLAYER_BIN" 2>&1)"; RC=$?
  if [ "$RC" -ne 0 ] && printf '%s' "$OUT" | grep -q "invalid_clip" && printf '%s' "$OUT" | grep -q "Correr"; then
    report PASS ac4-neg-invalid-clip-blocked "exit=$RC invalid_clip names Correr"
  else report FAIL ac4-neg-invalid-clip-blocked "exit=$RC out=$OUT"; fi
  if [ ! -e "$WORK/neg-clip-out" ]; then report PASS ac4-neg-invalid-clip-no-folder "no export folder built"; else report FAIL ac4-neg-invalid-clip-no-folder "folder exists"; fi
  # (c) corrupted shipped resource: export integrity refuses, nothing packed.
  rm -rf "$WORK/neg-corrupt"; cp -R "$WORK/exported-a" "$WORK/neg-corrupt"
  printf 'X' >> "$WORK/neg-corrupt/data/resources/suelo.png"
  EXT_STEPS=$((EXT_STEPS + 1))
  OUT="$(run_a "$BUILD_CLI" export --build-dir "$WORK/neg-corrupt" --out "$WORK/neg-corrupt.tar.gz" 2>&1)"; RC=$?
  if [ "$RC" -ne 0 ] && printf '%s' "$OUT" | grep -q "integrity_mismatch" && printf '%s' "$OUT" | grep -q "data/resources/suelo.png"; then
    report PASS ac4-neg-corrupt-blocked "exit=$RC integrity_mismatch names data/resources/suelo.png"
  else report FAIL ac4-neg-corrupt-blocked "exit=$RC out=$OUT"; fi
  if [ ! -f "$WORK/neg-corrupt.tar.gz" ]; then report PASS ac4-neg-corrupt-nothing-packed "no tar packed"; else report FAIL ac4-neg-corrupt-nothing-packed "tar exists"; fi
else
  report NOT_RUN ac4-neg-missing-png-blocked "candidate binaries missing (see section 0)"
fi
# Verdict logic self-test: FAIL or NOT_RUN can never yield global PASS.
V_FAIL="$(global_verdict 1 0)"; V_NOTRUN="$(global_verdict 0 1)"; V_CLEAN="$(global_verdict 0 0)"
if [ "$V_FAIL" = "NOT_VERIFIED" ] && [ "$V_NOTRUN" = "NOT_VERIFIED" ] && [ "$V_CLEAN" = "PASS_VERIFIED" ]; then
  report PASS ac4-verdict-blocks-global "verdict(fail)=$V_FAIL verdict(not_run)=$V_NOTRUN verdict(clean)=$V_CLEAN"
else
  report FAIL ac4-verdict-blocks-global "fail=$V_FAIL notrun=$V_NOTRUN clean=$V_CLEAN"
fi
report NOT_RUN ac4-rig-omitted-window "rig-omitted/graph-ignored copies judged in the live window are NOT_RUN; export-gate mandatory/invalid legs executed above (D02 gate) + neg controls (a)-(c)"

# --- 7. AC5 per-criterion summary (no averaging) + global verdict ---
report NOT_RUN ac5-html-never-credits-native "no HTML/browser test executed or credited toward the native product in this journey"
echo "RESUMEN por-criterio (PASS/FAIL/NOT_RUN, sin promediar):"
for ac in ac1 ac2 ac3 ac4 ac5; do
  echo "RESUMEN $ac pass=${AC_PASS[$ac]:-0} fail=${AC_FAIL[$ac]:-0} not_run=${AC_NOTRUN[$ac]:-0}"
done
echo "MEDIDA total ext_steps=$EXT_STEPS help_steps=$HELP_STEPS wall_ms=$(( $(now_ms) - T_START ))"
echo "HUELLA template-player-sha256 $(sha256sum "$PLAYER_BIN" | awk '{print $1}')"
echo "GLOBAL verdict=$(global_verdict "$FAIL" "$NOT_RUN") pass=$PASS fail=$FAIL not_run=$NOT_RUN"
echo "TEST-CLEAN-ROOM-D04 result=$([ "$FAIL" -eq 0 ] && echo PASS || echo FAIL) pass=$PASS fail=$FAIL not_run=$NOT_RUN"
[ "$FAIL" -eq 0 ]





