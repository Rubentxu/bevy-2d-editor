#!/usr/bin/env bash
# Build the eight native Linux tools on the declared minimum platform
# (TASK-521 / DIST-02): Ubuntu 24.04 LTS, glibc 2.39.
#
# Why: building on the host (glibc 2.44) linked libm's atan2f at
# GLIBC_2.43, so editor-scene-cli / editor-mcp-server / editor-sdk-server
# failed to even start on glibc 2.41 (release v0.110.13 evidence in
# /tmp/r14/evidencia/release-historica.txt). Compiling and linking inside
# an Ubuntu 24.04 container caps every GLIBC_* reference at 2.39: the
# linker resolves symbols against that sysroot, whatever objects cargo
# reuses. A binary that still exceeds the baseline fails the ABI gate
# (scripts/check-abi.sh) and invalidates the build — with the offending
# binary and symbol named.
#
# What is pinned:
#   * container image: ubuntu:24.04 by digest (docker/baseline-build/)
#   * Rust toolchain: the exact host toolchain below, mounted read-only
#     and verified by its full `rustc --version` string inside the
#     container (the compiler is identical to the host release build;
#     only the system libc/libm side is fixed by the image).
#   * cargo registry: the host cache, mounted read-only (build is
#     --offline --locked; a machine without the cache must prime it once
#     with a normal host build, or set CARGO_HOME to a primed cache).
#   * target dir: target/baseline (isolated from the host target/ so no
#     host-built object can leak host-glibc references into the link
#     inputs' fingerprints); on success the eight finished binaries are
#     copied to target/release/, where scripts/package-release.sh
#     (TASK-520, unchanged) stages them.
#
# The whole run is wrapped in `bld rust` when bld is available (repo
# resource policy for heavy builds); set BASELINE_NO_BLD=1 to skip.
# Engine: podman preferred (rootless --userns=keep-id keeps mount
# ownership sane on SELinux hosts); docker fallback with --user uid:gid.
set -euo pipefail
cd "$(dirname "$0")/.."

IMAGE="bevy2d-baseline-build:24.04"
DOCKERFILE_DIR="docker/baseline-build"
RUST_TOOLCHAIN="${BASELINE_RUST_TOOLCHAIN:-1.99.0-x86_64-unknown-linux-gnu}"
EXPECTED_RUSTC="rustc 1.99.0 (b940084d7 2026-09-28)"
BASELINE_GLIBC="2.39"
BINS=(ai-proxy editor-code-mode editor-doctor-cli editor-mcp-server
      editor-playtest-cli editor-scene-cli editor-sdk-server play-scene)
PKGS=(-p ai-proxy -p editor-application -p editor-bevy -p examples-bevy-harness)

fail() { echo "build-baseline: ERROR $*" >&2; exit 1; }

# --- wrap in bld once (heavy build policy) ---
if [ -z "${BASELINE_VIA_BLD:-}" ] && [ "${BASELINE_NO_BLD:-}" != "1" ] \
   && command -v bld >/dev/null 2>&1; then
  export BASELINE_VIA_BLD=1
  echo "build-baseline: re-running under bld (BASELINE_NO_BLD=1 to skip)"
  exec bld rust bash scripts/build-baseline.sh "$@"
fi

# --- container engine ---
if command -v podman >/dev/null 2>&1; then
  ENG=(podman); USERNS=(--userns=keep-id); Z=":z"; RO=":ro,z"
elif command -v docker >/dev/null 2>&1; then
  ENG=(docker); USERNS=(--user "$(id -u):$(id -g)"); Z=""; RO=":ro"
else
  fail "podman or docker is required for the baseline build (no container engine found)"
fi

# --- pinned host inputs ---
TOOLCHAIN_DIR="${RUSTUP_HOME:-$HOME/.rustup}/toolchains/$RUST_TOOLCHAIN"
[ -x "$TOOLCHAIN_DIR/bin/rustc" ] || fail "pinned toolchain not found at $TOOLCHAIN_DIR (install it with: rustup toolchain install $RUST_TOOLCHAIN)"
REGISTRY_HOST="${CARGO_HOME:-$HOME/.cargo}/registry"
[ -d "$REGISTRY_HOST/cache" ] && [ -d "$REGISTRY_HOST/src" ] || fail "cargo registry cache not found at $REGISTRY_HOST (prime it once with a normal host build: cargo build --release --locked ${PKGS[*]})"

mkdir -p target/baseline-cargohome

echo "build-baseline: engine=${ENG[0]} image=$IMAGE toolchain=$RUST_TOOLCHAIN expected='$EXPECTED_RUSTC'"
echo "build-baseline: platform=Ubuntu 24.04 LTS glibc $BASELINE_GLIBC jobs=${CARGO_BUILD_JOBS:-16}"

"${ENG[@]}" build -f "$DOCKERFILE_DIR/Dockerfile" -t "$IMAGE" "$DOCKERFILE_DIR"

"${ENG[@]}" run --rm "${USERNS[@]}" \
  -e HOME=/tmp/home \
  -e PATH=/rustup-toolchain/bin:/usr/local/bin:/usr/bin:/bin \
  -e CARGO_HOME=/cargo-home \
  -e CARGO_TARGET_DIR=/work/target/baseline \
  -e CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-16}" \
  -v "$PWD:/work$Z" \
  -v "$TOOLCHAIN_DIR:/rustup-toolchain$RO" \
  -v "$PWD/target/baseline-cargohome:/cargo-home$Z" \
  -v "$REGISTRY_HOST:/cargo-registry$RO" \
  "$IMAGE" bash -c '
    set -euo pipefail
    mkdir -p "$CARGO_HOME/registry" /tmp/home
    ln -sfn /cargo-registry/cache "$CARGO_HOME/registry/cache"
    ln -sfn /cargo-registry/src "$CARGO_HOME/registry/src"
    ln -sfn /cargo-registry/index "$CARGO_HOME/registry/index"
    echo "container: $(ldd --version | head -n 1)"
    actual="$(rustc --version)"
    echo "container: $actual"
    [ "$actual" = "'"$EXPECTED_RUSTC"'" ] || { echo "build-baseline: ERROR toolchain mismatch: got '\''$actual'\'' want '\''"$EXPECTED_RUSTC"'\''" >&2; exit 1; }
    ldd --version | head -n 1 | grep -q "2\.39" || { echo "build-baseline: ERROR container glibc is not 2.39" >&2; exit 1; }
    cd /work
    cargo build --release --locked --offline '"${PKGS[*]}"'
  '

# --- install finished binaries where package-release.sh stages them ---
mkdir -p target/release
for b in "${BINS[@]}"; do
  src="target/baseline/release/$b"
  [ -x "$src" ] || fail "baseline build did not produce $src"
  cp "$src" "target/release/$b"
  echo "build-baseline: installed target/release/$b ($(stat -c %s "target/release/$b") bytes)"
done

# --- ABI gate: a binary above the baseline invalidates the build ---
bash scripts/check-abi.sh target/baseline/release "$BASELINE_GLIBC"

echo "build-baseline: PASS 8 binaries built on Ubuntu 24.04 LTS baseline (glibc $BASELINE_GLIBC), ABI gate green"
