#!/usr/bin/env bash
# Installed Rust consumer proof (TASK-629, RS-05; replaces the retired
# test-sdk-packaged-consumer.sh / npm tarball proof).
#
# Builds a zero-dependency Rust consumer OUTSIDE the checkout and runs
# it against the native binaries extracted from a release candidate:
#   * editor-scene-cli: create/get round-trip in a clean project
#   * editor-sdk-server: NDJSON CLI-parity request (`capabilities`)
#     plus session.close/EOF lifecycle (the retained Rust protocol —
#     this is server evidence, never labelled TS SDK evidence)
#   * editor-mcp-server: initialize handshake naming the version
# Also proves candidate identity basics: manifest version == workspace
# version, --version of each binary names it, baseline glibc pairing
# (TASK-521), and no server child leaks after the consumer exits.
#
# Usage:
#   scripts/test-rust-consumer-installed.sh [candidate-dir]
# CANDIDATE_DIR env overrides the argument; without either, the newest
# candidate under dist/candidates whose manifest version equals the
# workspace version is used. Post-cut candidates declare no
# versions_checked.sdk; a historical one, when present, must agree.
set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PASS=0; FAIL=0
ok() { PASS=$((PASS + 1)); echo "PASS $1"; }
bad() { FAIL=$((FAIL + 1)); echo "FAIL $1 ${2:-}"; }
fatal() { echo "FAIL $1"; echo "RUST CONSUMER INSTALLED PASS=$PASS FAIL=$((FAIL + 1))"; exit 1; }

WORKSPACE_VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/p' "$ROOT/Cargo.toml" | sed -n 's/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
[ -n "$WORKSPACE_VERSION" ] || fatal "cannot read workspace version"

CANDIDATE_DIR="${1:-${CANDIDATE_DIR:-}}"
if [ -z "$CANDIDATE_DIR" ]; then
  CANDIDATE_DIR="$(WORKSPACE_VERSION="$WORKSPACE_VERSION" ROOT="$ROOT" python3 - <<'PY'
import json, os, glob
root = os.environ["ROOT"]; ver = os.environ["WORKSPACE_VERSION"]
best = None
for mp in glob.glob(os.path.join(root, "dist/candidates/*/CANDIDATE-MANIFEST.json")):
    try: m = json.load(open(mp))
    except Exception: continue
    if m.get("version") == ver and (best is None or m.get("built_at_utc", "") > best[0]):
        best = (m.get("built_at_utc", ""), os.path.dirname(mp))
print(best[1] if best else "")
PY
)"
fi
[ -n "$CANDIDATE_DIR" ] && [ -f "$CANDIDATE_DIR/CANDIDATE-MANIFEST.json" ] \
  || fatal "candidate-dir not found (pass one or set CANDIDATE_DIR)"
case "$CANDIDATE_DIR" in
  /*) ;;
  *) CANDIDATE_DIR="$ROOT/$CANDIDATE_DIR" ;;
esac
MANIFEST_VERSION="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("version",""))' "$CANDIDATE_DIR/CANDIDATE-MANIFEST.json" 2>/dev/null || true)"
[ "$MANIFEST_VERSION" = "$WORKSPACE_VERSION" ] \
  && ok "candidate-manifest version=$MANIFEST_VERSION candidate=$(basename "$CANDIDATE_DIR")" \
  || bad "candidate-manifest version=$MANIFEST_VERSION workspace=$WORKSPACE_VERSION"
python3 - "$CANDIDATE_DIR/CANDIDATE-MANIFEST.json" "$WORKSPACE_VERSION" <<'PY' \
  && ok "versions-checked workspace/frontend agree (sdk absent or agrees)" \
  || bad "versions-checked disagree with candidate version"
import json, sys
m = json.load(open(sys.argv[1], encoding="utf-8"))
v = m.get("version"); checked = m.get("versions_checked", {})
sdk = checked.get("sdk")
ok = checked.get("workspace") == v and checked.get("frontend") == v \
     and (sdk is None or sdk == v) and v == sys.argv[2]
sys.exit(0 if ok else 1)
PY
NATIVE_TARBALL="$(python3 -c 'import json,sys; m=json.load(open(sys.argv[1])); print(next(a["file"] for a in m["artifacts"] if a["role"]=="native-package"))' "$CANDIDATE_DIR/CANDIDATE-MANIFEST.json")"
[ -f "$CANDIDATE_DIR/$NATIVE_TARBALL" ] || fatal "native tarball missing: $CANDIDATE_DIR/$NATIVE_TARBALL"

TMP="$(mktemp -d /tmp/rust-consumer-installed.XXXXXX)"
trap 'rm -rf "$TMP"' EXIT
echo "consumer workdir: $TMP (removed on exit)"
tar -xzf "$CANDIDATE_DIR/$NATIVE_TARBALL" -C "$TMP"
NATIVE_ROOT="$(tar -tzf "$CANDIDATE_DIR/$NATIVE_TARBALL" | head -n 1 | cut -d/ -f1)"
BIN="$TMP/$NATIVE_ROOT/bin"
[ -x "$BIN/editor-scene-cli" ] || fatal "candidate binaries not extracted at $BIN"

for b in editor-scene-cli editor-sdk-server editor-mcp-server; do
  max="$(objdump -T "$BIN/$b" 2>/dev/null | grep -oE 'GLIBC_[0-9]+\.[0-9]+' | sed 's/GLIBC_//' | sort -V | tail -n 1)"
  if [ -n "$max" ] && [ "$(printf '%s\n2.39\n' "$max" | sort -V | tail -n 1)" = "2.39" ]; then
    ok "baseline-glibc $b max=GLIBC_$max <= 2.39"
  else
    bad "baseline-glibc $b max=${max:-<none>}"
  fi
done
for b in editor-scene-cli editor-sdk-server editor-mcp-server play-scene; do
  out="$(timeout 10 "$BIN/$b" --version 2>/dev/null | head -n 1)"
  [ "$out" = "$b $WORKSPACE_VERSION" ] \
    && ok "binary-version $b -> $out" \
    || bad "binary-version $b -> '${out:-<empty>}' expected '$b $WORKSPACE_VERSION'"
done

# --- zero-dependency Rust consumer, built outside the checkout ---
mkdir -p "$TMP/consumer/src" "$TMP/proj-cli" "$TMP/proj-server" "$TMP/proj-mcp"
cat > "$TMP/consumer/Cargo.toml" <<'EOF'
[package]
name = "rust-consumer-installed"
version = "0.0.0"
edition = "2021"

[[bin]]
name = "rust-consumer-installed"
path = "src/main.rs"
EOF
cat > "$TMP/consumer/src/main.rs" <<'RS_EOF'
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn check(cond: bool, label: &str) {
    if !cond {
        eprintln!("ASSERT FAILED: {label}");
        std::process::exit(1);
    }
    println!("PASS {label}");
}
fn run(bin: &str, args: &[&str]) -> (i32, String) {
    let out = Command::new(bin)
        .args(args)
        .output()
        .expect("spawn binary");
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.code().unwrap_or(-1), text)
}

fn main() {
    let bin = std::env::var("BIN_DIR").expect("BIN_DIR");
    let tmp = std::env::var("CONSUMER_TMP").expect("CONSUMER_TMP");
    let version = std::env::var("WORKSPACE_VERSION").expect("WORKSPACE_VERSION");
    let cli = format!("{bin}/editor-scene-cli");
    let proj = format!("{tmp}/proj-cli");

    // CLI surface: create/get round-trip + capabilities inventory.
    let (code, created) = run(&cli, &["create", "--project-dir", &proj,
        "--path", "scenes/main.scene.json", "--scene-id", "main", "--name", "Main"]);
    check(code == 0 && created.contains("\"ok\":true"), "cli create ok:true");
    check(created.contains("\"revision\":\""), "cli create names a revision");
    let (code, got) = run(&cli, &["get", "--project-dir", &proj,
        "--path", "scenes/main.scene.json"]);
    check(code == 0 && got.contains("\"ok\":true"), "cli get round-trips the created scene");
    let (code, caps) = run(&cli, &["capabilities"]);
    check(code == 0 && caps.contains("capabilit"), "cli capabilities inventory printed");

    // Persistent NDJSON server: one CLI-parity request, then
    // session.close + EOF must end the process cleanly (exit 0).
    let server = format!("{bin}/editor-sdk-server");
    let server_proj = format!("{tmp}/proj-server");
    let mut child = Command::new(&server)
        .args(["--project-dir", &server_proj])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().expect("spawn editor-sdk-server");
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, "{{\"id\":1,\"args\":[\"capabilities\"]}}").unwrap();
    writeln!(stdin, "{{\"id\":2,\"method\":\"session.close\"}}").unwrap();
    drop(stdin);
    let stdout = child.wait_with_output().expect("editor-sdk-server output");
    let text = String::from_utf8_lossy(&stdout.stdout).into_owned();
    check(stdout.status.code() == Some(0), "sdk-server session.close/EOF exit 0");
    check(text.contains("\"id\":1") && text.contains("capabilit"),
          "sdk-server NDJSON request answered (capabilities payload named)");

    // MCP surface: initialize handshake names version + protocol.
    let mcp = format!("{bin}/editor-mcp-server");
    let mcp_proj = format!("{tmp}/proj-mcp");
    let mut child = Command::new(&mcp)
        .args(["--project-dir", &mcp_proj])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().expect("spawn editor-mcp-server");
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{{}},\"clientInfo\":{{\"name\":\"rust-consumer-installed\",\"version\":\"0\"}}}}}}").unwrap();
    stdin.flush().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).expect("mcp initialize line");
    drop(stdin);
    let _ = child.wait();
    check(line.contains("\"result\""), "mcp initialize answered with a result");
    check(line.contains(&format!("\"version\":\"{version}\"")),
          "mcp initialize names the candidate version");
    check(line.contains("2024-11-05"), "mcp initialize names protocolVersion");
    println!("RUST CONSUMER PASS");
}
RS_EOF

if command -v bld >/dev/null 2>&1; then CARGO="bld rust cargo"; else CARGO="cargo"; fi
if CARGO_TARGET_DIR="$TMP/target" $CARGO build --offline --manifest-path "$TMP/consumer/Cargo.toml" >"$TMP/build.log" 2>&1 \
   && BIN_DIR="$BIN" CONSUMER_TMP="$TMP" WORKSPACE_VERSION="$WORKSPACE_VERSION" \
        timeout 180 "$TMP/target/debug/rust-consumer-installed" >"$TMP/consumer.log" 2>&1; then
  cat "$TMP/consumer.log"
  ok "rust-consumer cli+ndjson-server+mcp against candidate binaries"
else
  cat "$TMP/build.log" "$TMP/consumer.log" 2>/dev/null
  bad "rust-consumer" "see log above"
fi

leaked=0
for _ in $(seq 1 20); do
  if pgrep -f "$TMP/$NATIVE_ROOT" >/dev/null 2>&1; then leaked=1; sleep 0.25; else leaked=0; break; fi
done
[ "$leaked" -eq 0 ] \
  && ok "no-leaked-server-children after consumer exit" \
  || bad "no-leaked-server-children" "$(pgrep -af "$TMP/$NATIVE_ROOT" || true)"

echo "RUST CONSUMER INSTALLED PASS=$PASS FAIL=$FAIL"
[ "$FAIL" -eq 0 ]
