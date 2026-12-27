# Baseline build environment for the native Linux tools (TASK-521 / DIST-02).
#
# Ubuntu 24.04 LTS = glibc 2.39: the declared minimum supported Linux
# platform (docs/distribution-plan.md, "Plataforma minima Linux"). Building
# the release binaries against this sysroot caps every GLIBC_* symbol
# reference at 2.39, so the tools start on Ubuntu 24.04 LTS and newer
# glibc systems. The host toolchain (glibc 2.44) produced GLIBC_2.43
# references (atan2f from libm) that made three binaries fail to start on
# glibc 2.41 (historical release v0.110.13 evidence).
#
# The Rust toolchain is NOT installed in this image: scripts/build-baseline.sh
# mounts a pinned host toolchain (verified by exact `rustc --version`
# output inside the container) so the build uses the identical compiler
# as the host release build. Only the system (libc/libm/linker) side of
# the build is fixed by this image, pinned by digest for reproducibility.
FROM ubuntu:24.04@sha256:2cdbdced2e493da98397988c0b9d4da21e8d4e4294a9bda51ee17d2df95e246a

# System build dependencies of the native workspace on Ubuntu 24.04:
# - build-essential: gcc/g++/make/libc headers the linker resolves against
#   glibc 2.39 (this is what caps the ABI).
# - pkg-config + libasound2-dev: alsa-sys (bevy_audio/cpal) finds alsa.pc
#   here; .cargo/config.toml keeps the host alsa-shim path harmless.
# - libwayland-dev + libxkbcommon-dev + libudev-dev: wayland-sys /
#   winit / input crates of editor-bevy probe these with pkg-config at
#   build time (first baseline canary failed on wayland-client).
# - file + binutils: readelf/objdump used by scripts/check-abi.sh.
# - git + ca-certificates + curl: cargo registry access and repo queries.
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      build-essential \
      pkg-config \
      libasound2-dev \
      libwayland-dev \
      libxkbcommon-dev \
      libudev-dev \
      git \
      ca-certificates \
      curl \
      file \
      binutils \
 && rm -rf /var/lib/apt/lists/*
