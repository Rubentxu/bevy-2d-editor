#!/usr/bin/env python3
"""TASK-186 spike (disposable): Bevy2D SceneDocument -> Saiakera modules Assembly.

Reads the real platformer-minimal scene (examples/platformer-minimal/scenes/
main.scene.json, SceneDocument v0.1) and writes a Saiakera modules document
(version 1) that the local saiakera binary can measure with
`saiakera modules <file>`. Stdlib only; no production code, no dependency.

Mapping (see docs/spikes/task186-saiakera-interoperability.md for losses):
- instances{} -> instances[] (id = instance_id, form = box)
- Transform2D translation px -> position m (px / 100), Bevy XY plane at z=0
- Transform2D scale px -> size m (px / 100), floored at 0.5 m (spike assumption:
  instance Transform2D scale is not a sprite size), depth fixed 0.6 m
- road/camera/subject are spike-declared (subject = player instance)
"""
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
SRC = REPO / "examples" / "platformer-minimal" / "scenes" / "main.scene.json"
DST = Path(sys.argv[1]) if len(sys.argv) > 1 else HERE / "bevy-platformer.modules.json"
PX_PER_M = 100.0
MIN_FOOTPRINT_M = 0.5
DEPTH_M = 0.6


def main() -> int:
    doc = json.loads(SRC.read_text())
    instances = []
    for key in sorted(doc.get("instances", {})):
        inst = doc["instances"][key]
        transform = None
        for comp in inst.get("instance_components", []):
            if comp.get("type_id") == "editor.Transform2D":
                transform = comp.get("values", {})
                break
        if transform is None:
            print(f"skip {key}: no editor.Transform2D instance component")
            continue
        t = transform.get("translation", {"x": 0, "y": 0})
        s = transform.get("scale", {"x": 1, "y": 1})
        instances.append(
            {
                "id": inst["instance_id"],
                "form": "box",
                "size": [
                    max(abs(s.get("x", 1)) / PX_PER_M, MIN_FOOTPRINT_M),
                    max(abs(s.get("y", 1)) / PX_PER_M, MIN_FOOTPRINT_M),
                    DEPTH_M,
                ],
                "position": [t.get("x", 0) / PX_PER_M, t.get("y", 0) / PX_PER_M, 0],
            }
        )
    out = {
        "version": 1,
        "name": "bevy2d-platformer-minimal-task186-spike",
        "road": {"x_limits": [-4.1, 4.1], "z_limits": [-0.5, 0.5]},
        "camera": {
            "eye": [0, -2.0, 12],
            "target": [0, -2.0, 0],
            "fov_deg": 38,
            "up": [0, 1, 0],
        },
        "subject": "inst_player_main",
        "instances": instances,
    }
    DST.write_text(json.dumps(out, indent=1) + "\n")
    print(f"wrote {len(instances)} instances -> {DST}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
