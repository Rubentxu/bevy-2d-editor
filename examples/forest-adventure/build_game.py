#!/usr/bin/env python3
"""Build "Forest Adventure" (TASK-201 / B15) from an EMPTY project using
only public Bevy2D interfaces: the persistent SDK server
(`editor-sdk-server`, newline-JSON CLI-parity args) — the same
transport Code Mode uses internally. No GUI, no editor/core edits.

The script is deterministic (fixed ids/layout; procedural PNGs with no
time chunks) and idempotent: a real run first removes the artifacts it
owns (scenes/level*.scene.json, assets/, resources/, project.json,
assets-src/) inside the project dir, then rebuilds from empty.

Usage:
  python3 build_game.py [--dry-run | --list] [--project-dir DIR]
                        [--server PATH]

--dry-run / --list print the full op plan without spawning a server.
A real run needs the SDK server binary; locate it via --server,
$EDITOR_SDK_SERVER, $CARGO_TARGET_DIR, the target-dir in
~/.cargo/config.toml, or <repo>/target/{debug,release}/.

Build the binary with:
  bld rust cargo build -p editor-application --bin editor-sdk-server

Game design constraints come from the REAL gameplay-runtime (see
DEFECTS.md): movement is horizontal-only, jump is a one-tick impulse
with NO gravity, enemy patrol bounds are absolute (+/-patrol_range),
pickups/enemies are recognized by exact entity name ("Pickup" /
"Enemy"), and there is no win/lose/score/camera/HUD system in the
core. Levels are therefore flat lanes: run, jump once onto the
airborne pickup line (y = 40), avoid the enemy/hazard, reach Goal.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import struct
import subprocess
import sys
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]

# --- Level layouts -------------------------------------------------------
# Colors mirror the Sprite2D tint each actor carries in the scene; the
# PNG textures carry the same palette so editor/offscreen renders and
# headless color sprites agree.


def _sprite(asset: str, color: tuple[float, float, float], anchor: str = "Center"):
    return {
        "type_id": "editor.Sprite2D",
        "values": {
            "asset": asset,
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


def _pickup(pid: str, x: float, y: float):
    return (pid, "Pickup", _base("Pickup", x, y, 1.0, 1.0,
                                  _sprite("pickup.png", (0.95, 0.8, 0.2))))


def level_entities(level: int):
    """(id, name, components) per entity. Names Enemy/Pickup are exact
    on purpose: gameplay-runtime attaches patrol/pickup behavior by
    those exact names (see DEFECTS.md D6/D7)."""
    if level == 1:
        ground_w, enemy_x, enemy_speed, enemy_range = 800.0, -240.0, 60.0, 240.0
        platforms = [("platform_a", "PlatformA", -180.0, 80.0),
                     ("platform_b", "PlatformB", 180.0, 120.0)]
        pickups = [_pickup("pickup_1", -60.0, 0.0),
                   _pickup("pickup_2", 80.0, 40.0),
                   _pickup("pickup_3", 240.0, 40.0)]
        hazards = [("hazard", "Hazard", 160.0, 0.0)]
        goal = (320.0, 40.0)
    elif level == 2:
        ground_w, enemy_x, enemy_speed, enemy_range = 1000.0, -360.0, 80.0, 360.0
        platforms = [("platform_a", "PlatformA", -240.0, 90.0),
                     ("platform_b", "PlatformB", 120.0, 130.0),
                     ("platform_c", "PlatformC", 360.0, 90.0)]
        pickups = [_pickup("pickup_1", -80.0, 0.0),
                   _pickup("pickup_2", 60.0, 40.0),
                   _pickup("pickup_3", 200.0, 40.0),
                   _pickup("pickup_4", 360.0, 40.0)]
        hazards = [("hazard", "Hazard", 240.0, 0.0)]
        goal = (440.0, 40.0)
    else:
        ground_w, enemy_x, enemy_speed, enemy_range = 1200.0, -480.0, 100.0, 480.0
        platforms = [("platform_a", "PlatformA", -300.0, 100.0),
                     ("platform_b", "PlatformB", 0.0, 150.0),
                     ("platform_c", "PlatformC", 300.0, 100.0),
                     ("platform_d", "PlatformD", 480.0, 140.0)]
        pickups = [_pickup("pickup_1", -100.0, 0.0),
                   _pickup("pickup_2", 40.0, 40.0),
                   _pickup("pickup_3", 180.0, 40.0),
                   _pickup("pickup_4", 320.0, 40.0),
                   _pickup("pickup_5", 460.0, 40.0)]
        hazards = [("hazard", "Hazard", 200.0, 0.0),
                   ("hazard_b", "HazardB", 400.0, 0.0)]
        goal = (560.0, 40.0)

    entities = [
        ("player", "Player", _base("Player", 0.0, 0.0, 1.0, 1.0,
                                   _sprite("player.png", (0.25, 0.85, 0.35))) + [
            {"type_id": "game.PlayerController",
             "values": {"speed": 200.0, "jump_force": 400.0}},
        ]),
        ("ground", "Ground", _base("Ground", 0.0, -40.0, ground_w, 40.0,
                                   _sprite("ground.png", (0.3, 0.6, 0.3),
                                           anchor="BottomCenter"))),
    ]
    for pid, pname, px, py in platforms:
        entities.append((pid, pname, _base(pname, px, py, 160.0, 24.0,
                                           _sprite("platform.png", (0.55, 0.38, 0.2)))))
    entities.append(("enemy", "Enemy", _base("Enemy", enemy_x, 0.0, 1.0, 1.0,
                                             _sprite("enemy.png", (0.85, 0.3, 0.2))) + [
        {"type_id": "game.EnemyPatrol",
         "values": {"speed": enemy_speed, "patrol_range": enemy_range}},
    ]))
    entities.extend(pickups)
    for hid, hname, hx, hy in hazards:
        entities.append((hid, hname, _base(hname, hx, hy, 1.0, 1.0,
                                           _sprite("hazard.png", (0.9, 0.15, 0.5)))))
    entities.append(("goal", "Goal", _base("Goal", goal[0], goal[1], 1.0, 1.0,
                                           _sprite("goal.png", (0.4, 0.95, 0.95)))))
    return entities


LEVELS = {
    1: {"scene_id": "level1", "name": "Level 1: Forest Clearing"},
    2: {"scene_id": "level2", "name": "Level 2: Pine Ridge"},
    3: {"scene_id": "level3", "name": "Level 3: Eldergrove Heart"},
}

# --- Procedural PNGs (stdlib only, byte-deterministic) -------------------


def _png_rgba(pixels: list[list[tuple[int, int, int, int]]]) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        body = tag + data
        return struct.pack(">I", len(data)) + body + struct.pack(
            ">I", zlib.crc32(body) & 0xFFFFFFFF)

    raw = b"".join(b"\x00" + b"".join(struct.pack("4B", *px) for px in row)
                   for row in pixels)
    ihdr = struct.pack(">IIBBBBB", len(pixels[0]), len(pixels), 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr)
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def _canvas(fill):
    return [[fill] * 32 for _ in range(32)]


def _rect(px, x0, y0, x1, y1, color):
    for y in range(y0, y1):
        for x in range(x0, x1):
            px[y][x] = color


def make_pngs() -> dict[str, bytes]:
    out: dict[str, bytes] = {}

    # player.png — green ranger: dark cloak, skin face, gold belt.
    px = _canvas((0, 0, 0, 0))
    _rect(px, 10, 4, 22, 10, (46, 120, 52, 255))
    _rect(px, 13, 8, 19, 14, (240, 200, 160, 255))
    _rect(px, 9, 14, 23, 28, (32, 96, 40, 255))
    _rect(px, 9, 20, 23, 22, (230, 190, 60, 255))
    _rect(px, 11, 28, 14, 32, (70, 45, 25, 255))
    _rect(px, 18, 28, 21, 32, (70, 45, 25, 255))
    out["player.png"] = _png_rgba(px)

    # enemy.png — brown boar with red eyes and white tusks.
    px = _canvas((0, 0, 0, 0))
    _rect(px, 6, 12, 26, 26, (140, 82, 48, 255))
    _rect(px, 20, 16, 27, 24, (165, 100, 60, 255))
    _rect(px, 8, 14, 11, 20, (110, 64, 36, 255))
    _rect(px, 23, 18, 25, 20, (220, 40, 40, 255))
    _rect(px, 25, 22, 27, 24, (245, 245, 240, 255))
    _rect(px, 9, 26, 12, 30, (90, 55, 30, 255))
    _rect(px, 20, 26, 23, 30, (90, 55, 30, 255))
    out["enemy.png"] = _png_rgba(px)

    # pickup.png — gold acorn (diamond body, brown cap).
    px = _canvas((0, 0, 0, 0))
    for y in range(32):
        half = min(y, 31 - y) // 2
        _rect(px, 16 - half, y, 16 + half + 1, y + 1, (240, 200, 60, 255))
    _rect(px, 10, 4, 22, 10, (130, 84, 40, 255))
    _rect(px, 15, 2, 17, 5, (90, 58, 28, 255))
    out["pickup.png"] = _png_rgba(px)

    # ground.png — grass band over speckled dirt.
    px = _canvas((120, 84, 48, 255))
    for y in range(32):
        for x in range(32):
            if y < 10:
                px[y][x] = (70, 160, 70, 255) if (x + y) % 3 else (52, 128, 54, 255)
            elif (x * 31 + y * 17) % 7 == 0:
                px[y][x] = (95, 64, 36, 255)
    out["ground.png"] = _png_rgba(px)

    # platform.png — wooden planks.
    px = _canvas((140, 96, 52, 255))
    for y in (7, 15, 23):
        _rect(px, 0, y, 32, y + 1, (100, 66, 34, 255))
    for x in (10, 21):
        _rect(px, x, 0, x + 1, 32, (100, 66, 34, 255))
    out["platform.png"] = _png_rgba(px)

    # hazard.png — thorn spikes on dark stone.
    px = _canvas((52, 40, 58, 255))
    for base in (4, 12, 20, 26):
        for i in range(9):
            _rect(px, base + i // 2, 30 - i, base + 4 - i // 2, 31 - i,
                  (225, 225, 235, 255))
    _rect(px, 0, 30, 32, 32, (30, 24, 34, 255))
    out["hazard.png"] = _png_rgba(px)

    # goal.png — white flag portal on a pole.
    px = _canvas((0, 0, 0, 0))
    _rect(px, 8, 3, 10, 29, (150, 110, 70, 255))
    _rect(px, 10, 4, 26, 14, (245, 245, 250, 255))
    _rect(px, 10, 4, 18, 9, (80, 200, 200, 255))
    _rect(px, 6, 28, 12, 30, (120, 88, 54, 255))
    out["goal.png"] = _png_rgba(px)
    return out


# --- Op plan -------------------------------------------------------------


def tile_paints(level: int) -> list[tuple[int, int, int]]:
    """(x, y, local_index) editor-side ground/platform rows. The tile
    layer is the editor representation of the terrain; the headless
    runtime does not materialize it (DEFECTS.md D4), so the layout
    above also carries matching platform entities for gameplay."""
    paints = [(x, 0, 1) for x in range(-12, 13)]          # ground band
    paints += [(x, 3, 2) for x in range(-8, -2)]          # platform A hint
    paints += [(x, 4, 2) for x in range(4, 10)]           # platform B hint
    if level >= 2:
        paints += [(x, 3, 2) for x in range(10, 15)]
    if level >= 3:
        paints += [(x, 5, 2) for x in range(-2, 3)]
        paints += [(x, 4, 2) for x in range(13, 18)]
    return paints


def build_plan(project_dir: Path) -> list[dict]:
    """Ordered steps. `op` steps are SDK-server CLI-parity arg lists;
    `write_png` / `seed_tile_layer` are local file steps the script
    owns (the seed is the documented workaround for the missing
    public layer-create op, DEFECTS.md D4)."""
    pd = str(project_dir)
    steps: list[dict] = []

    def args(*a: str) -> list[str]:
        return list(a)

    for name in make_pngs():
        steps.append({"kind": "write_png", "name": name,
                      "dest": f"assets-src/{name}"})
    for name in make_pngs():
        steps.append({"kind": "op", "args": args(
            "asset-import", "--project-dir", pd,
            "--from", str(project_dir / "assets-src" / name),
            "--name", name, "--mime-type", "image/png")})
    for level in (1, 2, 3):
        meta = LEVELS[level]
        scene = f"scenes/{meta['scene_id']}.scene.json"
        steps.append({"kind": "op", "args": args(
            "create", "--project-dir", pd, "--path", scene,
            "--scene-id", meta["scene_id"], "--name", meta["name"])})
        for eid, _name, comps in level_entities(level):
            steps.append({"kind": "op", "args": args(
                "entity-create", "--project-dir", pd, "--path", scene,
                "--id", eid, "--name", _name,
                "--components", json.dumps(comps))})
        # Demonstrate component-set-field on the public surface: the
        # authored jump_force is re-asserted through the dedicated op.
        steps.append({"kind": "op", "args": args(
            "component-set-field", "--project-dir", pd, "--path", scene,
            "--entity-id", "player", "--type-id", "game.PlayerController",
            "--field-path", "jump_force", "--value", "400.0")})
        logical = f"levels/level{level}-tiles"
        steps.append({"kind": "op", "args": args(
            "asset-create", "--project-dir", pd,
            "--logical-path", logical, "--role", "level")})
        steps.append({"kind": "seed_tile_layer", "level": level,
                      "logical_path": logical,
                      "asset_file": f"assets/levels/level{level}-tiles.asset.json"})
        for x, y, idx in tile_paints(level):
            steps.append({"kind": "op", "args": args(
                "asset-paint-tile", "--project-dir", pd,
                "--logical-path", logical, "--layer-id", "ground",
                f"--x={x}", f"--y={y}",
                "--tileset-id", "forest/tiles", "--local-index", str(idx))})
    return steps


OWNED_PATHS = ["scenes/level1.scene.json", "scenes/level2.scene.json",
               "scenes/level3.scene.json", "assets", "resources",
               "project.json", "assets-src", ".editor-write.lock"]


def clean_owned(project_dir: Path) -> None:
    for rel in OWNED_PATHS:
        target = project_dir / rel
        if target.is_dir():
            import shutil
            shutil.rmtree(target)
        elif target.exists():
            target.unlink()


# --- Server location + execution -----------------------------------------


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
    (same wire protocol as tests/differential_contract.rs)."""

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


def seed_tile_layer(project_dir: Path, asset_file: str) -> None:
    """Inject the empty TileLayer the paint op requires. There is no
    public CLI op to create a layer (layer creation is a GUI session
    flow — see crates/editor-application/tests/authoring_cli.rs), so
    this seeds the layer into the asset body the server just created,
    then every paint goes through asset-paint-tile. DEFECT D4."""
    path = project_dir / asset_file
    body = json.loads(path.read_text())
    body["layers"] = [{
        "kind": "tile", "id": "ground", "name": "Ground",
        "tileset_id": "forest/tiles", "grid": {}, "order": 0,
        "generation": 0, "grid_width": 50, "grid_height": 50,
    }]
    path.write_text(json.dumps(body, indent=2) + "\n")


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
        print(f"# forest-adventure plan: {len(plan)} steps "
              f"({sum(1 for s in plan if s['kind'] == 'op')} SDK ops) "
              f"for project {project_dir}")
        return 0

    binary = locate_server(ns.server)
    clean_owned(project_dir)
    project_dir.mkdir(parents=True, exist_ok=True)
    pngs = make_pngs()
    server = SdkServer(binary, project_dir)
    try:
        for step in plan:
            kind = step["kind"]
            if kind == "write_png":
                dest = project_dir / step["dest"]
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_bytes(pngs[step["name"]])
            elif kind == "seed_tile_layer":
                seed_tile_layer(project_dir, step["asset_file"])
            else:
                server.args_ok(step["args"])
    finally:
        server.close()
    print(f"FOREST-ADVENTURE BUILD PASS: {len(plan)} steps, "
          f"3 levels in {project_dir}")
    return 0


if __name__ == "__main__":
    sys.exit(main())


