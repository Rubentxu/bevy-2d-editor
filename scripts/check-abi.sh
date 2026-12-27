#!/usr/bin/env bash
# ABI gate for the native Linux tools (TASK-521 / DIST-02).
#
# Usage: scripts/check-abi.sh <bin-dir> [glibc-max]
#   <bin-dir>   directory holding the eight shipped binaries
#   [glibc-max] highest GLIBC_* symbol version allowed (default: 2.39,
#               the glibc of Ubuntu 24.04 LTS, the declared minimum
#               supported Linux platform — see docs/distribution-plan.md
#               §2.4 "Plataforma minima Linux")
#
# Per binary this prints one literal line:
#   ABI <bin> elf=<class> glibc_max=<ver> baseline=<ver> OK|FAIL [symbol=<name>]
# and verifies ELF class (64-bit) and machine (x86-64). It exits non-zero
# naming every offending binary and symbol. The failure diagnosis tells
# the operator to rebuild on the baseline environment — it NEVER suggests
# modifying the system glibc (AC #4 of TASK-521).
set -u

BIN_DIR="${1:-}"
BASELINE="${2:-2.39}"
BINS=(ai-proxy editor-code-mode editor-doctor-cli editor-mcp-server
      editor-playtest-cli editor-scene-cli editor-sdk-server play-scene)

if [ -z "$BIN_DIR" ] || [ ! -d "$BIN_DIR" ]; then
  echo "check-abi: ERROR binary directory required: scripts/check-abi.sh <bin-dir> [glibc-max]" >&2
  exit 2
fi
command -v objdump >/dev/null || { echo "check-abi: objdump (binutils) is required" >&2; exit 2; }
command -v readelf >/dev/null || { echo "check-abi: readelf (binutils) is required" >&2; exit 2; }

FAIL=0
for b in "${BINS[@]}"; do
  path="$BIN_DIR/$b"
  if [ ! -x "$path" ]; then
    echo "ABI $b FAIL missing-or-not-executable path=$path"
    FAIL=1
    continue
  fi
  header="$(LC_ALL=C readelf -h "$path" 2>/dev/null)"
  elf_class="$(printf '%s\n' "$header" | sed -n 's/.*Class:[[:space:]]*//p' | tr -d '[:space:]')"
  machine="$(printf '%s\n' "$header" | sed -n 's/.*Machine:[[:space:]]*//p')"
  machine_lc="$(printf '%s' "$machine" | tr '[:upper:]' '[:lower:]')"
  case "$machine_lc" in
    *x86-64*) arch_ok=1 ;;
    *) arch_ok=0 ;;
  esac
  max="$(objdump -T "$path" 2>/dev/null | grep -oE 'GLIBC_[0-9]+(\.[0-9]+)*' \
         | sed 's/^GLIBC_//' | sort -Vu | tail -n 1)"
  [ -n "$max" ] || max="none"
  if [ "$elf_class" != "ELF64" ] || [ "$arch_ok" != "1" ]; then
    echo "ABI $b FAIL elf=$elf_class machine=$machine (expected ELF64 x86-64)"
    FAIL=1
    continue
  fi
  if [ "$max" = "none" ]; then
    echo "ABI $b elf=ELF64 glibc_max=none baseline=$BASELINE OK (no GLIBC version references)"
    continue
  fi
  highest="$(printf '%s\n%s\n' "$max" "$BASELINE" | sort -V | tail -n 1)"
  if [ "$highest" = "$max" ] && [ "$max" != "$BASELINE" ]; then
    symbol="$(objdump -T "$path" 2>/dev/null | grep "GLIBC_$max" | head -n 1 | awk '{print $NF}')"
    echo "ABI $b elf=ELF64 glibc_max=$max baseline=$BASELINE FAIL symbol=$symbol"
    echo "check-abi: ERROR $b requires GLIBC_$max (symbol $symbol) above the minimum supported platform Ubuntu 24.04 LTS / glibc $BASELINE." >&2
    echo "check-abi: rebuild on the pinned baseline environment: scripts/build-baseline.sh" >&2
    echo "check-abi: do NOT modify the system glibc; run on Ubuntu 24.04 LTS or a newer-glibc distribution/container instead." >&2
    FAIL=1
  else
    echo "ABI $b elf=ELF64 glibc_max=$max baseline=$BASELINE OK"
  fi
done

if [ "$FAIL" -ne 0 ]; then
  echo "check-abi: FAIL (bin-dir=$BIN_DIR baseline-glibc=$BASELINE)" >&2
  exit 1
fi
echo "check-abi: PASS all ${#BINS[@]} binaries within glibc $BASELINE (bin-dir=$BIN_DIR)"
