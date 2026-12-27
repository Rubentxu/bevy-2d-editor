#!/usr/bin/env bash
# bevy2d — installed launcher for the user-level Studio install (TASK-526).
# This file is the SOURCE copied by scripts/install-user.sh into the
# versioned payload (<app>/versions/<candidate-id>/launcher/bevy2d);
# ~/.local/bin/bevy2d is a symlink to it. It carries no checkout-relative
# paths: the app dir is resolved from its own real location (or the
# BEVY2D_APP_DIR override), and the installed identity comes from the
# receipt written at install time (from CANDIDATE-MANIFEST.json, TASK-520).
#
# Subcommands: open | version [--json] | doctor | update <dir> |
# rollback | agent-config | plan|build|play|status|stop|cancel|
# export|verify (game operations, TASK-604) | uninstall | help.
# update/rollback are
# TASK-530: always explicit (never background/silent); update runs
# the installed installer copy against a local candidate/promoted
# dir; rollback switches to the retained previous generation
# (payload preserved by the installer, never rebuilt). Neither
# touches the browser OPFS project (TASK-523).
# Nothing here starts the AI proxy or an MCP server; `open` only serves
# the installed web bundle on loopback with frontend/scripts/
# serve-bundle.mjs semantics (TASK-522), vendored into the payload.
set -u

if [ -n "${BEVY2D_APP_DIR:-}" ]; then
  APP_DIR="$BEVY2D_APP_DIR"
else
  SELF="$(readlink -f "$0" 2>/dev/null || printf '%s' "$0")"
  SELF_DIR="$(dirname "$SELF")"
  case "$SELF_DIR" in
    */versions/*/launcher)
      APP_DIR="$(dirname "$(dirname "$(dirname "$SELF_DIR")")")"
      ;;
    *)
      APP_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/bevy2d-editor"
      ;;
  esac
fi
CURRENT_DIR="$APP_DIR/current"
RECEIPT="$APP_DIR/receipt.json"
WEB_ROOT="$CURRENT_DIR/web"
SERVE_BUNDLE="$CURRENT_DIR/serve-bundle.mjs"
DEFAULT_PORT="${BEVY2D_PORT:-8000}"

# Distribution components: single shared list (TASK-604). Import the
# copy vendored into this payload by install-user.sh (current/ is the
# version dir; the launcher's own ../ is the same file when APP_DIR
# came from SELF). Identical built-in fallback covers payloads that
# predate TASK-604; test-clean-install-consumer-604.sh proves parity.
DIST_COMPONENTS_SRC=""
for _dist_cand in "$CURRENT_DIR/distribution-components.sh" \
                  "$(dirname "$(readlink -f "$0" 2>/dev/null || printf '%s' "$0")")/../distribution-components.sh"; do
  if [ -f "$_dist_cand" ]; then DIST_COMPONENTS_SRC="$_dist_cand"; break; fi
done
if [ -n "$DIST_COMPONENTS_SRC" ]; then
  # shellcheck disable=SC1090
  . "$DIST_COMPONENTS_SRC"
fi
if [ -z "${DIST_TOOLS+x}" ]; then
  DIST_TOOLS=(ai-proxy editor-code-mode editor-doctor-cli editor-mcp-server
              editor-playtest-cli editor-scene-cli editor-sdk-server play-scene
              editor-build-cli)
  DIST_TEMPLATE_BINS=(play-window)
  DIST_PAYLOAD_BINARIES=("${DIST_TOOLS[@]}" "${DIST_TEMPLATE_BINS[@]}")
fi

usage() {
  cat <<'EOF'
bevy2d — Bevy 2D Editor (Studio local, instalacion de usuario)

Uso:
  bevy2d open [--port N] [--no-browser]   Sirve el editor web instalado en
                                          http://127.0.0.1:8000 (loopback) y
                                          abre el navegador. Puerto ocupado:
                                          error explicito, nunca cambia de
                                          origen en silencio (usa --port).
  bevy2d version [--json]                 Identidad instalada (del receipt:
                                          version, commit, target, digests).
  bevy2d doctor                           Diagnostico de la instalacion.
  bevy2d update <candidate-or-release-dir>
                                          Actualiza EXPLICITAMENTE a ese
                                          dir local (candidato TASK-520 o
                                          release promovida TASK-525):
                                          verifica hashes/promocion en
                                          staging, conserva la version
                                          anterior y solo activa si el
                                          doctor del payload nuevo pasa;
                                          si falla, rollback automatico.
                                          Nunca en segundo plano ni de red.
  bevy2d rollback                         Vuelve a la version anterior
                                          retenida (previous.json + payload
                                          conservado, TASK-530). Sin tocar
                                          datos del proyecto (OPFS intacto).
  bevy2d agent-config --project-dir DIR   Imprime el fragmento MCP del
                                          proyecto (solo stdout: nunca
                                          escribe la configuracion de
                                          ningun agente). Lectura por
                                          defecto (--read-only); --write
                                          solo con proyecto autorizado.
  bevy2d build --project-dir DIR --out OUT [--template PATH] [--run]
                                          Genera una carpeta Linux
                                          jugable (TASK-580) delegando
                                          en editor-build-cli del
                                          payload (plantilla play-window
                                          precompilada, sin compilar por
                                          proyecto). Sin --run no ejecuta
                                          nada; --run es el permiso
                                          separado para arrancar el juego.
                                          BEVY2D_BUILD_CLI lo sustituye.
  bevy2d plan --project-dir DIR [...]     Plan de distribucion sin
  bevy2d play --project-dir DIR --build-dir DIR [...]
  bevy2d status --project-dir DIR [...]   Estado de la operacion de
  bevy2d stop --project-dir DIR [...]     juego en curso (TASK-604):
  bevy2d cancel --project-dir DIR [...]   delegan en el editor-build-cli
                                          del payload, sin Cargo ni
                                          scripts del checkout. Para
                                          plan/build la plantilla
                                          play-window se resuelve por
                                          precedencia: --template >
                                          $BEVY2D_PLAYER_TEMPLATE >
                                          play-window junto al
                                          editor-build-cli instalado >
                                          rutas de Cargo del checkout.
  bevy2d export --build-dir DIR --out F.tar.gz [...]
  bevy2d verify --tar F.tar.gz            Empaqueta/verifica la carpeta
                                          de juego construida.
  bevy2d uninstall                        Desinstala solo los ficheros
                                          propios registrados en el receipt.
  bevy2d help                             Esta ayuda.

Variables: BEVY2D_PORT (defecto 8000), BEVY2D_NO_BROWSER=1, BEVY2D_APP_DIR,
BEVY2D_BUILD_CLI (sustituye el editor-build-cli del payload),
BEVY2D_PLAYER_TEMPLATE (plantilla play-window explicita; precedencia
sobre la que viaja junto al editor-build-cli instalado).
EOF
}

fail() { echo "bevy2d: ERROR $*" >&2; exit "${2:-1}"; }

require_receipt() {
  [ -f "$RECEIPT" ] || fail "no hay instalacion en $APP_DIR (falta receipt.json); instala con scripts/install-user.sh <candidate-dir>" 2
  command -v python3 >/dev/null 2>&1 || fail "python3 es necesario para leer el receipt de instalacion" 2
}

# Ownership guard for mutating commands (TASK-530 AC#3): an install
# whose receipt declares an external manager is diagnosis-only
# here; an owner mismatch is refused by name. Receipts written by
# TASK-526 carry no manager field — they are this installer's.
require_own_install() {
  require_receipt
  local current_user guard_out
  current_user="$(id -un 2>/dev/null || echo "${USER:-unknown}")"
  guard_out="$(python3 - "$RECEIPT" "$current_user" <<'PY'
import json, sys
try:
    with open(sys.argv[1], encoding="utf-8") as fh:
        r = json.load(fh)
except Exception as exc:
    print(f"receipt ilegible: {exc}")
    sys.exit(1)
manager = r.get("manager") or "bevy2d-installer"
owner = (r.get("owner") or {}).get("user", "")
if manager != "bevy2d-installer":
    print(f"EXTERNAL_MANAGER manager={manager} owner={owner}")
elif owner != sys.argv[2]:
    print(f"OWNER_MISMATCH owner={owner} current={sys.argv[2]}")
else:
    print("OK")
PY
)" || fail "receipt corrupto en $RECEIPT; nada cambiado (diagnostica con bevy2d doctor)" 2
  case "$guard_out" in
    OK) : ;;
    EXTERNAL_MANAGER*) fail "$guard_out: instalacion gestionada por un gestor externo; bevy2d solo diagnostica (doctor/version) y remite a ese gestor para actualizar/deshacer — nada cambiado" 2 ;;
    OWNER_MISMATCH*) fail "$guard_out: el receipt es de otro usuario; reinstala con tu usuario — nada cambiado" 2 ;;
    *) fail "guard de propiedad inesperado: $guard_out — nada cambiado" 2 ;;
  esac
}

# Active-session guard: refuse to switch payloads under a running
# `bevy2d open` serving the current generation.
require_no_active_session() {
  local hits
  hits="$(APP_DIR_GUARD="$APP_DIR" python3 - <<'PY'
import os
needle = os.environ["APP_DIR_GUARD"] + "/current/serve-bundle.mjs"
out = []
try:
    pids = [p for p in os.listdir("/proc") if p.isdigit()]
except OSError:
    pids = []
for pid in pids:
    try:
        with open(f"/proc/{pid}/cmdline", "rb") as fh:
            cmd = fh.read().decode("utf-8", "replace")
    except OSError:
        continue
    if needle in cmd and int(pid) != os.getpid():
        out.append(pid)
print(" ".join(sorted(out, key=int)))
PY
)"
  [ -z "$hits" ] || fail "sesion activa: bevy2d open esta sirviendo desde $APP_DIR/current (pids $hits); paralo (Ctrl+C en su terminal) y reejecuta — nada cambiado" 2
}

cmd_version() {
  require_receipt
  if [ "${1:-}" = "--json" ]; then
    python3 - "$RECEIPT" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as fh:
    r = json.load(fh)
keys = ["product", "version", "commit", "tree", "tree_state",
        "candidate_id", "candidate_id_web", "target", "planned_tag",
        "artifacts", "binaries", "missing_components", "owner", "installed_at_utc",
        "manager", "channel", "release_manifest", "previous_candidate_id",
        "source_candidate_dir", "paths"]
print(json.dumps({k: r.get(k) for k in keys}, indent=2, sort_keys=True))
PY
    return $?
  fi
  python3 - "$RECEIPT" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as fh:
    r = json.load(fh)
print(f"bevy2d-editor {r.get('version')} (Studio local)")
print(f"commit={r.get('commit')} candidate={r.get('candidate_id')}")
print(f"target={r.get('target')} planned_tag={r.get('planned_tag')} tree_state={r.get('tree_state')}")
owner = r.get("owner") or {}
print(f"installed_at_utc={r.get('installed_at_utc')} owner={owner.get('user')} (uid {owner.get('uid')})")
print(f"app_dir={r.get('paths', {}).get('data_home')}")
print(f"manager={r.get('manager') or 'bevy2d-installer'} channel={r.get('channel') or '-'}")
PY
  if [ -f "$APP_DIR/previous.json" ]; then
    PREV_SHOWN="$(python3 - "$APP_DIR/previous.json" "$RECEIPT" <<'PY'
import json, sys
try:
    prev = json.load(open(sys.argv[1], encoding="utf-8")).get("candidate_id", "")
    cur = json.load(open(sys.argv[2], encoding="utf-8")).get("candidate_id", "")
except Exception:
    prev = ""
print(prev if prev and prev != cur else "")
PY
)"
    [ -n "$PREV_SHOWN" ] && echo "previous=$PREV_SHOWN (payload retenido; vuelve con: bevy2d rollback)"
  fi
}

cmd_doctor() {
  FAILURES=0
  report() { # $1=PASS|FAIL $2=check $3=detail
    echo "DOCTOR $2 $1 $3"
    [ "$1" = "FAIL" ] && FAILURES=$((FAILURES + 1))
    return 0
  }
  if [ ! -f "$RECEIPT" ]; then
    report FAIL receipt "no existe $RECEIPT; instala con scripts/install-user.sh <candidate-dir>"
    echo "DOCTOR result=FAIL failures=$FAILURES"
    return 1
  fi
  if ! RECEIPT_SUMMARY="$(python3 - "$RECEIPT" <<'PY' 2>/dev/null
import json, sys
try:
    with open(sys.argv[1], encoding="utf-8") as fh:
        r = json.load(fh)
except Exception:
    sys.exit(1)
o = r.get("owner") or {}
p = r.get("paths") or {}
print("\t".join([str(r.get("version")), str(r.get("commit")), str(r.get("candidate_id")), str(o.get("user")), str(p.get("bin_home")), str(r.get("manager") or "bevy2d-installer")]))
PY
)"; then
    report FAIL receipt "no se puede parsear $RECEIPT (receipt corrupto)"
    echo "DOCTOR result=FAIL failures=$FAILURES"
    return 1
  fi
  IFS="$(printf '\t')" read -r R_VERSION R_COMMIT R_CANDIDATE R_OWNER R_BIN_HOME R_MANAGER <<EOF2
$RECEIPT_SUMMARY
EOF2
  report PASS receipt "version=$R_VERSION commit=$R_COMMIT candidate=$R_CANDIDATE"
  CURRENT_USER="$(id -un 2>/dev/null || echo "$USER")"
  if [ "$R_OWNER" = "$CURRENT_USER" ]; then
    report PASS owner "receipt owner=$R_OWNER coincide con el usuario actual"
  else
    report FAIL owner "receipt owner=$R_OWNER != usuario actual $CURRENT_USER; reinstala con tu usuario"
  fi
  # Manager (TASK-530 AC#3): external-manager installs are
  # diagnosis-only for bevy2d commands; doctor names the manager.
  if [ "$R_MANAGER" = "bevy2d-installer" ]; then
    report PASS manager "receipt manager=bevy2d-installer (instalador propio: update/rollback disponibles)"
  else
    report FAIL manager "receipt manager=$R_MANAGER (gestor externo): bevy2d solo diagnostica; actualiza/deshace con $R_MANAGER, no con bevy2d update/rollback"
  fi
  if [ -d "$CURRENT_DIR" ] && [ -f "$CURRENT_DIR/web/index.html" ]; then
    report PASS current "current -> $(readlink -f "$CURRENT_DIR" 2>/dev/null) con web/index.html"
  else
    report FAIL current "current no resuelve a un payload web valido en $CURRENT_DIR; reinstala"
  fi
  # Expected binaries come from THIS receipt's declared components
  # (TASK-604): a pre-TASK-604 payload passes presence for what it
  # declares and SKIP-declares distribution-components below for
  # what the shared list requires but the candidate never shipped.
  EXPECTED_BINS="$(python3 - "$RECEIPT" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as fh:
    r = json.load(fh)
print(" ".join(b.get("name", "") for b in r.get("binaries", []) if b.get("name")))
PY
)"
  MISSING_BINS=""
  for b in $EXPECTED_BINS; do
    [ -x "$CURRENT_DIR/native/bin/$b" ] || MISSING_BINS="$MISSING_BINS $b"
  done
  EXPECTED_COUNT="$(printf '%s' "$EXPECTED_BINS" | wc -w)"
  if [ -z "$MISSING_BINS" ]; then
    report PASS binaries-present "los $EXPECTED_COUNT binarios declarados en el receipt son ejecutables en current/native/bin"
  else
    report FAIL binaries-present "faltan o no son ejecutables:$MISSING_BINS; reinstala el candidato"
  fi
  # Shared-list completeness (TASK-604 AC#1): editor-build-cli and the
  # campaign-compatible play-window template must be declared too.
  MISSING_DIST=""
  for _comp in "${DIST_PAYLOAD_BINARIES[@]}"; do
    case " $EXPECTED_BINS " in
      *" $_comp "*) : ;;
      *) MISSING_DIST="$MISSING_DIST $_comp" ;;
    esac
  done
  if [ -z "$MISSING_DIST" ]; then
    report PASS distribution-components "el payload declara e incluye editor-build-cli y la plantilla play-window junto a las herramientas de la lista unica scripts/distribution-components.sh"
  else
    # Declared gap, not corruption: this payload's manifest predates
    # the shared list (receipt missing_components names the same
    # components). Doctor's integrity verdict covers declared-vs-
    # actual consistency — that stays PASS — while this SKIP line
    # declares the gap and how to close it; game commands needing a
    # missing component still fail precisely when invoked.
    echo "DOCTOR distribution-components SKIP faltan componentes de distribucion:$MISSING_DIST (payload anterior a la lista TASK-604, declarado en receipt missing_components); como obtenerlos: reinstala un candidato empaquetado con la lista unica scripts/distribution-components.sh (productor: scripts/package-release.sh; debe traer editor-build-cli y play-window en bin/) — los comandos de juego que los necesitan fallaran nombrando el componente"
  fi
  # Digest check against the receipt (hashes recorded from the manifest).
  DIGEST_FAIL=""
  while IFS="$(printf '\t')" read -r B_NAME B_SHA; do
    [ -n "$B_NAME" ] || continue
    ACTUAL_SHA="$(sha256sum "$CURRENT_DIR/native/bin/$B_NAME" 2>/dev/null | awk '{print $1}')"
    [ "$ACTUAL_SHA" = "$B_SHA" ] || DIGEST_FAIL="$DIGEST_FAIL $B_NAME"
  done <<DIGESTS
$(python3 - "$RECEIPT" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as fh:
    r = json.load(fh)
for b in r.get("binaries", []):
    print(f"{b.get('name')}\t{b.get('sha256')}")
PY
)
DIGESTS
  if [ -z "$DIGEST_FAIL" ]; then
    report PASS binaries-sha256 "sha256 de los binarios del receipt == receipt (manifiesto TASK-520/604)"
  else
    report FAIL binaries-sha256 "sha256 difiere del receipt en:$DIGEST_FAIL; reinstala la instalacion"
  fi
  if [ -f "$SERVE_BUNDLE" ]; then
    report PASS serve-bundle "serve-bundle.mjs (TASK-522) vendorizado en el payload"
  else
    report FAIL serve-bundle "falta $SERVE_BUNDLE; reinstala"
  fi
  if command -v node >/dev/null 2>&1; then
    report PASS node "node $(node --version 2>/dev/null) disponible para bevy2d open"
  else
    report FAIL node "node no esta en PATH; bevy2d open lo necesita (alternativa manual: python3 -m http.server, ver README)"
  fi
  LINK_FAIL=""
  for b in $EXPECTED_BINS bevy2d; do
    LINK_PATH="$R_BIN_HOME/$b"
    if [ -L "$LINK_PATH" ]; then
      TARGET_RESOLVED="$(readlink -f "$LINK_PATH" 2>/dev/null || echo "")"
      case "$TARGET_RESOLVED" in
        "$APP_DIR"/*) : ;;
        *) LINK_FAIL="$LINK_FAIL $b" ;;
      esac
    else
      LINK_FAIL="$LINK_FAIL $b"
    fi
  done
  if [ -z "$LINK_FAIL" ]; then
    report PASS bin-links "enlaces en $R_BIN_HOME apuntan dentro de $APP_DIR"
  else
    report FAIL bin-links "enlaces ausentes o ajenos a $APP_DIR en $R_BIN_HOME:$LINK_FAIL; reinstala"
  fi
  # Agent surface (TASK-528): the MCP/CLI binaries an agent spawns via
  # `bevy2d agent-config` must report the receipt version — a mismatch
  # here is the named incompatible_version cause, not an opaque
  # protocol failure at first use.
  AGENT_VERSION_FAIL=""
  for b in editor-mcp-server editor-scene-cli editor-build-cli; do
    # Only binaries this payload declares are version-checked; a
    # missing editor-build-cli is named by distribution-components
    # above, not double-counted here (pre-TASK-604 payloads).
    case " $EXPECTED_BINS " in
      *" $b "*) : ;;
      *) continue ;;
    esac
    BIN_PATH="$R_BIN_HOME/$b"
    [ -x "$BIN_PATH" ] || BIN_PATH="$CURRENT_DIR/native/bin/$b"
    if [ -x "$BIN_PATH" ]; then
      BIN_OUT="$(timeout 10 "$BIN_PATH" --version 2>/dev/null | head -n 1)"
      BIN_VER="$(printf '%s' "$BIN_OUT" | grep -oE '[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.-]+)?' | head -n 1)"
      [ "$BIN_VER" = "$R_VERSION" ] || AGENT_VERSION_FAIL="$AGENT_VERSION_FAIL $b='$BIN_VER'"
    else
      AGENT_VERSION_FAIL="$AGENT_VERSION_FAIL $b='<ausente>'"
    fi
  done
  if [ -z "$AGENT_VERSION_FAIL" ]; then
    report PASS agent-binary-version "editor-mcp-server/editor-scene-cli/editor-build-cli (declarados) --version == receipt version=$R_VERSION (superficie de agentes TASK-528/604)"
  else
    report FAIL agent-binary-version "version de binarios de agente difiere del receipt:$AGENT_VERSION_FAIL (receipt version=$R_VERSION); instalacion incompatible, reinstala el mismo candidato"
  fi
  # Retained previous generation (TASK-530): previous.json must
  # name a different candidate whose payload is still on disk.
  if [ -f "$APP_DIR/previous.json" ]; then
    PREV_CANDIDATE="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("candidate_id",""))' "$APP_DIR/previous.json" 2>/dev/null || echo "")"
    if [ -z "$PREV_CANDIDATE" ]; then
      report FAIL previous-payload "previous.json ilegible en $APP_DIR; rollback no disponible hasta reinstalar"
    elif [ "$PREV_CANDIDATE" = "$R_CANDIDATE" ]; then
      report FAIL previous-payload "previous.json == candidate actual ($R_CANDIDATE); estado inconsistente, rollback no disponible"
    elif [ -f "$APP_DIR/versions/$PREV_CANDIDATE/web/index.html" ] && [ -x "$APP_DIR/versions/$PREV_CANDIDATE/native/bin/editor-scene-cli" ]; then
      report PASS previous-payload "previous=$PREV_CANDIDATE payload conservado en versions/ (bevy2d rollback)"
    else
      report FAIL previous-payload "previous.json apunta a $PREV_CANDIDATE sin payload conservado en $APP_DIR/versions/$PREV_CANDIDATE; reinstala ese candidato para recuperarlo"
    fi
  else
    report PASS previous-payload "sin version anterior retenida (instalacion fresca, reinstalacion o rollback ya aplicado)"
  fi
  if [ "$FAILURES" -eq 0 ]; then
    echo "DOCTOR result=PASS failures=0"
    return 0
  fi
  echo "DOCTOR result=FAIL failures=$FAILURES"
  return 1
}

cmd_open() {
  require_receipt
  PORT="$DEFAULT_PORT"; HOST="127.0.0.1"; OPEN_BROWSER=1
  [ -n "${BEVY2D_NO_BROWSER:-}" ] && OPEN_BROWSER=0
  while [ $# -gt 0 ]; do
    case "$1" in
      --port) [ $# -ge 2 ] || fail "bevy2d open: --port necesita un valor" 2; PORT="$2"; shift 2 ;;
      --port=*) PORT="${1#--port=}"; shift ;;
      --host) [ $# -ge 2 ] || fail "bevy2d open: --host necesita un valor" 2; HOST="$2"; shift 2 ;;
      --host=*) HOST="${1#--host=}"; shift ;;
      --no-browser) OPEN_BROWSER=0; shift ;;
      *) fail "bevy2d open: argumento desconocido $1 (usa bevy2d help)" 2 ;;
    esac
  done
  case "$HOST" in
    127.0.0.1|localhost|::1) : ;;
    *) fail "bevy2d open: solo loopback (host=$HOST rechazado); omite --host para http://127.0.0.1:$PORT" 2 ;;
  esac
  case "$PORT" in
    ''|*[!0-9]*) fail "bevy2d open: puerto invalido $PORT" 2 ;;
  esac
  if [ "$PORT" -lt 1 ] || [ "$PORT" -gt 65535 ]; then
    fail "bevy2d open: puerto fuera de rango $PORT" 2
  fi
  [ -f "$WEB_ROOT/index.html" ] || fail "no se encuentra el bundle web en $WEB_ROOT; reinstala con scripts/install-user.sh" 2
  [ -f "$SERVE_BUNDLE" ] || fail "falta $SERVE_BUNDLE en el payload; reinstala con scripts/install-user.sh" 2
  command -v node >/dev/null 2>&1 || fail "node no esta en PATH y bevy2d open lo necesita para servir el bundle; alternativa manual sin instalar: python3 -m http.server $PORT --directory \"$WEB_ROOT\" --bind 127.0.0.1" 2
  # Busy-port guard: never silently move to another origin.
  if ! python3 - "$HOST" "$PORT" <<'PY'
import socket, sys
host, port = sys.argv[1], int(sys.argv[2])
probe = socket.socket(socket.AF_INET6 if ":" in host else socket.AF_INET, socket.SOCK_STREAM)
try:
    probe.bind((host, port))
except OSError:
    sys.exit(1)
finally:
    probe.close()
PY
  then
    fail "puerto $PORT ocupado en $HOST: el origen http://$HOST:$PORT/ ya esta en uso y NO se cambia en silencio; libera el puerto o reejecuta con --port <puerto-libre> (p. ej. --port 8001)" 3
  fi
  URL="http://$HOST:$PORT/"
  echo "bevy2d open: Studio local en $URL (Ctrl+C para parar)"
  if [ "$OPEN_BROWSER" -eq 1 ] && command -v xdg-open >/dev/null 2>&1 \
     && { [ -n "${DISPLAY:-}" ] || [ -n "${WAYLAND_DISPLAY:-}" ]; }; then
    xdg-open "$URL" >/dev/null 2>&1 &
  fi
  exec node "$SERVE_BUNDLE" "$WEB_ROOT" --port "$PORT" --host "$HOST"
}

cmd_agent_config() {
  # Per-project MCP fragment (TASK-528, DIST-09): printed to stdout
  # only — this never writes any agent host configuration. The
  # command path comes from the install receipt's links; the project
  # dir must already exist (it becomes the server's authorized root).
  require_receipt
  PROJECT_DIR=""; WITH_WRITE=0
  while [ $# -gt 0 ]; do
    case "$1" in
      --project-dir) [ $# -ge 2 ] || fail "bevy2d agent-config: --project-dir necesita un valor" 2; PROJECT_DIR="$2"; shift 2 ;;
      --project-dir=*) PROJECT_DIR="${1#--project-dir=}"; shift ;;
      --write) WITH_WRITE=1; shift ;;
      *) fail "bevy2d agent-config: argumento desconocido $1 (usa bevy2d help)" 2 ;;
    esac
  done
  [ -n "$PROJECT_DIR" ] || fail "bevy2d agent-config: --project-dir <dir> explicito requerido (sin glob ni escaneo de proyectos)" 2
  if [ ! -d "$PROJECT_DIR" ]; then
    fail "bevy2d agent-config: proyecto no autorizado: --project-dir '$PROJECT_DIR' no existe o no es un directorio; crea el proyecto o corrige la ruta (nada configurado)" 2
  fi
  PROJECT_ABS="$(cd "$PROJECT_DIR" && pwd -P)"
  MCP_BIN="$(python3 - "$RECEIPT" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as fh:
    r = json.load(fh)
paths = r.get("paths") or {}
links = paths.get("links") or {}
print(links.get("editor-mcp-server") or f"{paths.get('bin_home', '')}/editor-mcp-server")
PY
)"
  [ -n "$MCP_BIN" ] && [ -x "$MCP_BIN" ] || fail "bevy2d agent-config: instalacion/ruta: editor-mcp-server no ejecutable en '$MCP_BIN' (receipt $RECEIPT); reinstala con scripts/install-user.sh" 2
  python3 - "$MCP_BIN" "$PROJECT_ABS" "$WITH_WRITE" <<'PY'
import json, sys
command, project_dir, with_write = sys.argv[1], sys.argv[2], sys.argv[3] == "1"
args = ["--project-dir", project_dir]
if not with_write:
    args.append("--read-only")
print(json.dumps({"mcpServers": {"bevy-editor": {"command": command, "args": args}}}, indent=2))
PY
}

cmd_update() {
  # Explicit update (TASK-530): the user names a LOCAL candidate or
  # promoted-release dir; the installed installer copy does
  # staging + promoted-binding verification + previous retention
  # + doctor gate with auto-rollback. No network, no background.
  if [ ! -f "$RECEIPT" ]; then
    fail "sin instalacion previa en $APP_DIR (falta receipt.json): nada que actualizar; instala primero con scripts/install-user.sh <candidate-dir>" 2
  fi
  require_own_install
  local target_dir="${1:-}"
  [ -n "$target_dir" ] || fail "bevy2d update: <candidate-or-release-dir> explicito requerido (sin glob ni escaneo); p. ej. bevy2d update dist/releases/beta/<candidate-id>" 2
  [ -d "$target_dir" ] || fail "bevy2d update: dir no existe: $target_dir (nada cambiado)" 2
  require_no_active_session
  local installer="$APP_DIR/install-user.sh"
  if [ ! -f "$installer" ]; then
    fail "no se encuentra $installer (instalacion previa a TASK-530); actualiza desde el checkout: scripts/install-user.sh $target_dir" 2
  fi
  local bin_home desktop_file
  bin_home="$(python3 -c 'import json,sys; print((json.load(open(sys.argv[1])).get("paths") or {}).get("bin_home",""))' "$RECEIPT" 2>/dev/null || echo "")"
  desktop_file="$(python3 -c 'import json,sys; print((json.load(open(sys.argv[1])).get("paths") or {}).get("desktop_file") or "")' "$RECEIPT" 2>/dev/null || echo "")"
  [ -n "$bin_home" ] || fail "bevy2d update: receipt sin paths.bin_home en $RECEIPT; diagnostica con bevy2d doctor" 2
  echo "bevy2d update: actualizando explicitamente desde $target_dir (instalacion en $APP_DIR)"
  if [ -n "$desktop_file" ]; then
    exec bash "$installer" "$target_dir" --data-home "$(dirname "$APP_DIR")" --bin-dir "$bin_home"
  else
    exec bash "$installer" "$target_dir" --data-home "$(dirname "$APP_DIR")" --bin-dir "$bin_home" --no-desktop
  fi
}

cmd_rollback() {
  # Explicit rollback (TASK-530): switch current+receipt+links to
  # the retained previous generation (previous.json). The payload
  # rolled back FROM becomes the new retained previous (symmetric:
  # `bevy2d rollback` again redoes it). Binary rollback never
  # touches user data: the project lives in browser OPFS (TASK-523).
  require_own_install
  local previous_receipt="$APP_DIR/previous.json"
  [ -f "$previous_receipt" ] || fail "sin version anterior retenida en $APP_DIR (falta previous.json): instalacion fresca o ya revertida; para volver a otra version reinstala su candidato con scripts/install-user.sh <candidate-dir>" 2
  require_no_active_session
  local prev_candidate cur_candidate version_dir prev_bin_home
  prev_candidate="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("candidate_id",""))' "$previous_receipt" 2>/dev/null || echo "")"
  cur_candidate="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("candidate_id",""))' "$RECEIPT" 2>/dev/null || echo "")"
  [ -n "$prev_candidate" ] || fail "previous.json ilegible en $previous_receipt; nada cambiado (diagnostica con bevy2d doctor)" 2
  [ "$prev_candidate" != "$cur_candidate" ] || fail "previous.json == candidate actual ($cur_candidate); nada a lo que volver (diagnostica con bevy2d doctor)" 2
  version_dir="$APP_DIR/versions/$prev_candidate"
  if [ ! -f "$version_dir/web/index.html" ] || [ ! -x "$version_dir/native/bin/editor-scene-cli" ]; then
    fail "payload anterior ausente en $version_dir (candidate=$prev_candidate): no se reconstruye; reinstala ese candidato con scripts/install-user.sh <candidate-dir> — nada cambiado" 2
  fi
  prev_bin_home="$(python3 -c 'import json,sys; print((json.load(open(sys.argv[1])).get("paths") or {}).get("bin_home",""))' "$previous_receipt" 2>/dev/null || echo "")"
  [ -n "$prev_bin_home" ] || fail "previous.json sin paths.bin_home; nada cambiado" 2
  # Swap receipts atomically (both copies staged before any rename):
  # outgoing receipt becomes the new previous.json (its payload is
  # retained too), previous receipt becomes receipt.json.
  local tmp_cur tmp_prev
  tmp_cur="$(mktemp "$APP_DIR/.rollback-cur.XXXXXX")" || fail "sin temporal en $APP_DIR para el intercambio de receipts — nada cambiado" 2
  tmp_prev="$(mktemp "$APP_DIR/.rollback-prev.XXXXXX")" || { rm -f "$tmp_cur"; fail "sin temporal en $APP_DIR para el intercambio de receipts — nada cambiado" 2; }
  cp "$RECEIPT" "$tmp_cur" && cp "$previous_receipt" "$tmp_prev" || { rm -f "$tmp_cur" "$tmp_prev"; fail "no se pudieron copiar los receipts para el intercambio — nada cambiado" 2; }
  mv "$tmp_prev" "$RECEIPT" || { rm -f "$tmp_cur"; fail "rollback falló al instalar el receipt anterior; previous.json intacto, current intacto" 2; }
  chmod 644 "$RECEIPT" 2>/dev/null || true
  mv "$tmp_cur" "$previous_receipt" || fail "rollback aplicado (receipt ya es $prev_candidate) pero no se pudo archivar el receipt saliente; estado: current=$prev_candidate previous=stale (diagnostica con bevy2d doctor)" 2
  ln -sfn "versions/$prev_candidate" "$APP_DIR/current"
  # Link exactly what the retained receipt declares (TASK-604): no
  # dangling editor-build-cli/play-window links into a payload that
  # predates them, and no missing links for one that includes them.
  local prev_bins bname
  prev_bins="$(python3 -c 'import json,sys; print(" ".join(b.get("name","") for b in json.load(open(sys.argv[1])).get("binaries",[])))' "$previous_receipt" 2>/dev/null || echo "")"
  for bname in $prev_bins; do
    ln -sfn "$version_dir/native/bin/$bname" "$prev_bin_home/$bname"
  done
  ln -sfn "$version_dir/launcher/bevy2d" "$prev_bin_home/bevy2d"
  echo "bevy2d rollback: version=$prev_candidate activa (desde $cur_candidate); payload saliente retenido como previous (repite bevy2d rollback para rehacer)"
  echo "bevy2d rollback: doctor de la version restaurada:"
  if cmd_doctor; then
    echo "bevy2d rollback: doctor PASS en $prev_candidate"
    return 0
  fi
  echo "bevy2d rollback: doctor FAIL en $prev_candidate (ver arriba); la version anterior queda activa igualmente — diagnostica/repara o desinstala" >&2
  return 1
}

resolve_build_cli() {
  # TASK-580 order: BEVY2D_BUILD_CLI override, then the payload copy,
  # then PATH. Prints the candidate path; non-zero when none exists.
  if [ -n "${BEVY2D_BUILD_CLI:-}" ]; then
    printf '%s\n' "$BEVY2D_BUILD_CLI"
  elif [ -x "$CURRENT_DIR/native/bin/editor-build-cli" ]; then
    printf '%s\n' "$CURRENT_DIR/native/bin/editor-build-cli"
  elif command -v editor-build-cli >/dev/null 2>&1; then
    command -v editor-build-cli
  else
    return 1
  fi
}

cmd_game() {
  # TASK-580/604: delegate a game operation to editor-build-cli.
  # Building/planning writes only where the caller names; no
  # receipt/ownership guard applies (nothing here mutates this
  # installation). For plan/build the player template resolves by
  # precedence (explicit always wins, never overridden):
  #   1. --template in the caller's args (passed through untouched)
  #   2. $BEVY2D_PLAYER_TEMPLATE (converted to --template here:
  #      build honors the env natively, plan only takes explicit)
  #   3. play-window shipped next to the resolved editor-build-cli
  #      (injected here as an explicit --template)
  #   4. editor-build-cli's own searched checkout paths
  #      ($CARGO_TARGET_DIR/release/play-window, ./target/release/
  #      play-window) — reached only when tiers 1-3 are all absent
  #      and one of those files exists; otherwise the missing
  #      component is declared precisely and nothing runs.
  local op="$1"; shift
  local cli
  cli="$(resolve_build_cli)" || fail "bevy2d $op: editor-build-cli no encontrado (payload $CURRENT_DIR/native/bin/editor-build-cli ausente y sin binario en PATH); componente que falta: editor-build-cli; como obtenerlo: reinstala un candidato empaquetado con la lista unica scripts/distribution-components.sh (TASK-604) o define BEVY2D_BUILD_CLI=<ruta> — nada ejecutado" 2
  [ -x "$cli" ] || fail "bevy2d $op: editor-build-cli no ejecutable en '$cli'; nada ejecutado" 2
  case "$op" in
    plan|build)
      local has_template=0 _a
      for _a in "$@"; do
        case "$_a" in --template|--template=*) has_template=1 ;; esac
      done
      if [ "$has_template" -eq 0 ] && [ -n "${BEVY2D_PLAYER_TEMPLATE:-}" ]; then
        # Tier 2 (env) converted to an explicit --template: build
        # honors the env natively, but plan's executor only accepts
        # an explicit path, so passing it through untouched would
        # block a correctly configured user. Same path, same winner.
        exec "$cli" "$op" --template "$BEVY2D_PLAYER_TEMPLATE" "$@"
      fi
      if [ "$has_template" -eq 0 ]; then
        local cli_real cli_dir sibling=""
        cli_real="$(readlink -f "$cli" 2>/dev/null || printf '%s' "$cli")"
        cli_dir="$(dirname "$cli_real")"
        local _cand
        for _cand in "$cli_dir/play-window" "$cli_dir/play-window.exe"; do
          if [ -f "$_cand" ] && [ -x "$_cand" ]; then sibling="$_cand"; break; fi
        done
        if [ -n "$sibling" ]; then
          echo "bevy2d: plantilla junto a editor-build-cli: $sibling (precedencia: --template > BEVY2D_PLAYER_TEMPLATE > junto al binario)" >&2
          exec "$cli" "$op" --template "$sibling" "$@"
        fi
        local rust_found=""
        if [ -n "${CARGO_TARGET_DIR:-}" ] && [ -f "$CARGO_TARGET_DIR/release/play-window" ]; then
          rust_found="$CARGO_TARGET_DIR/release/play-window"
        elif [ -f "target/release/play-window" ]; then
          rust_found="target/release/play-window"
        fi
        if [ -z "$rust_found" ]; then
          fail "bevy2d $op: plantilla play-window no encontrada; buscado: --template explicito (ausente), BEVY2D_PLAYER_TEMPLATE (vacio), junto a editor-build-cli ($cli_dir/play-window), ${CARGO_TARGET_DIR:-<sin CARGO_TARGET_DIR>}/release/play-window, ./target/release/play-window; componente que falta: play-window (plantilla de jugador precompilada compatible con campana); como obtenerlo: reinstala un candidato que la incluya junto a editor-build-cli (lista scripts/distribution-components.sh), o compilala una vez en un checkout (cargo build --release -p editor-bevy --bin play-window) y pasala con --template <ruta> o BEVY2D_PLAYER_TEMPLATE=<ruta> — nada ejecutado" 2
        fi
      fi
      ;;
  esac
  exec "$cli" "$op" "$@"
}

cmd_build() {
  # TASK-580 entry point, now shared with every game operation.
  cmd_game build "$@"
}

cmd_uninstall() {
  UNINSTALLER="$APP_DIR/uninstall-user.sh"
  [ -f "$UNINSTALLER" ] || fail "no se encuentra $UNINSTALLER; usa scripts/uninstall-user.sh del checkout/candidato" 2
  exec bash "$UNINSTALLER" --data-home "$(dirname "$APP_DIR")"
}

main() {
  case "${1:-help}" in
    open) shift; cmd_open "$@" ;;
    version) shift; cmd_version "${1:-}" ;;
    doctor) cmd_doctor ;;
    update) shift; cmd_update "$@" ;;
    rollback) cmd_rollback ;;
    agent-config) shift; cmd_agent_config "$@" ;;
    build) shift; cmd_build "$@" ;;
    plan|play|status|stop|cancel|export|verify) local _op="$1"; shift; cmd_game "$_op" "$@" ;;
    uninstall) cmd_uninstall ;;
    help|-h|--help) usage ;;
    *) echo "bevy2d: ERROR comando desconocido $1" >&2; usage >&2; exit 2 ;;
  esac
}
main "$@"
