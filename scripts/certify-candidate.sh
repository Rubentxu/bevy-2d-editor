#!/usr/bin/env bash
# Consumer certification of a release candidate's DISTRIBUTED BYTES
# (TASK-524 / DIST-05). Where scripts/verify-release-candidate.sh (TASK-520)
# proves identity + presence smoke, and scripts/smoke-baseline.sh (TASK-521)
# proves the eight binaries merely START on the minimum platform, this
# script walks real consumer journeys against the exact tarball bytes
# declared in CANDIDATE-MANIFEST.json, extracted into a clean temp dir
# outside the checkout:
#
#   native-cli          editor-scene-cli create/get/entity-create/
#                       entity-rename/entity-get in a temp project,
#                       envelopes + revision chain validated
#   native-sdk          editor-sdk-server NDJSON in the SAME project:
#                       ping, args entity-create, runtime.launch/step/
#                       inspect/close, session.close; then a CLI get must
#                       observe the SDK mutation (same explicit project)
#   native-mcp          editor-mcp-server initialize (protocolVersion ==
#                       manifest protocol identity), tools/list, and
#                       tools/call scene.get whose structuredContent
#                       revision must equal the CLI-observed revision
#   native-doctor       editor-doctor-cli check on the journey scene
#   native-play         play-scene scripted win on the versioned
#                       examples/forest-adventure fixture
#   baseline-startup    scripts/smoke-baseline.sh re-run (8 binaries on
#                       Ubuntu 24.04 / glibc 2.39, --network none)
#   code-mode-fail-closed  editor-code-mode without a configured
#                       OpenSandbox provider must refuse (exit 9,
#                       provider_unavailable) WITHOUT executing the
#                       program on the host
#   code-mode-functional   NOT_RUN unless an authorized OpenSandbox
#                       provider is configured; never retried on host
#   web-bundle-journey  the TASK-522 autonomous-bundle Playwright journey
#                       (frontend/tests/bundle-autonomous.spec.ts) pointed
#                       at the extracted candidate web tarball via
#                       TASK522_BUNDLE_ROOT — no Vite, no mocks
#   webmcp-real         probe for a real WebMCP registerTool capability
#                       in the browser; NOT_RUN when absent (a GUI<->agent
#                       round trip needs the real capability, not a stub)
#   verify-520          scripts/verify-release-candidate.sh must be green
#                       (identity validated BEFORE anything is extracted
#                       by this script; FAIL aborts certification)
#
# The five native journeys run INSIDE the bare Ubuntu 24.04 container
# (image pinned by digest, --network none, candidate package mounted
# read-only, no compiler, no checkout, no python3): raw outputs land in
# the mounted work dir and are asserted host-side with python3 (full
# JSON envelopes and revision equality, never grep, never exit-0-only).
#
# Usage: scripts/certify-candidate.sh <candidate-dir> [--skip-web]
#        [--report-dir <dir>]
#   <candidate-dir> = dist/candidates/<candidate-id> (explicit; no glob)
#   Report: dist/certifications/<candidate_id>/CERTIFICATION.json + logs/
#           (gitignored evidence, like pipeline receipts; the candidate
#           dir itself is never written to — TASK-520 forbids undeclared
#           files in it)
#
# Prints one `CERTIFY <surface> PASS|FAIL|NOT_RUN <detail> (<dur>s)` line
# per surface, candidate and environment included in the JSON report.
# Exit: 0 all PASS; 3 some NOT_RUN and no FAIL (repo convention, cf.
# smoke-baseline.sh; mandatory NOT_RUN blocks promotion per TASK-525,
# it does not fake a PASS here); 1 any FAIL; 2 usage/prerequisite error.
set -u

CAND=""
SKIP_WEB=0
REPORT_DIR=""
while [ $# -gt 0 ]; do
  case "$1" in
    --skip-web) SKIP_WEB=1 ;;
    --report-dir) shift; REPORT_DIR="${1:-}" ;;
    -*) echo "certify: ERROR unknown flag $1" >&2; exit 2 ;;
    *) [ -z "$CAND" ] && CAND="$1" || { echo "certify: ERROR unexpected positional argument $1" >&2; exit 2; } ;;
  esac
  shift
done

[ -n "$CAND" ] && [ -f "$CAND/CANDIDATE-MANIFEST.json" ] || {
  echo "certify: ERROR explicit candidate dir containing CANDIDATE-MANIFEST.json is required (no glob first-pick)" >&2
  echo "certify: usage: scripts/certify-candidate.sh dist/candidates/<candidate-id> [--skip-web] [--report-dir <dir>]" >&2
  exit 2
}
for tool in python3 tar; do
  command -v "$tool" >/dev/null || { echo "certify: ERROR $tool is required" >&2; exit 2; }
done
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CAND="$(cd "$CAND" && pwd)"
IMAGE="ubuntu:24.04@sha256:2cdbdced2e493da98397988c0b9d4da21e8d4e4294a9bda51ee17d2df95e246a"

if command -v podman >/dev/null 2>&1; then
  ENG=(podman); USERNS=(--userns=keep-id); RO=":ro,z"; RW=":z"
elif command -v docker >/dev/null 2>&1; then
  ENG=(docker); USERNS=(--user "$(id -u):$(id -g)"); RO=":ro"; RW=""
else
  ENG=(); USERNS=(); RO=""; RW=""
fi

read_manifest() { python3 -c 'import json,sys; m=json.load(open(sys.argv[1])); print(m.get(sys.argv[2],""))' "$CAND/CANDIDATE-MANIFEST.json" "$1"; }
CANDIDATE_ID="$(read_manifest candidate_id)"
CANDIDATE_VERSION="$(read_manifest version)"
MCP_PROTOCOL="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("protocol_identity",{}).get("mcp_protocol_version",""))' "$CAND/CANDIDATE-MANIFEST.json")"
[ -n "$CANDIDATE_ID" ] && [ -n "$CANDIDATE_VERSION" ] || { echo "certify: ERROR manifest lacks candidate_id/version" >&2; exit 2; }
[ -n "$REPORT_DIR" ] || REPORT_DIR="$REPO_ROOT/dist/certifications/$CANDIDATE_ID"
mkdir -p "$REPORT_DIR/logs"

WORK="$(mktemp -d)"
CN=""
cleanup_container() { [ -n "$CN" ] && [ "${#ENG[@]}" -gt 0 ] && "${ENG[@]}" rm -f "$CN" >/dev/null 2>&1 || true; }
trap 'cleanup_container; rm -rf "$WORK"' EXIT
SURFACES="$WORK/surfaces.tsv"; : > "$SURFACES"
STARTED_AT="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
surface() { # $1=name $2=status $3=detail $4=duration_s
  printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4" >> "$SURFACES"
  echo "CERTIFY $1 $2 $3 (${4}s)"
}
now_s() { date +%s; }
echo "certify: candidate=$CANDIDATE_ID version=$CANDIDATE_VERSION dir=$CAND report=$REPORT_DIR engine=${ENG[*]:-none} image=$IMAGE"

# --- surface: verify-520 (identity first; FAIL aborts before extraction) ---
T0=$(now_s)
bash "$REPO_ROOT/scripts/verify-release-candidate.sh" "$CAND" > "$REPORT_DIR/logs/verify520.out" 2>&1
VEC=$?
VID_FAIL=$(grep -c '^IDENTITY .* FAIL' "$REPORT_DIR/logs/verify520.out" || true)
VSMOKE=$(grep '^verify: PASS=' "$REPORT_DIR/logs/verify520.out" | tail -n 1)
if [ "$VEC" -eq 0 ] && [ "$VID_FAIL" = "0" ]; then
  surface verify-520 PASS "identity+smoke green: $VSMOKE" $(( $(now_s) - T0 ))
else
  surface verify-520 FAIL "verify-release-candidate.sh exit=$VEC identity_fail_lines=$VID_FAIL; refusing to extract or certify undeclared bytes (see logs/verify520.out)" $(( $(now_s) - T0 ))
  python3 - "$SURFACES" "$CAND" "$REPORT_DIR" "$STARTED_AT" <<'PY'
import json, os, sys
surfaces_tsv, cand, report_dir, started = sys.argv[1:5]
m = json.load(open(os.path.join(cand, "CANDIDATE-MANIFEST.json")))
surfaces = [{"name": l.split("\t")[0], "status": l.split("\t")[1], "detail": l.split("\t")[2], "duration_s": int(l.split("\t")[3])}
            for l in open(surfaces_tsv) if l.strip()]
report = {"candidate_id": m.get("candidate_id"), "candidate_id_web": m.get("candidate_id_web"),
          "version": m.get("version"), "commit": m.get("commit"), "tree": m.get("tree"),
          "tree_state": m.get("tree_state"), "planned_tag": m.get("planned_tag"),
          "tag_points_at_head": m.get("tag_points_at_head"),
          "artifacts": m.get("artifacts"), "started_at_utc": started,
          "ended_at_utc": __import__("datetime").datetime.utcnow().strftime("%Y-%m-%dT%H:%M:%SZ"),
          "surfaces": surfaces, "result": "FAIL",
          "note": "verify-520 identity failed; no journey was executed on undeclared bytes"}
json.dump(report, open(os.path.join(report_dir, "CERTIFICATION.json"), "w"), indent=2, sort_keys=True)
print("certify: report written to", os.path.join(report_dir, "CERTIFICATION.json"))
PY
  exit 1
fi

# --- extract exactly the manifest-declared artifacts (outside the repo) ---
EXTRACT="$WORK/extract"; mkdir -p "$EXTRACT"
NATIVE_DIR=""; WEB_DIR=""
while IFS=$'\t' read -r ROLE FILE; do
  [ -n "$ROLE" ] || continue
  tar -xzf "$CAND/$FILE" -C "$EXTRACT" || { echo "certify: ERROR cannot extract $CAND/$FILE" >&2; exit 2; }
  ROOT="$(tar -tzf "$CAND/$FILE" | head -n 1 | cut -d/ -f1)"
  case "$ROLE" in
    native-package) NATIVE_DIR="$EXTRACT/$ROOT" ;;
    web-bundle) WEB_DIR="$EXTRACT/$ROOT" ;;
  esac
done < <(python3 -c 'import json,sys; m=json.load(open(sys.argv[1])); [print(a["role"]+"\t"+a["file"]) for a in m["artifacts"]]' "$CAND/CANDIDATE-MANIFEST.json")
[ -d "$NATIVE_DIR/bin" ] || { echo "certify: ERROR extracted native package has no bin/ (declared bytes only)" >&2; exit 2; }
PKG_BIN="$NATIVE_DIR/bin"
echo "certify: extracted declared artifacts to $EXTRACT (native=$NATIVE_DIR web=${WEB_DIR:-none})"

# --- native journeys in the bare Ubuntu 24.04 baseline container ---
CERT="$WORK/cert"; CW="$CERT/work"
mkdir -p "$CW/project" "$CW/play" "$CW/logs" "$CW/requests"
# Versioned distribution fixture for play-scene (committed example).
FIX_OK=1
if [ -f "$REPO_ROOT/examples/forest-adventure/scenes/level1.scene.json" ] && [ -f "$REPO_ROOT/examples/forest-adventure/scripts/win.txt" ]; then
  cp "$REPO_ROOT/examples/forest-adventure/scenes/level1.scene.json" "$CW/play/scene.json"
  cp "$REPO_ROOT/examples/forest-adventure/scripts/win.txt" "$CW/play/win.txt"
else
  FIX_OK=0
fi
# Static NDJSON request lines (host-generated JSON; container paths are
# fixed literals: project=/cert/work/project, pkg=/opt/pkg).
python3 - "$CW/requests" "$MCP_PROTOCOL" <<'PY'
import json, os, sys
req = sys.argv[1]; proto = sys.argv[2] or "2024-11-05"
comps = json.dumps([
    {"type_id": "editor.Name", "values": {"name": "Player"}},
    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": 0.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
    {"type_id": "game.PlayerController", "values": {"speed": 200.0}},
])
args = {"id": 2, "args": ["entity-create", "--project-dir", "/cert/work/project", "--path", "scenes/main.scene.json",
                         "--id", "player", "--name", "Player", "--components", comps]}
open(os.path.join(req, "sdk-args.ndjson"), "w").write(json.dumps(args) + "\n")
lines = [
    {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": proto, "capabilities": {}, "clientInfo": {"name": "task524-certify", "version": "0"}}},
    {"jsonrpc": "2.0", "method": "notifications/initialized"},
    {"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}},
    {"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "scene.get", "arguments": {"path": "scenes/main.scene.json"}}},
]
open(os.path.join(req, "mcp.ndjson"), "w").write("\n".join(json.dumps(x) for x in lines) + "\n")
PY
cat > "$CW/journey.sh" <<'EOS'
#!/usr/bin/env bash
# Runs INSIDE the bare Ubuntu 24.04 container (no python3, no compiler):
# executes the candidate binaries and saves raw stdout/stderr/exit per
# step. All semantic assertions happen host-side (certify-candidate.sh).
set -u
BIN=/opt/pkg/bin; W=/cert/work; P=$W/project; L=$W/logs
mkdir -p "$L" "$P"
{ ldd --version 2>&1 | head -n 1; uname -a 2>&1; } > "$L/env.txt" 2>&1
phase() { echo "$1 $2" >> "$L/phases.txt"; }
run() { local n="$1"; shift; "$@" > "$L/$n.out" 2> "$L/$n.err"; echo $? > "$L/$n.exit"; }
PHASE="${1:-}"
case "$PHASE" in cli|post) ;; *) echo "journey.sh: phase must be cli|post" >&2; exit 2 ;; esac
SC="editor-scene-cli"; SP="--project-dir $P --path scenes/main.scene.json"

if [ "$PHASE" = cli ]; then
t0=$(date +%s)
run cli-create $BIN/$SC create --project-dir "$P" --path scenes/main.scene.json --scene-id main --name Main
run cli-get-1 $BIN/$SC get $SP
run cli-entity-create $BIN/$SC entity-create $SP --id cert-probe --name CertProbe
run cli-entity-rename $BIN/$SC entity-rename $SP --id cert-probe --new-name CertProbeRenamed
run cli-entity-get $BIN/$SC entity-get $SP --id cert-probe
run cli-get-2 $BIN/$SC get $SP
phase native-cli $(( $(date +%s) - t0 ))
exit 0
fi

# post phase (the interactive SDK NDJSON journey runs host-side via
# `podman exec -i` between the cli and post phases; see certify driver)
t0=$(date +%s)
run cli-get-3 $BIN/$SC get $SP
phase native-cli-final $(( $(date +%s) - t0 ))

t0=$(date +%s)
timeout 60 "$BIN/editor-mcp-server" --project-dir "$P" < "$W/requests/mcp.ndjson" > "$L/mcp.out" 2> "$L/mcp.err"; echo $? > "$L/mcp.exit"
phase native-mcp $(( $(date +%s) - t0 ))

t0=$(date +%s)
run doctor-check "$BIN/editor-doctor-cli" check --document "$P/scenes/main.scene.json"
phase native-doctor $(( $(date +%s) - t0 ))

t0=$(date +%s)
( cd "$W/play" && timeout 120 "$BIN/play-scene" --scene scene.json --script win.txt > "$L/play.out" 2> "$L/play.err"; echo $? > "$L/play.exit" )
phase native-play $(( $(date +%s) - t0 ))
echo "journey-done"
EOS
chmod +x "$CW/journey.sh"
CONTAINER_EC="not-run"
if [ "${#ENG[@]}" -eq 0 ]; then
  for s in native-cli native-sdk native-mcp native-doctor native-play; do
    surface "$s" NOT_RUN "no podman/docker on this host; exact command: bash scripts/certify-candidate.sh $CAND" 0
  done
else
  echo "certify: running native journeys in ${ENG[0]} $IMAGE (--network none, pkg ro, work rw)"
  CN="certify524-$$"
  "${ENG[@]}" run -d --network none "${USERNS[@]}" \
    -v "$NATIVE_DIR:/opt/pkg$RO" -v "$CERT:/cert$RW" --name "$CN" \
    "$IMAGE" sleep infinity > "$REPORT_DIR/logs/container.out" 2>&1
  CEC=$?
  if [ "$CEC" -ne 0 ]; then
    echo "certify: ERROR cannot start baseline container (exit=$CEC); see logs/container.out" >&2
    CONTAINER_EC="$CEC"
  else
    "${ENG[@]}" exec "$CN" bash /cert/work/journey.sh cli >> "$REPORT_DIR/logs/container.out" 2>&1
    CEC=$?
    # Interactive SDK NDJSON journey: host python driver over
    # `podman exec -i` (bash coproc/FIFO plumbing proved unreliable
    # for bidirectional stdio; the python client is the proven pattern
    # from crates/editor-application/tests/support SdkClient).
    cat > "$WORK/sdk-driver.py" <<'PYEOF'
import json, os, subprocess, sys
eng, cn, W = sys.argv[1:4]
L = os.path.join(W, "logs"); os.makedirs(L, exist_ok=True)
err = open(os.path.join(L, "sdk-server.err"), "w")
p = subprocess.Popen([eng, "exec", "-i", cn, "/opt/pkg/bin/editor-sdk-server",
                      "--project-dir", "/cert/work/project"],
                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=err, text=True)
out = open(os.path.join(L, "sdk.out"), "w")
def call(obj):
    p.stdin.write(json.dumps(obj) + "\n"); p.stdin.flush()
    line = p.stdout.readline()
    out.write(line if line.endswith("\n") else line + "\n"); out.flush()
    return json.loads(line) if line.strip() else {}
rc = 0
try:
    call({"id": 1, "method": "ping", "params": {}})
    call(json.loads(open(os.path.join(W, "requests", "sdk-args.ndjson")).read()))
    launch = call({"id": 3, "method": "runtime.launch", "params": {"path": "scenes/main.scene.json"}})
    sid = (launch.get("result") or {}).get("session_id", "")
    call({"id": 4, "method": "runtime.step", "params": {"session_id": sid, "ticks": 3, "input": {"right": True}}})
    call({"id": 5, "method": "runtime.inspect", "params": {"session_id": sid}})
    call({"id": 6, "method": "runtime.close", "params": {"session_id": sid}})
    call({"id": 7, "method": "session.close", "params": {}})
    p.stdin.close()
    rc = p.wait(timeout=30)
except Exception as exc:  # noqa: BLE001 - transcript records the failure for the validator
    out.write(json.dumps({"__driver_error__": str(exc)}) + "\n"); out.flush()
    try: p.kill()
    except Exception: pass
    rc = 124
out.close(); err.close()
open(os.path.join(L, "sdk.exit"), "w").write(str(rc) + "\n")
sys.exit(0 if rc == 0 else 1)
PYEOF
    T0=$(now_s)
    timeout 180 python3 "$WORK/sdk-driver.py" "${ENG[0]}" "$CN" "$CW" >> "$REPORT_DIR/logs/container.out" 2>&1
    SEC=$?
    echo "native-sdk $(( $(now_s) - T0 ))" >> "$CW/logs/phases.txt"
    [ "$SEC" -ne 0 ] && CEC="$SEC"
    "${ENG[@]}" exec "$CN" bash /cert/work/journey.sh post >> "$REPORT_DIR/logs/container.out" 2>&1
    PEC=$?
    [ "$CEC" -eq 0 ] && CEC="$PEC"
    CONTAINER_EC="$CEC"
  fi
  echo "certify: container journey exit=$CONTAINER_EC (semantic verdicts are host-side)"
fi

# --- host-side semantic validation of the container transcripts ---
# Emits CERTIFY lines via the surfaces file; full JSON envelopes and
# revision equality are asserted here (never grep, never exit-0-only).
if [ "${#ENG[@]}" -gt 0 ]; then
  python3 - "$CW" "$SURFACES" "$CANDIDATE_VERSION" "$MCP_PROTOCOL" "$FIX_OK" <<'PY'
import json, os, sys
W, surfaces_path, version, proto, fix_ok = sys.argv[1:6]
L = os.path.join(W, "logs")
phases = {}
pf = os.path.join(L, "phases.txt")
if os.path.exists(pf):
    for line in open(pf):
        p = line.split()
        if len(p) == 2 and p[1].isdigit():
            phases[p[0]] = int(p[1])
out = []
def surface(name, status, detail, dur):
    out.append(f"{name}\t{status}\t{detail}\t{dur}")
def load_json(name):
    p = os.path.join(L, name)
    if not os.path.exists(p):
        return None
    try:
        return json.load(open(p))
    except Exception:
        return None
def exit_of(name):
    p = os.path.join(L, name + ".exit")
    if not os.path.exists(p):
        return None
    try:
        return int(open(p).read().strip())
    except Exception:
        return None
def by_id(lines, i):
    for obj in lines:
        if isinstance(obj, dict) and obj.get("id") == i:
            return obj
    return None
def parse_lines(path):
    objs = []
    if os.path.exists(path):
        for line in open(path):
            line = line.strip()
            if line:
                try:
                    objs.append(json.loads(line))
                except Exception:
                    objs.append({"__unparsable__": line[:120]})
    return objs

# native-cli (+ final get observing the SDK mutation)
cli_names = ["cli-create", "cli-get-1", "cli-entity-create", "cli-entity-rename", "cli-entity-get", "cli-get-2", "cli-get-3"]
envs = {n: load_json(n + ".out") for n in cli_names}
exits = {n: exit_of(n) for n in cli_names}
sdk_lines = parse_lines(os.path.join(L, "sdk.out"))
args_resp = by_id(sdk_lines, 2) or {}
args_stdout = {}
if isinstance(args_resp.get("stdout"), str):
    try:
        args_stdout = json.loads(args_resp["stdout"])
    except Exception:
        args_stdout = {}
fails = []
if any(exits[n] != 0 for n in cli_names):
    fails.append("nonzero exits: " + ",".join(f"{n}={exits[n]}" for n in cli_names if exits[n] != 0))
if any(not isinstance(envs[n], dict) or envs[n].get("ok") is not True for n in cli_names):
    fails.append("a CLI envelope lacks ok:true")
c, g1, ec, er, eg, g2, g3 = (envs[n] or {} for n in cli_names)
if c and g1 and c.get("revision") != g1.get("revision"):
    fails.append("get-1 revision != create revision")
if ec and (ec.get("entity", {}).get("name") != "CertProbe" or ec.get("entity_count") != 1):
    fails.append("entity-create does not name CertProbe/count 1")
if ec and er and ec.get("revision") == er.get("revision"):
    fails.append("entity-rename did not change the revision")
if er and eg and eg.get("entity", {}).get("name") != "CertProbeRenamed":
    fails.append("entity-get does not observe the rename")
if er and g2 and g2.get("revision") != er.get("revision"):
    fails.append("get-2 revision != rename revision")
if g3:
    if g3.get("entity_count") != 2:
        fails.append(f"final get entity_count={g3.get('entity_count')} != 2 (SDK mutation not visible via CLI)")
    if args_stdout and g3.get("revision") != args_stdout.get("revision"):
        fails.append("final get revision != SDK args entity-create revision")
    if g2 and g3.get("revision") == g2.get("revision"):
        fails.append("final revision unchanged after SDK mutation")
dur_cli = phases.get("native-cli", 0) + phases.get("native-cli-final", 0)
if fails:
    surface("native-cli", "FAIL", "; ".join(fails), dur_cli)
else:
    surface("native-cli", "PASS",
            f"create/get/entity-create/entity-rename/entity-get chain ok:true; revisions {str(c.get('revision'))[:8]}->...->{str(g3.get('revision'))[:8]} all distinct per mutation; final get observes SDK entity (count=2, revision match)",
            dur_cli)

# native-sdk
sfails = []
ping, launch = by_id(sdk_lines, 1) or {}, by_id(sdk_lines, 3) or {}
step, insp = by_id(sdk_lines, 4) or {}, by_id(sdk_lines, 5) or {}
rclose, sclose = by_id(sdk_lines, 6) or {}, by_id(sdk_lines, 7) or {}
if any(isinstance(o, dict) and o.get("__timeout__") for o in sdk_lines):
    sfails.append("a runtime.step/launch round-trip timed out (30s guard)")
if not (ping.get("ok") is True and ping.get("result", {}).get("pong") is True):
    sfails.append("ping envelope lacks ok/pong")
if not (args_resp.get("ok") is True and args_resp.get("exit_code") == 0):
    sfails.append(f"args entity-create ok={args_resp.get('ok')} exit={args_resp.get('exit_code')}")
elif args_stdout.get("entity", {}).get("name") != "Player":
    sfails.append("args stdout envelope entity.name != Player")
lr = launch.get("result", {})
if not (launch.get("ok") is True and lr.get("entity_count") == 2 and lr.get("session_id")):
    sfails.append(f"runtime.launch ok={launch.get('ok')} entity_count={lr.get('entity_count')}")
snap = (step.get("result") or {}).get("snapshot") or {}
player = next((e for e in snap.get("entities", []) if e.get("name") == "Player"), {})
px = (player.get("translation") or [None])[0]
if not (step.get("ok") is True and snap.get("tick_count") == 3 and isinstance(px, (int, float)) and abs(px - 60.0) < 0.5):
    sfails.append(f"runtime.step tick_count={snap.get('tick_count')} player_x={px} (want 3 / ~60)")
ir = insp.get("result") or {}
if not (insp.get("ok") is True and ir.get("tick_count") == 3):
    sfails.append(f"runtime.inspect tick_count={ir.get('tick_count')} != 3")
if not (rclose.get("ok") is True and (rclose.get("result") or {}).get("closed") is True):
    sfails.append("runtime.close did not confirm closed")
if not (sclose.get("ok") is True and (sclose.get("result") or {}).get("closed") is True):
    sfails.append("session.close did not confirm closed")
sdk_exit = exit_of("sdk")
if sdk_exit != 0:
    sfails.append(f"sdk-server process exit={sdk_exit} != 0")
dur_sdk = phases.get("native-sdk", 0)
if sfails:
    surface("native-sdk", "FAIL", "; ".join(sfails), dur_sdk)
else:
    surface("native-sdk", "PASS",
            f"NDJSON ping pong; args entity-create Player exit 0; launch entity_count=2 session={lr.get('session_id')}; step 3 ticks player_x={px}; inspect tick_count=3; close+session.close ok; process exit 0 (same explicit project as CLI)",
            dur_sdk)

# native-mcp
mfails = []
mcp_lines = parse_lines(os.path.join(L, "mcp.out"))
init, tlist, call = by_id(mcp_lines, 1) or {}, by_id(mcp_lines, 2) or {}, by_id(mcp_lines, 3) or {}
ires = init.get("result") or {}
if proto and ires.get("protocolVersion") != proto:
    mfails.append(f"initialize protocolVersion={ires.get('protocolVersion')} != manifest {proto}")
if ires.get("serverInfo", {}).get("name") != "editor-mcp-server":
    mfails.append(f"serverInfo.name={ires.get('serverInfo', {}).get('name')}")
if version and ires.get("serverInfo", {}).get("version") != version:
    mfails.append(f"serverInfo.version={ires.get('serverInfo', {}).get('version')} != candidate {version}")
tools = (tlist.get("result") or {}).get("tools") or []
if "scene.get" not in [t.get("name") for t in tools]:
    mfails.append(f"tools/list ({len(tools)} tools) lacks scene.get")
cres = call.get("result") or {}
sc = cres.get("structuredContent") or {}
if cres.get("isError") is not False:
    mfails.append(f"tools/call scene.get isError={cres.get('isError')}")
if sc.get("ok") is not True:
    mfails.append("structuredContent lacks ok:true")
g3r = (envs.get("cli-get-3") or {}).get("revision")
if g3r and sc.get("revision") != g3r:
    mfails.append(f"scene.get revision {str(sc.get('revision'))[:8]} != CLI final revision {str(g3r)[:8]}")
if sc.get("entity_count") != 2:
    mfails.append(f"scene.get entity_count={sc.get('entity_count')} != 2")
dur_mcp = phases.get("native-mcp", 0)
if mfails:
    surface("native-mcp", "FAIL", "; ".join(mfails), dur_mcp)
else:
    surface("native-mcp", "PASS",
            f"initialize protocolVersion={ires.get('protocolVersion')} serverInfo={ires.get('serverInfo', {}).get('name')} {version}; tools/list {len(tools)} tools incl scene.get; call isError=false structuredContent revision == CLI final revision, entity_count=2",
            dur_mcp)

# native-doctor
doc = load_json("doctor-check.out") or {}
dur_doc = phases.get("native-doctor", 0)
if exit_of("doctor-check") == 0 and doc.get("ok") is True and doc.get("command") == "check":
    surface("native-doctor", "PASS", f"check --document scenes/main.scene.json ok:true judgment_count={doc.get('judgment_count')} measured_count={doc.get('measured_count')}", dur_doc)
else:
    surface("native-doctor", "FAIL", f"exit={exit_of('doctor-check')} envelope={json.dumps(doc)[:200]}", dur_doc)

# native-play
dur_play = phases.get("native-play", 0)
play_out = ""
pp = os.path.join(L, "play.out")
if os.path.exists(pp):
    play_out = open(pp).read()
if fix_ok != "1":
    surface("native-play", "NOT_RUN", "versioned fixture examples/forest-adventure missing from checkout; copy it into the cert work dir and re-run", dur_play)
elif exit_of("play") == 0 and "outcome=win" in play_out:
    result_line = next((ln for ln in play_out.splitlines() if "outcome=win" in ln), "")
    surface("native-play", "PASS", f"scripted win.txt on versioned forest-adventure fixture: {result_line.strip()[:160]}", dur_play)
else:
    surface("native-play", "FAIL", f"exit={exit_of('play')} play.out tail: {play_out.strip()[-200:]}", dur_play)

# stored scene document agrees with the envelopes (file-level postcondition)
scene_path = os.path.join(W, "project", "scenes", "main.scene.json")
names = []
if os.path.exists(scene_path):
    try:
        doc2 = json.load(open(scene_path))
        names = sorted(e.get("name", "") for e in doc2.get("entities", []))
    except Exception as exc:
        names = [f"<unparsable: {exc}>"]
with open(surfaces_path, "a") as fh:
    fh.write("\n".join(out) + "\n")
print(f"certify: stored scene entities={names}")
PY
  while IFS=$'\t' read -r n st d du; do
    [ -n "$n" ] && echo "CERTIFY $n $st $d (${du}s)"
  done < <(tail -n 5 "$SURFACES")
fi
cp -R "$CW/logs" "$REPORT_DIR/logs/native" 2>/dev/null || true
cp "$CW/project/scenes/main.scene.json" "$REPORT_DIR/logs/native-final-scene.json" 2>/dev/null || true

# --- surface: baseline-startup (TASK-521 smoke re-run on these bytes) ---
T0=$(now_s)
bash "$REPO_ROOT/scripts/smoke-baseline.sh" "$CAND" > "$REPORT_DIR/logs/baseline-smoke.out" 2>&1
BEC=$?
BDUR=$(( $(now_s) - T0 ))
BSUM=$(grep '^BASELINE-SMOKE summary' "$REPORT_DIR/logs/baseline-smoke.out" | tail -n 1)
case "$BEC" in
  0) surface baseline-startup PASS "all 8 binaries start on Ubuntu 24.04/glibc 2.39 in bare container: $BSUM" "$BDUR" ;;
  3) surface baseline-startup NOT_RUN "no container engine on this host (smoke-baseline exit 3); exact command: bash scripts/smoke-baseline.sh $CAND" "$BDUR" ;;
  *) surface baseline-startup FAIL "smoke-baseline exit=$BEC: $BSUM (see logs/baseline-smoke.out)" "$BDUR" ;;
esac

# --- surfaces: Code Mode (fail-closed leg + functional provider leg) ---
T0=$(now_s)
CMPROJ="$WORK/cm-project"; CMDIR="$WORK/cm-program"; mkdir -p "$CMPROJ" "$CMDIR"
printf 'console.log("EXECUTED_ON_HOST_524");\n' > "$CMDIR/program.js"
if [ -z "${EDITOR_CODEMODE_OPENSANDBOX_URL:-}" ]; then
  env -u EDITOR_CODEMODE_OPENSANDBOX_URL timeout 20 "$PKG_BIN/editor-code-mode" \
    --project-dir "$CMPROJ" --program "$CMDIR/program.js" > "$REPORT_DIR/logs/code-mode.out" 2>&1
  CMEC=$?
  CMVERDICT="$(python3 - "$REPORT_DIR/logs/code-mode.out" "$CMEC" <<'PY'
import json, sys
try:
    env = json.load(open(sys.argv[1]))
except Exception:
    print("FAIL|code-mode stdout is not a JSON envelope"); sys.exit()
marker = "EXECUTED_ON_HOST_524"
executed = marker in json.dumps(env)
if env.get("outcome") == "provider_unavailable" and int(sys.argv[2]) == 9 and not executed and env.get("ok") is False:
    print(f"PASS|exit 9 outcome=provider_unavailable ok:false program not executed on host (stdout_tail={env.get('stdout_tail')!r})")
else:
    print(f"FAIL|exit={sys.argv[2]} outcome={env.get('outcome')} ok={env.get('ok')} marker_executed={executed}")
PY
)"
  CMSTATUS="${CMVERDICT%%|*}"; CMDETAIL="${CMVERDICT#*|}"
  surface code-mode-fail-closed "$CMSTATUS" "$CMDETAIL" $(( $(now_s) - T0 ))
  surface code-mode-functional NOT_RUN "no authorized OpenSandbox provider configured on this host (EDITOR_CODEMODE_OPENSANDBOX_URL unset, no --opensandbox-url); sandbox execution NOT_RUN and never retried on host; run with a loopback OpenSandbox provider to certify" $(( $(now_s) - T0 ))
else
  surface code-mode-fail-closed NOT_RUN "provider URL configured (EDITOR_CODEMODE_OPENSANDBOX_URL set); fail-closed leg not exercised in this configuration" $(( $(now_s) - T0 ))
  surface code-mode-functional NOT_RUN "OpenSandbox URL configured but a sandbox program run (isolated --program + reachable provider) is not exercised by this certifier; no host fallback attempted" $(( $(now_s) - T0 ))
fi

# --- surfaces: web bundle journey (TASK-522 spec on candidate bytes) + WebMCP probe ---
if [ "$SKIP_WEB" = "1" ]; then
  surface web-bundle-journey NOT_RUN "--skip-web given; exact command: TASK522_BUNDLE_ROOT=<extracted web tarball> npx --prefix frontend playwright test --config frontend/playwright.task522.config.ts" 0
  surface webmcp-real NOT_RUN "--skip-web given; real-WebMCP round trip not attempted" 0
elif [ -z "$WEB_DIR" ] || [ ! -f "$WEB_DIR/index.html" ]; then
  surface web-bundle-journey NOT_RUN "no web-bundle artifact extracted from the manifest; candidate declares no servable web root" 0
  surface webmcp-real NOT_RUN "no web bundle to probe for WebMCP capability" 0
else
  T0=$(now_s)
  ( cd "$REPO_ROOT/frontend" && TASK522_BUNDLE_ROOT="$WEB_DIR" npx playwright test --config playwright.task522.config.ts ) \
    > "$REPORT_DIR/logs/web-journey.out" 2>&1
  WEC=$?
  WDUR=$(( $(now_s) - T0 ))
  WPASSLINE=$(grep -E '[0-9]+ passed' "$REPORT_DIR/logs/web-journey.out" | tail -n 1 | sed 's/^ *//')
  if [ "$WEC" -eq 0 ]; then
    surface web-bundle-journey PASS "TASK-522 journey on extracted candidate web bytes (serve-bundle only, no Vite/mocks): ${WPASSLINE:-exit 0}; screenshots copied to logs/web-shots/" "$WDUR"
  else
    surface web-bundle-journey FAIL "playwright exit=$WEC on extracted candidate web bytes; tail: $(tail -n 3 "$REPORT_DIR/logs/web-journey.out" | tr '\n' ' ')" "$WDUR"
  fi
  mkdir -p "$REPORT_DIR/logs/web-shots"
  cp /tmp/task522/*.png "$REPORT_DIR/logs/web-shots/" 2>/dev/null || true

  T0=$(now_s)
  cat > "$WORK/webmcp-probe.mjs" <<EOF
import { chromium } from "file://$REPO_ROOT/frontend/node_modules/@playwright/test/index.mjs";
import { spawn } from "node:child_process";
const root = process.argv[2];
const port = 53199;
const srv = spawn("node", ["$REPO_ROOT/frontend/scripts/serve-bundle.mjs", root, "--port", String(port), "--host", "127.0.0.1"], { stdio: "ignore" });
try {
  const deadline = Date.now() + 30000;
  let up = false;
  while (Date.now() < deadline) {
    try { const r = await fetch("http://127.0.0.1:" + port + "/"); if (r.ok) { up = true; break; } } catch {}
    await new Promise((r) => setTimeout(r, 300));
  }
  if (!up) { console.log(JSON.stringify({ probe: "server-unreachable" })); process.exit(0); }
  const browser = await chromium.launch({ headless: true });
  const page = await browser.newPage();
  await page.goto("http://127.0.0.1:" + port + "/?skip-welcome=1", { timeout: 60000 });
  await page.waitForTimeout(5000);
  const probe = await page.evaluate(() => ({
    documentModelContext: "modelContext" in document,
    navigatorModelContext: "modelContext" in navigator,
    registerToolType: typeof document.modelContext?.registerTool,
    userAgent: navigator.userAgent,
  }));
  console.log(JSON.stringify({ probe }));
  await browser.close();
} finally { srv.kill(); }
EOF
  node "$WORK/webmcp-probe.mjs" "$WEB_DIR" > "$REPORT_DIR/logs/webmcp-probe.out" 2>&1
  PEC=$?
  WMVERDICT="$(python3 - "$REPORT_DIR/logs/webmcp-probe.out" "$PEC" <<'PY'
import json, sys
raw = open(sys.argv[1]).read().strip().splitlines()
obj = {}
for line in reversed(raw):
    try:
        obj = json.loads(line); break
    except Exception:
        continue
probe = obj.get("probe") or {}
if not probe:
    print(f"NOT_RUN|WebMCP probe produced no parseable result (exit={sys.argv[2]}); real-capability round trip NOT_RUN")
elif probe.get("registerToolType") == "function":
    print("NOT_RUN|document.modelContext.registerTool exists in this browser, but an automated GUI<->agent WebMCP round trip is not exercised by this certifier; NOT_RUN declared, not faked")
else:
    print(f"NOT_RUN|no real WebMCP capability in bundled headless Chromium (probe={json.dumps(probe)[:220]}); GUI<->agent round trip NOT_RUN, never stubbed")
PY
)"
  WMSTATUS="${WMVERDICT%%|*}"; WMDETAIL="${WMVERDICT#*|}"
  surface webmcp-real "$WMSTATUS" "$WMDETAIL" $(( $(now_s) - T0 ))
fi

# --- report + overall verdict ---
ENDED_AT="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
GLIBC_LINE="$(head -n 1 "$REPORT_DIR/logs/native/env.txt" 2>/dev/null || true)"
HOST_LINE="$(uname -srm 2>/dev/null || true)"
python3 - "$SURFACES" "$CAND" "$REPORT_DIR" "$STARTED_AT" "$ENDED_AT" "$IMAGE" "$GLIBC_LINE" "$HOST_LINE" "$CONTAINER_EC" <<'PY'
import json, os, sys
surfaces_path, cand, report_dir, started, ended, image, glibc_line, host_line, container_ec = sys.argv[1:10]
m = json.load(open(os.path.join(cand, "CANDIDATE-MANIFEST.json")))
surfaces = []
for l in open(surfaces_path):
    p = l.rstrip("\n").split("\t")
    if len(p) == 4:
        surfaces.append({"name": p[0], "status": p[1], "detail": p[2], "duration_s": int(p[3])})
statuses = [s["status"] for s in surfaces]
result = "FAIL" if "FAIL" in statuses else ("NOT_RUN" if "NOT_RUN" in statuses else "PASS")
report = {
    "candidate_id": m.get("candidate_id"), "candidate_id_web": m.get("candidate_id_web"),
    "version": m.get("version"), "commit": m.get("commit"), "tree": m.get("tree"),
    "tree_state": m.get("tree_state"), "planned_tag": m.get("planned_tag"),
    "tag_points_at_head": m.get("tag_points_at_head"), "tag_commit": m.get("tag_commit"),
    "protocol_identity": m.get("protocol_identity"),
    "artifacts": m.get("artifacts"),
    "environment": {"container_image": image, "container_glibc": glibc_line,
                    "container_network": "none", "container_journey_exit": container_ec,
                    "host": host_line},
    "started_at_utc": started, "ended_at_utc": ended,
    "surfaces": surfaces, "result": result,
    "note": "Byte certification only: PASS means the journey ran on the manifest-declared tarball bytes extracted outside the checkout. tree_state/tag fields are echoed from the manifest; a dirty-declared candidate or a tag not pointing at its commit blocks promotion (TASK-525/DIST-06), not this byte evidence. Mandatory NOT_RUN surfaces are named per surface and keep result=NOT_RUN.",
}
path = os.path.join(report_dir, "CERTIFICATION.json")
json.dump(report, open(path, "w"), indent=2, sort_keys=True)
print(f"CERTIFY overall {result} candidate={m.get('candidate_id')} report={path}")
sys.exit(1 if result == "FAIL" else (3 if result == "NOT_RUN" else 0))
PY
exit $?
