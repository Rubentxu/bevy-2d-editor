#!/usr/bin/env bash
# Uninstall the user-level Studio install (TASK-526) removing ONLY the
# files recorded in the install receipt: the ~/.local/bin symlinks that
# point inside the app dir, the versioned payload, the `current` link,
# the .desktop entry and the receipt itself. The retained-previous
# receipt (previous.json, TASK-530) and the installed installer copy
# (install-user.sh, TASK-530) are own files of the app dir and are
# removed with it; payloads of ALL retained generations go too. Unrelated files sharing
# those directories are preserved. Idempotent: uninstalling twice (or
# with nothing installed) succeeds and reports it.
#
# Usage: scripts/uninstall-user.sh [--data-home DIR] [--bin-dir DIR]
# Defaults follow XDG: data ${XDG_DATA_HOME:-~/.local/share}, bin
# ${XDG_BIN_HOME:-~/.local/bin}. The receipt inside the app dir is
# authoritative for bin_home/desktop paths; the flags only locate the
# app dir (and act as fallback when no receipt survives).
set -u

DATA_HOME_ARG=""; BIN_HOME_ARG=""
while [ $# -gt 0 ]; do
  case "$1" in
    --data-home) DATA_HOME_ARG="${2:?uninstall: --data-home necesita un valor}"; shift 2 ;;
    --data-home=*) DATA_HOME_ARG="${1#--data-home=}"; shift ;;
    --bin-dir) BIN_HOME_ARG="${2:?uninstall: --bin-dir necesita un valor}"; shift 2 ;;
    --bin-dir=*) BIN_HOME_ARG="${1#--bin-dir=}"; shift ;;
    -h|--help) echo "Uso: scripts/uninstall-user.sh [--data-home DIR] [--bin-dir DIR]"; exit 0 ;;
    *) echo "uninstall: ERROR argumento desconocido $1" >&2; exit 2 ;;
  esac
done

DATA_HOME="${DATA_HOME_ARG:-${XDG_DATA_HOME:-$HOME/.local/share}}"
BIN_HOME="${BIN_HOME_ARG:-${XDG_BIN_HOME:-$HOME/.local/bin}}"
APP_DIR="$DATA_HOME/bevy2d-editor"
RECEIPT="$APP_DIR/receipt.json"

[ -n "$APP_DIR" ] && [ "$APP_DIR" != "/" ] || { echo "uninstall: ERROR app dir invalido '$APP_DIR'" >&2; exit 2; }

removed_any=0
note_removed() { echo "uninstall: removed $1"; removed_any=1; }

# --- receipt-guided removal (authoritative path list) ---
if [ -f "$RECEIPT" ]; then
  command -v python3 >/dev/null 2>&1 || { echo "uninstall: ERROR python3 es necesario para leer el receipt" >&2; exit 2; }
  RECEIPT_PATHS="$(python3 - "$RECEIPT" <<'PY'
import json, sys
try:
    with open(sys.argv[1], encoding="utf-8") as fh:
        r = json.load(fh)
except Exception:
    sys.exit(1)
p = r.get("paths") or {}
print(p.get("bin_home") or "")
print(p.get("desktop_file") or "")
for link in (p.get("links") or {}).values():
    print(link)
PY
)" || { echo "uninstall: ERROR receipt corrupto en $RECEIPT; borrado manual guiado: revisa $APP_DIR" >&2; exit 2; }
  R_BIN_HOME="$(printf '%s\n' "$RECEIPT_PATHS" | sed -n '1p')"
  R_DESKTOP="$(printf '%s\n' "$RECEIPT_PATHS" | sed -n '2p')"
  [ -n "$R_BIN_HOME" ] && BIN_HOME="$R_BIN_HOME"
  printf '%s\n' "$RECEIPT_PATHS" | tail -n +3 | while IFS= read -r LINK_PATH; do
    [ -n "$LINK_PATH" ] || continue
    if [ -L "$LINK_PATH" ]; then
      TARGET_RESOLVED="$(readlink -f "$LINK_PATH" 2>/dev/null || echo "")"
      case "$TARGET_RESOLVED" in
        "$APP_DIR"/*)
          rm -f "$LINK_PATH" && echo "uninstall: removed $LINK_PATH"
          ;;
        *)
          echo "uninstall: KEPT $LINK_PATH (ya no apunta a esta instalacion)"
          ;;
      esac
    elif [ -e "$LINK_PATH" ]; then
      echo "uninstall: KEPT $LINK_PATH (no es un enlace de esta instalacion)"
    fi
  done
  # The subshell above cannot set removed_any; detect links afterwards.
  if [ -n "$R_DESKTOP" ] && [ -f "$R_DESKTOP" ]; then
    case "$R_DESKTOP" in
      "$DATA_HOME"/applications/*) rm -f "$R_DESKTOP" && note_removed "$R_DESKTOP" ;;
      *) echo "uninstall: KEPT $R_DESKTOP (fuera de $DATA_HOME/applications)" ;;
    esac
  fi
fi

# --- fallback sweep: our bin symlinks even without a readable receipt ---
if [ -d "$BIN_HOME" ]; then
  for LINK_PATH in "$BIN_HOME"/*; do
    [ -L "$LINK_PATH" ] || continue
    TARGET_RESOLVED="$(readlink -f "$LINK_PATH" 2>/dev/null || echo "")"
    case "$TARGET_RESOLVED" in
      "$APP_DIR"/*) rm -f "$LINK_PATH" && note_removed "$LINK_PATH" ;;
    esac
  done
fi

# --- payload: confined to $APP_DIR/versions (own tree only) ---
if [ -d "$APP_DIR/versions" ]; then
  for VERSION_PATH in "$APP_DIR"/versions/*; do
    [ -d "$VERSION_PATH" ] || continue
    case "$VERSION_PATH" in
      "$APP_DIR"/versions/*) rm -rf "$VERSION_PATH" && note_removed "$VERSION_PATH" ;;
      *) echo "uninstall: KEPT $VERSION_PATH (fuera del arbol de versiones)" ;;
    esac
  done
  rmdir "$APP_DIR/versions" 2>/dev/null || true
fi
if [ -L "$APP_DIR/current" ] || [ -e "$APP_DIR/current" ]; then
  rm -f "$APP_DIR/current" && note_removed "$APP_DIR/current"
fi
for OWN_FILE in uninstall-user.sh install-user.sh receipt.json previous.json; do
  if [ -f "$APP_DIR/$OWN_FILE" ]; then
    rm -f "$APP_DIR/$OWN_FILE" && note_removed "$APP_DIR/$OWN_FILE"
  fi
done
if [ -d "$APP_DIR" ]; then
  if rmdir "$APP_DIR" 2>/dev/null; then
    note_removed "$APP_DIR"
  else
    echo "uninstall: quedan ficheros ajenos en $APP_DIR (preservados):"
    ls -1 "$APP_DIR"
  fi
fi

if [ "$removed_any" -eq 1 ]; then
  echo "uninstall: bevy2d-editor desinstalado de $APP_DIR (solo ficheros propios)"
else
  echo "uninstall: nada instalado en $APP_DIR (ya desinstalado)"
fi
exit 0
