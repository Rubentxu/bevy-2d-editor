#!/usr/bin/env bash
# Install Bevy 2D Editor (Studio local) for the current user from a
# release candidate — one unprivileged journey (TASK-526 / DIST-07):
#
#   scripts/install-user.sh <candidate-dir>
#
# <candidate-dir> is a dist/candidates/<candidate-id>/ directory as
# produced by scripts/package-release.sh (TASK-520), or the same files
# downloaded from a release (tarballs + SHA256SUMS +
# CANDIDATE-MANIFEST.json). Explicit dir required: no glob first-pick.
#
# What it does, without sudo, without touching system paths, and
# without any Rust/Node/build toolchain (tar + sha256sum + python3):
#   1. Verifies SHA256SUMS and every manifest artifact hash.
#   2. Extracts the native + web tarballs into a staged versioned
#      payload under ${XDG_DATA_HOME:-~/.local/share}/bevy2d-editor/
#      versions/<candidate-id>/ (native/, web/, serve-bundle.mjs from
#      TASK-522, launcher/).
#   3. Points `current` at it and links the eight tools + `bevy2d`
#      into ${XDG_BIN_HOME:-~/.local/bin} (refuses to clobber files
#      that are not links into this app dir).
#   4. Writes receipt.json (version/digest/target/owner/paths from
#      the candidate manifest — never hand-written identity) and a
#      .desktop entry (skippable with --no-desktop).
# Starts no proxy and no MCP server. Reinstalling the same candidate
# is idempotent; installing a newer candidate replaces the old one.
# The manual tar journey (TASK-313) keeps working unchanged.
set -euo pipefail

fail() { echo "install-user: ERROR $*" >&2; exit 1; }

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
LAUNCHER_SRC="$REPO_ROOT/scripts/bevy2d-launcher.sh"
UNINSTALLER_SRC="$REPO_ROOT/scripts/uninstall-user.sh"
SERVE_SRC="$REPO_ROOT/frontend/scripts/serve-bundle.mjs"

CANDIDATE=""; DATA_HOME_ARG=""; BIN_HOME_ARG=""; NO_DESKTOP=0
while [ $# -gt 0 ]; do
  case "$1" in
    --data-home) DATA_HOME_ARG="${2:?install-user: --data-home necesita un valor}"; shift 2 ;;
    --data-home=*) DATA_HOME_ARG="${1#--data-home=}"; shift ;;
    --bin-dir) BIN_HOME_ARG="${2:?install-user: --bin-dir necesita un valor}"; shift 2 ;;
    --bin-dir=*) BIN_HOME_ARG="${1#--bin-dir=}"; shift ;;
    --no-desktop) NO_DESKTOP=1; shift ;;
    -h|--help) echo "Uso: scripts/install-user.sh <candidate-dir> [--data-home DIR] [--bin-dir DIR] [--no-desktop]"; exit 0 ;;
    --*) fail "argumento desconocido $1 (usa --help)" ;;
    *) [ -z "$CANDIDATE" ] || fail "candidate-dir duplicado: $CANDIDATE y $1"; CANDIDATE="$1"; shift ;;
  esac
done
[ -n "$CANDIDATE" ] || fail "candidate-dir explicito requerido (sin glob): scripts/install-user.sh dist/candidates/<candidate-id>"
[ -d "$CANDIDATE" ] || fail "candidate dir no existe: $CANDIDATE"
CANDIDATE_ABS="$(cd "$CANDIDATE" && pwd)"
[ -f "$CANDIDATE_ABS/CANDIDATE-MANIFEST.json" ] || fail "falta CANDIDATE-MANIFEST.json en $CANDIDATE_ABS (descarga junto a los tarballs o usa dist/candidates/<id>)"
[ -f "$CANDIDATE_ABS/SHA256SUMS" ] || fail "falta SHA256SUMS en $CANDIDATE_ABS"
for tool in tar sha256sum python3; do
  command -v "$tool" >/dev/null 2>&1 || fail "$tool es necesario para instalar (sin toolchain de desarrollo)"
done
for src in "$LAUNCHER_SRC" "$UNINSTALLER_SRC" "$SERVE_SRC"; do
  [ -f "$src" ] || fail "falta fuente del instalador: $src (ejecuta desde el checkout o el paquete del candidato)"
done

# --- verify candidate bytes against SHA256SUMS + manifest artifacts ---
echo "install-user: verifying $CANDIDATE_ABS"
(cd "$CANDIDATE_ABS" && sha256sum -c SHA256SUMS) || fail "sha256sum -c SHA256SUMS fallo; candidato corrupto o incompleto, no se instala nada"
MANIFEST_TSV="$(python3 - "$CANDIDATE_ABS/CANDIDATE-MANIFEST.json" <<'PY'
import json, sys
try:
    with open(sys.argv[1], encoding="utf-8") as fh:
        m = json.load(fh)
except Exception as exc:
    print(f"manifest ilegible: {exc}", file=sys.stderr)
    sys.exit(1)
required = ["candidate_id", "candidate_id_web", "version", "commit", "tree",
            "tree_state", "planned_tag", "artifacts", "binaries"]
missing = [k for k in required if k not in m]
if missing:
    print(f"manifest sin campos {missing}", file=sys.stderr)
    sys.exit(1)
roles = {a.get("role"): a for a in m["artifacts"]}
if "native-package" not in roles or "web-bundle" not in roles:
    print("manifest sin roles native-package/web-bundle", file=sys.stderr)
    sys.exit(1)
for key in ["candidate_id", "candidate_id_web", "version", "commit", "tree", "tree_state", "planned_tag"]:
    print(f"scalar\t{key}\t{m[key]}")
print(f"scalar\ttarget\t{roles['native-package'].get('target_real')}")
for a in m["artifacts"]:
    print(f"artifact\t{a['role']}\t{a['file']}\t{a['sha256']}\t{a['bytes']}\t{a.get('target_real')}")
for b in m["binaries"]:
    print(f"binary\t{b['name']}\t{b['sha256']}\t{b['bytes']}")
PY
)" || fail "CANDIDATE-MANIFEST.json invalido en $CANDIDATE_ABS"
scalar() { printf '%s\n' "$MANIFEST_TSV" | awk -F '\t' -v k="$1" '$1=="scalar" && $2==k {print $3; exit}'; }
CANDIDATE_ID="$(scalar candidate_id)"; CANDIDATE_ID_WEB="$(scalar candidate_id_web)"
VERSION="$(scalar version)"; COMMIT="$(scalar commit)"; TREE_HASH="$(scalar tree)"
TREE_STATE="$(scalar tree_state)"; PLANNED_TAG="$(scalar planned_tag)"; TARGET="$(scalar target)"
[ -n "$CANDIDATE_ID" ] && [ -n "$VERSION" ] && [ -n "$COMMIT" ] && [ -n "$TARGET" ] \
  || fail "manifiesto sin identidad completa (candidate/version/commit/target)"
NATIVE_FILE="$(printf '%s\n' "$MANIFEST_TSV" | awk -F '\t' '$1=="artifact" && $2=="native-package" {print $3; exit}')"
WEB_FILE="$(printf '%s\n' "$MANIFEST_TSV" | awk -F '\t' '$1=="artifact" && $2=="web-bundle" {print $3; exit}')"
[ -n "$NATIVE_FILE" ] && [ -n "$WEB_FILE" ] || fail "manifiesto sin artefactos native/web"
for entry in "$NATIVE_FILE" "$WEB_FILE"; do
  [ -f "$CANDIDATE_ABS/$entry" ] || fail "artefacto del manifiesto ausente: $CANDIDATE_ABS/$entry"
done
printf '%s\n' "$MANIFEST_TSV" | awk -F '\t' '$1=="artifact" {print $4"  "$3}' \
  | (cd "$CANDIDATE_ABS" && sha256sum -c -) >/dev/null \
  || fail "hashes del manifiesto no coinciden con los bytes del candidato"
echo "install-user: verified candidate=$CANDIDATE_ID version=$VERSION commit=$COMMIT target=$TARGET"

# --- user destinations (XDG defaults, explicit overrides) ---
DATA_HOME="${DATA_HOME_ARG:-${XDG_DATA_HOME:-$HOME/.local/share}}"
BIN_HOME="${BIN_HOME_ARG:-${XDG_BIN_HOME:-$HOME/.local/bin}}"
APPS_HOME="$DATA_HOME/applications"
APP_DIR="$DATA_HOME/bevy2d-editor"
VERSION_DIR="$APP_DIR/versions/$CANDIDATE_ID"
CURRENT_DIR="$APP_DIR/current"
RECEIPT="$APP_DIR/receipt.json"
BINS=(ai-proxy editor-code-mode editor-doctor-cli editor-mcp-server
      editor-playtest-cli editor-scene-cli editor-sdk-server play-scene)
[ -n "$APP_DIR" ] && [ "$APP_DIR" != "/" ] || fail "destino invalido '$APP_DIR'"
case "$CANDIDATE_ID" in */*|'') fail "candidate_id inseguro: $CANDIDATE_ID" ;; esac

# Pre-flight: never clobber a bin path that is not already our symlink.
mkdir -p "$APP_DIR/versions" "$BIN_HOME"
for name in "${BINS[@]}" bevy2d; do
  DEST="$BIN_HOME/$name"
  if [ -e "$DEST" ] || [ -L "$DEST" ]; then
    if [ -L "$DEST" ]; then
      DEST_TARGET="$(readlink -f "$DEST" 2>/dev/null || echo "")"
      case "$DEST_TARGET" in
        "$APP_DIR"/*) : ;;
        *) fail "se niega a sobrescribir $DEST (apunta a $DEST_TARGET, fuera de $APP_DIR); mueve ese fichero o usa --bin-dir" ;;
      esac
    else
      fail "se niega a sobrescribir $DEST (fichero ajeno); muevelo o usa --bin-dir"
    fi
  fi
done
PREVIOUS_CANDIDATE=""
if [ -f "$RECEIPT" ]; then
  PREVIOUS_CANDIDATE="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("candidate_id",""))' "$RECEIPT" 2>/dev/null || echo "")"
fi
if [ "$PREVIOUS_CANDIDATE" = "$CANDIDATE_ID" ]; then
  echo "install-user: candidate $CANDIDATE_ID ya instalado; reinstalacion idempotente (mismos enlaces, payload refrescado)"
elif [ -n "$PREVIOUS_CANDIDATE" ]; then
  echo "install-user: actualizando desde $PREVIOUS_CANDIDATE a $CANDIDATE_ID"
fi

# --- stage the full payload before touching the live install ---
STAGE="$(mktemp -d "$APP_DIR/.staging.XXXXXX")"
cleanup_stage() { rm -rf "$STAGE"; }
trap cleanup_stage EXIT
mkdir -p "$STAGE/version/native" "$STAGE/version/web" "$STAGE/version/launcher" "$STAGE/extract-native" "$STAGE/extract-web"
tar -xzf "$CANDIDATE_ABS/$NATIVE_FILE" -C "$STAGE/extract-native"
tar -xzf "$CANDIDATE_ABS/$WEB_FILE" -C "$STAGE/extract-web"
NATIVE_SRC="$(find "$STAGE/extract-native" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
WEB_SRC="$(find "$STAGE/extract-web" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
[ -n "$NATIVE_SRC" ] && [ -d "$NATIVE_SRC/bin" ] || fail "tarball nativo sin layout bin/: $NATIVE_FILE"
[ -n "$WEB_SRC" ] && [ -f "$WEB_SRC/index.html" ] || fail "tarball web sin index.html: $WEB_FILE"
cp -R "$NATIVE_SRC/." "$STAGE/version/native/"
cp -R "$WEB_SRC/." "$STAGE/version/web/"
for b in "${BINS[@]}"; do
  [ -x "$STAGE/version/native/bin/$b" ] || fail "payload nativo incompleto: falta bin/$b ejecutable"
  chmod +x "$STAGE/version/native/bin/$b"
done
cp "$SERVE_SRC" "$STAGE/version/serve-bundle.mjs"
cp "$LAUNCHER_SRC" "$STAGE/version/launcher/bevy2d"
chmod +x "$STAGE/version/launcher/bevy2d"
cp "$UNINSTALLER_SRC" "$APP_DIR/uninstall-user.sh"

# --- swap payload + current + links (previous install intact on failure above) ---
rm -rf "$VERSION_DIR"
mv "$STAGE/version" "$VERSION_DIR"
ln -sfn "versions/$CANDIDATE_ID" "$APP_DIR/current"
for b in "${BINS[@]}"; do
  ln -sfn "$VERSION_DIR/native/bin/$b" "$BIN_HOME/$b"
done
ln -sfn "$VERSION_DIR/launcher/bevy2d" "$BIN_HOME/bevy2d"
# Prune superseded version dirs (payload only; receipt is rewritten below).
for OLD_DIR in "$APP_DIR"/versions/*; do
  [ -d "$OLD_DIR" ] || continue
  [ "$OLD_DIR" = "$VERSION_DIR" ] && continue
  rm -rf "$OLD_DIR"
  echo "install-user: removed superseded payload $OLD_DIR"
done
rm -rf "$STAGE/extract-native" "$STAGE/extract-web"
trap - EXIT; rm -rf "$STAGE"

# --- desktop entry (thin launcher; optional) ---
DESKTOP_FILE=""
if [ "$NO_DESKTOP" -eq 0 ]; then
  mkdir -p "$APPS_HOME"
  DESKTOP_FILE="$APPS_HOME/bevy2d-editor.desktop"
  cat > "$DESKTOP_FILE" <<EOF
[Desktop Entry]
Type=Application
Name=Bevy 2D Editor
GenericName=Bevy 2D Editor (Studio local)
Comment=Editor 2D en el navegador — $VERSION ($CANDIDATE_ID)
Exec=$BIN_HOME/bevy2d open
Icon=applications-internet
Terminal=false
Categories=Development;IDE;
EOF
fi

# --- receipt: identity copied from the candidate manifest, never by hand ---
INSTALLED_AT_UTC="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
OWNER_USER="$(id -un 2>/dev/null || echo "${USER:-unknown}")"
OWNER_UID="$(id -u 2>/dev/null || echo 0)"
LINKS_JSON="$(python3 - "${BINS[@]}" bevy2d "$BIN_HOME" <<'PY'
import json, sys
names, bin_home = sys.argv[1:-1], sys.argv[-1]
links = {name: f"{bin_home}/{name}" for name in names}
print(json.dumps(links, sort_keys=True))
PY
)"
RECEIPT_TMP="$(mktemp "$APP_DIR/.receipt.XXXXXX")"
MANIFEST_TSV="$MANIFEST_TSV" python3 - "$RECEIPT_TMP" "$CANDIDATE_ID" "$CANDIDATE_ID_WEB" \
  "$VERSION" "$COMMIT" "$TREE_HASH" "$TREE_STATE" "$PLANNED_TAG" "$TARGET" \
  "$CANDIDATE_ABS" "$INSTALLED_AT_UTC" "$OWNER_USER" "$OWNER_UID" "$HOME" \
  "$APP_DIR" "$VERSION_DIR" "$BIN_HOME" "$CURRENT_DIR" "$WEB_FILE" "$VERSION_DIR/web" \
  "$DESKTOP_FILE" "$LINKS_JSON" <<'PY'
import json, os, sys
(out, candidate_id, candidate_id_web, version, commit, tree, tree_state,
 planned_tag, target, source_dir, installed_at, owner_user, owner_uid,
 home, app_dir, version_dir, bin_home, current_dir, web_file, web_root,
 desktop_file, links_json) = sys.argv[1:23]
artifacts, binaries = [], []
for line in os.environ["MANIFEST_TSV"].splitlines():
    parts = line.split("\t")
    if parts[0] == "artifact":
        artifacts.append({"role": parts[1], "file": parts[2], "sha256": parts[3],
                          "bytes": int(parts[4]), "target_real": parts[5]})
    elif parts[0] == "binary":
        binaries.append({"name": parts[1], "sha256": parts[2], "bytes": int(parts[3])})
links = json.loads(links_json)
files = [version_dir, current_dir, f"{app_dir}/uninstall-user.sh",
         f"{app_dir}/receipt.json"] + sorted(links.values())
if desktop_file:
    files.append(desktop_file)
receipt = {
    "product": "bevy2d-editor",
    "version": version,
    "commit": commit,
    "tree": tree,
    "tree_state": tree_state,
    "candidate_id": candidate_id,
    "candidate_id_web": candidate_id_web,
    "target": target,
    "planned_tag": planned_tag,
    "web_artifact": web_file,
    "artifacts": artifacts,
    "binaries": binaries,
    "owner": {"user": owner_user, "uid": int(owner_uid), "home": home},
    "installed_at_utc": installed_at,
    "source_candidate_dir": source_dir,
    "installer": "scripts/install-user.sh (TASK-526)",
    "paths": {
        "data_home": app_dir,
        "version_dir": version_dir,
        "current_link": current_dir,
        "bin_home": bin_home,
        "links": links,
        "web_root": web_root,
        "desktop_file": desktop_file or None,
    },
    "files": files,
}
with open(out, "w", encoding="utf-8") as fh:
    json.dump(receipt, fh, indent=2, sort_keys=True)
    fh.write("\n")
PY
mv "$RECEIPT_TMP" "$RECEIPT"
chmod 644 "$RECEIPT"

echo "install-user: installed version=$VERSION candidate=$CANDIDATE_ID commit=$COMMIT target=$TARGET"
echo "install-user: payload=$VERSION_DIR"
echo "install-user: receipt=$RECEIPT"
echo "install-user: bins linked in $BIN_HOME (editor-scene-cli, bevy2d, ...)"
case ":$PATH:" in
  *":$BIN_HOME:"*) ;;
  *)
    echo "install-user: NOTE $BIN_HOME no esta en tu PATH; para esta sesion: export PATH=\"$BIN_HOME:\$PATH\""
    echo "install-user: para siempre anade esa linea a tu ~/.bashrc o ~/.profile (el instalador nunca edita tu shell)"
    ;;
esac
echo "install-user: siguiente paso: bevy2d open   (o bevy2d version --json | bevy2d doctor)"
