#!/usr/bin/env python3
"""MCP stdio probe for the TASK-185 agent journey.

Spawns the real ``editor-mcp-server`` binary (TASK-176) over stdio,
speaks newline-delimited JSON-RPC (``initialize`` ->
``notifications/initialized`` -> ``tools/list`` -> ``tools/call``),
verifies the bounded tool surface and the progressive-discovery
contract against the TASK-171 inventory, then reaps the child
(stdin close, then terminate+wait). The server never outlives this
probe.

Usage:
    agent-journey-mcp.py --server <path> --project-dir <dir>

Prints one JSON summary line on stdout; exits 0 only if every
assertion holds. Assertions are the verification, not the spawn.
"""
import argparse
import json
import subprocess
import sys


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--server", required=True)
    ap.add_argument("--project-dir", required=True)
    args = ap.parse_args()

    proc = subprocess.Popen(
        [args.server, "--project-dir", args.project_dir],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    next_id = 0

    def send(obj):
        proc.stdin.write(json.dumps(obj) + "\n")
        proc.stdin.flush()

    def request(method, params):
        nonlocal next_id
        next_id += 1
        send({"jsonrpc": "2.0", "id": next_id, "method": method, "params": params})
        while True:
            line = proc.stdout.readline()
            if not line:
                raise RuntimeError(f"server closed stdout during {method}")
            msg = json.loads(line)
            if msg.get("id") != next_id:
                continue
            if "error" in msg:
                raise RuntimeError(f"{method} error: {msg['error']}")
            return msg["result"]

    def call(name, arguments):
        result = request("tools/call", {"name": name, "arguments": arguments})
        assert result.get("isError") is False, f"{name} failed: {result}"
        structured = result.get("structuredContent")
        assert structured is not None, f"{name} must return structuredContent"
        return structured

    checks = []
    try:
        init = request(
            "initialize",
            {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "task185-journey", "version": "0.1.0"},
            },
        )
        checks.append(f"initialize server={init.get('serverInfo', {}).get('name')}")
        send({"jsonrpc": "2.0", "method": "notifications/initialized"})

        listed = request("tools/list", {})
        names = sorted(t["name"] for t in listed.get("tools", []))
        expected = {
            "discover", "describe", "inspect",
            "scene.create", "scene.get", "scene.save", "scene.list",
            "lens.list", "lens.query",
        }
        assert expected.issubset(set(names)), f"tools/list missing {expected - set(names)}: {names}"
        checks.append(f"tools/list={names}")

        found = call("discover", {"limit": 100})
        total = found.get("total")
        items = found.get("items") or found.get("capabilities") or []
        assert total == 130, f"discover total must be 130, got {total}"
        assert len(items) == 100, f"discover limit=100 must return one 100-item page, got {len(items)}"
        checks.append(f"discover total={total} items={len(items)}")

        described = call("describe", {"id": "scene.create"})
        assert described.get("id") == "scene.create", f"describe mismatch: {described}"
        checks.append(f"describe scene.create status={described.get('status')}")

        lens = call("lens.list", {})
        descriptors = lens.get("lenses") or lens.get("items") or []
        assert len(descriptors) >= 1, f"lens.list empty: {lens}"
        checks.append(f"lens.list count={len(descriptors)}")
    finally:
        try:
            if proc.stdin:
                proc.stdin.close()
        except Exception:
            pass
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.terminate()
            proc.wait(timeout=5)

    print(json.dumps({"ok": True, "checks": checks}))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:  # noqa: BLE001 - probe must fail loudly
        print(json.dumps({"ok": False, "error": str(exc)}), file=sys.stderr)
        sys.exit(1)
