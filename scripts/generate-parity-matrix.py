#!/usr/bin/env python3
"""Generate docs/agentic-parity-matrix.md from the TASK-171 inventory.

Source of truth: crates/editor-protocol/capabilities.json (golden
copy of editor_protocol::CAPABILITIES, checked by the
capability_inventory test). Every inventoried capability gets one
row; every public surface gets one cell with the inventory
vocabulary (available / ui-only / not-implemented).

Surfaces and their verifiable entry points:
- GUI: frontend session (editor.dispatchCommand and friends).
- CLI: editor-scene-cli subcommands (TASK-172).
- SDK TS: EditorSdk methods mirroring the CLI (TASK-174).
- MCP: editor-mcp-server stdio tools (TASK-176 + lenses TASK-181).
- WebMCP: the catalog-derived registered browser tools (TASK-196,
  `derived_webmcp_tools` over the TASK-187 passports).
- Code Mode: the TASK-177 bridge default allowlist over MCP.

Classification rules are explicit below, grouped by inventory api.
The generator FAILS rather than emitting an undocumented cell:
any not-implemented/ui-only cell without a reason, or any
inventory id the rules do not cover, aborts generation. That is
the "no undeclared gaps" contract (TASK-185 AC1).

Usage (from repo root):
    python3 scripts/generate-parity-matrix.py
Re-running rewrites docs/agentic-parity-matrix.md deterministically.
"""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
INVENTORY = ROOT / "crates" / "editor-protocol" / "capabilities.json"
OUTPUT = ROOT / "docs" / "agentic-parity-matrix.md"

SURFACES = ["GUI", "CLI", "SDK TS", "MCP", "WebMCP", "Code Mode"]

# TASK-187 passport surface names (capabilities.json `passports[].surfaces`)
# mapped onto the matrix surface names above.
PASSPORT_SURFACE_NAMES = {
    "gui": "GUI",
    "cli": "CLI",
    "sdk": "SDK TS",
    "mcp": "MCP",
    "web-mcp": "WebMCP",
    "code-mode": "Code Mode",
}
AVAILABLE = "available"
UI_ONLY = "ui-only"
NOT_IMPL = "not-implemented"

# Reason strings for recurring gaps (single declaration per cause).
R_PROTOCOL_NO_ADAPTER = (
    "declared in editor-protocol traits; no working adapter "
    "(inventory not-implemented, adapter none)"
)
R_PROTOCOL_TYPED_ONLY = (
    "typed protocol op with editor-bevy/editor-wasm adapter only; "
    "no entry point on this surface"
)
R_FRONTEND_WIDGET = (
    "frontend widget/modal/selection state; no protocol operation "
    "backs it (inventory ui-only)"
)
R_BROWSER_SESSION = "browser (frontend/WASM) session only; no agent-surface entry point"
R_GUI_WEB_STORE = (
    "GUI edits scenes in the browser web store (editor.scene* ui-only caps), "
    "not the native filesystem surface behind this id"
)
R_MCP_NO_FULL_DOC = (
    "agent surfaces deliberately expose no full-document read for this op "
    "(bounded responses, TASK-176); CLI open / SDK openScene serve it"
)
R_WEBMCP_NO_DOC_ANALOGUE = (
    "no open-document analogue; TASK-196 keeps this op on stdio MCP + CLI/SDK"
)
R_WEBMCP_NOT_SESSION_OP = (
    "not a graphic-session dispatcher op (TASK-196 derived WebMCP set): "
    "runs on the native filesystem / asset / logic bridges; agents use MCP/Code Mode"
)


def classify(cap):
    """Return {surface: (cell, reason_or_None)} for one inventory entry."""
    cid, api, op, status = cap["id"], cap["api"], cap["operation"], cap["status"]

    def row(gui, cli, sdk, mcp, webmcp, codemode):
        return {
            "GUI": gui, "CLI": cli, "SDK TS": sdk,
            "MCP": mcp, "WebMCP": webmcp, "Code Mode": codemode,
        }

    # editor-mcp.* — the MCP server's own surface ids (TASK-176).
    if api == "editor-mcp":
        if op in ("discover", "describe", "inspect"):
            return row(
                (NOT_IMPL, "no GUI discovery surface; agents use MCP/WebMCP discover"),
                (NOT_IMPL, "not a CLI subcommand; the CLI prints the raw inventory via capabilities"),
                (NOT_IMPL, "SDK mirrors the CLI only (TASK-174); no discovery methods"),
                (AVAILABLE, None), (AVAILABLE, None), (AVAILABLE, None),
            )
        # scene.create / scene.get / scene.save / scene.list
        web = (AVAILABLE, None) if op == "scene.get" else (NOT_IMPL, R_WEBMCP_NO_DOC_ANALOGUE)
        return row(
            (UI_ONLY, R_GUI_WEB_STORE),
            (AVAILABLE, None), (AVAILABLE, None), (AVAILABLE, None),
            web, (AVAILABLE, None),
        )

    # editor-lens.* — context lenses over MCP (TASK-181); since
    # TASK-195 the Code Mode allowlist is catalog-derived and
    # includes the lens tools.
    if api == "editor-lens":
        return row(
            (NOT_IMPL, "lenses are agent-context projections (TASK-181), not GUI panels"),
            (NOT_IMPL, "no lens subcommand; lenses ride the MCP surface"),
            (NOT_IMPL, "TASK-174 SDK has no lens methods"),
            (AVAILABLE, None),
            (NOT_IMPL, "lenses are MCP projections; not in the TASK-196 derived WebMCP set"),
            (AVAILABLE, None),
        )

    # editor-sdk.* — persistent transport + runtime session
    # (TASK-194), SDK surface only (TASK-195 declared exceptions).
    if api == "editor-sdk":
        why = ("MCP/CodeMode not applicable (passport exception): stateful "
               "runtime session on the persistent SDK transport; MCP tools "
               "are stateless store operations" if op == "runtime-session"
               else "MCP/CodeMode not applicable (passport exception): this "
               "entry is the persistent SDK transport itself")
        return row(
            (NOT_IMPL, "no GUI surface; the persistent transport serves the TS SDK"),
            (NOT_IMPL, "no CLI subcommand; the short CLI spawn transport covers CLI parity"),
            (AVAILABLE, None),
            (NOT_IMPL, why), (NOT_IMPL, why), (NOT_IMPL, why),
        )

    # editor-codemode.run — Code Mode itself (TASK-177).
    if cid == "editor-codemode.run":
        return row(
            (NOT_IMPL, "Code Mode is a host binary over MCP, not a GUI feature"),
            (NOT_IMPL, "separate binary: editor-code-mode"),
            (NOT_IMPL, "no SDK method; agents invoke the editor-code-mode binary"),
            (NOT_IMPL, "Code Mode is the host over MCP, not an MCP tool"),
            (NOT_IMPL, "not a WebMCP tool (TASK-196 derived set)"),
            (AVAILABLE, None),
        )

    # Native scene ops + inventory listing (TASK-172 ids, api editor-cli).
    if api == "editor-cli":
        gui = ((UI_ONLY, R_GUI_WEB_STORE) if cid.startswith("scene.")
               else (NOT_IMPL, "no GUI surface reads the capability inventory"))
        if cid == "scene.open":
            agent = (NOT_IMPL, R_MCP_NO_FULL_DOC)
            return row(gui, (AVAILABLE, None), (AVAILABLE, None), agent, agent, agent)
        if cid in ("scene.get", "capabilities.list"):
            return row(gui, (AVAILABLE, None), (AVAILABLE, None),
                       (AVAILABLE, None), (AVAILABLE, None), (AVAILABLE, None))
        # TASK-192/193 authoring + logic/animation ops: GUI parity +
        # CLI + SDK TS + catalog-derived MCP tools and Code Mode
        # allowlist (TASK-195; the passport surfaces_of
        # classification matches exactly). TASK-196: the
        # scene-session dispatcher ops (entity/component authoring
        # + schema listing) also carry the WebMCP surface; the rest
        # (scene.rename, instance/asset, logic/animation) stay out
        # with the declared not-a-session-op reason.
        if cid in (
            "scene.rename", "entity.create", "entity.rename", "entity.delete",
            "entity.get", "entity.list", "entity.reparent", "component.add",
            "component.remove", "component.set_field",
            "component.set_field_multiple", "component.schemas",
            "instance.place", "instance.remove", "asset.import",
            "asset.create", "asset.list", "asset.open", "asset.add_entity",
            "asset.paint_tile", "asset.erase_tile",
            # TASK-193 logic/animation ops (GUI processor parity).
            "logic.create", "logic.open", "logic.list", "logic.node_types",
            "logic.validate", "logic.add_node", "logic.remove_node",
            "logic.set_node_field", "logic.connect", "logic.disconnect",
            "logic.apply_command", "logic.bind", "logic.unbind",
            "anim.clip_upsert", "anim.clip_remove", "anim.clip_rename",
            "anim.clip_list", "anim.marker_add", "anim.marker_remove",
            "anim.assign",
        ):
            authoring_gui = ((UI_ONLY, R_GUI_WEB_STORE) if cid == "scene.rename"
                             else (AVAILABLE, None))
            web = ((AVAILABLE, None) if cid in (
                "entity.create", "entity.rename", "entity.delete",
                "entity.get", "entity.list", "entity.reparent",
                "component.add", "component.remove", "component.set_field",
                "component.set_field_multiple", "component.schemas",
            ) else (NOT_IMPL, R_WEBMCP_NOT_SESSION_OP))
            return row(
                authoring_gui, (AVAILABLE, None), (AVAILABLE, None),
                (AVAILABLE, None), web,
                (AVAILABLE, None),
            )
        # TASK-238 rigging ops (`rig.*` over the shared RigService):
        # GUI parity is the WASM rig bridge (TASK-236) for the ops
        # it exposes; the TASK-235 instance ops have no bridge
        # handler yet (declared gap, no Gui passport surface).
        # CLI/SDK/MCP/CodeMode share the one service through the
        # scene-CLI dispatch; WebMCP stays out (native-store ops,
        # not graphic-session dispatcher ops — TASK-196 exception
        # shape, declared in the passport derivation).
        if cid.startswith("rig."):
            instance_ops = (
                "rig.add_instance", "rig.select_instance",
                "rig.set_instance_bone_rotation",
            )
            gui_rig = ((NOT_IMPL,
                        "no WASM rig bridge handler for the TASK-235 "
                        "instance ops yet (TASK-238 declared gap); "
                        "CLI/SDK/MCP/CodeMode execute the shared service")
                       if cid in instance_ops else (AVAILABLE, None))
            return row(
                gui_rig, (AVAILABLE, None), (AVAILABLE, None),
                (AVAILABLE, None), (NOT_IMPL, R_WEBMCP_NOT_SESSION_OP),
                (AVAILABLE, None),
            )
        return row(gui, (AVAILABLE, None), (AVAILABLE, None),
                   (AVAILABLE, None), (NOT_IMPL, R_WEBMCP_NO_DOC_ANALOGUE), (AVAILABLE, None))

    # editor-playtest.* — replay inspection/proposal surfaces
    # (TASK-254): dedicated CLI binary + SDK methods + MCP tools
    # over the one gameplay-runtime core; passport surfaces are
    # [Cli, Sdk, Mcp, CodeMode]. No GUI panel or WebMCP tool yet
    # (replay GUI scrub NOT_RUN in TASK-254).
    if api == "editor-playtest":
        return row(
            (NOT_IMPL, "no GUI playtest panel yet; headless inspection over the shared replay core (TASK-254)"),
            (AVAILABLE, None), (AVAILABLE, None),
            (AVAILABLE, None), (NOT_IMPL, R_WEBMCP_NOT_SESSION_OP),
            (AVAILABLE, None),
        )

    # Frontend catalog caps (editor.* / edit.*).
    if cap["adapter"] == "frontend":
        if status == UI_ONLY:
            gap = (NOT_IMPL, R_FRONTEND_WIDGET)
            return row((UI_ONLY, R_FRONTEND_WIDGET), gap, gap, gap, gap, gap)
        # available frontend caps: dispatchCommand, getSceneSnapshot, edit.*
        web = gap = (NOT_IMPL, R_BROWSER_SESSION)
        if cid == "edit.undo":
            web = (AVAILABLE, None)  # scene.undo tool shares GUI history (TASK-180, derived TASK-196)
        elif cid == "editor.getSceneSnapshot":
            web = (NOT_IMPL, "WebMCP inspect/scene.get summarize the open document; this cap is not exposed verbatim")
        elif cid == "editor.dispatchCommand":
            web = (NOT_IMPL, "internal session entry point; the TASK-196 derived WebMCP tools run over the same dispatcher")
        return row((AVAILABLE, None), gap, gap, gap, web, gap)

    # editor-protocol trait caps (SceneApi, WorldApi, ...).
    if cap["adapter"] not in ("editor-bevy", "editor-wasm", "none"):
        raise ValueError(f"unclassified capability {cid} (adapter={cap['adapter']})")
    if status == AVAILABLE:
        gap = (NOT_IMPL, R_PROTOCOL_TYPED_ONLY)
        return row((AVAILABLE, None), gap, gap, gap,
                   (NOT_IMPL, "not registered on the WebMCP surface (TASK-196 derived set)"), gap)
    # not-implemented trait caps: no adapter anywhere, with two
    # declared surface exceptions where a live session tool does
    # implement the user-visible operation today.
    gap = (NOT_IMPL, R_PROTOCOL_NO_ADAPTER)
    cells = {s: gap for s in SURFACES}
    if api == "SceneApi":
        cells["GUI"] = (UI_ONLY, "entity editing exists in the GUI through the change-set/dispatcher flow, not the typed SceneApi trait (inventory note)")
    if cid == "SceneApi.set_field":
        cells["WebMCP"] = (AVAILABLE, None)  # component.set_field (TASK-196 derived)
    return cells


# TASK-238 evidence (generated section below): per-rig-capability
# execution evidence by interface. A rig capability missing here
# aborts generation — no rig row without declared evidence.
# PASS means the adapter was executed in the named gate; NOT_RUN
# is declared, never upgraded by inventory presence.
RIG_EVIDENCE = {
    "gui_bridge": (
        "bridge over RigServicePort in wasm_rig_studio (TASK-236), "
        "service-tested; browser execution NOT_RUN in the Rust gate"
    ),
    "gui_gap": "NOT_RUN — no bridge handler yet (declared gap)",
    "cli": "PASS — tests/rig_cli.rs + tests/rig_parity.rs path C (TASK-238)",
    "sdk": (
        "PASS via persistent-transport args dispatch (= CLI core, "
        "rig_parity path C); typed TS SDK methods NOT_RUN "
        "(none exist; no node_modules in this gate)"
    ),
    "mcp": "PASS — tests/rig_parity.rs path D (real editor-mcp-server stdio binary)",
    "webmcp": "NOT_RUN — no WebMcp passport surface (declared exception)",
    "codemode": (
        "allowlist PASS (derived_codemode_tools; code_mode gate); "
        "execution NOT_RUN — OpenSandbox provider unreachable, "
        "runner fails closed (provider_unavailable)"
    ),
}
RIG_BRIDGE_OPS = {
    "rig.get", "rig.create", "rig.set_bone_rotation",
    "rig.set_bone_translation", "rig.set_ik_target",
    "rig.set_vertex_weight", "rig.set_active_skin",
    "rig.generate_walk_clip", "rig.set_active_clip",
    "rig.edit_clip_rotation_key",
}

# TASK-238 audit of the remaining Studios: declared gaps only.
# Nothing here claims PASS; each row cites the code that exists
# and the surface(s) with no adapter or no inventory entry.
STUDIO_AUDIT = [
    ("Rigging Studio", "RigService (editor-application) + RigOp contract (editor-model) + Bevy runtime (TASK-237)",
     "inventoried TASK-238 (13 rig.* entries); CLI/MCP/CodeMode executed, GUI bridge partial, WebMCP none"),
    ("Sprite Studio", "wasm_sprite_studio bridge; sprite_cli sidecar library; scene-cli sprite-* subcommands exist",
     "GAP: zero inventory entries — no passport, no derived MCP/CodeMode/WebMCP tools"),
    ("Atlas Studio", "wasm_atlas_studio bridge; atlas_cli library; scene-cli atlas-* subcommands exist",
     "GAP: zero inventory entries — no passport, no derived MCP/CodeMode/WebMCP tools"),
    ("World Workspace", "WorldApi trait (editor-protocol) + WorldWorkspace GUI panel",
     "GAP (declared since TASK-187): all WorldApi.* inventory entries not-implemented, no native service adapter"),
    ("Logic Graph / Animation", "SceneService logic/animation ops (TASK-193)",
     "covered: inventoried logic.*/anim.*, CLI/SDK/MCP/CodeMode; WebMCP exception declared (TASK-196). No new gap"),
    ("Physics Studio", "editor-model physics types; SetPhysicsStudioState processor arm (editor-bevy)",
     "GAP: no inventory entries, no native CLI/MCP authoring ops — NOT_RUN"),
    ("Audio Synth", "editor-model audio_synth + editor-application audio_synth tests",
     "GAP: synth library only; no inventory entries, no CLI/MCP surface — NOT_RUN"),
    ("Localization", "editor-model localization + LocalizationService (editor-application)",
     "GAP: service only; no inventory entries, no CLI/MCP surface — NOT_RUN"),
    ("Character Blueprint / Gameplay Lab", "editor-model character_blueprint / gameplay_lab",
     "GAP: model types only; no inventory entries, no CLI/MCP surface — NOT_RUN"),
]


def main() -> int:
    inventory = json.loads(INVENTORY.read_text())
    caps = inventory["capabilities"]
    # TASK-187: the matrix must not diverge from the canonical
    # passports. Every passport needs a justified exception when it
    # has no applicable surface, and its surface set must equal the
    # matrix row's available set.
    passports = {p["id"]: p for p in inventory.get("passports", [])}
    rows = []
    undeclared = []
    for cap in caps:
        passport = passports.get(cap["id"])
        if passport is None:
            undeclared.append(f"{cap['id']}: missing TASK-187 passport")
            continue
        if not passport["surfaces"] and not passport.get("exception"):
            undeclared.append(f"{cap['id']}: no applicable surface and no passport exception")
        cells = classify(cap)
        # A passport surface is applicable whether the matrix cell is
        # `available` or the GUI-only `ui-only` context exception.
        matrix_available = {
            s for s in SURFACES if cells[s][0] in (AVAILABLE, UI_ONLY)
        }
        passport_available = {
            PASSPORT_SURFACE_NAMES[s] for s in passport["surfaces"]
        }
        if matrix_available != passport_available:
            undeclared.append(
                f"{cap['id']}: surfaces diverge "
                f"(passport={sorted(passport_available)}, matrix={sorted(matrix_available)})"
            )
        assert set(cells) == set(SURFACES), f"{cap['id']}: surface set mismatch"
        notes = []
        for surface in SURFACES:
            cell, reason = cells[surface]
            assert cell in (AVAILABLE, UI_ONLY, NOT_IMPL), f"{cap['id']}/{surface}: bad cell {cell}"
            if cell != AVAILABLE:
                if not reason:
                    undeclared.append(f"{cap['id']} x {surface}")
                notes.append(f"{surface}: {reason}")
        rows.append((cap, cells, "; ".join(notes) if notes else "—"))
    if undeclared:
        print("UNDECLARED GAPS (refusing to emit matrix):", file=sys.stderr)
        for gap in undeclared:
            print(f"  {gap}", file=sys.stderr)
        return 1

    counts = {s: {AVAILABLE: 0, UI_ONLY: 0, NOT_IMPL: 0} for s in SURFACES}
    for _, cells, _ in rows:
        for surface in SURFACES:
            counts[surface][cells[surface][0]] += 1

    lines = [
        "# Agentic parity matrix (TASK-185, TASK-187 passports, TASK-238 rigging evidence)",
        "",
        "Generated by `python3 scripts/generate-parity-matrix.py` from",
        "`crates/editor-protocol/capabilities.json` (TASK-171 inventory).",
        "Do not edit by hand; fix the inventory or the generator rules and re-run.",
        "",
        "Surfaces: GUI (frontend session) / CLI (`editor-scene-cli`, TASK-172) /",
        "SDK TS (`EditorSdk`, TASK-174) / MCP (`editor-mcp-server` stdio, TASK-176+181) /",
        "WebMCP (browser tools derived from the passports, TASK-196) / Code Mode (`editor-code-mode` bridge, TASK-177).",
        "Cell vocabulary is the inventory's: `available`, `ui-only`, `not-implemented`.",
        "Every non-available cell carries its declared reason in Notes.",
        "",
        "## Per-surface counts",
        "",
        "| Surface | available | ui-only | not-implemented |",
        "| --- | --- | --- | --- |",
    ]
    for surface in SURFACES:
        c = counts[surface]
        lines.append(f"| {surface} | {c[AVAILABLE]} | {c[UI_ONLY]} | {c[NOT_IMPL]} |")
    lines += [
        "",
        f"Inventory entries: {len(caps)}.",
        "",
        "## Matrix",
        "",
        "| Capability | Inventory status | Adapter | " + " | ".join(SURFACES) + " | Notes (declared gaps) |",
        "| --- | --- | --- | " + " | ".join("---" for _ in SURFACES) + " | --- |",
    ]
    for cap, cells, notes in rows:
        line = f"| `{cap['id']}` | {cap['status']} | {cap['adapter']} |"
        line += "".join(f" {cells[s][0]} |" for s in SURFACES)
        lines.append(line + f" {notes} |")
    lines.append("")

    # TASK-238: rigging evidence section (capability x passport
    # profile x interface) + remaining-Studios audit. Generated
    # from the same passports; fails if a rig capability has no
    # evidence entry or a passport surface has no status.
    rig_caps = [c for c in caps if c["id"].startswith("rig.")]
    lines += [
        "## TASK-238 rigging evidence (capability x profile x interface)",
        "",
        "Profile = TASK-187 passport predicates. Evidence PASS means the",
        "adapter executed in the named gate; NOT_RUN is declared and is",
        "never upgraded by inventory presence alone.",
        "",
        "| Capability | declared | implemented | authorized | verified | GUI | CLI | SDK | MCP | WebMCP | Code Mode |",
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
    ]
    for cap in rig_caps:
        cid = cap["id"]
        passport = passports[cid]
        gui_ev = RIG_EVIDENCE["gui_bridge"] if cid in RIG_BRIDGE_OPS else RIG_EVIDENCE["gui_gap"]
        cells = {
            "GUI": gui_ev,
            "CLI": RIG_EVIDENCE["cli"],
            "SDK": RIG_EVIDENCE["sdk"],
            "MCP": RIG_EVIDENCE["mcp"],
            "WebMCP": RIG_EVIDENCE["webmcp"],
            "Code Mode": RIG_EVIDENCE["codemode"],
        }
        # No evidence cell may claim PASS on a surface the passport
        # does not grant (except the declared NOT_RUN cells).
        granted = {
            ("SDK" if PASSPORT_SURFACE_NAMES[s] == "SDK TS" else PASSPORT_SURFACE_NAMES[s])
            for s in passport["surfaces"]
        }
        for surface, text in cells.items():
            if text.startswith("PASS") and surface not in granted:
                undeclared.append(f"{cid} x {surface}: PASS evidence without passport surface")
        lines.append(
            f"| `{cid}` | {str(passport['declared']).lower()} | {str(passport['implemented']).lower()} "
            f"| {str(passport['authorized']).lower()} | {str(passport['verified']).lower()} "
            f"| {cells['GUI']} | {cells['CLI']} | {cells['SDK']} | {cells['MCP']} "
            f"| {cells['WebMCP']} | {cells['Code Mode']} |"
        )
    if undeclared:
        print("UNDECLARED GAPS (refusing to emit matrix):", file=sys.stderr)
        for gap in undeclared:
            print(f"  {gap}", file=sys.stderr)
        return 1
    lines += [
        "",
        "Differential proof (TASK-238 AC1): tests/rig_parity.rs runs one",
        "12-op scenario (create, bone rotation/translation, IK, vertex",
        "weight, skin, walk bake, key edit, clip clear, instance add/pose/",
        "select) through the service, the RigServicePort, the CLI dispatch",
        "and the real MCP stdio binary — per-step rig revisions must match",
        "exactly, and stale-revision / unknown-instance / unknown-bone error",
        "objects must be byte-equal across service, CLI and MCP.",
        "",
        "## Remaining Studios audit (TASK-238) — declared gaps",
        "",
        "| Studio | What exists | Gap (no PASS claimed) |",
        "| --- | --- | --- |",
    ]
    for studio, exists, gap in STUDIO_AUDIT:
        lines.append(f"| {studio} | {exists} | {gap} |")
    lines.append("")

    OUTPUT.write_text("\n".join(lines))
    print(f"wrote {OUTPUT.relative_to(ROOT)} ({len(caps)} capabilities)")
    for surface in SURFACES:
        c = counts[surface]
        print(f"  {surface}: available={c[AVAILABLE]} ui-only={c[UI_ONLY]} not-implemented={c[NOT_IMPL]}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
