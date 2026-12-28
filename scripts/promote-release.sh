#!/usr/bin/env bash
# Promote a CERTIFIED release candidate to a verifiable release artifact
# WITHOUT rebuilding it (TASK-525 / DIST-06).
#
# The candidate bytes are never rebuilt, retarred or re-marked here: this
# script consumes the exact candidate produced by
# scripts/package-release.sh (TASK-520: CANDIDATE-MANIFEST.json +
# SHA256SUMS + tarballs) and the consumer certification from
# scripts/certify-candidate.sh (TASK-524/DIST-05:
# CERTIFICATION.json), recomputes every hash at promotion time and, only
# if the bytes on disk still match BOTH the candidate manifest and the
# certified artifact digests, stages a local release directory
# dist/releases/<channel>/<candidate-id>/ with the same identity
# (channel-scoped so a beta draft never blocks a later stable
# promotion of the identical bytes, and vice versa):
#
#   * exact copies of the declared candidate files (tarballs,
#     SHA256SUMS, CANDIDATE-MANIFEST.json, dirty patch files when the
#     candidate declares them), hashes re-verified after copying
#   * optional CycloneDX SBOM copied in as sbom.cdx.json together with
#     its declared scope (--sbom-scope is mandatory when --sbom is given)
#   * RELEASE-MANIFEST.json binding candidate_id/version/commit/tree,
#     the exact asset list with digests, the certification evidence
#     (path + sha256 + recomputed per-surface verdict), the SBOM scope,
#     the stable-promotion blockers and the named publication steps
#
# Channels (explicit --channel is required; there is no default):
#   --channel stable  Strict. Requires ALL of: tree_state=clean
#                     (AC#1), tag_points_at_head=true with
#                     planned_tag=v<version> recorded in the manifest
#                     (the tag must ALREADY exist pointing at the
#                     candidate commit; this script never creates,
#                     moves or reuses tags), certification with no FAIL
#                     and no NOT_RUN surface, and an SBOM asset. Any
#                     miss rejects the promotion (exit 1, destination
#                     untouched) naming every blocker.
#   --channel beta    Explicit opt-in pre-release draft. Requires the
#                     same identity recomputation and certification
#                     binding (no FAIL surfaces), but dirty tree,
#                     tag-not-at-commit, named NOT_RUN surfaces or a
#                     missing SBOM do not reject: they are recorded in
#                     RELEASE-MANIFEST.json as stable_blockers. The
#                     candidate_id and every digest are identical to
#                     the certified candidate — beta never renames or
#                     re-identifies bytes (AC#2).
#
# Authority boundary (AC#3): promotion is LOCAL only. This script
# creates no git tags, moves no tags, touches no remotes, publishes
# nothing and signs nothing. SHA256SUMS / RELEASE-MANIFEST digests are
# integrity checksums, NOT a signature or attestation; the signature
# status is recorded as NOT_RUN (no signer identity/policy configured
# in this repo — see TASK-318) and never faked. The external publish
# act (tag push if a new tag is authorized, GitHub draft release from
# the promoted assets, undraft after operator authorization, then
# download-and-reverify) is enumerated in RELEASE-MANIFEST.json
# (publication.next_steps) and docs/distribution-plan.md §12 as a named
# supervisor/operator step; it is NOT executed here.
#
# Re-promotion within a channel is idempotent: if
# dist/releases/<channel>/<candidate-id>/ already exists with identical
# asset digests and certification digest, the script exits 0 changing
# nothing; if the existing destination differs in any digest,
# promotion is rejected and the previous release is preserved
# untouched (AC#4).
#
# Usage: scripts/promote-release.sh <candidate-dir> --channel stable|beta
#           [--cert <CERTIFICATION.json>]
#           [--sbom <file.cdx.json> --sbom-scope <text>]
#           [--out-root <dir>]
#   <candidate-dir> explicit (no glob first-pick, TASK-520 rule).
#   --cert defaults to dist/certifications/<candidate-id>/CERTIFICATION.json
#   --out-root defaults to dist/releases
#
# Prints one `PROMOTE-GATE <name> PASS|FAIL|BLOCK <detail>` line per
# gate and a final `PROMOTE result=...` line.
# Exit: 0 promoted or idempotent; 1 rejected (identity, certification
# binding, channel gate or destination conflict); 2 usage/prerequisite.
set -u
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"

CAND=""; CHANNEL=""; CERT=""; SBOM=""; SBOM_SCOPE=""; OUT_ROOT=""
while [ $# -gt 0 ]; do
  case "$1" in
    --channel) shift; CHANNEL="${1:-}" ;;
    --cert) shift; CERT="${1:-}" ;;
    --sbom) shift; SBOM="${1:-}" ;;
    --sbom-scope) shift; SBOM_SCOPE="${1:-}" ;;
    --out-root) shift; OUT_ROOT="${1:-}" ;;
    -*) echo "promote: ERROR unknown flag $1" >&2; exit 2 ;;
    *) [ -z "$CAND" ] && CAND="$1" || { echo "promote: ERROR unexpected positional argument $1" >&2; exit 2; } ;;
  esac
  shift
done

case "$CHANNEL" in
  stable|beta) ;;
  *) echo "promote: ERROR --channel stable|beta is required (explicit channel; no default)" >&2
     echo "promote: usage: scripts/promote-release.sh <candidate-dir> --channel stable|beta [--cert F] [--sbom F --sbom-scope T] [--out-root D]" >&2
     exit 2 ;;
esac
[ -n "$CAND" ] && [ -f "$CAND/CANDIDATE-MANIFEST.json" ] || {
  echo "promote: ERROR explicit candidate dir containing CANDIDATE-MANIFEST.json is required (no glob first-pick)" >&2
  echo "promote: usage: scripts/promote-release.sh <candidate-dir> --channel stable|beta" >&2
  exit 2
}
if [ -n "$SBOM" ]; then
  [ -f "$SBOM" ] || { echo "promote: ERROR --sbom file not found: $SBOM" >&2; exit 2; }
  [ -n "$SBOM_SCOPE" ] || { echo "promote: ERROR --sbom-scope <text> is required with --sbom (declared scope, AC#1)" >&2; exit 2; }
elif [ -n "$SBOM_SCOPE" ]; then
  echo "promote: ERROR --sbom-scope without --sbom" >&2; exit 2
fi
command -v python3 >/dev/null || { echo "promote: ERROR python3 is required" >&2; exit 2; }
[ -n "$OUT_ROOT" ] || OUT_ROOT="$REPO_ROOT/dist/releases"

export PROMOTE_CAND="$CAND" PROMOTE_CHANNEL="$CHANNEL" PROMOTE_CERT="$CERT"
export PROMOTE_SBOM="$SBOM" PROMOTE_SBOM_SCOPE="$SBOM_SCOPE"
export PROMOTE_OUT_ROOT="$OUT_ROOT" PROMOTE_REPO="$REPO_ROOT"
python3 - <<'PY'
import datetime, hashlib, json, os, shutil, sys, tarfile, tempfile

cand_arg = os.environ["PROMOTE_CAND"]
cand = os.path.abspath(cand_arg)
channel = os.environ["PROMOTE_CHANNEL"]
cert_env = os.environ.get("PROMOTE_CERT", "")
sbom_env = os.environ.get("PROMOTE_SBOM", "")
sbom_scope = os.environ.get("PROMOTE_SBOM_SCOPE", "")
out_root = os.path.abspath(os.environ["PROMOTE_OUT_ROOT"])
repo_root = os.environ["PROMOTE_REPO"]

hard = []        # reasons rejecting BOTH channels
blockers = []    # stable-only blockers (beta records them, stable rejects)

def gate(name, status, detail):
    print(f"PROMOTE-GATE {name} {status} {detail}")

def sha256_and_bytes(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest(), os.path.getsize(path)

# --- load candidate manifest (TASK-520 identity source) ---
try:
    with open(os.path.join(cand, "CANDIDATE-MANIFEST.json"), encoding="utf-8") as fh:
        manifest = json.load(fh)
except Exception as exc:  # noqa: BLE001
    gate("identity-manifest-parse", "FAIL", f"cannot parse CANDIDATE-MANIFEST.json: {exc}")
    print(f"PROMOTE result=REJECTED channel={channel} candidate=? dest=-")
    sys.exit(1)

CID = manifest.get("candidate_id", "")
print(f"promote: candidate={CID} channel={channel} source={cand_arg}")

required = ["candidate_id", "candidate_id_web", "version", "commit", "tree",
            "tree_state", "planned_tag", "artifacts", "binaries", "lockfiles", "toolchain"]
missing = [k for k in required if k not in manifest]
if missing:
    gate("identity-manifest-fields", "FAIL", f"missing={missing}")
    hard.append(f"identity-manifest-fields: manifest lacks {missing}")
else:
    gate("identity-manifest-fields", "PASS", f"candidate={CID}")

checked = manifest.get("versions_checked", {})
# TASK-629 (RS-05): new candidates declare NO versions_checked.sdk (the
# TypeScript SDK package is retired). Historical candidates that do
# declare it stay promotable: when present it must still agree, but its
# absence is never a failure for new candidates.
sdk_checked = checked.get("sdk")
agree = all(v == manifest.get("version") for v in
            [checked.get("workspace"), checked.get("frontend")]) \
        and (sdk_checked is None or sdk_checked == manifest.get("version"))
sdk_detail = sdk_checked if sdk_checked is not None else "<absent: new-shape TASK-629>"
if agree:
    gate("identity-version-sources", "PASS",
         f"workspace={checked.get('workspace')} frontend={checked.get('frontend')} sdk={sdk_detail}")
else:
    gate("identity-version-sources", "FAIL",
         f"workspace={checked.get('workspace')} frontend={checked.get('frontend')} sdk={sdk_detail} version={manifest.get('version')}")
    hard.append("identity-version-sources: workspace/frontend versions disagree (sdk only checked when present, historical shape)")

artifacts = manifest.get("artifacts", [])
native_art = next((a for a in artifacts if a.get("role") == "native-package"), {})
expect_cid = f"{manifest.get('version')}-{str(manifest.get('commit'))[:12]}-{native_art.get('target_real','')}"
if CID == expect_cid and manifest.get("candidate_id_web") == f"{manifest.get('version')}-{str(manifest.get('commit'))[:12]}-web":
    gate("identity-candidate-id", "PASS", f"candidate_id={CID} derives from version+commit12+target_real")
else:
    gate("identity-candidate-id", "FAIL", f"candidate_id={CID} != expected {expect_cid} (or web id mismatch)")
    hard.append("identity-candidate-id: candidate_id does not derive from version/commit/target in manifest")

# --- identity recomputation against the actual bytes (TASK-520 checks) ---
expected_files = {"CANDIDATE-MANIFEST.json", "SHA256SUMS"}
hash_ok, hash_detail, asset_hashes = True, [], {}
for art in artifacts:
    expected_files.add(art.get("file", ""))
    path = os.path.join(cand, art.get("file", ""))
    if not os.path.isfile(path):
        hash_ok = False; hash_detail.append(f"{art.get('file')}:missing"); continue
    digest, size = sha256_and_bytes(path)
    asset_hashes[art.get("file", "")] = {"sha256": digest, "bytes": size, "role": art.get("role")}
    if digest != art.get("sha256") or size != art.get("bytes"):
        hash_ok = False
        hash_detail.append(f"{art.get('file')}:hash/bytes mismatch (manifest {art.get('sha256')}/{art.get('bytes')} actual {digest}/{size})")
if hash_ok:
    gate("identity-artifacts-hash", "PASS", f"{len(artifacts)} artifacts match manifest bytes+sha256 recomputed now")
else:
    gate("identity-artifacts-hash", "FAIL", "; ".join(hash_detail))
    hard.append(f"identity-artifacts-hash: {'; '.join(hash_detail)}")

dirty = manifest.get("dirty_patch") or {}
if manifest.get("tree_state") == "dirty-declared":
    probs = []
    for key, label in [(dirty, "dirty-patch"), ((dirty.get("untracked_list") or {}), "dirty-untracked")]:
        fname = key.get("file", "")
        expected_files.add(fname)
        fpath = os.path.join(cand, fname)
        if not os.path.isfile(fpath):
            probs.append(f"{label}:declared file {fname} missing"); continue
        digest, size = sha256_and_bytes(fpath)
        asset_hashes[fname] = {"sha256": digest, "bytes": size,
                               "role": "dirty-patch" if label == "dirty-patch" else "dirty-untracked-list"}
        if digest != key.get("sha256") or size != key.get("bytes"):
            probs.append(f"{label}:hash/bytes mismatch (manifest {key.get('sha256')}/{key.get('bytes')} actual {digest}/{size})")
    if probs:
        gate("identity-dirty-patch-hash", "FAIL", "; ".join(probs))
        hard.append(f"identity-dirty-patch-hash: {'; '.join(probs)}")
    else:
        gate("identity-dirty-patch-hash", "PASS", "dirty.patch + dirty-untracked.txt match manifest recomputed now")
elif manifest.get("tree_state") == "clean":
    if manifest.get("dirty_patch") is None:
        gate("identity-dirty-patch-hash", "PASS", "tree_state=clean, no patch declared")
    else:
        gate("identity-dirty-patch-hash", "FAIL", "tree_state=clean but dirty_patch declared")
        hard.append("identity-dirty-patch-hash: clean candidate declares a dirty patch")
else:
    gate("identity-dirty-patch-hash", "FAIL", f"unknown tree_state={manifest.get('tree_state')}")
    hard.append(f"identity-dirty-patch-hash: unknown tree_state={manifest.get('tree_state')}")

actual_files = set()
for root, _dirs, files in os.walk(cand):
    for name in files:
        actual_files.add(os.path.relpath(os.path.join(root, name), cand))
undeclared = sorted(actual_files - expected_files)
if not undeclared:
    gate("identity-no-undeclared", "PASS", f"exactly {len(expected_files)} declared files present")
else:
    gate("identity-no-undeclared", "FAIL", f"undeclared={undeclared}")
    hard.append(f"identity-no-undeclared: undeclared files {undeclared}")
# (artifact/dirty missing files already failed their own hash gates above)

sums_path = os.path.join(cand, "SHA256SUMS")
if not os.path.isfile(sums_path):
    gate("identity-sha256sums-exact", "FAIL", "SHA256SUMS missing")
    hard.append("identity-sha256sums-exact: SHA256SUMS missing")
else:
    want = {a.get("sha256"): a.get("file") for a in artifacts}
    got = {}
    with open(sums_path, encoding="utf-8") as fh:
        for line in fh:
            parts = line.split()
            if len(parts) >= 2:
                got[parts[0]] = parts[-1].lstrip("./")
    if got == want:
        gate("identity-sha256sums-exact", "PASS", f"SHA256SUMS entries={len(got)} == manifest artifacts")
    else:
        gate("identity-sha256sums-exact", "FAIL", f"SHA256SUMS entries={len(got)} manifest artifacts={len(want)} maps differ")
        hard.append("identity-sha256sums-exact: SHA256SUMS map != manifest artifacts map")
    d, s = sha256_and_bytes(sums_path)
    asset_hashes["SHA256SUMS"] = {"sha256": d, "bytes": s, "role": "sha256sums"}
d, s = sha256_and_bytes(os.path.join(cand, "CANDIDATE-MANIFEST.json"))
asset_hashes["CANDIDATE-MANIFEST.json"] = {"sha256": d, "bytes": s, "role": "candidate-manifest"}

info_ok, info_detail = True, []
role_candidate = {"native-package": manifest.get("candidate_id"),
                  "web-bundle": manifest.get("candidate_id_web")}
for art in artifacts:
    path = os.path.join(cand, art.get("file", ""))
    if not os.path.isfile(path):
        info_ok = False; info_detail.append(f"{art.get('file')}:missing"); continue
    try:
        with tarfile.open(path, "r:gz") as tf:
            member = next(m for m in tf.getmembers() if m.name.endswith("/BUILD-INFO.txt"))
            text = tf.extractfile(member).read().decode("utf-8")
    except Exception as exc:  # noqa: BLE001
        info_ok = False; info_detail.append(f"{art.get('file')}:BUILD-INFO unreadable ({exc})"); continue
    info = dict(line.split("=", 1) for line in text.strip().splitlines() if "=" in line)
    probs = []
    if info.get("version") != manifest.get("version"):
        probs.append(f"version={info.get('version')}")
    if info.get("commit") != manifest.get("commit"):
        probs.append(f"commit={info.get('commit')}")
    if info.get("candidate_id") != role_candidate.get(art.get("role")):
        probs.append(f"candidate_id={info.get('candidate_id')}")
    if probs:
        info_ok = False; info_detail.append(f"{art.get('file')}:{','.join(probs)}")
if info_ok:
    gate("identity-build-info", "PASS", "BUILD-INFO version/commit/candidate_id match manifest for every artifact")
else:
    gate("identity-build-info", "FAIL", "; ".join(info_detail))
    hard.append(f"identity-build-info: {'; '.join(info_detail)}")

# --- certification consumption (TASK-524 CERTIFICATION.json binding) ---
cert_file = os.path.abspath(cert_env) if cert_env else os.path.join(
    repo_root, "dist", "certifications", CID, "CERTIFICATION.json")
cert = None; cert_sha = None; cert_bytes = 0
surfaces = []; recomputed = "PASS"; fail_surfaces = []; notrun_surfaces = []
if not os.path.isfile(cert_file):
    gate("cert-file", "FAIL", f"certification not found: {cert_file} (run scripts/certify-candidate.sh first)")
    hard.append(f"cert-file: certification missing at {cert_file}")
else:
    cert_sha, cert_bytes = sha256_and_bytes(cert_file)
    try:
        with open(cert_file, encoding="utf-8") as fh:
            cert = json.load(fh)
    except Exception as exc:  # noqa: BLE001
        gate("cert-file", "FAIL", f"cannot parse {cert_file}: {exc}")
        hard.append(f"cert-file: unparseable certification JSON ({exc})")
    else:
        gate("cert-file", "PASS", f"certification={cert_file} sha256={cert_sha}")

if cert is not None:
    # Binding: the certification must describe THESE bytes of THIS candidate.
    mism = []
    if cert.get("candidate_id") != CID:
        mism.append(f"candidate_id cert={cert.get('candidate_id')} manifest={CID}")
    for field in ["candidate_id_web", "version", "commit", "tree", "tree_state",
                  "planned_tag", "tag_points_at_head", "tag_commit"]:
        if field in cert and cert.get(field) != manifest.get(field):
            mism.append(f"{field} cert={cert.get(field)!r} manifest={manifest.get(field)!r}")
    cert_art = {(a.get("file"), a.get("sha256"), a.get("bytes")) for a in cert.get("artifacts", [])}
    man_art = {(a.get("file"), a.get("sha256"), a.get("bytes")) for a in artifacts}
    if cert_art != man_art:
        mism.append(f"artifacts differ (cert-only={sorted(cert_art - man_art)} manifest-only={sorted(man_art - cert_art)})")
    if mism:
        gate("cert-candidate-binding", "FAIL", "; ".join(mism))
        hard.append(f"cert-candidate-binding: certification does not bind to current candidate bytes ({'; '.join(mism)})")
    else:
        gate("cert-candidate-binding", "PASS",
             "candidate_id, echoed identity fields and artifact digests == manifest (certified bytes == bytes now)")

    raw_surfaces = cert.get("surfaces")
    if not isinstance(raw_surfaces, list) or not raw_surfaces or \
            any(not isinstance(s, dict) or s.get("status") not in ("PASS", "FAIL", "NOT_RUN") for s in raw_surfaces):
        gate("cert-surfaces", "FAIL", "surfaces missing/malformed in certification")
        hard.append("cert-surfaces: certification surfaces missing or malformed")
    else:
        surfaces = [{"name": s.get("name", "?"), "status": s.get("status")} for s in raw_surfaces]
        fail_surfaces = [s["name"] for s in surfaces if s["status"] == "FAIL"]
        notrun_surfaces = [s["name"] for s in surfaces if s["status"] == "NOT_RUN"]
        recomputed = "FAIL" if fail_surfaces else ("NOT_RUN" if notrun_surfaces else "PASS")
        claimed = cert.get("result")
        if claimed is not None and claimed != recomputed:
            gate("cert-result-consistent", "FAIL", f"claimed result={claimed} recomputed={recomputed}")
            hard.append(f"cert-result-consistent: claimed {claimed} != recomputed {recomputed}")
        else:
            gate("cert-result-consistent", "PASS", f"result={recomputed} recomputed from {len(surfaces)} surfaces")
        if fail_surfaces:
            gate("cert-no-fail", "FAIL", f"FAIL surfaces: {','.join(fail_surfaces)}")
            hard.append(f"cert-no-fail: FAIL surfaces {fail_surfaces}")
        else:
            gate("cert-no-fail", "PASS", "no FAIL surfaces in certification")

# --- SBOM asset (optional for beta, mandatory for stable) ---
sbom_info = None
if sbom_env:
    sbom_src = os.path.abspath(sbom_env)
    try:
        with open(sbom_src, encoding="utf-8") as fh:
            sbom_doc = json.load(fh)
        if sbom_doc.get("bomFormat") != "CycloneDX":
            raise ValueError(f"bomFormat={sbom_doc.get('bomFormat')!r} != 'CycloneDX'")
        d, s = sha256_and_bytes(sbom_src)
        sbom_info = {"file": "sbom.cdx.json", "source_basename": os.path.basename(sbom_src),
                     "sha256": d, "bytes": s, "scope": sbom_scope, "src_path": sbom_src}
        gate("gate-sbom-present", "PASS", f"CycloneDX sbom sha256={d} scope={sbom_scope!r}")
    except Exception as exc:  # noqa: BLE001
        gate("gate-sbom-present", "FAIL", f"invalid SBOM {sbom_src}: {exc}")
        hard.append(f"gate-sbom-present: SBOM asset invalid ({exc})")

# --- stable-only blockers (beta records them; stable rejects on them) ---
def stable_gate(name, passed, ok_detail, block_detail):
    if passed:
        gate(name, "PASS", ok_detail)
    else:
        blockers.append(f"{name}: {block_detail}")
        gate(name, "FAIL" if channel == "stable" else "BLOCK", block_detail)

stable_gate("gate-tree-clean", manifest.get("tree_state") == "clean",
            "tree_state=clean (candidate built from a clean revision)",
            f"tree_state={manifest.get('tree_state')} != clean (stable exige revision limpia, AC#1)")
planned_ok = manifest.get("planned_tag") == f"v{manifest.get('version')}"
tag_ok = planned_ok and manifest.get("tag_points_at_head") is True
stable_gate("gate-tag-at-commit", tag_ok,
            f"{manifest.get('planned_tag')} already points at candidate commit {manifest.get('commit')}",
            f"planned_tag={manifest.get('planned_tag')} (v<version> shape ok={planned_ok}) "
            f"tag_commit={manifest.get('tag_commit')} != candidate commit {manifest.get('commit')} "
            f"tag_points_at_head={manifest.get('tag_points_at_head')} (stable exige tag existente en el commit; "
            f"promocion nunca mueve/reutiliza tags, AC#2)")
if cert is not None and not fail_surfaces:
    stable_gate("gate-cert-notrun", not notrun_surfaces,
                f"certification result={recomputed}: no NOT_RUN surfaces",
                f"certification NOT_RUN surfaces: {','.join(notrun_surfaces)} (recomputed={recomputed}; bare NOT_RUN bloquea stable)")
elif cert is None:
    gate("gate-cert-notrun", "FAIL", "no usable certification surfaces (see cert gates above)")
# (FAIL surfaces already hard-rejected both channels via cert-no-fail)
if sbom_env and sbom_info is not None:
    pass  # gate-sbom-present PASS already printed
elif not sbom_env:
    stable_gate("gate-sbom-present", False, "",
                "sbom missing (stable exige SBOM CycloneDX con alcance declarado, AC#1)")

if channel == "stable":
    hard = hard + blockers
if hard:
    # Print stable blockers as rejects too when channel=stable already counted;
    # for beta, blockers do not reject.
    reasons = hard if channel == "stable" else hard
    print(f"PROMOTE result=REJECTED channel={channel} candidate={CID} dest={os.path.join(out_root, channel, CID)}")
    for r in reasons:
        print(f"PROMOTE-REJECT {r}")
    if channel == "beta" and blockers:
        for b in blockers:
            print(f"PROMOTE-BLOCKER {b}")
    sys.exit(1)

# --- destination: idempotency / preservation of a previous release ---
dest = os.path.join(out_root, channel, CID)
expected_assets = dict(asset_hashes)  # file -> {sha256, bytes, role}
if sbom_info is not None:
    expected_assets["sbom.cdx.json"] = {"sha256": sbom_info["sha256"], "bytes": sbom_info["bytes"], "role": "sbom"}

def dest_matches():
    if not os.path.isdir(dest):
        return False, "destination exists but is not a directory"
    for fname, meta in expected_assets.items():
        p = os.path.join(dest, fname)
        if not os.path.isfile(p):
            return False, f"missing {fname}"
        d, s = sha256_and_bytes(p)
        if d != meta["sha256"] or s != meta["bytes"]:
            return False, f"{fname} digest differs (dest {d}/{s} != expected {meta['sha256']}/{meta['bytes']})"
    rel_path = os.path.join(dest, "RELEASE-MANIFEST.json")
    if not os.path.isfile(rel_path):
        return False, "RELEASE-MANIFEST.json missing"
    try:
        rel = json.load(open(rel_path, encoding="utf-8"))
    except Exception as exc:  # noqa: BLE001
        return False, f"RELEASE-MANIFEST.json unparseable ({exc})"
    if rel.get("candidate_id") != CID or rel.get("channel") != channel:
        return False, f"identity differs (channel/candidate mismatch)"
    if (rel.get("certification") or {}).get("sha256") != cert_sha:
        return False, "certification digest differs"
    rel_sbom = (rel.get("sbom") or {}).get("sha256") if rel.get("sbom") else None
    if rel_sbom != (sbom_info["sha256"] if sbom_info else None):
        return False, "sbom digest differs"
    rel_assets = {a.get("file"): a.get("sha256") for a in rel.get("assets", [])}
    want_assets = {f: m["sha256"] for f, m in expected_assets.items()}
    if rel_assets != want_assets:
        return False, "asset digest map in RELEASE-MANIFEST.json differs"
    return True, "identical digests/channel/certification"

if os.path.exists(dest):
    same, why = dest_matches()
    if same:
        gate("gate-destination-free", "PASS", f"destination already promoted identically (idempotent no-op): {dest}")
        print(f"PROMOTE result=IDEMPOTENT channel={channel} candidate={CID} dest={dest}")
        sys.exit(0)
    gate("gate-destination-free", "FAIL", f"destination exists with different identity ({why}); previous release preserved")
    print(f"PROMOTE result=REJECTED channel={channel} candidate={CID} dest={dest}")
    print(f"PROMOTE-REJECT gate-destination-free: existing {dest} differs ({why}); refusing to overwrite a previous release (AC#4)")
    sys.exit(1)
gate("gate-destination-free", "PASS", f"destination free: {dest}")

# --- stage exact copies, write RELEASE-MANIFEST, re-verify, install ---
stage = tempfile.mkdtemp(prefix="promote-stage-")
try:
    for fname in expected_assets:
        if fname == "sbom.cdx.json":
            shutil.copyfile(sbom_info["src_path"], os.path.join(stage, fname))
        else:
            shutil.copyfile(os.path.join(cand, fname), os.path.join(stage, fname))
    assets = [{"role": m["role"], "file": f, "sha256": m["sha256"], "bytes": m["bytes"]}
              for f, m in sorted(expected_assets.items())]
    promoted_at = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    native_target = native_art.get("target_real", "")
    release_manifest = {
        "release_manifest_version": 1,
        "kind": "bevy2d-editor-promoted-release",
        "promoted_at_utc": promoted_at,
        "channel": channel,
        "candidate_id": CID,
        "candidate_id_web": manifest.get("candidate_id_web"),
        "version": manifest.get("version"),
        "commit": manifest.get("commit"),
        "tree": manifest.get("tree"),
        "tree_state": manifest.get("tree_state"),
        "planned_tag": manifest.get("planned_tag"),
        "tag_exists": manifest.get("tag_exists"),
        "tag_commit": manifest.get("tag_commit"),
        "tag_points_at_head": manifest.get("tag_points_at_head"),
        "source_candidate_dir": cand_arg,
        "lockfiles": manifest.get("lockfiles"),
        "protocol_identity": manifest.get("protocol_identity"),
        "assets": assets,
        "assets_note": "exact promoted asset list; RELEASE-MANIFEST.json itself excluded (self-reference)",
        "certification": {
            "file": os.path.basename(cert_file),
            "sha256": cert_sha,
            "bytes": cert_bytes,
            "candidate_id": cert.get("candidate_id") if cert else None,
            "result_claimed": cert.get("result") if cert else None,
            "result_recomputed": recomputed,
            "surfaces": surfaces,
            "ended_at_utc": cert.get("ended_at_utc") if cert else None,
        },
        "sbom": ({"file": sbom_info["file"], "source_basename": sbom_info["source_basename"],
                  "sha256": sbom_info["sha256"], "bytes": sbom_info["bytes"],
                  "scope": sbom_info["scope"]} if sbom_info else None),
        "stable_blockers": list(blockers),
        "signature": {
            "status": "NOT_RUN",
            "detail": "no signer identity/policy configured in this repo (TASK-318 Sigstore pending an operator OIDC decision); SHA256SUMS and RELEASE-MANIFEST digests are integrity checksums, NOT a signature or attestation",
        },
        "publication": {
            "status": "NOT_PUBLISHED_LOCAL_DRAFT_ONLY",
            "next_steps": [
                f"tag: verify {manifest.get('planned_tag')} exists pointing at {manifest.get('commit')}; create it only if absent and authorized; NEVER move/reuse an existing tag (AC#2)",
                f"draft: gh release create {manifest.get('planned_tag')} --draft --title 'Bevy 2D Editor {manifest.get('planned_tag')}' --notes-file <notas> <exact assets from this RELEASE-MANIFEST, staged in {dest}>",
                "publish: only after explicit operator authorization, undraft the release (external action, not executed by promote-release.sh)",
                "verify remote: download the published assets to a clean dir, sha256sum -c SHA256SUMS, then scripts/verify-release-candidate.sh <dir> (AC#4)",
            ],
        },
        "platforms": {
            "native_target": native_target,
            "web_target": "wasm32-unknown-unknown",
            "not_run": "docs/distribution-plan.md §10.7 (macOS/Windows/musl NOT_RUN; preserve the previous release and never claim unexecuted platforms)",
        },
    }
    with open(os.path.join(stage, "RELEASE-MANIFEST.json"), "w", encoding="utf-8") as fh:
        json.dump(release_manifest, fh, indent=2, sort_keys=True)
        fh.write("\n")
    # Re-verify staged copies against the certified/manifest digests.
    for fname, meta in expected_assets.items():
        d, s = sha256_and_bytes(os.path.join(stage, fname))
        if d != meta["sha256"] or s != meta["bytes"]:
            print(f"PROMOTE result=REJECTED channel={channel} candidate={CID} dest={dest}")
            print(f"PROMOTE-REJECT staging-verify: staged {fname} digest mismatch after copy (internal error, nothing installed)")
            sys.exit(1)
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    if os.path.exists(dest):
        print(f"PROMOTE result=REJECTED channel={channel} candidate={CID} dest={dest}")
        print("PROMOTE-REJECT gate-destination-free: destination appeared during staging; previous release preserved")
        sys.exit(1)
    try:
        os.rename(stage, dest)
    except OSError:
        # Cross-device stage (e.g. /tmp tmpfs vs repo): copytree refuses
        # an existing dest, preserving the previous release on conflict.
        shutil.copytree(stage, dest)
        shutil.rmtree(stage, ignore_errors=True)
    stage = None
except SystemExit:
    raise
except Exception as exc:  # noqa: BLE001
    print(f"PROMOTE result=REJECTED channel={channel} candidate={CID} dest={dest}")
    print(f"PROMOTE-REJECT staging: {exc}")
    sys.exit(1)
finally:
    if stage is not None and os.path.isdir(stage):
        shutil.rmtree(stage, ignore_errors=True)

print(f"PROMOTE result=PROMOTED channel={channel} candidate={CID} dest={dest} assets={len(assets)}")
for b in blockers:
    print(f"PROMOTE-BLOCKER {b}")
PY
