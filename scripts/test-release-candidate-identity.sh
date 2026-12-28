#!/usr/bin/env bash
# Cheap candidate-identity test for scripts/package-release.sh and
# scripts/verify-release-candidate.sh (TASK-520 / DIST-01, AC #3).
#
# Builds a throwaway git repo in a mktemp dir with the REAL scripts and
# marker binaries (no Rust compile), then proves:
#   * two coexisting versions keep isolated candidate dirs, hashes intact
#   * two targets coexist; a cross target is never satisfied from the
#     host build dir, and its manifest declares the real target
#   * version-source discrepancies and RELEASE_VERSION mismatches fail
#   * a dirty tree fails by default and only ships dirty-declared with
#     its patch recorded and hashed
#   * rebuilding into an existing candidate dir is refused
#   * verify-release-candidate.sh rejects tampered, crossed and
#     undeclared-file candidates, and refuses glob/parent-dir selection
#     (no first-candidate pick), while identity lines PASS on an intact
#     candidate (consumer smoke on marker bins is expected to FAIL;
#     this test asserts the IDENTITY gate only)
#   * packaging creates no tags and touches no remotes
#
# Exit 0 iff every identity assertion passes.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
REPO="$WORK/repo"
HOST_TRIPLE="$(rustc -vV | sed -n 's/^host: //p')"
PASS=0; FAIL=0
ok()  { echo "TEST PASS $1"; PASS=$((PASS + 1)); }
bad() { echo "TEST FAIL $1 $2"; FAIL=$((FAIL + 1)); }
assert_contains() { # $1=name $2=file $3=needle
  if grep -qF -- "$3" "$2" 2>/dev/null; then ok "$1"; else bad "$1" "expected '$3' in $2"; fi
}
assert_not_contains() { # $1=name $2=file $3=needle
  if grep -qF -- "$3" "$2" 2>/dev/null; then bad "$1" "unexpected '$3' in $2"; else ok "$1"; fi
}

mkdir -p "$REPO/scripts" "$REPO/frontend/dist/assets" \
         "$REPO/target/release"
cp "$ROOT/scripts/package-release.sh" "$ROOT/scripts/verify-release-candidate.sh" "$REPO/scripts/"
chmod +x "$REPO/scripts/"*.sh

cat > "$REPO/Cargo.toml" <<'EOF'
[workspace]
members = []
resolver = "2"

[workspace.package]
version = "0.1.0"
EOF
# TASK-629 (RS-05): no frontend/src/sdk/package.json fixture any more —
# the TypeScript SDK package is retired; new manifests carry no
# versions_checked.sdk (historical reading is covered in S8 below).
printf '{"name": "bevy-2d-editor-spike", "private": true, "version": "0.1.0"}\n' > "$REPO/frontend/package.json"
printf '{"lockfileVersion": 3}\n' > "$REPO/frontend/package-lock.json"
printf 'fake cargo lock\n' > "$REPO/Cargo.lock"
printf 'MIT\n' > "$REPO/LICENSE-MIT"
printf 'Apache\n' > "$REPO/LICENSE-APACHE"
printf '<html>fake</html>\n' > "$REPO/frontend/dist/index.html"
printf 'fake-wasm' > "$REPO/frontend/dist/assets/fake.wasm"
printf 'tracked\n' > "$REPO/tracked.txt"
printf 'dist/\ntarget/\n' > "$REPO/.gitignore"

make_bins() { # $1=release dir
  mkdir -p "$1"
  for b in ai-proxy editor-code-mode editor-doctor-cli editor-mcp-server \
           editor-playtest-cli editor-scene-cli editor-sdk-server play-scene \
           editor-build-cli play-window; do
    if [ "$b" = "play-window" ]; then
      # Host builds probe the staged template for --campaign (TASK-604).
      cat > "$1/$b" <<'EOS'
#!/bin/sh
if [ "${1:-}" = "--help" ]; then echo "play-window help --campaign <catalog>"; exit 0; fi
echo marker-play-window "$@"
exit 0
EOS
    elif [ "$b" = "ai-proxy" ]; then
      cat > "$1/$b" <<'EOS'
#!/bin/sh
if [ "${1:-}" = "--help" ]; then echo "ai-proxy help"; exit 0; fi
exec python3 -m http.server "${PORT:-8000}" --bind 127.0.0.1 >/dev/null 2>&1
EOS
    else
      printf '#!/bin/sh\necho marker-%s "$@"\nexit 0\n' "$b" > "$1/$b"
    fi
    chmod +x "$1/$b"
  done
}
make_bins "$REPO/target/release"

cd "$REPO" || exit 1
git init -q -b main 2>/dev/null || { git init -q && git checkout -q -b main; }
git config user.email "identity-test@example.invalid"
git config user.name "Identity Test"
git add -A
git commit -qm "chore(fixture): v0.1.0"
git tag v0.1.0
TAGS_BEFORE="$(git tag -l)"
REMOTES_BEFORE="$(git remote -v)"

mfield() { # $1=manifest $2=dotted/key path (digits = list index)
  python3 - "$1" "$2" <<'PY'
import json, sys
m = json.load(open(sys.argv[1], encoding="utf-8"))
for part in sys.argv[2].split("."):
    m = m[int(part)] if part.isdigit() else m[part]
print(m)
PY
}
pkg() { # runs package-release.sh in sandbox; echoes exit code; log at $WORK/pkg.log
  local ec=0
  (cd "$REPO" && "$@" bash scripts/package-release.sh >"$WORK/pkg.log" 2>&1) || ec=$?
  echo "$ec"
}
set_version() { # $1=new version across the two remaining sources
  sed -i "s/^version = \".*\"/version = \"$1\"/" "$REPO/Cargo.toml"
  sed -i "s/\"version\": \"[^\"]*\"/\"version\": \"$1\"/" \
    "$REPO/frontend/package.json"
}
cand_dir() { echo "dist/candidates/$1-$(git -C "$REPO" rev-parse --short=12 HEAD)-$2"; }

# --- S1: v0.1.0 host candidate, clean tree ---
C1="$(cand_dir 0.1.0 "$HOST_TRIPLE")"
ec="$(pkg env)"
[ "$ec" = "0" ] && ok "s1-build-v0.1.0" || bad "s1-build-v0.1.0" "exit=$ec $(cat "$WORK/pkg.log")"
[ -f "$REPO/$C1/CANDIDATE-MANIFEST.json" ] && ok "s1-manifest-exists" || bad "s1-manifest-exists" "$C1 missing"
if [ -f "$REPO/$C1/CANDIDATE-MANIFEST.json" ]; then
  [ "$(mfield "$REPO/$C1/CANDIDATE-MANIFEST.json" version)" = "0.1.0" ] && ok "s1-manifest-version" || bad "s1-manifest-version" ""
  [ "$(mfield "$REPO/$C1/CANDIDATE-MANIFEST.json" tree_state)" = "clean" ] && ok "s1-tree-clean" || bad "s1-tree-clean" ""
  [ "$(mfield "$REPO/$C1/CANDIDATE-MANIFEST.json" artifacts.0.target_real)" = "$HOST_TRIPLE" ] && ok "s1-native-target-real" || bad "s1-native-target-real" ""
  [ "$(mfield "$REPO/$C1/CANDIDATE-MANIFEST.json" artifacts.1.target_real)" = "wasm32-unknown-unknown" ] && ok "s1-web-target-independent" || bad "s1-web-target-independent" ""
  [ "$(wc -l < "$REPO/$C1/SHA256SUMS" | tr -d ' ')" = "2" ] && ok "s1-sha256sums-per-candidate" || bad "s1-sha256sums-per-candidate" ""
  # TASK-629: new-shape manifest declares no versions_checked.sdk.
  [ -z "$(mfield "$REPO/$C1/CANDIDATE-MANIFEST.json" versions_checked.sdk 2>/dev/null)" ] && ok "s1-no-sdk-version-key" || bad "s1-no-sdk-version-key" "versions_checked.sdk present in new manifest"
  [ "$(mfield "$REPO/$C1/CANDIDATE-MANIFEST.json" typescript_sdk.status)" = "retired" ] && ok "s1-typescript-sdk-retired" || bad "s1-typescript-sdk-retired" ""
fi
C1_NATIVE_SHA_BEFORE="$(cd "$REPO/$C1" && sha256sum bevy2d-editor-0.1.0-native-"$HOST_TRIPLE".tar.gz | awk '{print $1}')"

# --- S2: bump to 0.2.0; both candidates coexist, first untouched ---
set_version 0.2.0
git add -A && git commit -qm "chore(fixture): v0.2.0"
C2="$(cand_dir 0.2.0 "$HOST_TRIPLE")"
ec="$(pkg env)"
[ "$ec" = "0" ] && ok "s2-build-v0.2.0" || bad "s2-build-v0.2.0" "exit=$ec $(cat "$WORK/pkg.log")"
C1_NATIVE_SHA_AFTER="$(cd "$REPO/$C1" 2>/dev/null && sha256sum bevy2d-editor-0.1.0-native-"$HOST_TRIPLE".tar.gz | awk '{print $1}')"
[ -n "$C1_NATIVE_SHA_BEFORE" ] && [ "$C1_NATIVE_SHA_BEFORE" = "$C1_NATIVE_SHA_AFTER" ] && ok "s2-first-candidate-untouched" || bad "s2-first-candidate-untouched" ""
[ "$(mfield "$REPO/$C2/CANDIDATE-MANIFEST.json" version)" = "0.2.0" ] && ok "s2-second-version-manifest" || bad "s2-second-version-manifest" ""

# --- S3: dirty tree refused by default; declared with patch on opt-in ---
echo "dirty change" >> "$REPO/tracked.txt"
ec="$(pkg env)"
[ "$ec" != "0" ] && ok "s3-dirty-refused" || bad "s3-dirty-refused" "exit=0"
assert_contains "s3-dirty-diagnostic" "$WORK/pkg.log" "not clean"
make_bins "$REPO/target/x86_64-unknown-linux-musl/release"
ec="$(pkg env RELEASE_ALLOW_DIRTY=1 RELEASE_TARGET=x86_64-unknown-linux-musl)"
[ "$ec" = "0" ] && ok "s3-dirty-declared-builds" || bad "s3-dirty-declared-builds" "exit=$ec $(cat "$WORK/pkg.log")"
C3="dist/candidates/0.2.0-$(git -C "$REPO" rev-parse --short=12 HEAD)-x86_64-unknown-linux-musl"
[ "$(mfield "$REPO/$C3/CANDIDATE-MANIFEST.json" tree_state)" = "dirty-declared" ] && ok "s3-manifest-dirty-declared" || bad "s3-manifest-dirty-declared" ""
PATCH_SHA="$(sha256sum "$REPO/$C3/dirty.patch" 2>/dev/null | awk '{print $1}')"
[ -n "$PATCH_SHA" ] && [ "$(mfield "$REPO/$C3/CANDIDATE-MANIFEST.json" dirty_patch.sha256)" = "$PATCH_SHA" ] && ok "s3-patch-hash-in-manifest" || bad "s3-patch-hash-in-manifest" ""
[ "$(mfield "$REPO/$C3/CANDIDATE-MANIFEST.json" artifacts.0.target_real)" = "x86_64-unknown-linux-musl" ] && ok "s3-musl-target-real" || bad "s3-musl-target-real" ""
git checkout -q -- tracked.txt

# --- S4: cross target never satisfied from the host dir ---
ec="$(pkg env RELEASE_TARGET=aarch64-unknown-linux-gnu)"
[ "$ec" != "0" ] && ok "s4-cross-without-bins-refused" || bad "s4-cross-without-bins-refused" "host bins satisfied a cross target!"
assert_contains "s4-cross-diagnostic" "$WORK/pkg.log" "aarch64-unknown-linux-gnu/release"
make_bins "$REPO/target/aarch64-unknown-linux-gnu/release"
ec="$(pkg env RELEASE_TARGET=aarch64-unknown-linux-gnu)"
[ "$ec" = "0" ] && ok "s4-cross-builds" || bad "s4-cross-builds" "exit=$ec $(cat "$WORK/pkg.log")"
C4="dist/candidates/0.2.0-$(git -C "$REPO" rev-parse --short=12 HEAD)-aarch64-unknown-linux-gnu"
[ "$(mfield "$REPO/$C4/CANDIDATE-MANIFEST.json" artifacts.0.target_real)" = "aarch64-unknown-linux-gnu" ] && ok "s4-manifest-target-real" || bad "s4-manifest-target-real" ""

# --- S5: version-source discrepancy refused ---
sed -i 's/"version": "0.2.0"/"version": "0.3.0"/' "$REPO/frontend/package.json"
git add -A && git commit -qm "chore(fixture): frontend skew"
ec="$(pkg env)"
[ "$ec" != "0" ] && ok "s5-version-skew-refused" || bad "s5-version-skew-refused" "exit=0"
assert_contains "s5-skew-diagnostic" "$WORK/pkg.log" "frontend/package.json version=0.3.0"
sed -i 's/"version": "0.3.0"/"version": "0.2.0"/' "$REPO/frontend/package.json"
git add -A && git commit -qm "chore(fixture): frontend restored"

# --- S6: RELEASE_VERSION must equal the workspace version ---
ec="$(pkg env RELEASE_VERSION=9.9.9)"
[ "$ec" != "0" ] && ok "s6-release-version-mismatch-refused" || bad "s6-release-version-mismatch-refused" "exit=0"
assert_contains "s6-diagnostic" "$WORK/pkg.log" "RELEASE_VERSION=9.9.9 != workspace version 0.2.0"

# --- S7: rebuilding into an existing candidate dir is refused ---
ec="$(pkg env)"
[ "$ec" = "0" ] && ok "s7-first-build" || bad "s7-first-build" "exit=$ec $(cat "$WORK/pkg.log")"
ec="$(pkg env)"
[ "$ec" != "0" ] && ok "s7-overwrite-refused" || bad "s7-overwrite-refused" "exit=0"
assert_contains "s7-overwrite-diagnostic" "$WORK/pkg.log" "already exists"

# --- S8: verify script identity gate (marker bins: smoke FAIL is expected) ---
verify_run() { # $1=dir (may be empty) -> echoes exit code; log $WORK/verify.log
  local ec=0
  (cd "$REPO" && bash scripts/verify-release-candidate.sh $1 >"$WORK/verify.log" 2>&1) || ec=$?
  echo "$ec"
}
ec="$(verify_run "$C4")"
assert_contains "s8-intact-identity-pass" "$WORK/verify.log" "IDENTITY artifacts-hash PASS"
assert_not_contains "s8-intact-no-identity-fail" "$WORK/verify.log" "IDENTITY manifest-fields FAIL"
assert_not_contains "s8-intact-no-identity-fail2" "$WORK/verify.log" "IDENTITY build-info-match FAIL"
assert_contains "s8-newshape-version-sources-pass" "$WORK/verify.log" "IDENTITY version-sources-agree PASS"

# --- S8b (TASK-629): historical shape WITH versions_checked.sdk still reads ---
inject_sdk() { # $1=manifest $2=sdk value
  python3 - "$1" "$2" <<'PY'
import json, sys
p, val = sys.argv[1], sys.argv[2]
m = json.load(open(p, encoding="utf-8"))
m["versions_checked"]["sdk"] = val
m.pop("typescript_sdk", None)
json.dump(m, open(p, "w", encoding="utf-8"), indent=2, sort_keys=True)
PY
}
cp -R "$REPO/$C4" "$WORK/historical"
inject_sdk "$WORK/historical/CANDIDATE-MANIFEST.json" "0.2.0"
ec="$(verify_run "$WORK/historical")"
assert_contains "s8b-historical-sdk-agrees-pass" "$WORK/verify.log" "IDENTITY version-sources-agree PASS"
assert_contains "s8b-historical-sdk-named" "$WORK/verify.log" "sdk=0.2.0"
assert_not_contains "s8b-historical-no-version-fail" "$WORK/verify.log" "IDENTITY version-sources-agree FAIL"

cp -R "$REPO/$C4" "$WORK/historical-bad"
inject_sdk "$WORK/historical-bad/CANDIDATE-MANIFEST.json" "9.9.9"
ec="$(verify_run "$WORK/historical-bad")"
[ "$ec" = "2" ] && ok "s8b-historical-mismatch-refused-exit2" || bad "s8b-historical-mismatch-refused-exit2" "exit=$ec"
assert_contains "s8b-historical-mismatch-fails" "$WORK/verify.log" "IDENTITY version-sources-agree FAIL"

cp -R "$REPO/$C4" "$WORK/tampered"
printf 'x' >> "$WORK/tampered"/bevy2d-editor-0.2.0-web.tar.gz
ec="$(verify_run "$WORK/tampered")"
[ "$ec" = "2" ] && ok "s8-tampered-refused-exit2" || bad "s8-tampered-refused-exit2" "exit=$ec"
assert_contains "s8-tampered-hash-fail" "$WORK/verify.log" "IDENTITY artifacts-hash FAIL"

cp -R "$REPO/$C4" "$WORK/undeclared"
touch "$WORK/undeclared/evil.txt"
ec="$(verify_run "$WORK/undeclared")"
[ "$ec" = "2" ] && ok "s8-undeclared-refused-exit2" || bad "s8-undeclared-refused-exit2" "exit=$ec"
assert_contains "s8-undeclared-fail" "$WORK/verify.log" "IDENTITY no-undeclared-files FAIL"

cp -R "$REPO/$C4" "$WORK/crossed"
# Stale/crossed evidence: the v0.1.0 web tarball (different version AND
# commit) taking the place of C4's declared web artifact.
cp "$REPO/$C1"/bevy2d-editor-0.1.0-web.tar.gz "$WORK/crossed/bevy2d-editor-0.2.0-web.tar.gz"
ec="$(verify_run "$WORK/crossed")"
[ "$ec" = "2" ] && ok "s8-crossed-refused-exit2" || bad "s8-crossed-refused-exit2" "exit=$ec"
assert_contains "s8-crossed-fail" "$WORK/verify.log" "IDENTITY build-info-match FAIL"

ec="$(verify_run "dist/candidates")"
[ "$ec" = "2" ] && ok "s8-parent-dir-refused" || bad "s8-parent-dir-refused" "exit=$ec"
assert_contains "s8-no-glob-diagnostic" "$WORK/verify.log" "no glob first-pick"
ec="$(verify_run "")"
[ "$ec" = "2" ] && ok "s8-no-arg-refused" || bad "s8-no-arg-refused" "exit=$ec"

# --- S9: packaging created no tags and touched no remotes ---
[ "$(git -C "$REPO" tag -l)" = "$TAGS_BEFORE" ] && ok "s9-tags-unchanged" || bad "s9-tags-unchanged" ""
[ "$(git -C "$REPO" remote -v)" = "$REMOTES_BEFORE" ] && ok "s9-remotes-unchanged" || bad "s9-remotes-unchanged" ""

echo "identity-test: PASS=$PASS FAIL=$FAIL (fixture repo: $REPO, deleted on exit)"
[ "$FAIL" -eq 0 ]
