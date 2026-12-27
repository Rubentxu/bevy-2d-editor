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
#   3. Points `current` at it and links the tools declared in the
#      candidate manifest (scripts/distribution-components.sh:
#      TASK-526 tools + editor-build-cli + play-window template)
#      plus `bevy2d` into ${XDG_BIN_HOME:-~/.local/bin} (refuses to
#      clobber files that are not links into this app dir). A
#      candidate predating TASK-604 installs with its missing
#      components declared (receipt missing_components, doctor
#      distribution-components SKIP naming how to obtain them).
#   4. Writes receipt.json (version/digest/target/owner/paths from
#      the candidate manifest — never hand-written identity) and a
#      .desktop entry (skippable with --no-desktop).
# Starts no proxy and no MCP server. Reinstalling the same candidate
# is idempotent. Installing a DIFFERENT candidate is an explicit
# update (TASK-530): the previous generation (payload + its receipt
# in previous.json) is RETAINED until the new payload passes the
# doctor integrity gate (binaries-sha256 / agent-binary-version /
# current); on gate failure the previous generation is restored
# automatically. Only generations older than the retained previous
# are pruned, and only after the gate passes. `bevy2d rollback`
# (installed launcher) switches back to the retained generation.
# A promoted release dir (TASK-525: RELEASE-MANIFEST.json present)
# is verified against the candidate manifest + certification
# verdict BEFORE anything is touched; a binding mismatch rejects
# the update with the live install intact. Updates are always
# explicit (this command or `bevy2d update <dir>`): no background
# fetch, no network, no silent activation. The user project lives
# in browser OPFS (TASK-523) and is never touched here.
# The manual tar journey (TASK-313) keeps working unchanged.
set -euo pipefail

fail() { echo "install-user: ERROR $*" >&2; exit 1; }

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
SCRIPT_ABS="$SCRIPT_DIR/$(basename "$0")"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
# Distribution components: single shared list (TASK-604). Prefer the
# checkout copy; the installed copy ($APP_DIR/distribution-components.sh,
# vendored by the previous install) is the fallback for `bevy2d update`.
# Identical built-in fallback covers a loose installed copy predating
# TASK-604; scripts/test-clean-install-consumer-604.sh proves parity.
DIST_COMPONENTS_SRC=""
for _dist_cand in "$REPO_ROOT/scripts/distribution-components.sh" \
                  "$SCRIPT_DIR/distribution-components.sh" \
                  "$SCRIPT_DIR/current/distribution-components.sh"; do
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
# Source resolution: checkout layout first; installed-copy layout
# ($APP_DIR/install-user.sh, used by `bevy2d update`) falls back to
# the payload vendored beside it (previous generation's launcher /
# serve-bundle — documented: the installed-copy update lags the
# launcher by one generation, the checkout path does not).
LAUNCHER_SRC=""; UNINSTALLER_SRC=""; SERVE_SRC=""
if [ -f "$REPO_ROOT/scripts/bevy2d-launcher.sh" ] && [ -f "$REPO_ROOT/scripts/uninstall-user.sh" ] && [ -f "$REPO_ROOT/frontend/scripts/serve-bundle.mjs" ]; then
  LAUNCHER_SRC="$REPO_ROOT/scripts/bevy2d-launcher.sh"
  UNINSTALLER_SRC="$REPO_ROOT/scripts/uninstall-user.sh"
  SERVE_SRC="$REPO_ROOT/frontend/scripts/serve-bundle.mjs"
elif [ -f "$SCRIPT_DIR/current/launcher/bevy2d" ] && [ -f "$SCRIPT_DIR/uninstall-user.sh" ] && [ -f "$SCRIPT_DIR/current/serve-bundle.mjs" ]; then
  LAUNCHER_SRC="$SCRIPT_DIR/current/launcher/bevy2d"
  UNINSTALLER_SRC="$SCRIPT_DIR/uninstall-user.sh"
  SERVE_SRC="$SCRIPT_DIR/current/serve-bundle.mjs"
fi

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
  [ -n "$src" ] && [ -f "$src" ] || fail "falta fuente del instalador (checkout scripts/ o copia instalada en el app dir); ejecuta desde el checkout: scripts/install-user.sh <candidate-dir>"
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
    # version/role columns exist since TASK-604; older manifests get
    # the candidate version + tool role by default (receipt parity).
    print(f"binary\t{b['name']}\t{b['sha256']}\t{b['bytes']}\t{b.get('version') or m.get('version', '')}\t{b.get('role') or 'tool'}")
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

# --- promoted-release consumption (TASK-525/TASK-530) ---
# If the given dir is a promoted release (RELEASE-MANIFEST.json),
# its binding is verified BEFORE anything is touched: identity vs
# CANDIDATE-MANIFEST, every asset digest recomputed, certification
# verdict != FAIL. Signature status stays NOT_RUN (no signer policy
# in this repo, TASK-318/525): digests are integrity checks, not a
# signature, and the receipt records the release-manifest digest.
PROMOTED_CHANNEL=""; RELEASE_MANIFEST_SHA=""; CERT_RESULT=""
if [ -f "$CANDIDATE_ABS/RELEASE-MANIFEST.json" ]; then
  PROMOTED_TSV="$(python3 - "$CANDIDATE_ABS" <<'PY'
import hashlib, json, os, sys
cand = sys.argv[1]

def load(name):
    with open(os.path.join(cand, name), encoding="utf-8") as fh:
        return json.load(fh)

def sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest(), os.path.getsize(path)

try:
    rel = load("RELEASE-MANIFEST.json")
    man = load("CANDIDATE-MANIFEST.json")
except Exception as exc:
    print(f"promocion ilegible (RELEASE-MANIFEST/CANDIDATE-MANIFEST): {exc}", file=sys.stderr)
    sys.exit(1)
problems = []
if rel.get("kind") != "bevy2d-editor-promoted-release":
    problems.append(f"RELEASE-MANIFEST kind={rel.get('kind')!r} != bevy2d-editor-promoted-release")
for field in ["candidate_id", "version", "commit", "candidate_id_web"]:
    if rel.get(field) != man.get(field):
        problems.append(f"binding {field}: release={rel.get(field)!r} manifest={man.get(field)!r}")
channel = rel.get("channel")
if channel not in ("stable", "beta"):
    problems.append(f"channel={channel!r} no es stable|beta")
man_art = {a.get("file"): a for a in man.get("artifacts", [])}
for asset in rel.get("assets", []):
    fname = asset.get("file", "")
    path = os.path.join(cand, fname)
    if not os.path.isfile(path):
        problems.append(f"asset ausente: {fname}")
        continue
    digest, size = sha(path)
    if digest != asset.get("sha256") or size != asset.get("bytes"):
        problems.append(f"asset {fname} digest/bytes mismatch (release {asset.get('sha256')}/{asset.get('bytes')} actual {digest}/{size})")
    if fname in man_art and man_art[fname].get("sha256") != digest:
        problems.append(f"asset {fname} no coincide con el manifest del candidato")
cert = rel.get("certification") or {}
cert_result = cert.get("result_recomputed")
if cert_result == "FAIL":
    problems.append("certificacion promovida con result_recomputed=FAIL")
if problems:
    for p in problems:
        print(f"promocion rechazada: {p}", file=sys.stderr)
    sys.exit(1)
rel_sha, _ = sha(os.path.join(cand, "RELEASE-MANIFEST.json"))
print(f"channel\t{channel}")
print(f"release_manifest_sha256\t{rel_sha}")
print(f"cert_result\t{cert_result}")
PY
)" || fail "dir promovido (TASK-525) invalido en $CANDIDATE_ABS; actualizacion rechazada SIN tocar la instalacion actual"
  PROMOTED_CHANNEL="$(printf '%s\n' "$PROMOTED_TSV" | awk -F '\t' '$1=="channel" {print $2; exit}')"
  RELEASE_MANIFEST_SHA="$(printf '%s\n' "$PROMOTED_TSV" | awk -F '\t' '$1=="release_manifest_sha256" {print $2; exit}')"
  CERT_RESULT="$(printf '%s\n' "$PROMOTED_TSV" | awk -F '\t' '$1=="cert_result" {print $2; exit}')"
  echo "install-user: promoted release verified channel=$PROMOTED_CHANNEL release_manifest_sha256=$RELEASE_MANIFEST_SHA cert=$CERT_RESULT (firma NOT_RUN: digests de integridad, TASK-525)"
  [ "$CERT_RESULT" = "PASS" ] || echo "install-user: NOTE el canal promovido no certifica PASS completo (cert=$CERT_RESULT); actualizacion explicita a ese pin local"
fi

# --- user destinations (XDG defaults, explicit overrides) ---
DATA_HOME="${DATA_HOME_ARG:-${XDG_DATA_HOME:-$HOME/.local/share}}"
BIN_HOME="${BIN_HOME_ARG:-${XDG_BIN_HOME:-$HOME/.local/bin}}"
APPS_HOME="$DATA_HOME/applications"
APP_DIR="$DATA_HOME/bevy2d-editor"
VERSION_DIR="$APP_DIR/versions/$CANDIDATE_ID"
CURRENT_DIR="$APP_DIR/current"
RECEIPT="$APP_DIR/receipt.json"
PREVIOUS_RECEIPT="$APP_DIR/previous.json"
# Binaries declared by THIS candidate manifest (TASK-604): the
# receipt/links follow the manifest, not this installer's vintage, so
# a pre-TASK-604 candidate (no editor-build-cli/play-window) still
# installs — with the missing components declared precisely below and
# in the receipt instead of silently pretending to be complete.
BINS=()
while IFS= read -r _bin_name; do
  [ -n "$_bin_name" ] && BINS+=("$_bin_name")
done <<EOF2
$(printf '%s\n' "$MANIFEST_TSV" | awk -F '\t' '$1=="binary" {print $2}')
EOF2
MISSING_COMPONENTS=""
for _comp in "${DIST_PAYLOAD_BINARIES[@]}"; do
  _declared=0
  for _bin_name in "${BINS[@]}"; do
    [ "${_bin_name%.exe}" = "$_comp" ] && _declared=1
  done
  [ "$_declared" -eq 0 ] && MISSING_COMPONENTS="$MISSING_COMPONENTS $_comp"
done
MISSING_COMPONENTS="$(printf '%s' "$MISSING_COMPONENTS" | sed 's/^ //')"
if [ -n "$MISSING_COMPONENTS" ]; then
  echo "install-user: NOTE candidate sin componentes de distribucion:$MISSING_COMPONENTS (ausentes del manifiesto/payload); como obtenerlos: instala un candidato empaquetado con la lista unica scripts/distribution-components.sh (TASK-604: scripts/package-release.sh del productor de la release, o la descarga equivalente que los incluya junto a editor-build-cli); hasta entonces bevy2d doctor/version declararan el hueco y bevy2d plan/build fallaran nombrando el componente que falta"
fi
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

# --- ownership guards (TASK-530 AC#3): external manager = diagnose only ---
if [ -f "$RECEIPT" ]; then
  CURRENT_USER_GUARD="$(id -un 2>/dev/null || echo "${USER:-unknown}")"
  GUARD_OUT="$(python3 - "$RECEIPT" "$CURRENT_USER_GUARD" <<'PY'
import json, sys
try:
    with open(sys.argv[1], encoding="utf-8") as fh:
        r = json.load(fh)
except Exception as exc:
    print(f"receipt ilegible: {exc}")
    sys.exit(1)
manager = r.get("manager") or "bevy2d-installer"  # receipts TASK-526 sin campo: instalador propio
owner = (r.get("owner") or {}).get("user", "")
if manager != "bevy2d-installer":
    print(f"EXTERNAL_MANAGER manager={manager} owner={owner}")
elif owner != sys.argv[2]:
    print(f"OWNER_MISMATCH owner={owner} current={sys.argv[2]}")
else:
    print("OK")
PY
)" || fail "receipt corrupto en $RECEIPT; nada cambiado (diagnostica con bevy2d doctor)"
  case "$GUARD_OUT" in
    OK) : ;;
    EXTERNAL_MANAGER*) fail "${GUARD_OUT}: instalacion gestionada por un gestor externo; los comandos propios solo diagnostican (bevy2d doctor/version) y no cambian la instalacion — usa ese gestor para actualizar" ;;
    OWNER_MISMATCH*) fail "${GUARD_OUT}: el receipt es de otro usuario; reinstala con tu usuario (nada cambiado)" ;;
    *) fail "guard de propiedad inesperado: $GUARD_OUT (nada cambiado)" ;;
  esac
fi

# --- active-session guard (TASK-530): never switch under a running `bevy2d open` ---
ACTIVE_PIDS="$(APP_DIR_GUARD="$APP_DIR" python3 - <<'PY'
import os
needle = os.environ["APP_DIR_GUARD"] + "/current/serve-bundle.mjs"
hits = []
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
        hits.append(pid)
print(" ".join(sorted(hits, key=int)))
PY
)"
if [ -n "$ACTIVE_PIDS" ]; then
  fail "sesion activa: bevy2d open esta sirviendo desde $APP_DIR/current (pids $ACTIVE_PIDS); para el servidor (Ctrl+C en su terminal) y reejecuta la actualizacion — no se conmuta nada con la sesion viva"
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
  [ -x "$STAGE/version/native/bin/$b" ] || fail "payload nativo incompleto: falta bin/$b ejecutable (declarado en el manifiesto del candidato pero ausente del tarball $NATIVE_FILE); como obtenerlo: re-descarga/re-empaqueta el candidato completo con scripts/package-release.sh (lista scripts/distribution-components.sh) — nada conmutado"
  chmod +x "$STAGE/version/native/bin/$b"
done
cp "$SERVE_SRC" "$STAGE/version/serve-bundle.mjs"
cp "$LAUNCHER_SRC" "$STAGE/version/launcher/bevy2d"
chmod +x "$STAGE/version/launcher/bevy2d"
# Vendor the shared distribution-component list into the payload
# (TASK-604) so the installed launcher imports the exact list this
# install used; older payloads without it use the launcher fallback.
if [ -n "$DIST_COMPONENTS_SRC" ] && [ -f "$DIST_COMPONENTS_SRC" ]; then
  cp "$DIST_COMPONENTS_SRC" "$STAGE/version/distribution-components.sh"
fi
# Copy-if-different: when running the INSTALLED copy
# ($APP_DIR/install-user.sh via `bevy2d update`), the uninstaller
# and installer sources ARE the destinations (cp refuses same-file).
copy_if_different() { # $1=src $2=dst
  local src_real dst_real
  src_real="$(readlink -f "$1" 2>/dev/null || echo "$1")"
  dst_real="$(readlink -f "$2" 2>/dev/null || echo "$2")"
  [ "$src_real" = "$dst_real" ] && return 0
  cp "$1" "$2"
}
copy_if_different "$UNINSTALLER_SRC" "$APP_DIR/uninstall-user.sh" && chmod +x "$APP_DIR/uninstall-user.sh" || true
# Installed copy of this installer for `bevy2d update` (TASK-530).
copy_if_different "$SCRIPT_ABS" "$APP_DIR/install-user.sh" && chmod +x "$APP_DIR/install-user.sh" || true

# --- retain the previous generation BEFORE switching (TASK-530) ---
# Distinct-candidate switch: the outgoing receipt becomes
# previous.json and its payload dir is NOT pruned until the new
# payload passes the doctor gate below. Same-candidate reinstall
# leaves any retained previous generation untouched.
RETAINED_PREVIOUS=""
if [ -n "$PREVIOUS_CANDIDATE" ] && [ "$PREVIOUS_CANDIDATE" != "$CANDIDATE_ID" ] && [ -f "$RECEIPT" ]; then
  PREV_TMP="$(mktemp "$APP_DIR/.previous.XXXXXX")"
  cp "$RECEIPT" "$PREV_TMP" && mv "$PREV_TMP" "$PREVIOUS_RECEIPT" || fail "no se pudo conservar receipt anterior en $PREVIOUS_RECEIPT (nada conmutado)"
  RETAINED_PREVIOUS="$PREVIOUS_CANDIDATE"
  echo "install-user: version anterior conservada candidate=$RETAINED_PREVIOUS (payload intacto: bevy2d rollback)"
fi

# --- swap payload + current + links (previous install intact on failure above) ---
rm -rf "$VERSION_DIR"
mv "$STAGE/version" "$VERSION_DIR"
ln -sfn "versions/$CANDIDATE_ID" "$APP_DIR/current"
for b in "${BINS[@]}"; do
  ln -sfn "$VERSION_DIR/native/bin/$b" "$BIN_HOME/$b"
done
ln -sfn "$VERSION_DIR/launcher/bevy2d" "$BIN_HOME/bevy2d"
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
RECEIPT_PREVIOUS=""
if [ -n "$RETAINED_PREVIOUS" ]; then
  RECEIPT_PREVIOUS="$RETAINED_PREVIOUS"
elif [ -f "$PREVIOUS_RECEIPT" ]; then
  RECEIPT_PREVIOUS="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("candidate_id",""))' "$PREVIOUS_RECEIPT" 2>/dev/null || echo "")"
  [ "$RECEIPT_PREVIOUS" = "$CANDIDATE_ID" ] && RECEIPT_PREVIOUS=""
fi
RECEIPT_TMP="$(mktemp "$APP_DIR/.receipt.XXXXXX")"
MANIFEST_TSV="$MANIFEST_TSV" python3 - "$RECEIPT_TMP" "$CANDIDATE_ID" "$CANDIDATE_ID_WEB" \
  "$VERSION" "$COMMIT" "$TREE_HASH" "$TREE_STATE" "$PLANNED_TAG" "$TARGET" \
  "$CANDIDATE_ABS" "$INSTALLED_AT_UTC" "$OWNER_USER" "$OWNER_UID" "$HOME" \
  "$APP_DIR" "$VERSION_DIR" "$BIN_HOME" "$CURRENT_DIR" "$WEB_FILE" "$VERSION_DIR/web" \
  "$DESKTOP_FILE" "$LINKS_JSON" "$PROMOTED_CHANNEL" "$RELEASE_MANIFEST_SHA" "$RECEIPT_PREVIOUS" "$MISSING_COMPONENTS" <<'PY'
import json, os, sys
(out, candidate_id, candidate_id_web, version, commit, tree, tree_state,
 planned_tag, target, source_dir, installed_at, owner_user, owner_uid,
 home, app_dir, version_dir, bin_home, current_dir, web_file, web_root,
 desktop_file, links_json, channel, release_manifest_sha,
 previous_candidate_id, missing_components) = sys.argv[1:27]
artifacts, binaries = [], []
for line in os.environ["MANIFEST_TSV"].splitlines():
    parts = line.split("\t")
    if parts[0] == "artifact":
        artifacts.append({"role": parts[1], "file": parts[2], "sha256": parts[3],
                          "bytes": int(parts[4]), "target_real": parts[5]})
    elif parts[0] == "binary":
        entry = {"name": parts[1], "sha256": parts[2], "bytes": int(parts[3])}
        if len(parts) > 4 and parts[4]:
            entry["version"] = parts[4]
        if len(parts) > 5 and parts[5]:
            entry["role"] = parts[5]
        binaries.append(entry)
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
    "installer": "scripts/install-user.sh (TASK-526/530)",
    "manager": "bevy2d-installer",
    "channel": channel or None,
    "release_manifest": ({"file": "RELEASE-MANIFEST.json", "sha256": release_manifest_sha} if release_manifest_sha else None),
    "previous_candidate_id": previous_candidate_id or None,
    "missing_components": [c for c in missing_components.split() if c],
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

# --- doctor integrity gate (TASK-530): auto-rollback on failure ---
# Runs the NEW payload's `bevy2d doctor`. Rollback triggers only on
# install-integrity failures (current / binaries-present /
# binaries-sha256 / agent-binary-version): a missing `node` is an
# environment warning for `open`, not a payload defect (TASK-526
# installs without node), so it never rolls back. Likewise a
# distribution-components gap (TASK-604: a candidate predating
# editor-build-cli/play-window) is declared (doctor SKIP), not
# rolled back — the install is honest about the gap and doctor
# names how to close it.
DOCTOR_OUT="$(BEVY2D_APP_DIR="$APP_DIR" bash "$VERSION_DIR/launcher/bevy2d" doctor 2>&1)" || true
echo "install-user: doctor gate (payload nuevo $CANDIDATE_ID):"
printf '%s\n' "$DOCTOR_OUT" | sed 's/^/install-user:   /'
GATE_FAILS="$(printf '%s\n' "$DOCTOR_OUT" | grep -E '^DOCTOR (current|binaries-present|binaries-sha256|agent-binary-version) FAIL' || true)"
if ! grep -q '^DOCTOR result=' <<<"$DOCTOR_OUT"; then
  GATE_FAILS="${GATE_FAILS}doctor-no-result (doctor no produjo resultado)"
fi
restore_previous_generation() { # $1 = candidate id to restore from previous.json
  local prev_cid="$1" prev_dir="$APP_DIR/versions/$1"
  local rtmp; rtmp="$(mktemp "$APP_DIR/.receipt.XXXXXX")"
  cp "$PREVIOUS_RECEIPT" "$rtmp" && mv "$rtmp" "$RECEIPT" && chmod 644 "$RECEIPT"
  ln -sfn "versions/$prev_cid" "$APP_DIR/current"
  # Link exactly what the retained receipt declares (TASK-604): a
  # previous generation predating editor-build-cli/play-window must
  # not gain dangling links its payload never had.
  local prev_bins bname
  prev_bins="$(python3 -c 'import json,sys; print(" ".join(b.get("name","") for b in json.load(open(sys.argv[1])).get("binaries",[])))' "$PREVIOUS_RECEIPT" 2>/dev/null || echo "")"
  for bname in $prev_bins; do ln -sfn "$prev_dir/native/bin/$bname" "$BIN_HOME/$bname"; done
  ln -sfn "$prev_dir/launcher/bevy2d" "$BIN_HOME/bevy2d"
}
if [ -n "$GATE_FAILS" ]; then
  if [ -n "$RETAINED_PREVIOUS" ]; then
    echo "install-user: DOCTOR GATE FAIL en $CANDIDATE_ID:" >&2
    printf '%s\n' "$GATE_FAILS" >&2
    restore_previous_generation "$RETAINED_PREVIOUS"
    rm -f "$PREVIOUS_RECEIPT"
    rm -rf "$VERSION_DIR"
    rm -f "$APP_DIR/current" 2>/dev/null || true
    ln -sfn "versions/$RETAINED_PREVIOUS" "$APP_DIR/current"
    echo "install-user: ROLLBACK aplicado a candidate=$RETAINED_PREVIOUS (payload conservado intacto, sin reconstruir); el candidato rechazado $CANDIDATE_ID se retiro (sus bytes siguen en $CANDIDATE_ABS)" >&2
    echo "install-user: ERROR actualizacion rechazada por doctor gate; la instalacion anterior sigue activa" >&2
    exit 1
  elif [ -z "$PREVIOUS_CANDIDATE" ]; then
    echo "install-user: DOCTOR GATE FAIL en instalacion fresca $CANDIDATE_ID:" >&2
    printf '%s\n' "$GATE_FAILS" >&2
    for bname in "${BINS[@]}" bevy2d; do rm -f "$BIN_HOME/$bname"; done
    [ -n "$DESKTOP_FILE" ] && rm -f "$DESKTOP_FILE"
    rm -f "$APP_DIR/current" "$RECEIPT"
    rm -rf "$VERSION_DIR"
    rmdir "$APP_DIR/versions" 2>/dev/null || true
    echo "install-user: ERROR doctor gate fallo; instalaciones fresca retirada por completo (nada quedo instalado)" >&2
    exit 1
  else
    echo "install-user: DOCTOR GATE FAIL en reinstalacion del mismo candidate $CANDIDATE_ID:" >&2
    printf '%s\n' "$GATE_FAILS" >&2
    echo "install-user: ERROR los bytes son los verificados por hash; el fallo es de entorno/ejecucion — diagnostica con bevy2d doctor, reinstala el mismo candidato o desinstala (la instalacion queda como estaba)" >&2
    exit 1
  fi
fi
echo "install-user: doctor gate PASS candidate=$CANDIDATE_ID"
# Prune only generations older than the retained previous (payloads;
# the candidate dirs that produced them are never ours to delete).
KEEP_PREV_DIR=""
[ -n "$RECEIPT_PREVIOUS" ] && KEEP_PREV_DIR="$APP_DIR/versions/$RECEIPT_PREVIOUS"
for OLD_DIR in "$APP_DIR"/versions/*; do
  [ -d "$OLD_DIR" ] || continue
  [ "$OLD_DIR" = "$VERSION_DIR" ] && continue
  [ -n "$KEEP_PREV_DIR" ] && [ "$OLD_DIR" = "$KEEP_PREV_DIR" ] && continue
  rm -rf "$OLD_DIR"
  echo "install-user: removed superseded payload $OLD_DIR (anterior a la version retenida)"
done
if [ -n "$RECEIPT_PREVIOUS" ]; then
  echo "install-user: version anterior retenida candidate=$RECEIPT_PREVIOUS (vuelve con: bevy2d rollback)"
fi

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
