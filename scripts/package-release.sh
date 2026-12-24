#!/usr/bin/env bash
# Package a release candidate into dist/ from already-built outputs.
#
# Builds nothing itself: pipelines/release/release.pipeline.kts builds once
# per revision (native release profile + web bundle via tools/wasm-build),
# then calls this script to stage, tar and checksum the exact bytes.
# This script publishes NOTHING. After verification, the supervisor uploads
# dist/*.tar.gz + dist/SHA256SUMS to a GitHub Release (see
# docs/distribution-plan.md, "Publicacion").
#
# Version: $RELEASE_VERSION (with or without leading v) wins; otherwise the
# next patch after the newest git tag (v0.110.11 -> 0.110.12). The tag is a
# package-name label only: this script never creates tags or manifests.
# Native binaries keep reporting their crate version (0.1.0) via clap; the
# release version of the bytes is recorded in BUILD-INFO.txt inside each
# package together with the source commit.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ -n "${RELEASE_VERSION:-}" ]; then
  VERSION="${RELEASE_VERSION#v}"
else
  LATEST="$(git tag --sort=-v:refname | head -n 1 | sed 's/^v//')"
  if [ -n "$LATEST" ]; then
    IFS=. read -r MAJ MIN PAT <<<"$LATEST"
    VERSION="$MAJ.$MIN.$((PAT + 1))"
  else
    VERSION="0.0.0"
  fi
fi
TRIPLE="${RELEASE_TARGET:-$(rustc -vV | sed -n 's/^host: //p')}"
COMMIT="$(git rev-parse HEAD)"
if git diff --quiet HEAD 2>/dev/null; then TREE="clean"; else TREE="tracked-dirty"; fi
TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
NATIVE_NAME="bevy2d-editor-$VERSION-native-$TRIPLE"
WEB_NAME="bevy2d-editor-$VERSION-web-$TRIPLE"
BINS=(ai-proxy editor-code-mode editor-doctor-cli editor-mcp-server
      editor-playtest-cli editor-scene-cli editor-sdk-server play-scene)
# Windows targets emit .exe binaries; --target builds land in a per-triple
# subdir. Resolve per binary so a host-native build (release/) keeps working
# unchanged and a cross build staged by hand (release/<triple>/) is found.
EXE=""; case "$TRIPLE" in *windows*) EXE=".exe";; esac
bin_src() { # $1=binary name -> path of the built output to package
  if [ -x "$TARGET_DIR/release/$1$EXE" ]; then echo "$TARGET_DIR/release/$1$EXE"
  elif [ -x "$TARGET_DIR/$TRIPLE/release/$1$EXE" ]; then echo "$TARGET_DIR/$TRIPLE/release/$1$EXE"
  else echo "$TARGET_DIR/release/$1$EXE"; fi
}

echo "package: version=$VERSION target=$TRIPLE commit=$COMMIT tree=$TREE"
echo "package: native=$NATIVE_NAME.tar.gz web=$WEB_NAME.tar.gz"

# --- fail loudly before staging anything when build outputs are missing ---
MISSING=0
for b in "${BINS[@]}"; do
  if [ ! -x "$(bin_src "$b")" ]; then
    echo "package: MISSING native binary $(bin_src "$b") (run the native-build stage first)" >&2
    MISSING=1
  fi
done
if [ ! -f frontend/dist/index.html ]; then
  echo "package: MISSING frontend/dist/index.html (run the web-bundle stage first)" >&2
  MISSING=1
fi
[ "$MISSING" -eq 0 ] || exit 1

STAGE="dist/stage"
rm -rf "$STAGE"
mkdir -p "$STAGE/$NATIVE_NAME/bin" "$STAGE/$WEB_NAME"

build_info() { # $1=product $2=extra line
  cat <<EOF
product=$1
version=$VERSION
commit=$COMMIT
tree=$TREE
target=$TRIPLE
built_at_utc=$(date -u +%Y-%m-%dT%H:%M:%SZ)
rustc=$(rustc --version)
$2
EOF
}

# --- native package: release binaries + licenses + install README ---
for b in "${BINS[@]}"; do
  cp "$(bin_src "$b")" "$STAGE/$NATIVE_NAME/bin/$b$EXE"
  chmod +x "$STAGE/$NATIVE_NAME/bin/$b$EXE"
done
cp LICENSE-MIT LICENSE-APACHE "$STAGE/$NATIVE_NAME/"
build_info "$NATIVE_NAME" "contents=bin/{${BINS[*]}}" > "$STAGE/$NATIVE_NAME/BUILD-INFO.txt"
cat > "$STAGE/$NATIVE_NAME/README.md" <<'EOF'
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

Verify integrity first: `sha256sum -c SHA256SUMS` next to the tarball.

## Binaries

| Binary | What it is |
| --- | --- |
| `editor-scene-cli` | Create/save/query editor scenes in a project dir (JSON envelopes, exit codes 0/2/3/4/5/6) |
| `editor-mcp-server` | MCP server over stdio for one `--project-dir` (agents: Claude/Codex/etc.) |
| `editor-sdk-server` | Persistent stdio server for the TypeScript SDK (NDJSON; runtime sessions) |
| `editor-code-mode` | Run one JS program against the MCP tools inside OpenSandbox (requires a provider URL) |
| `editor-playtest-cli` | Batch-verify/inspect replay recordings headlessly (`verify`/`inspect`/`render-window`/`propose-correction`) |
| `editor-doctor-cli` | Batch Asset/Motion Doctor over scene JSON (`check`/`correct`/`impact`) |
| `play-scene` | Play an editor scene JSON with scripted inputs; exit 0=WIN 1=LOSE 2=playing 3=error |
| `ai-proxy` | Local HTTP proxy holding your OpenAI key server-side (`POST /v1/propose`); needs `OPENAI_API_KEY` |

Notes:

- These binaries report their crate version (`0.1.0`) via `--version` where
  supported; the package version is the tarball name / BUILD-INFO.txt.
- `ai-proxy` binds loopback by default and refuses non-loopback binds unless
  `AI_PROXY_ALLOW_NON_LOOPBACK=1`. It never logs or returns your API key.
- `editor-code-mode` is fail-closed: without a reachable OpenSandbox
  provider (`--opensandbox-url` / `EDITOR_CODEMODE_OPENSANDBOX_URL`) nothing
  executes on the host.
- The TypeScript SDK (`frontend/src/sdk`, in the source repo) spawns
  `editor-scene-cli` / `editor-sdk-server` / `editor-mcp-server` from your
  PATH — no extra install needed.

## License

MIT OR Apache-2.0 — see `LICENSE-MIT` and `LICENSE-APACHE` in this package.
EOF

# --- web package: static frontend bundle (React + Rust/WASM editor) ---
cp -R frontend/dist/. "$STAGE/$WEB_NAME/"
cp LICENSE-MIT LICENSE-APACHE "$STAGE/$WEB_NAME/"
build_info "$WEB_NAME" "contents=static bundle (index.html + assets/, WASM editor core)" > "$STAGE/$WEB_NAME/BUILD-INFO.txt"
cat > "$STAGE/$WEB_NAME/README.md" <<'EOF'
# Bevy 2D Editor — web bundle

Browser-based Bevy 2D editor: React/TypeScript UI plus the Rust editor core
compiled to WebAssembly. Project data stays in your browser (OPFS); there is
no account and no phone-home. The optional AI features talk to a separate
`ai-proxy` binary (native package) that you run yourself.

## Run it (any static file server)

```sh
tar -xzf bevy2d-editor-<version>-web-<target>.tar.gz
cd bevy2d-editor-<version>-web-<target>
python3 -m http.server 8000
# open http://localhost:8000 in Chromium/Chrome
```

Verify integrity first: `sha256sum -c SHA256SUMS` next to the tarball.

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

# --- tar + aggregate checksums (integrity only; not a signature) ---
tar --sort=name --owner=0 --group=0 --numeric-owner \
  -czf "dist/$NATIVE_NAME.tar.gz" -C "$STAGE" "$NATIVE_NAME"
tar --sort=name --owner=0 --group=0 --numeric-owner \
  -czf "dist/$WEB_NAME.tar.gz" -C "$STAGE" "$WEB_NAME"
rm -rf "$STAGE"
(cd dist && sha256sum ./*.tar.gz > SHA256SUMS && sha256sum -c SHA256SUMS)

echo "package: artifacts in dist/:"
ls -l dist/
echo "package: dist/SHA256SUMS:"
cat dist/SHA256SUMS
