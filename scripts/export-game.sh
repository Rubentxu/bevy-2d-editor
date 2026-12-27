#!/usr/bin/env bash
# export-game.sh — portable Linux game package (TASK-582, PG-07 R16).
#
#   export        --build-dir <TASK-580 folder> --out <game.tar.gz>
#                 [--id <build-info-sha256|plan-fingerprint>] [--force]
#                 Packs the EXISTING built folder named by its
#                 immutable build id; never rebuilds a project and
#                 never publishes. Delegates to editor-build-cli
#                 (game_build_cli export), which verifies BUILD-INFO
#                 digests first and writes <out>.sha256.
#   verify        --tar <game.tar.gz>
#                 Consumer pre-flight: integrity/compatibility/
#                 essentials checked on THIS host before anything
#                 starts; the JSON names the cause on failure.
#   consumer-test --tar <game.tar.gz> [--work <dir>] [--window-probe] [--keep]
#                 Isolated consumer proof: clean profile (fresh
#                 HOME/XDG dirs), no network (unshare -rn when the
#                 host allows it, declared otherwise), extraction
#                 under a READ-ONLY path WITH SPACES, headless
#                 declared-equivalent play (move / restart / long
#                 probes for win+lose / clean close), user data
#                 outside the package, player+asset identity
#                 compared against BUILD-INFO before and after.
#                 Hosts other than this one (Bazzite, minimal
#                 Linux) are reported NOT_RUN, never PASS.
#                 TASK-599: PASS requires executed ticks>0 and an
#                 observed win/lose; simulated-without-victory is
#                 RESULT=PARTIAL (exit 1), never PASS.
set -u
cd "$(dirname "$0")/.." || exit 2

fail() { echo "export-game: ERROR $*" >&2; exit 2; }

run_cli() {
  # BEVY2D_BUILD_CLI (explicit host path) wins; otherwise go
  # through cargo run so a stale target/debug binary from an
  # older source state can never answer for this checkout
  # (observed in the TASK-582 smoke: a cached binary predating
  # the export subcommand).
  if [ -n "${BEVY2D_BUILD_CLI:-}" ] && [ -x "$BEVY2D_BUILD_CLI" ]; then
    "$BEVY2D_BUILD_CLI" "$@"
  else
    cargo run -q -p editor-application --bin editor-build-cli -- "$@"
  fi
}

cmd_export() { run_cli export "$@"; }
cmd_verify() { run_cli verify "$@"; }

slug_of() { # $1 = package root (holds BUILD-INFO.json)
  python3 - "$1/BUILD-INFO.json" <<'PY'
import json, sys
print(json.load(open(sys.argv[1], encoding="utf-8"))["executable"])
PY
}

sha_of() { sha256sum "$1" | awk '{print $1}'; }

cmd_consumer_test() {
  # WORK/KEEP/PKG are globals: the EXIT-trap cleanup must still
  # see them after this function returns.
  local TAR="" WINDOW_PROBE=0
  WORK=""; KEEP=0
  while [ $# -gt 0 ]; do
    case "$1" in
      --tar) [ $# -ge 2 ] || fail "consumer-test: --tar necesita un valor"; TAR="$2"; shift 2 ;;
      --tar=*) TAR="${1#--tar=}"; shift ;;
      --work) [ $# -ge 2 ] || fail "consumer-test: --work necesita un valor"; WORK="$2"; shift 2 ;;
      --work=*) WORK="${1#--work=}"; shift ;;
      --window-probe) WINDOW_PROBE=1; shift ;;
      --keep) KEEP=1; shift ;;
      *) fail "consumer-test: argumento desconocido $1" ;;
    esac
  done
  [ -n "$TAR" ] || fail "consumer-test: --tar <game.tar.gz> explicito requerido"
  [ -f "$TAR" ] || fail "consumer-test: paquete '$TAR' no existe; nada probado"
  command -v python3 >/dev/null 2>&1 || fail "consumer-test: python3 necesario para leer BUILD-INFO/EXPORT-INFO"
  command -v tar >/dev/null 2>&1 || fail "consumer-test: tar necesario para extraer el paquete"

  local OWN_WORK=0
  if [ -z "$WORK" ]; then WORK="$(mktemp -d "${TMPDIR:-/tmp}/bevy2d-consumer.XXXXXX")" || fail "sin directorio temporal"; OWN_WORK=1; fi
  # Spaces + read-only in the extraction path are part of the proof.
  local EXTRACT_ROOT="$WORK/consumer test (solo lectura)"
  local PROFILE="$WORK/profile limpio"
  PKG=""
  cleanup() {
    if [ -n "$PKG" ] && [ -d "$PKG" ]; then chmod -R u+w "$PKG" 2>/dev/null || true; fi
    if [ "$KEEP" -eq 0 ]; then rm -rf "$WORK"; else echo "consumer-test: workdir conservado en $WORK" >&2; fi
  }
  mkdir -p "$EXTRACT_ROOT" "$PROFILE/home" "$PROFILE/.local/share" "$PROFILE/.config" "$WORK/tmp" \
    || fail "no se puede crear el perfil limpio en $WORK"
  trap cleanup EXIT

  echo "CONSUMER host_kernel=$(uname -sr 2>/dev/null) host_arch=$(uname -m)"
  echo "CONSUMER abi=$(ldd --version 2>/dev/null | head -n 1)"
  if [ -n "${DISPLAY:-}" ]; then echo "CONSUMER graphics_display=present"; else echo "CONSUMER graphics_display=absent"; fi
  if [ -n "${WAYLAND_DISPLAY:-}" ]; then echo "CONSUMER graphics_wayland=present"; else echo "CONSUMER graphics_wayland=absent"; fi

  # AC#3 gate: integrity/compatibility BEFORE starting anything.
  echo "CONSUMER preflight=verify --tar $TAR"
  local VERIFY_JSON
  if ! VERIFY_JSON="$(run_cli verify --tar "$TAR")"; then
    echo "CONSUMER preflight=FAIL causa-relatada-por-verify (el juego NO arranco)" >&2
    exit 1
  fi
  echo "CONSUMER preflight=PASS $VERIFY_JSON"

  echo "CONSUMER extract=$EXTRACT_ROOT"
  tar -xzf "$TAR" -C "$EXTRACT_ROOT" || fail "extraccion del paquete fallida en $EXTRACT_ROOT"
  PKG="$(find "$EXTRACT_ROOT" -maxdepth 2 -name BUILD-INFO.json -printf '%h\n' | head -n 1)"
  [ -n "$PKG" ] || fail "el paquete extraido no contiene BUILD-INFO.json"
  local SLUG
  SLUG="$(slug_of "$PKG")" || fail "BUILD-INFO.json ilegible en $PKG"
  echo "CONSUMER package_root=$PKG executable=$SLUG"
  echo "CONSUMER player_file=$(file "$PKG/player" 2>/dev/null | cut -c1-160)"

  # Identity BEFORE the runs: extracted bytes == BUILD-INFO record.
  local PLAYER_SHA_BEFORE LAUNCHER_SHA_BEFORE
  PLAYER_SHA_BEFORE="$(sha_of "$PKG/player")"
  LAUNCHER_SHA_BEFORE="$(sha_of "$PKG/$SLUG")"
  python3 - "$PKG" <<'PY' || fail "identidad extraido-vs-BUILD-INFO difiere antes de arrancar"
import hashlib, json, sys
root = sys.argv[1]
info = json.load(open(f"{root}/BUILD-INFO.json", encoding="utf-8"))
bad = []
for f in info["files"]:
    data = open(f"{root}/{f['path']}", "rb").read()
    if len(data) != f["bytes"] or hashlib.sha256(data).hexdigest() != f["sha256"]:
        bad.append(f["path"])
if bad:
    print(f"CONSUMER identity=FAIL archivos={bad}", file=sys.stderr); sys.exit(1)
print(f"CONSUMER identity=ok files={len(info['files'])} build_info_sha256={hashlib.sha256(open(f'{root}/BUILD-INFO.json','rb').read()).hexdigest()}")
PY
  echo "CONSUMER player_sha256_before=$PLAYER_SHA_BEFORE launcher_sha256_before=$LAUNCHER_SHA_BEFORE"

  # Read-only package: the game must run without writing inside it.
  chmod -R a-w "$PKG" || fail "no se pudo hacer $PKG de solo lectura"
  [ -w "$PKG/player" ] && fail "el paquete NO quedo de solo lectura en $PKG"
  echo "CONSUMER package_readonly=yes path_with_spaces=yes"

  # Clean profile + no network. unshare -rn (user+network ns) when
  # permitted; otherwise the limitation is DECLARED, never hidden.
  local NET_PREFIX="" NET_METHOD="unavailable"
  if timeout 5 unshare -rn true 2>/dev/null; then
    NET_PREFIX="unshare -rn"; NET_METHOD="unshare-rn(netns+userns)"
  else
    NET_METHOD="NOT_AVAILABLE_env-scrubbed-only"
  fi
  echo "CONSUMER network_isolation=$NET_METHOD"
  echo "CONSUMER user_data_dir=$PROFILE (fuera del paquete)"

  local LOG="$WORK/runs.log"
  : > "$LOG"
  local -a ENVX=(PATH="$PATH" HOME="$PROFILE/home"
    XDG_DATA_HOME="$PROFILE/.local/share" XDG_CONFIG_HOME="$PROFILE/.config"
    XDG_CACHE_HOME="$PROFILE/.cache" TMPDIR="$WORK/tmp")
  [ -n "${DISPLAY:-}" ] && ENVX+=("DISPLAY=$DISPLAY")
  [ -n "${WAYLAND_DISPLAY:-}" ] && ENVX+=("WAYLAND_DISPLAY=$WAYLAND_DISPLAY")
  # Window mode needs the session runtime dir to reach the
  # compositor (observed: env -i without it panics in winit);
  # headless probes ignore it.
  [ -n "${XDG_RUNTIME_DIR:-}" ] && ENVX+=("XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR")
  run_probe() { # $1=name $2=inputs $3=extra-args
    local name="$1" inputs="$2" extra="${3:-}"
    local out rc line
    # shellcheck disable=SC2086
    out="$(timeout 180 env -i "${ENVX[@]}" $NET_PREFIX "$PKG/$SLUG" --headless --inputs "$inputs" $extra 2>&1)"
    rc=$?
    printf '%s' "$out" > "$WORK/run-$name.log"
    local result_line ticks
    result_line="$(printf '%s\n' "$out" | grep -E '^RESULT' | head -n 1)"
    # TASK-599: a RESULT declaration without executed ticks is no
    # evidence (a receipt at zero steps certifies nothing). Each
    # probe line publishes its observed tick count.
    ticks="$(printf '%s' "$result_line" | grep -oE 'ticks=[0-9]+' | cut -d= -f2)"
    [ -n "$ticks" ] || ticks=0
    line="CONSUMER probe_$name exit=$rc ticks=$ticks ${result_line:-RESULT_LINE_ABSENT}"
    echo "$line"
    echo "$line" >> "$LOG"
    printf '%s\n' "$out" >> "$LOG"
    return 0
  }

  # Long probes: enough ticks to reach an edge in either direction.
  local LONG_R LONG_L
  LONG_R="$(python3 -c 'print(",".join(["R"]*600))')"
  LONG_L="$(python3 -c 'print(",".join(["L"]*600))')"

  # Jump-assisted and left-excursion probes: generic platformer
  # exploration (jump a hazard, grab pickups on both sides). A
  # game that never reaches win/lose under them is reported
  # NOT_OBSERVED honestly below, never faked.
  local JUMP_RUN EXCURSION
  JUMP_RUN="$(python3 -c 'print(",".join(["R","R","RJ"]+["R"]*800))')"
  EXCURSION="$(python3 -c 'print(",".join(["L","L","L","RJ"]+["R"]*200))')"

  run_probe move "R,R,R,J,R,L,L" "--trace"
  run_probe restart "R,R,RESTART,R,R"
  run_probe long_right "$LONG_R"
  run_probe long_left "$LONG_L"
  run_probe jump_run "$JUMP_RUN"
  run_probe excursion "$EXCURSION"
  run_probe close "R,."

  if [ "$WINDOW_PROBE" -eq 1 ]; then
    local wout wrc
    timeout 8 env -i "${ENVX[@]}" $NET_PREFIX "$PKG/$SLUG" > "$WORK/run-window.log" 2>&1
    wrc=$?
    wout="$(head -n 1 "$WORK/run-window.log" 2>/dev/null | cut -c1-120)"
    echo "CONSUMER probe_window timeout_exit=$wrc (124=ventana abierta y proceso vivo al cortar; salida: $wout)"
  else
    echo "CONSUMER probe_window=NOT_RUN (equivalente headless declarado; usa --window-probe en un host con display)"
  fi

  # Verdicts from recorded exit codes + executed ticks
  # (0=WIN 1=LOSE 2=playing-at-close 3=error). Declared !=
  # observed: win/lose count as OBSERVED only with ticks>0.
  local MOVE_RC RIGHT_RC LEFT_RC JUMP_RC EXC_RC MOVE_TICKS
  probe_field() { grep -E "^CONSUMER probe_$1 " "$LOG" | sed -E "s/.*$2=([0-9]+).*/\1/" | head -n 1; }
  MOVE_RC="$(probe_field move exit)"; MOVE_TICKS="$(probe_field move ticks)"
  RIGHT_RC="$(probe_field long_right exit)"; RIGHT_TICKS="$(probe_field long_right ticks)"
  LEFT_RC="$(probe_field long_left exit)"; LEFT_TICKS="$(probe_field long_left ticks)"
  JUMP_RC="$(probe_field jump_run exit)"; JUMP_TICKS="$(probe_field jump_run ticks)"
  EXC_RC="$(probe_field excursion exit)"; EXC_TICKS="$(probe_field excursion ticks)"
  local WIN=NOT_OBSERVED LOSE=NOT_OBSERVED
  for spec in "$RIGHT_RC:$RIGHT_TICKS" "$LEFT_RC:$LEFT_TICKS" "$JUMP_RC:$JUMP_TICKS" "$EXC_RC:$EXC_TICKS"; do
    case "$spec" in
      0:*[!0]*|0:[1-9]*) WIN=OBSERVED ;;
    esac
    case "$spec" in
      1:*[!0]*|1:[1-9]*) LOSE=OBSERVED ;;
    esac
  done
  echo "CONSUMER move_exit=$MOVE_RC move_ticks=$MOVE_TICKS win=$WIN lose=$LOSE restart_probe=ver-run-restart.log close=ver-run-close.log"

  # Identity AFTER: package bytes unchanged, nothing written inside.
  local PLAYER_SHA_AFTER
  PLAYER_SHA_AFTER="$(sha_of "$PKG/player")"
  if [ "$PLAYER_SHA_AFTER" = "$PLAYER_SHA_BEFORE" ]; then
    echo "CONSUMER identity_after=ok player_sha256=$PLAYER_SHA_AFTER"
  else
    echo "CONSUMER identity_after=FAIL player cambio dentro del paquete de solo lectura" >&2
    exit 1
  fi
  echo "CONSUMER profile_files=$(find "$PROFILE" -type f | wc -l | tr -d ' ') (datos de usuario fuera del paquete)"

  if grep -qiE '^ID=.*bazzite' /etc/os-release 2>/dev/null; then
    echo "CONSUMER host_bazzite=THIS_HOST ($(grep -E '^PRETTY_NAME=' /etc/os-release 2>/dev/null | cut -d= -f2- | tr -d '"'))"
  else
    echo "CONSUMER host_bazzite=NOT_RUN (host objetivo ausente en esta ejecucion)"
  fi
  echo "CONSUMER host_minimal_linux=NOT_RUN (host objetivo ausente en esta ejecucion)"
  if [ "$MOVE_RC" = "3" ] || [ -z "$MOVE_RC" ] || [ -z "$MOVE_TICKS" ] || [ "$MOVE_TICKS" = "0" ]; then
    echo "CONSUMER RESULT=FAIL (el probe de movimiento no llego a simular ticks>0; declarado != observado)" >&2
    exit 1
  fi
  if [ "$WIN" = "NOT_OBSERVED" ] && [ "$LOSE" = "NOT_OBSERVED" ]; then
    echo "CONSUMER RESULT=PARTIAL paquete-simulado victory_observed=no win=NOT_OBSERVED lose=NOT_OBSERVED (otros hosts NOT_RUN arriba)" >&2
    exit 1
  fi
  echo "CONSUMER RESULT=PASS paquete-creado-y-verificado-en-este-host victory_observed=yes (otros hosts NOT_RUN arriba)"
}

main() {
  case "${1:-}" in
    export) shift; cmd_export "$@" ;;
    verify) shift; cmd_verify "$@" ;;
    consumer-test) shift; cmd_consumer_test "$@" ;;
    ""|-h|--help|help)
      cat <<'EOF'
uso: scripts/export-game.sh export --build-dir <carpeta-build> --out <juego.tar.gz> [--id <id>] [--force]
     scripts/export-game.sh verify --tar <juego.tar.gz>
     scripts/export-game.sh consumer-test --tar <juego.tar.gz> [--work <dir>] [--window-probe] [--keep]
EOF
      ;;
    *) fail "subcomando desconocido: $1 (export|verify|consumer-test)" ;;
  esac
}
main "$@"
