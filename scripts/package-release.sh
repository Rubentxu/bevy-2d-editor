#!/usr/bin/env bash
# Package a release candidate into dist/candidates/<candidate-id>/ from
# already-built outputs.
#
# Builds nothing itself: pipelines/release/release.pipeline.kts builds once
# per revision (native release profile + web bundle via tools/wasm-build),
# then calls this script to stage, tar and checksum the exact bytes.
# This script publishes NOTHING, creates NO tags and touches NO remote
# configuration (read-only git queries only). After verification, the
# supervisor uploads the candidate tarballs + SHA256SUMS to a GitHub
# Release (see docs/distribution-plan.md, "Publicacion").
#
# Candidate identity (TASK-520 / DIST-01):
#   * SemVer source of truth is [workspace.package].version in Cargo.toml.
#     frontend/package.json must match it exactly; RELEASE_VERSION, when
#     set, must equal it too. There is
#     NO derivation from the newest git tag any more: bumping the release
#     version is a committed workspace change, never a packaging-time
#     invention. The planned tag is v<workspace version>; RELEASE_TAG,
#     when set, must equal it. Whether that tag already exists and points
#     at HEAD is recorded in the manifest (tag_points_at_head) and is a
#     promotion gate (DIST-06), not something packaging silently fixes.
#   * The tree must be clean (tracked AND untracked). The only escape is
#     an explicit RELEASE_ALLOW_DIRTY=1, which ships a dirty-declared
#     candidate: dirty.patch (git diff HEAD --binary) plus the untracked
#     file list are stored in the candidate dir and hashed in the
#     manifest, so the bytes always declare exactly which source they
#     came from (commit + patch).
#   * Native target resolution is strict: RELEASE_TARGET set means ONLY
#     $CARGO_TARGET_DIR/<triple>/release/ is consulted (never the host
#     build). Without RELEASE_TARGET, the host triple is the target and
#     the host release dir is used.
#   * Every candidate lands in its own isolated directory
#     dist/candidates/<version>-<commit12>-<native-triple>/ holding both
#     tarballs, a per-candidate SHA256SUMS (never an aggregate over older
#     candidates) and CANDIDATE-MANIFEST.json generated from the real
#     staged bytes (artifact roles, real targets, bytes, SHA-256,
#     per-binary hashes, commit/tree, lockfile hashes, toolchain).
#     Rebuilding into an existing candidate dir is refused
#     (RELEASE_FORCE_CANDIDATE=1 overrides explicitly). Staging happens
#     in a private mktemp dir, never in a shared dist/stage.
#   * The web bundle has its own identity, independent of the native
#     triple: bevy2d-editor-<version>-web.tar.gz (MIGRATION from the old
#     bevy2d-editor-<version>-web-<triple>.tar.gz name), BUILD-INFO
#     target=wasm32-unknown-unknown and a web-specific candidate_id in
#     the manifest. The native tarball name is unchanged:
#     bevy2d-editor-<version>-native-<triple>.tar.gz.
#   * Protocol identity (MCP protocolVersion) is independent of the
#     product SemVer: it is recorded in the manifest as extracted from
#     the tree, never derived from the version.
# Native binaries keep reporting their crate version via clap; crates
# inherit workspace version, so --version must equal the candidate
# version where the binary defines it (checked by the consumer smoke).
# TypeScript SDK retired (TASK-629 / RS-05): new manifests carry NO
# versions_checked.sdk and package no npm tarball. Historical candidates
# that do declare it stay readable: verify/promote require it to agree
# with the candidate version whenever it is present, and never require
# it for new candidates. Historical releases are never deleted.
set -euo pipefail
cd "$(dirname "$0")/.."

fail() { echo "package: ERROR $*" >&2; exit 1; }

# --- distribution components: single shared list (TASK-604) ---
# scripts/distribution-components.sh is the source of the native
# payload component list; install-user.sh and the installed launcher
# consume the same list (vendored into the payload at install time).
# Identical built-in fallback covers a loose copy of this script
# without its sibling file (parity proven by
# scripts/test-clean-install-consumer-604.sh).
DIST_COMPONENTS_SRC="$PWD/scripts/distribution-components.sh"
if [ -f "$DIST_COMPONENTS_SRC" ]; then
  # shellcheck disable=SC1090
  . "$DIST_COMPONENTS_SRC"
fi
if [ -z "${DIST_TOOLS+x}" ]; then
  DIST_TOOLS=(ai-proxy editor-code-mode editor-doctor-cli editor-mcp-server
              editor-playtest-cli editor-scene-cli editor-sdk-server play-scene
              editor-build-cli)
  DIST_TEMPLATE_BINS=(play-window)
  DIST_PAYLOAD_BINARIES=("${DIST_TOOLS[@]}" "${DIST_TEMPLATE_BINS[@]}")
  DIST_BUILD_CLI="editor-build-cli"
  DIST_TEMPLATE_NAME="play-window"
fi

command -v python3 >/dev/null || fail "python3 is required (manifest generation)"
command -v git >/dev/null || fail "git is required"
command -v sha256sum >/dev/null || fail "sha256sum is required"
command -v tar >/dev/null || fail "tar is required"

json_version() { python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("version", "") or "")' "$1" 2>/dev/null || echo ""; }

# --- version identity: workspace Cargo.toml is the only source ---
WORKSPACE_VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/p' Cargo.toml | sed -n 's/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
[ -n "$WORKSPACE_VERSION" ] || fail "cannot read [workspace.package].version from Cargo.toml"
FRONTEND_VERSION="$(json_version frontend/package.json)"
VERSION="$WORKSPACE_VERSION"
if [ -n "${RELEASE_VERSION:-}" ] && [ "${RELEASE_VERSION#v}" != "$VERSION" ]; then
  fail "RELEASE_VERSION=${RELEASE_VERSION} != workspace version $VERSION (Cargo.toml [workspace.package] is the SemVer source; bump it in a commit, not at packaging time)"
fi
MISMATCH=0
if [ "$FRONTEND_VERSION" != "$VERSION" ]; then
  echo "package: ERROR frontend/package.json version=${FRONTEND_VERSION:-<missing>} != workspace $VERSION" >&2; MISMATCH=1
fi
[ "$MISMATCH" -eq 0 ] || fail "version sources disagree; refusing to package a candidate with ambiguous identity"
PLANNED_TAG="v$VERSION"
if [ -n "${RELEASE_TAG:-}" ] && [ "$RELEASE_TAG" != "$PLANNED_TAG" ]; then
  fail "RELEASE_TAG=$RELEASE_TAG != planned tag $PLANNED_TAG for workspace version $VERSION"
fi

COMMIT="$(git rev-parse HEAD)"
COMMIT_SHORT="$(git rev-parse --short=12 HEAD)"
TREE_HASH="$(git rev-parse "HEAD^{tree}")"
TAG_EXISTS=false; TAG_COMMIT=""; TAG_POINTS_AT_HEAD=false
if TAG_COMMIT="$(git rev-parse -q --verify "refs/tags/$PLANNED_TAG^{commit}" 2>/dev/null)"; then
  TAG_EXISTS=true
  [ "$TAG_COMMIT" = "$COMMIT" ] && TAG_POINTS_AT_HEAD=true
fi

# --- tree cleanliness: tracked changes AND untracked files count ---
DIRTY_STATUS="$(git status --porcelain --untracked-files=all)"
if [ -n "$DIRTY_STATUS" ]; then
  if [ "${RELEASE_ALLOW_DIRTY:-}" != "1" ]; then
    echo "package: ERROR working tree is not clean (tracked changes or untracked files present)" >&2
    echo "package: refusing to label unknown bytes with commit $COMMIT. Commit/clean everything," >&2
    echo "package: or re-run with RELEASE_ALLOW_DIRTY=1 to ship a dirty-declared candidate (patch recorded)." >&2
    printf '%s\n' "$DIRTY_STATUS" | head -n 20 >&2
    exit 1
  fi
  TREE_STATE="dirty-declared"
else
  TREE_STATE="clean"
fi

# --- native target resolution (strict; no host fallback for cross) ---
HOST_TRIPLE="$(rustc -vV | sed -n 's/^host: //p')"
TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
if [ -n "${RELEASE_TARGET:-}" ]; then
  TRIPLE="$RELEASE_TARGET"
  CROSS_BUILD=1
else
  TRIPLE="$HOST_TRIPLE"
  CROSS_BUILD=0
fi
NATIVE_NAME="bevy2d-editor-$VERSION-native-$TRIPLE"
WEB_NAME="bevy2d-editor-$VERSION-web"
CANDIDATE_ID="$VERSION-$COMMIT_SHORT-$TRIPLE"
WEB_CANDIDATE_ID="$VERSION-$COMMIT_SHORT-web"
CANDIDATE_REL="dist/candidates/$CANDIDATE_ID"
# Native payload components from the shared list (TASK-604):
# 9 linked tools (incl. editor-build-cli) + the play-window player
# template. The template is copied as `player` into built games and
# supports campaign catalogs; it travels next to editor-build-cli so
# the installed launcher can resolve it as a sibling (see README).
BINS=("${DIST_PAYLOAD_BINARIES[@]}")
# Windows targets emit .exe binaries.
EXE=""; case "$TRIPLE" in *windows*) EXE=".exe";; esac
bin_src() { # $1=binary name -> path of the built output to package
  if [ "$CROSS_BUILD" -eq 1 ]; then
    echo "$TARGET_DIR/$TRIPLE/release/$1$EXE"
  elif [ -x "$TARGET_DIR/release/$1$EXE" ]; then
    echo "$TARGET_DIR/release/$1$EXE"
  elif [ -x "$TARGET_DIR/$TRIPLE/release/$1$EXE" ]; then
    echo "$TARGET_DIR/$TRIPLE/release/$1$EXE"
  elif [ -x "$TARGET_DIR/baseline/release/$1$EXE" ]; then
    # Baseline (glibc 2.39) build dir: the release pipeline builds
    # every bin of the shipped packages there (incl. editor-build-cli
    # and play-window, TASK-604) before copying its known list to
    # target/release; packaging must still find the new components.
    echo "$TARGET_DIR/baseline/release/$1$EXE"
  elif [ -x "$PWD/target/baseline/release/$1$EXE" ]; then
    echo "$PWD/target/baseline/release/$1$EXE"
  else
    echo "$TARGET_DIR/$TRIPLE/release/$1$EXE"
  fi
}

echo "package: version=$VERSION target=$TRIPLE commit=$COMMIT tree=$TREE_HASH tree_state=$TREE_STATE planned_tag=$PLANNED_TAG tag_points_at_head=$TAG_POINTS_AT_HEAD"
echo "package: candidate_id=$CANDIDATE_ID web_candidate_id=$WEB_CANDIDATE_ID"
echo "package: native=$NATIVE_NAME.tar.gz web=$WEB_NAME.tar.gz"

# --- fail loudly before staging anything when build outputs are missing ---
MISSING=0
for b in "${BINS[@]}"; do
  if [ ! -x "$(bin_src "$b")" ]; then
    echo "package: MISSING native binary $(bin_src "$b") (run the native-build stage for target $TRIPLE first; cross builds are never satisfied from the host dir)" >&2
    MISSING=1
  fi
done
if [ ! -f frontend/dist/index.html ]; then
  echo "package: MISSING frontend/dist/index.html (run the web-bundle stage first)" >&2
  MISSING=1
fi
for lf in Cargo.lock frontend/package-lock.json; do
  if [ ! -f "$lf" ]; then
    echo "package: MISSING lockfile $lf (candidate identity requires locked dependency hashes)" >&2
    MISSING=1
  fi
done
[ "$MISSING" -eq 0 ] || exit 1

if [ -e "$CANDIDATE_REL" ] && [ "${RELEASE_FORCE_CANDIDATE:-}" != "1" ]; then
  fail "candidate dir $CANDIDATE_REL already exists; refusing to overwrite verified bytes (use RELEASE_FORCE_CANDIDATE=1 only for a deliberate rebuild of the same identity)"
fi

# --- private staging (never a shared dist/stage) ---
STAGE="$(mktemp -d)"
cleanup_stage() { rm -rf "$STAGE"; }
trap cleanup_stage EXIT
mkdir -p "$STAGE/final" "$STAGE/pkg/$NATIVE_NAME/bin" "$STAGE/pkg/$WEB_NAME" "$STAGE/out"

if [ "$TREE_STATE" = "dirty-declared" ]; then
  git diff HEAD --binary > "$STAGE/final/dirty.patch"
  git ls-files --others --exclude-standard > "$STAGE/final/dirty-untracked.txt" || true
fi

RUSTC_VERSION="$(rustc --version)"
CARGO_VERSION="$(cargo --version)"
NODE_VERSION="$(node --version 2>/dev/null || echo none)"
WASM_PACK_VERSION="$(wasm-pack --version 2>/dev/null || echo none)"
BUILT_AT_UTC="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
CARGO_LOCK_SHA="$(sha256sum Cargo.lock | awk '{print $1}')"
CARGO_LOCK_BYTES="$(stat -c %s Cargo.lock)"
FE_LOCK_SHA="$(sha256sum frontend/package-lock.json | awk '{print $1}')"
FE_LOCK_BYTES="$(stat -c %s frontend/package-lock.json)"
MCP_PROTOCOL_VERSION=""
if [ -f crates/editor-application/src/bin/editor-code-mode.rs ]; then
  MCP_PROTOCOL_VERSION="$(grep -o '"protocolVersion": "[^"]*"' crates/editor-application/src/bin/editor-code-mode.rs | head -n 1 | sed 's/.*: "//; s/"$//' || true)"
fi

build_info() { # $1=product $2=target $3=candidate_id $4=extra line
  cat <<EOF
product=$1
version=$VERSION
commit=$COMMIT
tree=$TREE_HASH
tree_state=$TREE_STATE
target=$2
candidate_id=$3
planned_tag=$PLANNED_TAG
tag_points_at_head=$TAG_POINTS_AT_HEAD
built_at_utc=$BUILT_AT_UTC
rustc=$RUSTC_VERSION
cargo=$CARGO_VERSION
cargo_lock_sha256=$CARGO_LOCK_SHA
frontend_lock_sha256=$FE_LOCK_SHA
$4
EOF
}

# --- native package: release binaries + licenses + install README ---
for b in "${BINS[@]}"; do
  cp "$(bin_src "$b")" "$STAGE/pkg/$NATIVE_NAME/bin/$b$EXE"
  chmod +x "$STAGE/pkg/$NATIVE_NAME/bin/$b$EXE"
done
# Player-template gate (TASK-604 AC#1): the shipped play-window must
# be campaign-compatible — its --help advertises --campaign catalogs
# (TASK-583/598). Probed on the staged bytes; a template without
# campaign support fails packaging instead of shipping a declared
# compatible component that is not. Cross builds cannot execute the
# staged binary on this host: recorded as not-run-cross-build.
TEMPLATE_FILE="$DIST_TEMPLATE_NAME$EXE"
TEMPLATE_SHA="$(sha256sum "$STAGE/pkg/$NATIVE_NAME/bin/$TEMPLATE_FILE" | awk '{print $1}')"
TEMPLATE_BYTES="$(stat -c %s "$STAGE/pkg/$NATIVE_NAME/bin/$TEMPLATE_FILE")"
TEMPLATE_HELP="$(timeout 15 "$STAGE/pkg/$NATIVE_NAME/bin/$TEMPLATE_FILE" --help 2>/dev/null || true)"
if [ "$CROSS_BUILD" -eq 1 ]; then
  CAMPAIGN_PROBE="not-run-cross-build"
elif grep -q -- '--campaign' <<<"$TEMPLATE_HELP"; then
  CAMPAIGN_PROBE="pass"
else
  fail "staged player template bin/$TEMPLATE_FILE does not advertise --campaign (campaign-incompatible play-window); refusing to package it as the TASK-604 template component — rebuild play-window from a tree with campaign support (editor-bevy bin play-window, TASK-598)"
fi
echo "package: player_template=$TEMPLATE_FILE sha256=$TEMPLATE_SHA bytes=$TEMPLATE_BYTES campaign_probe=$CAMPAIGN_PROBE"
cp LICENSE-MIT LICENSE-APACHE "$STAGE/pkg/$NATIVE_NAME/"
build_info "$NATIVE_NAME" "$TRIPLE" "$CANDIDATE_ID" "contents=bin/{${BINS[*]}}" > "$STAGE/pkg/$NATIVE_NAME/BUILD-INFO.txt"
cat > "$STAGE/pkg/$NATIVE_NAME/README.md" <<'EOF'
# Bevy 2D Editor — native tools

Native command-line tools for Bevy 2D Editor (scene authoring, MCP/code-mode
agents, playtests, asset doctor and the optional AI proxy), built for
the platform recorded in BUILD-INFO.txt (see that file for the exact target and commit).

## Install

```sh
tar -xzf bevy2d-editor-<version>-native-<target>.tar.gz
export PATH="$PWD/bevy2d-editor-<version>-native-<target>/bin:$PATH"
editor-scene-cli --help
```

Verify integrity first: `sha256sum -c SHA256SUMS` next to the tarball
(the SHA256SUMS shipped in the same candidate directory).

## Binaries

| Binary | What it is |
| --- | --- |
| `editor-scene-cli` | Create/save/query editor scenes in a project dir (JSON envelopes, exit codes 0/2/3/4/5/6) |
| `editor-mcp-server` | MCP server over stdio for one `--project-dir` (agents: Claude/Codex/etc.) |
| `editor-sdk-server` | Persistent stdio NDJSON server (runtime sessions; protocol kept after the TypeScript SDK retirement, TASK-629) |
| `editor-code-mode` | Run one JS program against the MCP tools inside OpenSandbox (requires a provider URL) |
| `editor-playtest-cli` | Batch-verify/inspect replay recordings headlessly (`verify`/`inspect`/`render-window`/`propose-correction`) |
| `editor-doctor-cli` | Batch Asset/Motion Doctor over scene JSON (`check`/`correct`/`impact`) |
| `play-scene` | Play an editor scene JSON with scripted inputs; exit 0=WIN 1=LOSE 2=playing 3=error |
| `ai-proxy` | Local HTTP proxy holding your OpenAI key server-side (`POST /v1/propose`); needs `OPENAI_API_KEY` |
| `editor-build-cli` | Build playable Linux folders from a project + the precompiled `play-window` template (`plan`/`build`/`play`/`status`/`stop`/`cancel`/`export`/`verify`); compiles nothing per project |
| `play-window` | Precompiled player template (campaign-compatible, `--campaign` catalogs): `editor-build-cli` copies it as `player` into every built folder; also runnable directly for campaign catalogs |

Game builds without a checkout or Cargo (installed via
`install-user.sh`, whose `bevy2d` launcher delegates to the payload
`editor-build-cli`):

```sh
bevy2d plan   --project-dir <dir>
bevy2d build  --project-dir <dir> --out <game-folder>
bevy2d play   --project-dir <dir> --build-dir <game-folder>
bevy2d status --project-dir <dir>
bevy2d stop   --project-dir <dir>
bevy2d export --build-dir <game-folder> --out <game.tar.gz>
bevy2d verify --tar <game.tar.gz>
```

Player-template resolution precedence (explicit always wins):
`--template <path>` > `$BEVY2D_PLAYER_TEMPLATE` > the `play-window`
shipped next to the installed `editor-build-cli` in `bin/` >
`$CARGO_TARGET_DIR/release/play-window` > `./target/release/play-window`.
Calling `editor-build-cli` directly (without the launcher) uses the
same precedence minus the sibling step: `build` honors
`BEVY2D_PLAYER_TEMPLATE`, while `plan` only accepts an explicit
`--template` today (its executor never consults the environment),
so pass `--template bin/play-window` (the shipped sibling) for bare
direct `plan` invocations.

Notes:

- These binaries report the workspace version via `--version` where
  supported; the package version is the tarball name / BUILD-INFO.txt.
- `ai-proxy` binds loopback by default and refuses non-loopback binds unless
  `AI_PROXY_ALLOW_NON_LOOPBACK=1`. It never logs or returns your API key.
- `editor-code-mode` is fail-closed: without a reachable OpenSandbox
  provider (`--opensandbox-url` / `EDITOR_CODEMODE_OPENSANDBOX_URL`) nothing
  executes on the host.
- The TypeScript SDK package (`@bevy2d/editor-sdk`) was retired
  (TASK-629): there is no npm release and no compatibility alias.
  Author from Rust (`editor-application` services, see the source
  repo's `examples/rust-consumer`), `editor-scene-cli`, the MCP
  server, or the `editor-sdk-server` NDJSON protocol directly.
  Historical npm versions stay published; they are not deleted.

## License

MIT OR Apache-2.0 — see `LICENSE-MIT` and `LICENSE-APACHE` in this package.
EOF

# --- web package: static frontend bundle (React + Rust/WASM editor) ---
cp -R frontend/dist/. "$STAGE/pkg/$WEB_NAME/"
cp LICENSE-MIT LICENSE-APACHE "$STAGE/pkg/$WEB_NAME/"
build_info "$WEB_NAME" "wasm32-unknown-unknown" "$WEB_CANDIDATE_ID" "contents=static bundle (index.html + assets/, WASM editor core)" > "$STAGE/pkg/$WEB_NAME/BUILD-INFO.txt"
cat > "$STAGE/pkg/$WEB_NAME/README.md" <<'EOF'
# Bevy 2D Editor — web bundle

Browser-based Bevy 2D editor: React/TypeScript UI plus the Rust editor core
compiled to WebAssembly. Project data stays in your browser (OPFS); there is
no account and no phone-home. The optional AI features talk to a separate
`ai-proxy` binary (native package) that you run yourself.

## Run it (any static file server)

```sh
tar -xzf bevy2d-editor-<version>-web.tar.gz
cd bevy2d-editor-<version>-web
python3 -m http.server 8000
# open http://localhost:8000 in Chromium/Chrome
```

Verify integrity first: `sha256sum -c SHA256SUMS` next to the tarball
(the SHA256SUMS shipped in the same candidate directory).

Hosting notes:

- Serve `*.wasm` as `application/wasm` (the local check above does).
- Deep links need an SPA fallback to `index.html` on your host; `/` alone
  works without it.
- Requires a modern Chromium/Chrome-class browser (WebAssembly, OPFS).
- Sample projects ship in the source repo under `examples/`; loading them
  from this static bundle needs those files served next to the bundle
  (see the source repo README, "Quickstart").

## License

MIT OR Apache-2.0 — see `LICENSE-MIT` and `LICENSE-APACHE` in this package.
EOF

# --- tar the staged packages (deterministic order/owners) ---
tar --sort=name --owner=0 --group=0 --numeric-owner \
  -czf "$STAGE/out/$NATIVE_NAME.tar.gz" -C "$STAGE/pkg" "$NATIVE_NAME"
tar --sort=name --owner=0 --group=0 --numeric-owner \
  -czf "$STAGE/out/$WEB_NAME.tar.gz" -C "$STAGE/pkg" "$WEB_NAME"
cp "$STAGE/out/$NATIVE_NAME.tar.gz" "$STAGE/out/$WEB_NAME.tar.gz" "$STAGE/final/"
(cd "$STAGE/final" && sha256sum "$NATIVE_NAME.tar.gz" "$WEB_NAME.tar.gz" > SHA256SUMS)

# --- per-artifact / per-binary inventory for the manifest ---
ARTIFACTS_TSV="$STAGE/artifacts.tsv"; BINARIES_TSV="$STAGE/binaries.tsv"
: > "$ARTIFACTS_TSV"; : > "$BINARIES_TSV"
printf 'native-package\t%s\t%s\t%s\t%s\n' "$NATIVE_NAME.tar.gz" "$TRIPLE" \
  "$(stat -c %s "$STAGE/final/$NATIVE_NAME.tar.gz")" \
  "$(sha256sum "$STAGE/final/$NATIVE_NAME.tar.gz" | awk '{print $1}')" >> "$ARTIFACTS_TSV"
printf 'web-bundle\t%s\t%s\t%s\t%s\n' "$WEB_NAME.tar.gz" "wasm32-unknown-unknown" \
  "$(stat -c %s "$STAGE/final/$WEB_NAME.tar.gz")" \
  "$(sha256sum "$STAGE/final/$WEB_NAME.tar.gz" | awk '{print $1}')" >> "$ARTIFACTS_TSV"
for b in "${BINS[@]}"; do
  BIN_ROLE="tool"
  for t in "${DIST_TEMPLATE_BINS[@]}"; do
    [ "$b" = "$t" ] && BIN_ROLE="template"
  done
  # version: every payload crate inherits the workspace SemVer (see
  # header), so the candidate version IS the per-binary version.
  printf '%s\t%s\t%s\t%s\t%s\n' "$b$EXE" \
    "$(stat -c %s "$STAGE/pkg/$NATIVE_NAME/bin/$b$EXE")" \
    "$(sha256sum "$STAGE/pkg/$NATIVE_NAME/bin/$b$EXE" | awk '{print $1}')" \
    "$VERSION" "$BIN_ROLE" >> "$BINARIES_TSV"
done
DIRTY_PATCH_SHA=""; DIRTY_PATCH_BYTES=0; DIRTY_UNTRACKED_SHA=""; DIRTY_UNTRACKED_BYTES=0
if [ "$TREE_STATE" = "dirty-declared" ]; then
  DIRTY_PATCH_SHA="$(sha256sum "$STAGE/final/dirty.patch" | awk '{print $1}')"
  DIRTY_PATCH_BYTES="$(stat -c %s "$STAGE/final/dirty.patch")"
  DIRTY_UNTRACKED_SHA="$(sha256sum "$STAGE/final/dirty-untracked.txt" | awk '{print $1}')"
  DIRTY_UNTRACKED_BYTES="$(stat -c %s "$STAGE/final/dirty-untracked.txt")"
fi
export CANDIDATE_ID WEB_CANDIDATE_ID VERSION WORKSPACE_VERSION FRONTEND_VERSION
export PLANNED_TAG TAG_EXISTS TAG_COMMIT TAG_POINTS_AT_HEAD COMMIT TREE_HASH TREE_STATE
export BUILT_AT_UTC RUSTC_VERSION CARGO_VERSION HOST_TRIPLE NODE_VERSION WASM_PACK_VERSION
export CARGO_LOCK_SHA CARGO_LOCK_BYTES FE_LOCK_SHA FE_LOCK_BYTES MCP_PROTOCOL_VERSION
export DIRTY_PATCH_SHA DIRTY_PATCH_BYTES DIRTY_UNTRACKED_SHA DIRTY_UNTRACKED_BYTES
export TEMPLATE_FILE TEMPLATE_SHA TEMPLATE_BYTES CAMPAIGN_PROBE DIST_TEMPLATE_NAME
DIST_TOOLS_CSV="$(IFS=,; printf '%s' "${DIST_TOOLS[*]}")"
DIST_TEMPLATE_CSV="$(IFS=,; printf '%s' "${DIST_TEMPLATE_BINS[*]}")"
export DIST_TOOLS_CSV DIST_TEMPLATE_CSV
python3 - "$ARTIFACTS_TSV" "$BINARIES_TSV" <<'PY' > "$STAGE/final/CANDIDATE-MANIFEST.json"
import json, os, sys

def env(name, default=""):
    return os.environ.get(name, default)

def load_tsv(path, cols):
    rows = []
    with open(path, encoding="utf-8") as fh:
        for line in fh:
            line = line.rstrip("\n")
            if not line:
                continue
            parts = line.split("\t")
            rows.append(dict(zip(cols, parts)))
    return rows

artifacts = []
for row in load_tsv(sys.argv[1], ["role", "file", "target_real", "bytes", "sha256"]):
    row["bytes"] = int(row["bytes"])
    artifacts.append(row)
binaries = []
for row in load_tsv(sys.argv[2], ["name", "bytes", "sha256", "version", "role"]):
    row["bytes"] = int(row["bytes"])
    binaries.append(row)

dirty_patch = None
if env("TREE_STATE") == "dirty-declared":
    dirty_patch = {
        "file": "dirty.patch",
        "bytes": int(env("DIRTY_PATCH_BYTES", "0")),
        "sha256": env("DIRTY_PATCH_SHA"),
        "untracked_list": {
            "file": "dirty-untracked.txt",
            "bytes": int(env("DIRTY_UNTRACKED_BYTES", "0")),
            "sha256": env("DIRTY_UNTRACKED_SHA"),
        },
    }

manifest = {
    "candidate_id": env("CANDIDATE_ID"),
    "candidate_id_web": env("WEB_CANDIDATE_ID"),
    "version": env("VERSION"),
    "version_source": "Cargo.toml [workspace.package].version",
    "versions_checked": {
        "workspace": env("WORKSPACE_VERSION"),
        "frontend": env("FRONTEND_VERSION"),
        "release_version_env": env("RELEASE_VERSION") or None,
    },
    "typescript_sdk": {
        "status": "retired",
        "task": "TASK-629 (RS-05)",
        "note": "no versions_checked.sdk and no npm package for new candidates; historical candidates carrying versions_checked.sdk remain readable (verify/promote require agreement only when present); historical releases are never deleted",
    },
    "planned_tag": env("PLANNED_TAG"),
    "tag_exists": env("TAG_EXISTS") == "true",
    "tag_commit": env("TAG_COMMIT") or None,
    "tag_points_at_head": env("TAG_POINTS_AT_HEAD") == "true",
    "commit": env("COMMIT"),
    "tree": env("TREE_HASH"),
    "tree_state": env("TREE_STATE"),
    "dirty_patch": dirty_patch,
    "protocol_identity": {
        "mcp_protocol_version": env("MCP_PROTOCOL_VERSION") or None,
        "note": "protocol/schema identity is independent of the product SemVer and is never derived from it",
    },
    "toolchain": {
        "rustc": env("RUSTC_VERSION"),
        "cargo": env("CARGO_VERSION"),
        "rustc_host": env("HOST_TRIPLE"),
        "node": env("NODE_VERSION"),
        "wasm_pack": env("WASM_PACK_VERSION"),
    },
    "lockfiles": {
        "Cargo.lock": {"bytes": int(env("CARGO_LOCK_BYTES", "0")), "sha256": env("CARGO_LOCK_SHA")},
        "frontend/package-lock.json": {"bytes": int(env("FE_LOCK_BYTES", "0")), "sha256": env("FE_LOCK_SHA")},
    },
    "binaries": binaries,
    "distribution_components": {
        "source": "scripts/distribution-components.sh",
        "tools": [n for n in env("DIST_TOOLS_CSV").split(",") if n],
        "template_bins": [n for n in env("DIST_TEMPLATE_CSV").split(",") if n],
        "note": "single shared component list (TASK-604) consumed by package-release.sh, install-user.sh and the installed bevy2d launcher; binaries[] declares name/version/role/bytes/sha256 for every component",
    },
    "player_template": {
        "name": env("DIST_TEMPLATE_NAME"),
        "file": env("TEMPLATE_FILE"),
        "version": env("VERSION"),
        "sha256": env("TEMPLATE_SHA"),
        "bytes": int(env("TEMPLATE_BYTES", "0")),
        "role": "template",
        "campaign_compatible": True if env("CAMPAIGN_PROBE") == "pass" else (None if env("CAMPAIGN_PROBE") else False),
        "campaign_probe": env("CAMPAIGN_PROBE") or None,
        "note": "precompiled play-window copied as `player` into built games; ships next to editor-build-cli in bin/ and resolves there when no explicit --template/BEVY2D_PLAYER_TEMPLATE is given",
    },
    "artifacts": artifacts,
    "built_at_utc": env("BUILT_AT_UTC"),
}
json.dump(manifest, sys.stdout, indent=2, sort_keys=True)
sys.stdout.write("\n")
PY

# --- install the candidate atomically-ish into its exclusive dir ---
mkdir -p dist/candidates
if [ -e "$CANDIDATE_REL" ]; then
  if [ "${RELEASE_FORCE_CANDIDATE:-}" != "1" ]; then
    fail "candidate dir $CANDIDATE_REL appeared during staging; refusing to overwrite"
  fi
  rm -rf "$CANDIDATE_REL"
fi
mv "$STAGE/final" "$CANDIDATE_REL"
(cd "$CANDIDATE_REL" && sha256sum -c SHA256SUMS)

echo "package: candidate_dir=$CANDIDATE_REL"
echo "CANDIDATE_DIR=$CANDIDATE_REL"
echo "package: artifacts in $CANDIDATE_REL:"
ls -l "$CANDIDATE_REL"
echo "package: $CANDIDATE_REL/SHA256SUMS:"
cat "$CANDIDATE_REL/SHA256SUMS"

