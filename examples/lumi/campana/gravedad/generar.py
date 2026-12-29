#!/usr/bin/env python3
"""TASK-590 (PG-15 R16): regenerates the eight gravity-profile Lumi
scenes byte-identically into project/scenes/.

Lineage: same level ids/seeds/hypotheses as the historical TASK-569
campaign (parent dir, preserved untouched); geometry re-authored for
the shared platform profile (TASK-578). Historical scenes assumed
lane-step movement without gravity, so positions are authored here:
ground top y=-260 (standing origin -244), floating platforms one-way
(standing origin = center_y + 28), pickups centered on the standing
origin of their surface (collection needs |dx|<16, |dy|<16), enemy
patrolling the walking lane (y=-244), goal on the walking lane.
Motivos per level live in project/campana.json (adjustments).

Win scripts (project/scripts/*.win.txt) are NOT generated here: they
were solved by beam search over an exact tick simulator (platform
substeps 1/60 x6 per 0.1s tick, patrol, pickup/outcome rules)
validated tick-by-tick against the play-scene oracle trace, then
oracle-verified. This script only fixes scene/resource/controller.

TASK-633 (SIM-06): every scene declares
"simulation_rules_version": "sim-rules-v2-60hz". The migration to
the 60 Hz rules version changes no geometry: the declared version
tells the drivers (play-scene, play-window headless/campaign/
window) to tick at 1/60 s and expand each 100 ms script token
into six steps with a single jump edge. The historical 10 Hz
campaign in ../ (parent dir) is untouched and declares nothing.

Usage: python3 generar.py [--check]
       python3 generar.py --migrate-scale <dir>
       python3 generar.py --restore-scale <dir>
  --check: fail (exit 1) if any committed scene differs.
  --migrate-scale / --restore-scale (TASK-809): rewrite the
  pre-TASK-809 scene files in <dir> in place. Migration maps the
  historical world-unit Transform2D.scale of collider-backed colour
  sprites onto the canonical 100-unit reference quad and normalises
  their visual pivot to the collider centre; restoration recovers the
  old authoring byte-identically (see README.md).
"""
import json, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
OUT = HERE / "project" / "scenes"

def comp(tid, values): return {"type_id": tid, "values": values}
def ent(eid, name, x, y, sx=1, sy=1, extra=None, visible=True, sprite=None):
    comps = [comp("editor.Name", {"name": name}),
             comp("editor.Transform2D", {"rotation": 0, "scale": {"x": sx, "y": sy}, "translation": {"x": x, "y": y}})]
    if sprite is not None: comps.append(comp("editor.Sprite2D", sprite))
    if visible: comps.append(comp("editor.Visible", {"visible": True}))
    for c in (extra or []): comps.append(c)
    e = {"components": comps, "id": eid, "name": name}
    if eid in ("player", "goal"): e["local_id"] = eid
    return e

PLAT_SPRITE = {"anchor": "Center", "color": {"a": 1, "b": 0.3, "g": 0.6, "r": 0.3}}
# TASK-809: the ground sprite is centred on its collider box
# (translation -280, half_height 20 -> top -260), so the authored
# anchor is Center. The previous BottomCenter put the visible box at
# [-280, -240] while the solid collider box was [-300, -260].
GROUND_SPRITE = {"anchor": "Center", "color": {"a": 1, "b": 0.3, "g": 0.6, "r": 0.3}}
PLAYER_SPRITE = {"anchor": "Center", "asset": "lumi.png", "color": {"a": 1.0, "b": 1.0, "g": 1.0, "r": 1.0}}
PICKUP_SPRITE = {"anchor": "Center", "color": {"a": 1, "b": 0.2, "g": 0.85, "r": 0.95}}
ENEMY_SPRITE = {"anchor": "Center", "color": {"a": 1, "b": 0.2, "g": 0.2, "r": 0.9}}
GOAL_SPRITE = {"anchor": "Center", "asset": "lumi.png", "color": {"a": 1.0, "b": 0.4, "g": 0.9, "r": 0.2}}
PROFILE = {"gravity": 1400, "max_fall_speed": 900, "jump_velocity": 650}
# TASK-809: editor.Transform2D.scale multiplies the 100x100
# reference quad of a colour-only Sprite2D (preview/Play and the
# Player's presentation_fixup). Author the scale as world size / 100
# so an 800x40 ground renders as 800x40 world units instead of
# 80000x4000; the explicit PlatformCollider stays in world units.
QUAD = 100.0

def qsc(units):
    value = units / QUAD
    return int(value) if float(value).is_integer() else value
def pc(hw, hh, ow=False):
    return comp("game.PlatformCollider", {"half_width": hw, "half_height": hh, "anchor_x": 0, "anchor_y": 0, "one_way": ow})

def scene(name, sid, W, platforms, pickups, enemy, goal_x, spawn_x):
    ents = []
    ents.append(ent("player", "Player", spawn_x, -240,
                    extra=[comp("game.PlayerController", {"speed": 200, "jump_force": 400}),
                           comp("game.PlatformProfile", dict(PROFILE)), pc(16, 16)],
                    sprite=PLAYER_SPRITE))
    ents.append(ent("ground", "Ground", 0, -280, sx=qsc(W), sy=qsc(40), extra=[pc(W / 2, 20)], sprite=GROUND_SPRITE))
    for i, (cx, cy, w) in enumerate(platforms):
        ents.append(ent(f"platform_{i}", "Platform", cx, cy, sx=qsc(w), sy=qsc(24), extra=[pc(w / 2, 12, ow=True)], sprite=PLAT_SPRITE))
    ents.append(ent("enemy", "Enemy", enemy["x"], enemy["y"], visible=False,
                    extra=[comp("game.EnemyPatrol", {"speed": enemy["speed"], "patrol_range": enemy["range"]})],
                    sprite=ENEMY_SPRITE))
    for i, (px, py) in enumerate(pickups):
        ents.append(ent(f"pickup_{i}", "Pickup", px, py, visible=False, sprite=PICKUP_SPRITE))
    ents.append(ent("goal", "Goal", goal_x, -244, sprite=GOAL_SPRITE))
    return {"entities": ents, "name": name, "scene_id": sid, "version": "0.1", "simulation_rules_version": "sim-rules-v2-60hz"}

LEVELS = {
 "nivel-1": dict(name="El despertar (gravedad)", platforms=[(-180,-202,160),(60,-162,180),(240,-212,140)], pickups=[(-300,-244),(-180,-174),(60,-134)], enemy={"x":170,"y":-244,"speed":60,"range":110}, goal_x=360, spawn_x=-360, W=800),
 "nivel-2": dict(name="Cinco plataformas (gravedad)", platforms=[(-260,-212,140),(-120,-182,140),(20,-152,140),(160,-182,140),(260,-212,120)], pickups=[(-120,-142),(20,-112),(160,-142)], enemy={"x":60,"y":-244,"speed":60,"range":140}, goal_x=360, spawn_x=-360, W=800),
 "nivel-3": dict(name="Travesía ancha (gravedad)", platforms=[(-380,-202,180),(-80,-162,180),(220,-192,180),(430,-222,160)], pickups=[(-520,-244),(-380,-162),(-80,-122),(300,-244)], enemy={"x":120,"y":-244,"speed":60,"range":150}, goal_x=560, spawn_x=-560, W=1200),
 "nivel-4": dict(name="Guardián veloz (gravedad)", platforms=[(-200,-202,160),(40,-162,180),(260,-202,140)], pickups=[(-320,-244),(-200,-174),(40,-134)], enemy={"x":180,"y":-244,"speed":120,"range":150}, goal_x=360, spawn_x=-360, W=800),
 "nivel-5": dict(name="Cosecha (gravedad)", platforms=[(-160,-202,160),(90,-162,180)], pickups=[(-300,-244),(-160,-174),(90,-134),(260,-244),(330,-244)], enemy={"x":20,"y":-244,"speed":60,"range":100}, goal_x=360, spawn_x=-360, W=800),
 "nivel-6": dict(name="Paso estrecho (gravedad)", platforms=[(-140,-202,150),(110,-172,150)], pickups=[(-140,-162),(110,-132)], enemy={"x":30,"y":-244,"speed":60,"range":170}, goal_x=280, spawn_x=-280, W=640),
 "nivel-7": dict(name="Solo suelo (gravedad)", platforms=[], pickups=[(-140,-244),(240,-244)], enemy={"x":60,"y":-244,"speed":60,"range":130}, goal_x=360, spawn_x=-360, W=800),
 "nivel-8": dict(name="El molino final (gravedad)", platforms=[(-340,-212,150),(-180,-182,150),(-20,-152,150),(140,-182,150),(300,-162,150),(420,-202,130)], pickups=[(-180,-142),(-20,-112),(140,-142),(340,-244)], enemy={"x":60,"y":-244,"speed":90,"range":150}, goal_x=460, spawn_x=-460, W=1000),
}

def _collider_sprite(entity):
    transform = sprite = collider = None
    for c in entity.get("components", []):
        tid = c.get("type_id")
        if tid == "editor.Transform2D": transform = c["values"]
        elif tid == "editor.Sprite2D": sprite = c["values"]
        elif tid == "game.PlatformCollider": collider = c["values"]
    return transform, sprite, collider

def _num(value):
    return int(value) if float(value).is_integer() else value

def rewrite_scale(scene_doc, direction):
    # TASK-809 reversible migration for collider-backed colour sprites.
    # migrate: pre-fix scenes wrote Transform2D.scale in world units; the
    # canonical contract for colour-only Sprite2D is world = 100 * scale
    # and the visual pivot is the collider centre (anchor Center, same
    # translation). restore: pre-fix world-unit scale and the historical
    # Ground BottomCenter anchor, byte-identical to the old generator.
    for entity in scene_doc.get("entities", []):
        transform, sprite, collider = _collider_sprite(entity)
        if transform is None or sprite is None or collider is None:
            continue
        if sprite.get("asset"):
            continue
        hw, hh = collider["half_width"], collider["half_height"]
        if direction == "migrate":
            transform["scale"] = {"x": _num(2 * hw / QUAD), "y": _num(2 * hh / QUAD)}
            sprite["anchor"] = "Center"
        else:
            transform["scale"] = {"x": _num(2 * hw), "y": _num(2 * hh)}
            sprite["anchor"] = "BottomCenter" if entity.get("id") == "ground" else "Center"
    return scene_doc

def rewrite_dir(direction, directory):
    target = Path(directory)
    paths = sorted(target.glob("*.scene.json"))
    if not paths:
        print(f"no *.scene.json in {target}"); sys.exit(1)
    for path in paths:
        doc = json.loads(path.read_text(encoding="utf-8"))
        path.write_text(json.dumps(rewrite_scale(doc, direction), indent=2) + "\n", encoding="utf-8")
        print(f"{direction} {path}")

def main():
    argv = sys.argv[1:]
    for flag, direction in (("--migrate-scale", "migrate"), ("--restore-scale", "restore")):
        if flag in argv:
            idx = argv.index(flag)
            if idx + 1 >= len(argv):
                print(f"missing directory for {flag}"); sys.exit(2)
            rewrite_dir(direction, argv[idx + 1])
            return
    check = "--check" in argv
    bad = []
    for lid, spec in LEVELS.items():
        text = json.dumps(scene(spec["name"], lid, spec["W"], spec["platforms"], spec["pickups"], spec["enemy"], spec["goal_x"], spec["spawn_x"]), indent=2) + "\n"
        path = OUT / f"{lid}.scene.json"
        if check:
            if not path.exists() or path.read_text(encoding="utf-8") != text: bad.append(lid)
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
            print(f"wrote {path}")
    if check:
        if bad: print("MISMATCH:", ", ".join(bad)); sys.exit(1)
        print(f"ok: {len(LEVELS)} scenes byte-identical")

if __name__ == "__main__":
    main()
