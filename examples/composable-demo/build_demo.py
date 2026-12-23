#!/usr/bin/env python3
"""Build the composable technical demo (TASK-205 / B15 successor)
from an EMPTY project using only public Bevy2D interfaces: the
persistent SDK server (`editor-sdk-server`, newline-JSON
CLI-parity args — the same transport Code Mode uses internally).
No GUI, no editor/core edits.

Unlike Forest Adventure (TASK-201, a complete game), this demo is
three SMALL technical scenes, each isolating one composition of
platformer-kit primitives on the shared product runtime
(TASK-190/203): name-seeded markers (`Pickup`/`Hazard`/`Goal`),
`game.PlayerController`, `game.EnemyPatrol` (spawn-relative,
TASK-203), movement 20 u/tick at speed 200, one-tick jump impulse
+40 y with no gravity (forest DEFECTS.md D1, not re-registered
here — see this folder's DEFECTS.md).

Scenarios (analytic playthroughs; verified via `play-scene`):

- `hop-pickups`   — jump over a ground hazard onto the airborne
  pickup line, enter the goal. WIN tick 11 (score 2/2);
  grounded run LOSEs on the hazard at tick 6 (score 1/2).
- `patrol-dodge`  — time one jump over a patrolling enemy lane,
  collect the airborne pickup, reach the airborne goal.
  WIN tick 15 (score 2/2); grounded run LOSEs by enemy at tick 11.
- `score-gate`    — the goal only wins with every pickup collected:
  detour left for the pickup, then run to the goal. WIN tick 15
  (score 1/1); running straight to the goal stays `playing`;
  idling LOSEs when the patrol reaches the player.

The script is deterministic (fixed ids/layout) and idempotent: a
real run first removes the artifacts it owns (`scenes/*.scene.json`,
`project.json`) inside the project dir, then rebuilds from empty.
Scenes are byte-identical between runs (project catalog ids may
vary, as in the rest of the product).

Usage:
  python3 build_demo.py [--dry-run | --list] [--project-dir DIR]
                        [--server PATH]

Build the binary with:
  bld rust cargo build -p editor-application --bin editor-sdk-server
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]


def _sprite(color: tuple[float, float, float], anchor: str = "Center"):
    return {
        "type_id": "editor.Sprite2D",
        "values": {
            "color": {"r": color[0], "g": color[1], "b": color[2], "a": 1.0},
            "anchor": anchor,
        },
    }


def _base(name: str, x: float, y: float, sx: float, sy: float, sprite: dict):
    return [
        {"type_id": "editor.Name", "values": {"name": name}},
        {
            "type_id": "editor.Transform2D",
            "values": {
                "translation": {"x": x, "y": y},
                "rotation": 0.0,
                "scale": {"x": sx, "y": sy},
            },
        },
        sprite,
        {"type_id": "editor.Visible", "values": {"visible": True}},
    ]


def _player():
    return ("player", "Player", _base("Player", 0.0, 0.0, 1.0, 1.0,
                                      _sprite((0.25, 0.85, 0.35))) + [
        {"type_id": "game.PlayerController",
         "values": {"speed": 200.0, "jump_force": 400.0}},
    ])


def _ground(width: float):
    return ("ground", "Ground", _base("Ground", 0.0, -40.0, width, 40.0,
                                      _sprite((0.3, 0.6, 0.3),
                                              anchor="BottomCenter")))


def _platform(pid: str, name: str, x: float, y: float):
    return (pid, name, _base(name, x, y, 160.0, 24.0,
                             _sprite((0.55, 0.38, 0.2))))


def _enemy(x: float, speed: float, patrol_range: float):
    return ("enemy", "Enemy", _base("Enemy", x, 0.0, 1.0, 1.0,
                                    _sprite((0.85, 0.3, 0.2))) + [
        {"type_id": "game.EnemyPatrol",
         "values": {"speed": speed, "patrol_range": patrol_range}},
    ])


def _pickup(pid: str, x: float, y: float):
    return (pid, "Pickup", _base("Pickup", x, y, 1.0, 1.0,
                                 _sprite((0.95, 0.8, 0.2))))


def _hazard(x: float, y: float):
    return ("hazard", "Hazard", _base("Hazard", x, y, 1.0, 1.0,
                                      _sprite((0.9, 0.15, 0.5))))


def _goal(x: float, y: float):
    return ("goal", "Goal", _base("Goal", x, y, 1.0, 1.0,
                                  _sprite((0.4, 0.95, 0.95))))


def scenario_entities(scenario: str):
    """(id, name, components) per entity. Names Enemy/Pickup/Hazard/
    Goal are exact on purpose: gameplay-runtime attaches patrol/
    pickup/hazard/goal behavior by those name rules at construction
    (gameplay-runtime/src/components.rs)."""
    if scenario == "hop-pickups":
        return [
            _player(),
            _ground(800.0),
            _platform("platform_a", "PlatformA", -180.0, 80.0),
            # Patrols [-260,-140]: texture for the lane, never touches
            # the win path (player runs right, enemy chases at 6/tick
            # vs player 20/tick from 200 behind).
            _enemy(-200.0, 60.0, 60.0),
            _pickup("pickup_1", 60.0, 0.0),
            _pickup("pickup_2", 200.0, 40.0),
            _hazard(140.0, 0.0),
            _goal(240.0, 40.0),
        ]
    if scenario == "patrol-dodge":
        return [
            _player(),
            _ground(900.0),
            _platform("platform_b", "PlatformB", 200.0, 120.0),
            # Sweeps [20,300] at 8/tick from x=160. Grounded player
            # (20/tick) catches it from behind ~tick 11 and loses;
            # the win script jumps at tick 8 (dy=40 clears contact).
            _enemy(160.0, 80.0, 140.0),
            _pickup("pickup_1", 60.0, 0.0),
            _pickup("pickup_2", 240.0, 40.0),
            _goal(320.0, 40.0),
        ]
    if scenario == "score-gate":
        return [
            _player(),
            _ground(800.0),
            _platform("platform_a", "PlatformA", -160.0, 100.0),
            # Sweeps [-240,0] at 6/tick: reaches an idling player
            # (overlap at tick 15) but never catches a runner (6<20).
            _enemy(-120.0, 60.0, 120.0),
            _pickup("pickup_1", -60.0, 0.0),
            _goal(200.0, 0.0),
        ]
    raise ValueError(f"unknown scenario {scenario!r}")


SCENARIOS = {
    "hop-pickups": {"scene_id": "hop-pickups",
                    "name": "Hop Pickups: jump the hazard"},
    "patrol-dodge": {"scene_id": "patrol-dodge",
                     "name": "Patrol Dodge: time the jump"},
    "score-gate": {"scene_id": "score-gate",
                   "name": "Score Gate: all pickups or no win"},
}


def build_plan(project_dir: Path) -> list[dict]:
    """Ordered SDK ops. `component-set-field` re-asserts the
    PlayerController jump_force/speed through the dedicated public
    op (same demonstration as TASK-201)."""
    pd = str(project_dir)
    steps: list[dict] = []

    def args(*a: str) -> list[str]:
        return list(a)

    for scenario, meta in SCENARIOS.items():
        scene = f"scenes/{meta['scene_id']}.scene.json"
        steps.append({"kind": "op", "args": args(
            "create", "--project-dir", pd, "--path", scene,
            "--scene-id", meta["scene_id"], "--name", meta["name"])})
        for eid, name, comps in scenario_entities(scenario):
            steps.append({"kind": "op", "args": args(
                "entity-create", "--project-dir", pd, "--path", scene,
                "--id", eid, "--name", name,
                "--components", json.dumps(comps))})
        steps.append({"kind": "op", "args": args(
            "component-set-field", "--project-dir", pd, "--path", scene,
            "--entity-id", "player", "--type-id", "game.PlayerController",
            "--field-path", "jump_force", "--value", "400.0")})
        steps.append({"kind": "op", "args": args(
            "component-set-field", "--project-dir", pd, "--path", scene,
            "--entity-id", "player", "--type-id", "game.PlayerController",
            "--field-path", "speed", "--value", "200.0")})
    return steps


OWNED_PATHS = ["scenes/hop-pickups.scene.json",
               "scenes/patrol-dodge.scene.json",
               "scenes/score-gate.scene.json",
               "project.json", ".editor-write.lock"]


def clean_owned(project_dir: Path) -> None:
    for rel in OWNED_PATHS:
        target = project_dir / rel
        if target.is_dir():
            import shutil
            shutil.rmtree(target)
        elif target.exists():
            target.unlink()


def locate_server(explicit: str | None) -> Path:
    candidates: list[Path] = []
    if explicit:
        candidates.append(Path(explicit))
    if os.environ.get("EDITOR_SDK_SERVER"):
        candidates.append(Path(os.environ["EDITOR_SDK_SERVER"]))
    if os.environ.get("CARGO_TARGET_DIR"):
        td = Path(os.environ["CARGO_TARGET_DIR"])
        candidates += [td / "debug/editor-sdk-server",
                       td / "release/editor-sdk-server"]
    cargo_cfg = Path.home() / ".cargo/config.toml"
    if cargo_cfg.exists():
        m = re.search(r'target-dir\s*=\s*"([^"]+)"',
                      cargo_cfg.read_text(errors="ignore"))
        if m:
            td = Path(m.group(1)).expanduser()
            candidates += [td / "debug/editor-sdk-server",
                           td / "release/editor-sdk-server"]
    candidates += [REPO / "target/debug/editor-sdk-server",
                   REPO / "target/release/editor-sdk-server",
                   Path.cwd() / "target/debug/editor-sdk-server"]
    for c in candidates:
        if c.exists():
            return c
    raise SystemExit(
        "editor-sdk-server not found; build it with:\n"
        "  bld rust cargo build -p editor-application "
        "--bin editor-sdk-server\n"
        "or pass --server / $EDITOR_SDK_SERVER. Tried:\n"
        + "\n".join(f"  {c}" for c in candidates))


class SdkServer:
    """Newline-JSON client for editor-sdk-server CLI-parity args
    (same wire protocol as tests/forest_adventure.rs)."""

    def __init__(self, binary: Path, project_dir: Path):
        project_dir.mkdir(parents=True, exist_ok=True)
        self.proc = subprocess.Popen(
            [str(binary), "--project-dir", str(project_dir)],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT, text=True, bufsize=1)
        assert self.proc.stdin and self.proc.stdout
        self.next_id = 1

    def args_ok(self, args: list[str]) -> dict:
        rid = self.next_id
        self.next_id += 1
        self.proc.stdin.write(json.dumps({"id": rid, "args": args}) + "\n")
        self.proc.stdin.flush()
        while True:
            line = self.proc.stdout.readline()
            if not line:
                raise SystemExit(f"server closed stdout during {args[:1]}")
            resp = json.loads(line)
            if resp.get("id") == rid:
                break
        if not resp.get("ok", True) or resp.get("exit_code", 0) != 0:
            raise SystemExit(f"op failed {args[:2]}: {resp}")
        return resp

    def close(self) -> None:
        try:
            if self.proc.stdin:
                self.proc.stdin.write(
                    json.dumps({"id": self.next_id,
                                "method": "session.close",
                                "params": {}}) + "\n")
                self.proc.stdin.flush()
            self.proc.wait(timeout=10)
        except Exception:
            self.proc.kill()


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--project-dir", default=str(HERE))
    ap.add_argument("--server", default=None)
    ap.add_argument("--dry-run", action="store_true",
                    help="print the op plan; spawn no server")
    ap.add_argument("--list", action="store_true",
                    help="alias for --dry-run (list the plan)")
    ns = ap.parse_args()

    project_dir = Path(ns.project_dir).resolve()
    plan = build_plan(project_dir)
    if ns.dry_run or ns.list:
        for step in plan:
            print(json.dumps(step))
        print(f"# composable-demo plan: {len(plan)} steps "
              f"({sum(1 for s in plan if s['kind'] == 'op')} SDK ops) "
              f"for project {project_dir}")
        return 0

    binary = locate_server(ns.server)
    clean_owned(project_dir)
    project_dir.mkdir(parents=True, exist_ok=True)
    server = SdkServer(binary, project_dir)
    try:
        for step in plan:
            server.args_ok(step["args"])
    finally:
        server.close()
    print(f"COMPOSABLE-DEMO BUILD PASS: {len(plan)} steps, "
          f"3 scenarios in {project_dir}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
