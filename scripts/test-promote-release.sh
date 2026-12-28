#!/usr/bin/env bash
# Promotion test for scripts/promote-release.sh (TASK-525 / DIST-06).
#
# Builds throwaway candidate fixtures (real tarballs + manifest schema,
# marker payloads, no Rust compile) mirroring scripts/package-release.sh
# output, a TASK-524-shaped CERTIFICATION.json per variant and a minimal
# CycloneDX SBOM, then proves:
#   * a clean, tag-at-commit, fully-PASS certified candidate promotes
#     to stable with identical digests (destination passes
#     `sha256sum -c SHA256SUMS`, RELEASE-MANIFEST asset list exact)
#   * re-promotion within a channel is an idempotent no-op
#   * a tampered tarball is rejected (identity recomputation) and a
#     certification bound to other digests is rejected (cert binding)
#   * dirty tree / tag-not-at-commit / NOT_RUN surfaces / missing SBOM
#     each reject stable naming the blocker, while beta (explicit
#     opt-in) promotes the SAME bytes recording stable_blockers
#   * a FAIL certification rejects even beta
#   * a destination with different identity is rejected and preserved
#   * channel is mandatory; the script invokes no git/gh/network tool
#
# Exit 0 iff every assertion passes.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PROMOTE="$ROOT/scripts/promote-release.sh"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
PASS=0; FAIL=0
ok()  { echo "TEST PASS $1"; PASS=$((PASS + 1)); }
bad() { echo "TEST FAIL $1 $2"; FAIL=$((FAIL + 1)); }
assert_contains() { # $1=name $2=file $3=needle
  if grep -qF -- "$3" "$2" 2>/dev/null; then ok "$1"; else bad "$1" "expected '$3' in $2"; fi
}
assert_exit() { # $1=name $2=expected_exit $3=actual_exit
  if [ "$2" = "$3" ]; then ok "$1"; else bad "$1" "expected exit $2 got $3"; fi
}
assert_absent() { # $1=name $2=path
  if [ ! -e "$2" ]; then ok "$1"; else bad "$1" "expected absent: $2"; fi
}
assert_present() { # $1=name $2=path
  if [ -e "$2" ]; then ok "$1"; else bad "$1" "expected present: $2"; fi
}

VERSION="9.9.9"
COMMIT="0123456789abcdef0123456789abcdef01234567"
COMMIT12="${COMMIT:0:12}"
TREE="bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
OTHER_COMMIT="dddddddddddddddddddddddddddddddddddddddd"
TRIPLE="x86_64-unknown-linux-gnu"
CID="$VERSION-$COMMIT12-$TRIPLE"
CID_WEB="$VERSION-$COMMIT12-web"
NATIVE_TAR="bevy2d-editor-$VERSION-native-$TRIPLE.tar.gz"
WEB_TAR="bevy2d-editor-$VERSION-web.tar.gz"

build_info() { # $1=product $2=target $3=candidate_id $4=tree_state $5=tag_points
  cat <<EOF
product=$1
version=$VERSION
commit=$COMMIT
tree=$TREE
tree_state=$4
target=$2
candidate_id=$3
planned_tag=v$VERSION
tag_points_at_head=$5
built_at_utc=2026-01-01T00:00:00Z
rustc=rustc 1.99.0 (fixture)
cargo=cargo 1.99.0 (fixture)
cargo_lock_sha256=cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc
frontend_lock_sha256=eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee
contents=fixture
EOF
}

make_case() { # $1=name $2=tree_state $3=tag_points(true|false) $4=cert_kind
  local name="$1" tree_state="$2" tag_points="$3" cert_kind="$4"
  local dir="$WORK/$name" cand="$WORK/$name/candidate" stage="$WORK/$name/stage"
  mkdir -p "$cand" "$stage/pkg/bevy2d-editor-$VERSION-native-$TRIPLE/bin" \
           "$stage/pkg/bevy2d-editor-$VERSION-web/assets"
  printf '#!/bin/sh\necho marker\n' > "$stage/pkg/bevy2d-editor-$VERSION-native-$TRIPLE/bin/marker-tool"
  chmod +x "$stage/pkg/bevy2d-editor-$VERSION-native-$TRIPLE/bin/marker-tool"
  printf '# fixture readme\n' > "$stage/pkg/bevy2d-editor-$VERSION-native-$TRIPLE/README.md"
  build_info "bevy2d-editor-$VERSION-native-$TRIPLE" "$TRIPLE" "$CID" "$tree_state" "$tag_points" \
    > "$stage/pkg/bevy2d-editor-$VERSION-native-$TRIPLE/BUILD-INFO.txt"
  printf '<html>fixture</html>\n' > "$stage/pkg/bevy2d-editor-$VERSION-web/index.html"
  printf '# fixture web readme\n' > "$stage/pkg/bevy2d-editor-$VERSION-web/README.md"
  build_info "bevy2d-editor-$VERSION-web" "wasm32-unknown-unknown" "$CID_WEB" "$tree_state" "$tag_points" \
    > "$stage/pkg/bevy2d-editor-$VERSION-web/BUILD-INFO.txt"
  tar --sort=name --owner=0 --group=0 --numeric-owner -czf "$cand/$NATIVE_TAR" \
      -C "$stage/pkg" "bevy2d-editor-$VERSION-native-$TRIPLE"
  tar --sort=name --owner=0 --group=0 --numeric-owner -czf "$cand/$WEB_TAR" \
      -C "$stage/pkg" "bevy2d-editor-$VERSION-web"
  (cd "$cand" && sha256sum "$NATIVE_TAR" "$WEB_TAR" > SHA256SUMS)
  if [ "$tree_state" = "dirty-declared" ]; then
    printf 'diff --git a/fake b/fake\n' > "$cand/dirty.patch"
    printf 'some/untracked.txt\n' > "$cand/dirty-untracked.txt"
  fi
  # Candidate manifest (schema mirrors package-release.sh) + certification.
  python3 - "$cand" "$stage" "$tree_state" "$tag_points" "$cert_kind" \
      "$VERSION" "$COMMIT" "$TREE" "$OTHER_COMMIT" "$TRIPLE" "$CID" "$CID_WEB" "$NATIVE_TAR" "$WEB_TAR" <<'PY'
import hashlib, json, os, sys
(cand, stage, tree_state, tag_points, cert_kind, version, commit, tree,
 other_commit, triple, cid, cid_web, native_tar, web_tar) = sys.argv[1:15]
def meta(path):
    data = open(path, "rb").read()
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}
tag_commit = commit if tag_points == "true" else other_commit
dirty_patch = None
if tree_state == "dirty-declared":
    patch = meta(os.path.join(cand, "dirty.patch"))
    untracked = meta(os.path.join(cand, "dirty-untracked.txt"))
    dirty_patch = {"file": "dirty.patch", "bytes": patch["bytes"], "sha256": patch["sha256"],
                   "untracked_list": {"file": "dirty-untracked.txt", "bytes": untracked["bytes"],
                                      "sha256": untracked["sha256"]}}
native_meta = meta(os.path.join(cand, native_tar))
web_meta = meta(os.path.join(cand, web_tar))
bin_meta = meta(os.path.join(stage, "pkg", f"bevy2d-editor-{version}-native-{triple}", "bin", "marker-tool"))
artifacts = [
    {"role": "native-package", "file": native_tar, "target_real": triple,
     "bytes": native_meta["bytes"], "sha256": native_meta["sha256"]},
    {"role": "web-bundle", "file": web_tar, "target_real": "wasm32-unknown-unknown",
     "bytes": web_meta["bytes"], "sha256": web_meta["sha256"]},
]
manifest = {
    "candidate_id": cid, "candidate_id_web": cid_web, "version": version,
    "version_source": "Cargo.toml [workspace.package].version",
    # TASK-629 (RS-05) new shape: NO versions_checked.sdk.
    "versions_checked": {"workspace": version, "frontend": version,
                         "release_version_env": None},
    "typescript_sdk": {"status": "retired", "task": "TASK-629 (RS-05)"},
    "planned_tag": f"v{version}", "tag_exists": True, "tag_commit": tag_commit,
    "tag_points_at_head": tag_points == "true",
    "commit": commit, "tree": tree, "tree_state": tree_state, "dirty_patch": dirty_patch,
    "protocol_identity": {"mcp_protocol_version": "2024-11-05", "note": "fixture"},
    "toolchain": {"rustc": "rustc 1.99.0 (fixture)", "cargo": "cargo 1.99.0 (fixture)",
                  "rustc_host": triple, "node": "v25.9.0", "wasm_pack": "wasm-pack 0.14.0"},
    "lockfiles": {"Cargo.lock": {"bytes": 3, "sha256": "c" * 64},
                  "frontend/package-lock.json": {"bytes": 3, "sha256": "e" * 64}},
    "binaries": [{"name": "marker-tool", "bytes": bin_meta["bytes"], "sha256": bin_meta["sha256"]}],
    "artifacts": artifacts, "built_at_utc": "2026-01-01T00:00:00Z",
}
json.dump(manifest, open(os.path.join(cand, "CANDIDATE-MANIFEST.json"), "w"), indent=2, sort_keys=True)

if cert_kind == "pass":
    surfaces = [{"name": "verify-520", "status": "PASS"}, {"name": "native-cli", "status": "PASS"}]
    result = "PASS"
elif cert_kind == "notrun":
    surfaces = [{"name": "verify-520", "status": "PASS"},
                {"name": "code-mode-functional", "status": "NOT_RUN"},
                {"name": "webmcp-real", "status": "NOT_RUN"}]
    result = "NOT_RUN"
else:  # fail
    surfaces = [{"name": "verify-520", "status": "PASS"}, {"name": "native-cli", "status": "FAIL"}]
    result = "FAIL"
cert = {"candidate_id": cid, "candidate_id_web": cid_web, "version": version,
        "commit": commit, "tree": tree, "tree_state": tree_state,
        "planned_tag": f"v{version}", "tag_commit": tag_commit,
        "tag_points_at_head": tag_points == "true", "artifacts": artifacts,
        "surfaces": surfaces, "result": result, "ended_at_utc": "2026-01-01T00:01:00Z"}
case_dir = os.path.dirname(cand)
json.dump(cert, open(os.path.join(case_dir, "cert.json"), "w"), indent=2, sort_keys=True)
PY
  printf '{"bomFormat":"CycloneDX","specVersion":"1.5","version":1,"components":[]}\n' > "$dir/sbom.cdx.json"
}

promote() { # $1=case $2=channel $3=logname ; cert/sbom/out under the case dir
  local dir="$WORK/$1"
  bash "$PROMOTE" "$dir/candidate" --channel "$2" --cert "$dir/cert.json" \
    --sbom "$dir/sbom.cdx.json" --sbom-scope "fixture CycloneDX over toy lockfiles" \
    --out-root "$dir/out" > "$dir/$3.log" 2>&1
  return $?
}

# --- case 1: clean + tagged + PASS cert + SBOM promotes to stable ---
make_case stable-ok clean true pass
promote stable-ok stable stable; ec=$?
assert_exit "stable-promote-exit0" 0 "$ec"
assert_contains "stable-promote-result" "$WORK/stable-ok/stable.log" "result=PROMOTED"
DEST1="$WORK/stable-ok/out/stable/$CID"
assert_present "stable-dest" "$DEST1/RELEASE-MANIFEST.json"
if (cd "$DEST1" && sha256sum -c SHA256SUMS >/dev/null 2>&1); then
  ok "stable-dest-sha256sum-c"
else bad "stable-dest-sha256sum-c" "sha256sum -c failed in promoted dest"; fi
python3 - "$DEST1" "$WORK/stable-ok/candidate/CANDIDATE-MANIFEST.json" <<'PY' && ok "stable-release-manifest-exact" || bad "stable-release-manifest-exact" "see python assertion"
import hashlib, json, os, sys
dest, cand_manifest_path = sys.argv[1:3]
rel = json.load(open(os.path.join(dest, "RELEASE-MANIFEST.json")))
man = json.load(open(cand_manifest_path))
assert rel["channel"] == "stable" and rel["candidate_id"] == man["candidate_id"], rel["channel"]
assert rel["stable_blockers"] == [], rel["stable_blockers"]
assert rel["certification"]["result_recomputed"] == "PASS"
assert rel["signature"]["status"] == "NOT_RUN"
assert rel["publication"]["status"] == "NOT_PUBLISHED_LOCAL_DRAFT_ONLY"
assert rel["sbom"]["scope"].startswith("fixture CycloneDX")
files_on_disk = set(os.listdir(dest))
want = {a["file"] for a in rel["assets"]} | {"RELEASE-MANIFEST.json"}
assert files_on_disk == want, (files_on_disk, want)
for a in rel["assets"]:
    data = open(os.path.join(dest, a["file"]), "rb").read()
    assert hashlib.sha256(data).hexdigest() == a["sha256"] and len(data) == a["bytes"], a["file"]
for a in man["artifacts"]:
    match = next(x for x in rel["assets"] if x["file"] == a["file"])
    assert match["sha256"] == a["sha256"], a["file"]
PY

# --- case 1b: re-promotion is idempotent (nothing changes) ---
BEFORE="$(sha256sum "$DEST1/RELEASE-MANIFEST.json" | awk '{print $1}')"
promote stable-ok stable again; ec=$?
assert_exit "idempotent-exit0" 0 "$ec"
assert_contains "idempotent-result" "$WORK/stable-ok/again.log" "result=IDEMPOTENT"
AFTER="$(sha256sum "$DEST1/RELEASE-MANIFEST.json" | awk '{print $1}')"
if [ "$BEFORE" = "$AFTER" ]; then ok "idempotent-manifest-unchanged"; else bad "idempotent-manifest-unchanged" "RELEASE-MANIFEST rewritten"; fi

# --- case 2: tampered tarball rejected, no destination ---
make_case tamper clean true pass
printf 'X' >> "$WORK/tamper/candidate/$NATIVE_TAR"
promote tamper stable stable; ec=$?
if [ "$ec" -ne 0 ]; then ok "tamper-rejected"; else bad "tamper-rejected" "exit 0 on tampered bytes"; fi
assert_contains "tamper-gate" "$WORK/tamper/stable.log" "identity-artifacts-hash FAIL"
assert_contains "tamper-result" "$WORK/tamper/stable.log" "result=REJECTED"
assert_absent "tamper-no-dest" "$WORK/tamper/out/stable/$CID"

# --- case 3: certification bound to other digests rejected (beta too) ---
make_case cert-mismatch clean true pass
python3 - "$WORK/cert-mismatch/cert.json" <<'PY'
import json, sys
p = sys.argv[1]; c = json.load(open(p))
c["artifacts"][0]["sha256"] = "f" * 64
json.dump(c, open(p, "w"), indent=2, sort_keys=True)
PY
promote cert-mismatch beta beta; ec=$?
if [ "$ec" -ne 0 ]; then ok "cert-mismatch-rejected"; else bad "cert-mismatch-rejected" "exit 0 with foreign certification"; fi
assert_contains "cert-mismatch-gate" "$WORK/cert-mismatch/beta.log" "cert-candidate-binding FAIL"
assert_absent "cert-mismatch-no-dest" "$WORK/cert-mismatch/out/beta/$CID"

# --- case 4: tag not at commit rejects stable, beta promotes same bytes ---
make_case tag-off clean false pass
promote tag-off stable stable; ec=$?
if [ "$ec" -ne 0 ]; then ok "tag-off-stable-rejected"; else bad "tag-off-stable-rejected" "stable exit 0"; fi
assert_contains "tag-off-gate" "$WORK/tag-off/stable.log" "gate-tag-at-commit FAIL"
assert_absent "tag-off-no-stable-dest" "$WORK/tag-off/out/stable/$CID"
promote tag-off beta beta; ec=$?
assert_exit "tag-off-beta-exit0" 0 "$ec"
assert_contains "tag-off-beta-blocker" "$WORK/tag-off/beta.log" "PROMOTE-BLOCKER gate-tag-at-commit"
if grep -q "gate-tag-at-commit" "$WORK/tag-off/out/beta/$CID/RELEASE-MANIFEST.json"; then
  ok "tag-off-beta-records-blocker"
else bad "tag-off-beta-records-blocker" "blocker missing from RELEASE-MANIFEST"; fi
assert_absent "tag-off-stable-still-absent" "$WORK/tag-off/out/stable/$CID"

# --- case 5: dirty-declared rejects stable; beta carries patch files ---
make_case dirty dirty-declared true pass
promote dirty stable stable; ec=$?
if [ "$ec" -ne 0 ]; then ok "dirty-stable-rejected"; else bad "dirty-stable-rejected" "stable exit 0"; fi
assert_contains "dirty-gate" "$WORK/dirty/stable.log" "gate-tree-clean FAIL"
promote dirty beta beta; ec=$?
assert_exit "dirty-beta-exit0" 0 "$ec"
assert_present "dirty-beta-patch-copied" "$WORK/dirty/out/beta/$CID/dirty.patch"
assert_present "dirty-beta-untracked-copied" "$WORK/dirty/out/beta/$CID/dirty-untracked.txt"

# --- case 6: NOT_RUN certification rejects stable, beta names blockers ---
make_case notrun clean true notrun
promote notrun stable stable; ec=$?
if [ "$ec" -ne 0 ]; then ok "notrun-stable-rejected"; else bad "notrun-stable-rejected" "stable exit 0"; fi
assert_contains "notrun-gate" "$WORK/notrun/stable.log" "gate-cert-notrun FAIL"
promote notrun beta beta; ec=$?
assert_exit "notrun-beta-exit0" 0 "$ec"
assert_contains "notrun-beta-blocker" "$WORK/notrun/beta.log" "code-mode-functional"

# --- case 7: stable without SBOM rejected ---
make_case no-sbom clean true pass
bash "$PROMOTE" "$WORK/no-sbom/candidate" --channel stable --cert "$WORK/no-sbom/cert.json" \
  --out-root "$WORK/no-sbom/out" > "$WORK/no-sbom/stable.log" 2>&1; ec=$?
if [ "$ec" -ne 0 ]; then ok "no-sbom-stable-rejected"; else bad "no-sbom-stable-rejected" "stable exit 0 without SBOM"; fi
assert_contains "no-sbom-gate" "$WORK/no-sbom/stable.log" "gate-sbom-present"

# --- case 8: FAIL certification rejects even beta ---
make_case failcert clean true fail
promote failcert beta beta; ec=$?
if [ "$ec" -ne 0 ]; then ok "failcert-beta-rejected"; else bad "failcert-beta-rejected" "beta exit 0 on FAIL cert"; fi
assert_contains "failcert-gate" "$WORK/failcert/beta.log" "cert-no-fail FAIL"
assert_absent "failcert-no-dest" "$WORK/failcert/out/beta/$CID"

# --- case 9: different existing destination preserved (conflict) ---
printf 'Y' >> "$DEST1/$WEB_TAR"
promote stable-ok stable conflict; ec=$?
if [ "$ec" -ne 0 ]; then ok "dest-conflict-rejected"; else bad "dest-conflict-rejected" "exit 0 over different dest"; fi
assert_contains "dest-conflict-msg" "$WORK/stable-ok/conflict.log" "gate-destination-free"

# --- case 10: channel is mandatory ---
bash "$PROMOTE" "$WORK/stable-ok/candidate" --cert "$WORK/stable-ok/cert.json" \
  --out-root "$WORK/stable-ok/out2" > "$WORK/no-channel.log" 2>&1; ec=$?
assert_exit "missing-channel-exit2" 2 "$ec"

# --- case 11: script invokes no git/gh/network execution machinery ---
if grep -Eq '^[[:space:]]*(gh|git|curl|wget)[[:space:]]' "$PROMOTE"; then
  bad "no-publish-invocation" "found a gh/git/curl command line in promote script"
else ok "no-publish-invocation"; fi
if grep -Eq 'subprocess|os\.system|Popen' "$PROMOTE"; then
  bad "no-subprocess" "promote script spawns subprocesses"
else ok "no-subprocess"; fi

# --- case 12 (TASK-629): historical shape WITH versions_checked.sdk reads ---
inject_sdk() { # $1=case $2=sdk value
  python3 - "$WORK/$1/candidate/CANDIDATE-MANIFEST.json" "$2" <<'PY'
import json, sys
p, val = sys.argv[1], sys.argv[2]
m = json.load(open(p, encoding="utf-8"))
m["versions_checked"]["sdk"] = val
m.pop("typescript_sdk", None)
json.dump(m, open(p, "w", encoding="utf-8"), indent=2, sort_keys=True)
PY
}
make_case hist-ok clean true pass
inject_sdk hist-ok "$VERSION"
promote hist-ok beta beta; ec=$?
assert_exit "hist-sdk-agrees-beta-exit0" 0 "$ec"
assert_contains "hist-sdk-agrees-gate" "$WORK/hist-ok/beta.log" "identity-version-sources PASS"
assert_contains "hist-sdk-agrees-named" "$WORK/hist-ok/beta.log" "sdk=$VERSION"

make_case hist-bad clean true pass
inject_sdk hist-bad "0.0.0"
promote hist-bad beta beta; ec=$?
if [ "$ec" -ne 0 ]; then ok "hist-sdk-mismatch-rejected"; else bad "hist-sdk-mismatch-rejected" "exit 0 on mismatched historical sdk"; fi
assert_contains "hist-sdk-mismatch-gate" "$WORK/hist-bad/beta.log" "identity-version-sources FAIL"
assert_absent "hist-sdk-mismatch-no-dest" "$WORK/hist-bad/out/beta/$CID"

echo "test-promote-release: PASS=$PASS FAIL=$FAIL"
[ "$FAIL" -eq 0 ]
