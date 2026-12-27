#!/usr/bin/env bash
# bevy2d — installed launcher for the user-level Studio install (TASK-526).
# This file is the SOURCE copied by scripts/install-user.sh into the
# versioned payload (<app>/versions/<candidate-id>/launcher/bevy2d);
# ~/.local/bin/bevy2d is a symlink to it. It carries no checkout-relative
# paths: the app dir is resolved from its own real location (or the
# BEVY2D_APP_DIR override), and the installed identity comes from the
# receipt written at install time (from CANDIDATE-MANIFEST.json, TASK-520).
#
# Subcommands: open | version [--json] | doctor | agent-config | uninstall | help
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
  bevy2d agent-config --project-dir DIR   Imprime el fragmento MCP del
                                          proyecto (solo stdout: nunca
                                          escribe la configuracion de
                                          ningun agente). Lectura por
                                          defecto (--read-only); --write
                                          solo con proyecto autorizado.
  bevy2d uninstall                        Desinstala solo los ficheros
                                          propios registrados en el receipt.
  bevy2d help                             Esta ayuda.

Variables: BEVY2D_PORT (defecto 8000), BEVY2D_NO_BROWSER=1, BEVY2D_APP_DIR.
EOF
}

fail() { echo "bevy2d: ERROR $*" >&2; exit "${2:-1}"; }

require_receipt() {
  [ -f "$RECEIPT" ] || fail "no hay instalacion en $APP_DIR (falta receipt.json); instala con scripts/install-user.sh <candidate-dir>" 2
  command -v python3 >/dev/null 2>&1 || fail "python3 es necesario para leer el receipt de instalacion" 2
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
        "artifacts", "binaries", "owner", "installed_at_utc",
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
PY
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
print("\t".join([str(r.get("version")), str(r.get("commit")), str(r.get("candidate_id")), str(o.get("user")), str(p.get("bin_home"))]))
PY
)"; then
    report FAIL receipt "no se puede parsear $RECEIPT (receipt corrupto)"
    echo "DOCTOR result=FAIL failures=$FAILURES"
    return 1
  fi
  IFS="$(printf '\t')" read -r R_VERSION R_COMMIT R_CANDIDATE R_OWNER R_BIN_HOME <<EOF2
$RECEIPT_SUMMARY
EOF2
  report PASS receipt "version=$R_VERSION commit=$R_COMMIT candidate=$R_CANDIDATE"
  CURRENT_USER="$(id -un 2>/dev/null || echo "$USER")"
  if [ "$R_OWNER" = "$CURRENT_USER" ]; then
    report PASS owner "receipt owner=$R_OWNER coincide con el usuario actual"
  else
    report FAIL owner "receipt owner=$R_OWNER != usuario actual $CURRENT_USER; reinstala con tu usuario"
  fi
  if [ -d "$CURRENT_DIR" ] && [ -f "$CURRENT_DIR/web/index.html" ]; then
    report PASS current "current -> $(readlink -f "$CURRENT_DIR" 2>/dev/null) con web/index.html"
  else
    report FAIL current "current no resuelve a un payload web valido en $CURRENT_DIR; reinstala"
  fi
  EXPECTED_BINS="ai-proxy editor-code-mode editor-doctor-cli editor-mcp-server editor-playtest-cli editor-scene-cli editor-sdk-server play-scene"
  MISSING_BINS=""
  for b in $EXPECTED_BINS; do
    [ -x "$CURRENT_DIR/native/bin/$b" ] || MISSING_BINS="$MISSING_BINS $b"
  done
  if [ -z "$MISSING_BINS" ]; then
    report PASS binaries-present "los ocho binarios nativos son ejecutables en current/native/bin"
  else
    report FAIL binaries-present "faltan o no son ejecutables:$MISSING_BINS; reinstala"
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
    report PASS binaries-sha256 "sha256 de los ocho binarios == receipt (manifiesto TASK-520)"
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
  for b in editor-mcp-server editor-scene-cli; do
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
    report PASS agent-binary-version "editor-mcp-server/editor-scene-cli --version == receipt version=$R_VERSION (superficie de agentes TASK-528)"
  else
    report FAIL agent-binary-version "version de binarios de agente difiere del receipt:$AGENT_VERSION_FAIL (receipt version=$R_VERSION); instalacion incompatible, reinstala el mismo candidato"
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
    agent-config) shift; cmd_agent_config "$@" ;;
    uninstall) cmd_uninstall ;;
    help|-h|--help) usage ;;
    *) echo "bevy2d: ERROR comando desconocido $1" >&2; usage >&2; exit 2 ;;
  esac
}
main "$@"
