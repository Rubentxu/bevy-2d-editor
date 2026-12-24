#!/usr/bin/env python3
"""Verify the Composition Lab (TASK-245) through the PRODUCT
runtime binary `play-scene` (TASK-203) — no test driver, no GUI.

Runs every versioned input script against the committed scene and
asserts the exact RESULT line fragment + exit code (0 WIN,
1 LOSE, 2 still playing). The Rust focal test
(`bld rust cargo test -p editor-application --test
composition_lab`) additionally proves the same outcomes on the
in-process headless loader, the persistent SDK runtime authored
from empty (gameplay + rig ops), and the compiled BSN export,
plus the blueprint/derivative composition witness.

Usage:
  bld rust cargo build -p examples-bevy-harness --bin play-scene
  python3 examples/composition-lab/verify.py [--play-scene PATH]
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
SCENE = "composition-lab"

# (script, expected RESULT fragment, expected exit code)
CASES = [
    ("win.txt", "RESULT outcome=win score=2/2 ticks=19", 0),
    ("lose-hazard.txt", "RESULT outcome=lose_hazard score=0/2 ticks=6", 1),
    ("lose-enemy.txt", "RESULT outcome=lose_enemy score=0/2 ticks=15", 1),
    ("gate.txt", "RESULT outcome=playing score=1/2 ticks=14", 2),
    ("restart-win.txt", "RESULT outcome=win score=2/2 ticks=19", 0),
]


def locate_play_scene(explicit: str | None) -> Path:
    candidates: list[Path] = []
    if explicit:
        candidates.append(Path(explicit))
    if os.environ.get("PLAY_SCENE"):
        candidates.append(Path(os.environ["PLAY_SCENE"]))
    if os.environ.get("CARGO_TARGET_DIR"):
        td = Path(os.environ["CARGO_TARGET_DIR"])
        candidates += [td / "debug/play-scene", td / "release/play-scene"]
    cargo_cfg = Path.home() / ".cargo/config.toml"
    if cargo_cfg.exists():
        m = re.search(r'target-dir\s*=\s*"([^"]+)"',
                      cargo_cfg.read_text(errors="ignore"))
        if m:
            td = Path(m.group(1)).expanduser()
            candidates += [td / "debug/play-scene", td / "release/play-scene"]
    candidates += [REPO / "target/debug/play-scene",
                   REPO / "target/release/play-scene",
                   Path.cwd() / "target/debug/play-scene"]
    for c in candidates:
        if c.exists():
            return c
    raise SystemExit(
        "play-scene not found; build it with:\n"
        "  bld rust cargo build -p examples-bevy-harness --bin play-scene\n"
        "or pass --play-scene / $PLAY_SCENE. Tried:\n"
        + "\n".join(f"  {c}" for c in candidates))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--play-scene", default=None)
    ns = ap.parse_args()

    binary = locate_play_scene(ns.play_scene)
    scene = HERE / "scenes" / f"{SCENE}.scene.json"
    failures = 0
    for script, expected, exit_code in CASES:
        proc = subprocess.run(
            [str(binary), "--scene", str(scene),
             "--script", str(HERE / "scripts" / script)],
            capture_output=True, text=True)
        result_line = next(
            (ln for ln in proc.stdout.splitlines() if ln.startswith("RESULT")),
            f"<no RESULT line; stdout={proc.stdout!r} stderr={proc.stderr!r}>")
        ok = expected in result_line and proc.returncode == exit_code
        status = "PASS" if ok else "FAIL"
        if not ok:
            failures += 1
        print(f"{status} {SCENE}/{script}: exit={proc.returncode} {result_line}")
    if failures:
        print(f"COMPOSITION-LAB VERIFY FAIL: {failures}/{len(CASES)} cases")
        return 1
    print(f"COMPOSITION-LAB VERIFY PASS: {len(CASES)}/{len(CASES)} cases "
          f"via play-scene ({binary})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
