#!/usr/bin/env bash
# Consumer verification for a release candidate, from the candidate bytes.
#
# Usage: scripts/verify-release-candidate.sh <candidate-dir>
#   <candidate-dir> = dist/candidates/<candidate-id> as produced by
#   scripts/package-release.sh (contains CANDIDATE-MANIFEST.json).
#   There is deliberately NO glob/default selection (TASK-520/DIST-01):
#   pointing this script at a parent dir holding several candidates is
#   refused instead of silently picking the first tarball found. The
#   manifest is validated against the actual bytes before anything is
#   extracted or executed: artifact hashes/sizes, exact SHA256SUMS
#   content, no undeclared files, and BUILD-INFO inside each tarball
#   matching the manifest version/commit/candidate_id.
#
# Extracts exactly the tarballs declared in the manifest into a fresh
# temp dir OUTSIDE the repo, then runs the minimal honest smoke per
# product against the extracted bytes only:
#   - clap binaries: --help (and --version where the binary defines it)
#   - editor-scene-cli / play-scene / ai-proxy: one functional round-trip
#   - editor-mcp-server / editor-sdk-server: one stdio protocol exchange
#   - editor-doctor-cli / editor-playtest-cli: no-args usage contract (exit 2)
#   - editor-code-mode: --help/--version only (functional run needs an
#     OpenSandbox provider -> SKIP, declared NOT_RUN)
#   - web bundle: static server + HTTP 200 for /, the JS entry and the WASM
#
# TASK-629 (RS-05): manifests without versions_checked.sdk (new shape)
# verify identically; historical manifests carrying it are still read
# (the key must agree with the candidate version when present). The
# editor-sdk-server smoke below is the retained Rust NDJSON protocol,
# never TypeScript SDK evidence (AC#3: CLI/server/Rust-API evidence is
# reported under its own product name, never relabelled).
#
# Prints one `SMOKE <product> PASS|FAIL|SKIP <detail>` line per check and
# exits non-zero iff any FAIL. Scene/script fixtures for play-scene are
# copied from the repo examples/ (a consumer brings their own project
# files the same way); every binary executed is the extracted one.
set -u
DIST="${1:-}"
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PASS=0; FAIL=0; SKIP=0
report() { # $1=PASS|FAIL|SKIP $2=product $3=detail
  echo "SMOKE $2 $1 $3"
  case "$1" in PASS) PASS=$((PASS + 1));; FAIL) FAIL=$((FAIL + 1));; *) SKIP=$((SKIP + 1));; esac
}
free_port() { python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()'; }

command -v curl >/dev/null || { echo "verify: curl is required" >&2; exit 2; }
command -v python3 >/dev/null || { echo "verify: python3 is required" >&2; exit 2; }
if [ -z "$DIST" ] || [ ! -f "$DIST/CANDIDATE-MANIFEST.json" ]; then
  echo "verify: ERROR explicit candidate dir containing CANDIDATE-MANIFEST.json is required (no glob first-pick)" >&2
  echo "verify: usage: scripts/verify-release-candidate.sh dist/candidates/<candidate-id>" >&2
  if [ -d "${DIST:-dist/candidates}" ]; then
    echo "verify: candidates present under ${DIST:-dist/candidates}:" >&2
    ls -1 "${DIST:-dist/candidates}" >&2 2>/dev/null || true
  fi
  exit 2
fi

# --- identity validation: manifest vs the actual candidate bytes ---
if ! python3 - "$DIST" <<'PY'
import hashlib, json, os, sys, tarfile

cand = sys.argv[1]
fails = []

def check(name, ok, detail):
    print(f"IDENTITY {name} {'PASS' if ok else 'FAIL'} {detail}")
    if not ok:
        fails.append(name)

def sha256_and_bytes(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest(), os.path.getsize(path)

try:
    with open(os.path.join(cand, "CANDIDATE-MANIFEST.json"), encoding="utf-8") as fh:
        manifest = json.load(fh)
except Exception as exc:  # noqa: BLE001 - reported as identity failure below
    print(f"IDENTITY manifest-parse FAIL cannot parse CANDIDATE-MANIFEST.json: {exc}")
    sys.exit(1)

required = ["candidate_id", "candidate_id_web", "version", "commit", "tree",
            "tree_state", "planned_tag", "artifacts", "binaries", "lockfiles", "toolchain"]
missing = [k for k in required if k not in manifest]
check("manifest-fields", not missing, f"candidate={manifest.get('candidate_id')} missing={missing or 'none'}")

checked = manifest.get("versions_checked", {})
# TASK-629 (RS-05): new candidates declare NO versions_checked.sdk (the
# TypeScript SDK package is retired). Historical candidates that do
# declare it stay readable: when present it must still agree, but its
# absence is never a failure for new candidates.
sdk_checked = checked.get("sdk")
agree = all(v == manifest.get("version") for v in
            [checked.get("workspace"), checked.get("frontend")]) \
        and (sdk_checked is None or sdk_checked == manifest.get("version"))
check("version-sources-agree", agree,
      f"workspace={checked.get('workspace')} frontend={checked.get('frontend')} "
      f"sdk={sdk_checked if sdk_checked is not None else '<absent: new-shape TASK-629>'} "
      f"version={manifest.get('version')}")

artifacts = manifest.get("artifacts", [])
hash_ok, hash_detail = True, []
expected_files = {"CANDIDATE-MANIFEST.json", "SHA256SUMS"}
for art in artifacts:
    expected_files.add(art.get("file", ""))
    path = os.path.join(cand, art.get("file", ""))
    if not os.path.isfile(path):
        hash_ok = False
        hash_detail.append(f"{art.get('file')}:missing")
        continue
    digest, size = sha256_and_bytes(path)
    if digest != art.get("sha256") or size != art.get("bytes"):
        hash_ok = False
        hash_detail.append(f"{art.get('file')}:hash/bytes mismatch (manifest {art.get('sha256')}/{art.get('bytes')} actual {digest}/{size})")
check("artifacts-hash", hash_ok, "; ".join(hash_detail) if hash_detail else f"{len(artifacts)} artifacts match manifest bytes+sha256")

if manifest.get("tree_state") == "dirty-declared":
    dirty = manifest.get("dirty_patch") or {}
    expected_files.add(dirty.get("file", "dirty.patch"))
    untracked = dirty.get("untracked_list") or {}
    expected_files.add(untracked.get("file", "dirty-untracked.txt"))
    patch_path = os.path.join(cand, dirty.get("file", "dirty.patch"))
    if os.path.isfile(patch_path):
        digest, size = sha256_and_bytes(patch_path)
        check("dirty-patch-hash", digest == dirty.get("sha256") and size == dirty.get("bytes"),
              f"patch sha256={digest}")
    else:
        check("dirty-patch-hash", False, "dirty.patch declared but missing from candidate dir")
elif manifest.get("tree_state") == "clean":
    check("dirty-patch-hash", manifest.get("dirty_patch") is None, "tree_state=clean, no patch declared")
else:
    check("dirty-patch-hash", False, f"unknown tree_state={manifest.get('tree_state')}")

actual_files = set()
for root, _dirs, files in os.walk(cand):
    for name in files:
        actual_files.add(os.path.relpath(os.path.join(root, name), cand))
undeclared = sorted(actual_files - expected_files)
check("no-undeclared-files", not undeclared,
      f"undeclared={undeclared}" if undeclared else f"exactly {len(expected_files)} declared files present")

sums_path = os.path.join(cand, "SHA256SUMS")
sums_ok, sums_detail = True, ""
if not os.path.isfile(sums_path):
    sums_ok, sums_detail = False, "SHA256SUMS missing"
else:
    want = {a.get("sha256"): a.get("file") for a in artifacts}
    got = {}
    with open(sums_path, encoding="utf-8") as fh:
        for line in fh:
            parts = line.split()
            if len(parts) >= 2:
                got[parts[0]] = parts[-1].lstrip("./")
    sums_ok = got == want
    sums_detail = f"SHA256SUMS entries={len(got)} manifest artifacts={len(want)}"
check("sha256sums-exact", sums_ok, sums_detail)

info_ok, info_detail = True, []
role_candidate = {"native-package": manifest.get("candidate_id"),
                  "web-bundle": manifest.get("candidate_id_web")}
for art in artifacts:
    path = os.path.join(cand, art.get("file", ""))
    if not os.path.isfile(path):
        info_ok = False
        info_detail.append(f"{art.get('file')}:missing")
        continue
    try:
        with tarfile.open(path, "r:gz") as tf:
            member = next(m for m in tf.getmembers() if m.name.endswith("/BUILD-INFO.txt"))
            text = tf.extractfile(member).read().decode("utf-8")
    except Exception as exc:  # noqa: BLE001
        info_ok = False
        info_detail.append(f"{art.get('file')}:BUILD-INFO unreadable ({exc})")
        continue
    info = dict(line.split("=", 1) for line in text.strip().splitlines() if "=" in line)
    probs = []
    if info.get("version") != manifest.get("version"):
        probs.append(f"version={info.get('version')}")
    if info.get("commit") != manifest.get("commit"):
        probs.append(f"commit={info.get('commit')}")
    if info.get("candidate_id") != role_candidate.get(art.get("role")):
        probs.append(f"candidate_id={info.get('candidate_id')}")
    if probs:
        info_ok = False
        info_detail.append(f"{art.get('file')}:{','.join(probs)}")
check("build-info-match", info_ok,
      "; ".join(info_detail) if info_detail else "BUILD-INFO version/commit/candidate_id match manifest for every artifact")

sys.exit(1 if fails else 0)
PY
then
  echo "verify: IDENTITY validation FAILED for $DIST; refusing to extract or smoke undeclared bytes" >&2
  exit 2
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
echo "verify: clean consumer dir $WORK (removed on exit)"
NATIVE_DIR=""; WEB_DIR=""
while IFS=$'\t' read -r ROLE FILE; do
  [ -n "$ROLE" ] || continue
  tar -xzf "$DIST/$FILE" -C "$WORK" || { echo "verify: cannot extract $DIST/$FILE" >&2; exit 2; }
  ROOT="$(tar -tzf "$DIST/$FILE" | head -n 1 | cut -d/ -f1)"
  case "$ROLE" in
    native-package) NATIVE_DIR="$WORK/$ROOT";;
    web-bundle) WEB_DIR="$WORK/$ROOT";;
  esac
done < <(python3 -c 'import json,sys; m=json.load(open(sys.argv[1])); [print(a["role"]+"\t"+a["file"]) for a in m["artifacts"]]' "$DIST/CANDIDATE-MANIFEST.json")
[ -n "$NATIVE_DIR" ] || { echo "verify: native tarball content not found" >&2; exit 2; }
[ -n "$WEB_DIR" ] || { echo "verify: web tarball content not found" >&2; exit 2; }
BIN="$NATIVE_DIR/bin"
PROJ="$WORK/project"; mkdir -p "$PROJ"

# --- editor-scene-cli: help/version + create/get/capabilities round-trip ---
B="$BIN/editor-scene-cli"
if timeout 10 "$B" --help >/dev/null 2>&1 && timeout 10 "$B" --version >/dev/null 2>&1; then
  report PASS editor-scene-cli "--help/--version exit 0 ($(timeout 10 "$B" --version 2>/dev/null | head -n 1))"
else report FAIL editor-scene-cli "--help or --version failed"; fi
if timeout 10 "$B" create --project-dir "$PROJ" --path scenes/main.scene.json --scene-id main --name Main >"$WORK/scene-create.out" 2>"$WORK/scene-create.err" \
   && [ -f "$PROJ/scenes/main.scene.json" ] \
   && timeout 10 "$B" get --project-dir "$PROJ" --path scenes/main.scene.json >>"$WORK/scene-create.out" 2>>"$WORK/scene-create.err"; then
  report PASS editor-scene-cli "create+get round-trip in clean project dir"
else report FAIL editor-scene-cli "create/get failed (see scene-create.out/err)"; fi
if timeout 10 "$B" capabilities >"$WORK/caps.out" 2>/dev/null && grep -q 'capabilit' "$WORK/caps.out"; then
  report PASS editor-scene-cli "capabilities inventory JSON printed"
else report FAIL editor-scene-cli "capabilities failed"; fi

# --- editor-mcp-server: help/version + initialize over stdio ---
B="$BIN/editor-mcp-server"
if timeout 10 "$B" --help >/dev/null 2>&1 && timeout 10 "$B" --version >/dev/null 2>&1; then
  report PASS editor-mcp-server "--help/--version exit 0"
else report FAIL editor-mcp-server "--help or --version failed"; fi
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"release-smoke","version":"0"}}}' \
  | timeout 10 "$B" --project-dir "$PROJ" >"$WORK/mcp.out" 2>"$WORK/mcp.err"
if grep -q '"result"' "$WORK/mcp.out"; then
  report PASS editor-mcp-server "initialize answered with a result over stdio"
else report FAIL editor-mcp-server "no initialize result (mcp.out/mcp.err captured)"; fi

# --- editor-sdk-server: help/version + session.close lifecycle over stdio ---
B="$BIN/editor-sdk-server"
if timeout 10 "$B" --help >/dev/null 2>&1 && timeout 10 "$B" --version >/dev/null 2>&1; then
  report PASS editor-sdk-server "--help/--version exit 0"
else report FAIL editor-sdk-server "--help or --version failed"; fi
printf '%s\n' '{"id":1,"method":"session.close"}' | timeout 10 "$B" --project-dir "$PROJ" >"$WORK/sdk.out" 2>"$WORK/sdk.err"
ec=$?
if [ "$ec" -eq 0 ]; then report PASS editor-sdk-server "session.close/EOF lifecycle exit 0"
else report FAIL editor-sdk-server "session.close exit=$ec"; fi

# --- editor-code-mode: help/version; functional needs OpenSandbox ---
B="$BIN/editor-code-mode"
if timeout 10 "$B" --help >/dev/null 2>&1; then
  report PASS editor-code-mode "--help exit 0"
else report FAIL editor-code-mode "--help failed"; fi
timeout 10 "$B" --version >/dev/null 2>&1 \
  && report PASS editor-code-mode "--version exit 0" \
  || report FAIL editor-code-mode "--version failed"
report SKIP editor-code-mode "functional run NOT_RUN: needs a reachable OpenSandbox provider (fail-closed by design)"

# --- editor-doctor-cli / editor-playtest-cli: usage contract (no clap) ---
for spec in "editor-doctor-cli" "editor-playtest-cli"; do
  B="$BIN/$spec"
  timeout 10 "$B" >"$WORK/$spec.out" 2>"$WORK/$spec.err"; ec=$?
  if [ "$ec" -eq 2 ] && grep -q '"ok": *false' "$WORK/$spec.err"; then
    report PASS "$spec" "no-args usage error exit 2 with ok:false JSON"
  else report FAIL "$spec" "no-args exit=$ec (expected 2 + ok:false on stderr)"; fi
done

# --- play-scene: --help + scripted WIN on the committed example scene ---
B="$BIN/play-scene"
if timeout 10 "$B" --help >/dev/null 2>&1; then report PASS play-scene "--help exit 0"
else report FAIL play-scene "--help failed"; fi
mkdir -p "$WORK/play"
cp "$REPO_ROOT/examples/forest-adventure/scenes/level1.scene.json" "$WORK/play/scene.json"
cp "$REPO_ROOT/examples/forest-adventure/scripts/win.txt" "$WORK/play/win.txt"
(cd "$WORK/play" && timeout 60 "$B" --scene scene.json --script win.txt >"$WORK/play.out" 2>"$WORK/play.err"); ec=$?
if [ "$ec" -eq 0 ] && grep -q 'RESULT' "$WORK/play.out"; then
  report PASS play-scene "scripted win.txt playthrough exit 0 ($(grep 'RESULT' "$WORK/play.out" | head -n 1))"
else report FAIL play-scene "playthrough exit=$ec (play.out/play.err captured)"; fi

# --- ai-proxy: --help + loopback start + unauthenticated /v1/health ---
B="$BIN/ai-proxy"
if timeout 10 "$B" --help >/dev/null 2>&1; then report PASS ai-proxy "--help exit 0"
else report FAIL ai-proxy "--help failed"; fi
timeout 10 "$B" --version >"$WORK/proxy-version.out" 2>&1; ec=$?
echo "SMOKE ai-proxy INFO --version exit=$ec ($(head -n 1 "$WORK/proxy-version.out")) [no clap version attr in this crate; see distribution-plan]"
PORT="$(free_port)"
OPENAI_API_KEY=sk-release-smoke PORT="$PORT" BIND_ADDR=127.0.0.1 "$B" >"$WORK/proxy.log" 2>&1 &
PROXY_PID=$!
CODE="000"
for _ in $(seq 1 50); do
  CODE="$(curl -s -o /dev/null -w '%{http_code}' -m 2 "http://127.0.0.1:$PORT/v1/health" 2>/dev/null || echo 000)"
  [ "$CODE" = "200" ] && break
  sleep 0.2
done
kill "$PROXY_PID" 2>/dev/null; wait "$PROXY_PID" 2>/dev/null
if [ "$CODE" = "200" ]; then report PASS ai-proxy "loopback start + GET /v1/health 200 (dummy key, no provider call)"
else report FAIL ai-proxy "GET /v1/health code=$CODE (proxy.log captured)"; fi

# --- web bundle: static serve, index + JS entry + WASM all HTTP 200 ---
PORT="$(free_port)"
python3 -m http.server "$PORT" --directory "$WEB_DIR" --bind 127.0.0.1 >"$WORK/web.log" 2>&1 &
WEB_PID=$!
sleep 1
CODE_INDEX="$(curl -s -o "$WORK/index.html" -w '%{http_code}' -m 5 "http://127.0.0.1:$PORT/" 2>/dev/null || echo 000)"
JS_REL="$(grep -o 'src="[^"]*\.js"' "$WORK/index.html" 2>/dev/null | head -n 1 | sed 's/src="//; s/"$//')"
CODE_JS="$(curl -s -o /dev/null -w '%{http_code}' -m 5 "http://127.0.0.1:$PORT$JS_REL" 2>/dev/null || echo 000)"
WASM_REL="/$(cd "$WEB_DIR" && find . -name '*.wasm' | head -n 1 | sed 's|^\./||')"
read -r CODE_WASM CT_WASM <<EOF2
$(curl -s -o /dev/null -w '%{http_code} %{content_type}' -m 10 "http://127.0.0.1:$PORT$WASM_REL" 2>/dev/null || echo "000 none")
EOF2
kill "$WEB_PID" 2>/dev/null; wait "$WEB_PID" 2>/dev/null
if [ "$CODE_INDEX" = "200" ]; then report PASS web-bundle "GET / 200 ($(wc -c <"$WORK/index.html" | tr -d ' ') bytes index)"
else report FAIL web-bundle "GET / code=$CODE_INDEX"; fi
if [ -n "$JS_REL" ] && [ "$CODE_JS" = "200" ]; then report PASS web-bundle "JS entry $JS_REL 200"
else report FAIL web-bundle "JS entry '$JS_REL' code=$CODE_JS"; fi
if [ "$CODE_WASM" = "200" ]; then report PASS web-bundle "WASM $WASM_REL 200 content-type=$CT_WASM"
else report FAIL web-bundle "WASM $WASM_REL code=$CODE_WASM"; fi

echo "verify: PASS=$PASS FAIL=$FAIL SKIP=$SKIP"
[ "$FAIL" -eq 0 ]
