#!/usr/bin/env python3
"""Build the Composition Lab (TASK-245, R12; successor of the
TASK-205 composable demo) from an EMPTY project using only public
Bevy2D interfaces: the persistent SDK server (`editor-sdk-server`,
newline-JSON CLI-parity args — the same transport Code Mode uses
internally). No GUI, no editor/core edits during acceptance:
whatever the public surface cannot do is registered in DEFECTS.md,
never patched around in the core.

One playable technical scene, `composition-lab`, composing the
shared pieces on the shared product runtime (`gameplay-runtime`,
TASK-190/203):

- **Explorer** — the `Player` entity (`game.PlayerController`,
  speed 200 = 20 u/tick, jump_force 400 = +40 y impulse on the
  rising edge, no gravity: forest DEFECTS.md D1). A biped rig
  definition is authored in the SAME scene document through the
  public rig ops (`rig-create --slug biped`, walk clip, a second
  instance `explorer_b` of the one definition, its forearm posed
  independently, selection restored to the source instance) —
  the TASK-235 definitions/instances pattern over the SDK.
- **Creatures** — TWO patrol entities sharing one component
  definition (`game.EnemyPatrol`, spawn-relative bounds,
  TASK-203) with different parameters (instances): `creature_a`
  sweeps [-240, 0] and owns the idle defeat; `creature_b` sweeps
  [-360, -240] as ambient second instance. Both must be named
  exactly `Enemy` or the runtime never seeds their patrol
  direction (DEFECTS.md CL1) — the name collision is the
  registered friction, not a silent choice.
- **Mechanism** — the score gate + hazard composition: the goal
  only wins with EVERY pickup collected (ground pickup behind
  the explorer, airborne pickup past the hazard), and the
  ground hazard punishes the un-jumped run. WIN / LOSE-hazard /
  LOSE-enemy / gate-holds / RESTART are all observable through
  the product binary `play-scene` and the focal Rust test.

Analytic playthroughs (movement 20 u/tick; a pickup's score
lands one tick after overlap — composable-demo DEFECTS.md CD6):

- `win.txt`          L×3 R×3 RJ R×12 → WIN tick 19, score 2/2
                     (pickup_1 collected from tick 4, airborne
                     pickup_2 overlapped tick 15 / scored 16,
                     goal overlapped at x=260 tick 19).
- `lose-hazard.txt`  R×6 → LOSE hazard tick 6, score 0/2.
- `lose-enemy.txt`   idle×15 → creature_a reaches the player,
                     LOSE enemy tick 15, score 0/2.
- `gate.txt`         RJ R×13 → reaches the goal with score 1/2,
                     still `playing` at tick 14 (gate holds).
- `restart-win.txt`  R×5 RESTART <win tokens> → WIN tick 19
                     after restart (tick counter reset).

The script is deterministic (fixed ids/layout; rig seed 42) and
idempotent: a real run first removes the artifacts it owns
(`scenes/composition-lab.scene.json`, `project.json`) inside the
project dir, then rebuilds from empty.

Usage:
  python3 build_lab.py [--dry-run | --list] [--project-dir DIR]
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

SCENE_PATH = "scenes/composition-lab.scene.json"
SCENE_ID = "composition-lab"
SCENE_NAME = "Composition Lab: explorer, creatures, mechanism"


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


def _creature(cid: str, x: float, speed: float, patrol_range: float,
              color: tuple[float, float, float]):
    # Name is exactly "Enemy" on purpose, twice: gameplay-runtime
    # seeds EnemyDirection only for that exact name
    # (components.rs is_enemy_entity_name), while patrol/contact
    # query the component. See DEFECTS.md CL1.
    return (cid, "Enemy", _base("Enemy", x, 0.0, 1.0, 1.0,
                                _sprite(color)) + [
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


def lab_entities():
    """(id, name, components) per entity of the Lab scene."""
    return [
        _player(),
        _ground(900.0),
        _platform("platform_a", "PlatformA", -160.0, 100.0),
        # Creature instance A: sweeps [-240, 0] at 6 u/tick;
        # reaches an idling explorer on tick 15 (x=-30, |dx|<32).
        _creature("creature_a", -120.0, 60.0, 120.0, (0.85, 0.3, 0.2)),
        # Creature instance B (same definition, other params):
        # sweeps [-360, -240] at 4 u/tick; never touches any
        # scripted path (leftmost explorer x is -60).
        _creature("creature_b", -300.0, 40.0, 60.0, (0.6, 0.3, 0.55)),
        _pickup("pickup_1", -60.0, 0.0),
        _pickup("pickup_2", 200.0, 40.0),
        _hazard(140.0, 0.0),
        _goal(280.0, 40.0),
    ]


def build_plan(project_dir: Path) -> list[dict]:
    """Ordered steps. `op` steps are SDK-server CLI-parity arg
    lists; `rig_*` steps are the public rig ops whose
    `--expected-revision` is chained from the previous envelope
    at execution time (the plan shows the template)."""
    pd = str(project_dir)
    steps: list[dict] = []

    def args(*a: str) -> list[str]:
        return list(a)

    steps.append({"kind": "op", "args": args(
        "create", "--project-dir", pd, "--path", SCENE_PATH,
        "--scene-id", SCENE_ID, "--name", SCENE_NAME)})
    for eid, name, comps in lab_entities():
        steps.append({"kind": "op", "args": args(
            "entity-create", "--project-dir", pd, "--path", SCENE_PATH,
            "--id", eid, "--name", name,
            "--components", json.dumps(comps))})
    # Component editability through the dedicated public op (the
    # GUI inspector's native-session equivalent): re-assert the
    # explorer controller's tuning field by field.
    for field, value in (("jump_force", "400.0"), ("speed", "200.0")):
        steps.append({"kind": "op", "args": args(
            "component-set-field", "--project-dir", pd,
            "--path", SCENE_PATH, "--entity-id", "player",
            "--type-id", "game.PlayerController",
            "--field-path", field, "--value", value)})
    # Explorer rig: ONE biped definition (rig-create), a baked
    # walk clip, a second instance of the same definition posed
    # independently, selection restored to the source instance.
    steps.append({"kind": "rig_create", "args_template": args(
        "rig-create", "--project-dir", pd, "--path", SCENE_PATH,
        "--slug", "biped", "--size", "180", "--seed", "42",
        "--expected-revision", "<absent rig>")})
    steps.append({"kind": "rig_walk", "args_template": args(
        "rig-generate-walk-clip", "--project-dir", pd,
        "--path", SCENE_PATH, "--clip-name", "walk",
        "--expected-revision", "<rig-revision>")})
    steps.append({"kind": "rig_add_instance", "args_template": args(
        "rig-add-instance", "--project-dir", pd, "--path", SCENE_PATH,
        "--definition-id", "<definition-id from rig-get>",
        "--instance-id", "explorer_b",
        "--expected-revision", "<rig-revision>")})
    steps.append({"kind": "rig_pose_variant", "args_template": args(
        "rig-set-instance-bone-rotation", "--project-dir", pd,
        "--path", SCENE_PATH, "--instance-id", "explorer_b",
        "--bone", "forearm_left", "--rotation-rad", "0.6",
        "--expected-revision", "<rig-revision>")})
    steps.append({"kind": "rig_select_source", "args_template": args(
        "rig-select-instance", "--project-dir", pd,
        "--path", SCENE_PATH,
        "--instance-id", "<source instance from rig-get>",
        "--expected-revision", "<rig-revision>")})
    return steps


OWNED_PATHS = ["scenes/composition-lab.scene.json",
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
    (same wire protocol as tests/composable_demo.rs). `args_ok`
    returns the parsed stdout envelope of the underlying CLI op."""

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
        stdout = resp.get("stdout") or ""
        try:
            return json.loads(stdout) if stdout.strip() else {}
        except json.JSONDecodeError:
            return {"stdout": stdout}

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


def _rig_revision(envelope: dict) -> str:
    rev = envelope.get("rig_revision")
    if not rev and isinstance(envelope.get("rig"), dict):
        rev = envelope["rig"].get("rig_revision")
    if not rev:
        raise SystemExit(f"rig envelope without rig_revision: {envelope}")
    return str(rev)


def _rig_summary(envelope: dict) -> dict:
    rig = envelope.get("rig")
    return rig if isinstance(rig, dict) else envelope


def run_rig_steps(server: SdkServer, project_dir: Path, steps: list[dict]) -> None:
    """Execute the rig_* steps, chaining --expected-revision from
    each envelope (rig revision, NOT the scene revision)."""
    pd = str(project_dir)
    revision = ""
    definition_id = None
    source_instance = None
    for step in steps:
        kind = step["kind"]
        if kind == "op":
            continue
        if kind == "rig_create":
            env = server.args_ok([
                "rig-create", "--project-dir", pd, "--path", SCENE_PATH,
                "--slug", "biped", "--size", "180", "--seed", "42",
                "--expected-revision", "",
            ])
            revision = _rig_revision(env)
        elif kind == "rig_walk":
            env = server.args_ok([
                "rig-generate-walk-clip", "--project-dir", pd,
                "--path", SCENE_PATH, "--clip-name", "walk",
                "--expected-revision", revision,
            ])
            revision = _rig_revision(env)
        elif kind == "rig_add_instance":
            summary = _rig_summary(server.args_ok([
                "rig-get", "--project-dir", pd, "--path", SCENE_PATH]))
            definition_id = summary["definition_ids"][0]
            source_instance = summary["instance_ids"][0]
            env = server.args_ok([
                "rig-add-instance", "--project-dir", pd,
                "--path", SCENE_PATH, "--definition-id", definition_id,
                "--instance-id", "explorer_b",
                "--expected-revision", revision,
            ])
            revision = _rig_revision(env)
        elif kind == "rig_pose_variant":
            env = server.args_ok([
                "rig-set-instance-bone-rotation", "--project-dir", pd,
                "--path", SCENE_PATH, "--instance-id", "explorer_b",
                "--bone", "forearm_left", "--rotation-rad", "0.6",
                "--expected-revision", revision,
            ])
            revision = _rig_revision(env)
        elif kind == "rig_select_source":
            env = server.args_ok([
                "rig-select-instance", "--project-dir", pd,
                "--path", SCENE_PATH, "--instance-id", source_instance,
                "--expected-revision", revision,
            ])
            revision = _rig_revision(env)
        else:  # pragma: no cover - plan-internal kinds only
            raise AssertionError(kind)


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
        n_ops = sum(1 for s in plan if s["kind"] == "op")
        print(f"# composition-lab plan: {len(plan)} steps "
              f"({n_ops} SDK ops + {len(plan) - n_ops} rig ops) "
              f"for project {project_dir}")
        return 0

    binary = locate_server(ns.server)
    clean_owned(project_dir)
    project_dir.mkdir(parents=True, exist_ok=True)
    server = SdkServer(binary, project_dir)
    try:
        for step in plan:
            if step["kind"] == "op":
                server.args_ok(step["args"])
        run_rig_steps(server, project_dir, plan)
    finally:
        server.close()
    print(f"COMPOSITION-LAB BUILD PASS: {len(plan)} steps, "
          f"1 scene in {project_dir}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
