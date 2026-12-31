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
- SDK server: persistent NDJSON dispatch of editor-sdk-server
  over the same core (passport surface `sdk`; the retired
  TypeScript SDK package never had typed methods over it —
  TASK-629 relabelled this column, counts unchanged).
- MCP: editor-mcp-server stdio tools (TASK-176 + lenses TASK-181).
- WebMCP: the catalog-derived registered browser tools (TASK-196,
  `derived_webmcp_tools` over the TASK-187 passports).
- Code Mode: the TASK-177 bridge default allowlist over MCP.

TASK-287: this generator is pure rendering of the golden JSON. The
per-capability classification (effect, surfaces, ui-only surfaces,
contract) lives as literal fields of each inventory entry in
Rust, so the matrix cells are read from `capabilities[].surfaces`
/ `ui_only_surfaces` and the passport list is only integrity-
checked against them (entry surfaces must equal passport
surfaces; a passport surface set with no exception fails). There
is no per-capability `classify` table here any more; gap reasons
below are small templates keyed by JSON fields (status, adapter,
passport exception), never by capability id. The generator FAILS
rather than emitting an undocumented cell: any non-available cell
without a reason aborts generation (TASK-185 AC1).

TASK-290: the status vocabulary is the Rust `EvidenceStatus`
enum in editor-protocol — availability (`available` / `ui-only` /
`not-implemented`) for cells, execution evidence (`pass` /
`not-run` / `wired`) for the TASK-238/271 tables. This script
mints no second vocabulary: it validates every passport's
`evidence` field against that enum's wire names (read from the
golden JSON) and classifies evidence-cell claims through the
same word set. The per-cell cause texts (named test gates,
declared gaps) stay literal below because they carry honest
provenance no enum variant can encode; their status word is
always one of the enum's.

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

SURFACES = ["GUI", "CLI", "SDK server", "MCP", "WebMCP", "Code Mode"]

# TASK-187 passport surface names (capabilities.json `passports[].surfaces`)
# mapped onto the matrix surface names above.
PASSPORT_SURFACE_NAMES = {
    "gui": "GUI",
    "cli": "CLI",
    "sdk": "SDK server",
    "mcp": "MCP",
    "web-mcp": "WebMCP",
    "code-mode": "Code Mode",
}
AVAILABLE = "available"
UI_ONLY = "ui-only"
NOT_IMPL = "not-implemented"

# TASK-290: wire names of editor_protocol::EvidenceStatus — the
# single status vocabulary. Availability words above are its
# first axis; these are the execution-evidence axis. Evidence
# cell texts below lead with (or contain) the screaming forms;
# the mapping is the enum's, never a per-table re-invention.
EVIDENCE_VOCABULARY = {
    "available", "ui-only", "not-implemented", "pass", "not-run", "wired",
}
_EVIDENCE_PREFIXES = {"PASS": "pass", "NOT_RUN": "not-run", "wired": "wired"}


def evidence_status_word(text):
    """EvidenceStatus wire name an evidence cell claims, by its
    leading status word; None for compound cells that lead with
    prose (e.g. "allowlist PASS (...); execution NOT_RUN ...")."""
    for prefix, wire in _EVIDENCE_PREFIXES.items():
        if text.startswith(prefix):
            return wire
    return None


def claims_executed_path(text):
    """True when the cell claims an executed/wired adapter path
    (`pass` or `wired` in EvidenceStatus vocabulary)."""
    return evidence_status_word(text) in ("pass", "wired")


def vocabulary_words_in(text):
    """EvidenceStatus words present in a (possibly compound)
    evidence cell text."""
    return {wire for prefix, wire in _EVIDENCE_PREFIXES.items() if prefix in text}

# Inverse of PASSPORT_SURFACE_NAMES: matrix surface -> passport key.
MATRIX_SURFACE_KEYS = {v: k for k, v in PASSPORT_SURFACE_NAMES.items()}

# Gap-reason templates, keyed only by golden JSON fields (TASK-287).
R_FRONTEND_WIDGET = (
    "frontend widget/modal/selection state; no protocol operation "
    "backs it (inventory ui-only)"
)
R_GUI_WEB_STORE = (
    "GUI edits scenes in the browser web store (editor.scene* ui-only caps), "
    "not the native filesystem surface behind this id"
)
R_BROWSER_SESSION = "browser (frontend/WASM) session only; no agent-surface entry point"


def gap_reason(cap, passport, surface):
    """Declared reason for one non-available cell, from JSON fields only."""
    pkey = MATRIX_SURFACE_KEYS[surface]
    if pkey in cap.get("ui_only_surfaces", []):
        # ui-only cell: frontend widget caps, or native scene-document
        # ops the GUI reaches only through the browser web store.
        return R_FRONTEND_WIDGET if cap["status"] == UI_ONLY else R_GUI_WEB_STORE
    # not-implemented cell.
    exception = passport.get("exception") or ""
    if exception.startswith("MCP/CodeMode not applicable:") and pkey in (
        "mcp", "web-mcp", "code-mode",
    ):
        return exception
    if cap["adapter"] == "frontend":
        return R_FRONTEND_WIDGET if cap["status"] == UI_ONLY else R_BROWSER_SESSION
    if surface == "WebMCP":
        return "no WebMCP tool derived for this operation (passport declares no WebMcp surface)"
    if surface == "GUI":
        return "no GUI adapter wired for this operation (passport declares no Gui surface)"
    surfaces = ", ".join(passport["surfaces"]) or "none"
    return f"no entry point on this surface (passport surfaces: {surfaces})"


def render_cells(cap, passport):
    """{surface: (cell, reason_or_None)} read purely from the golden fields."""
    surfaces = cap["surfaces"]
    ui_only = cap.get("ui_only_surfaces", [])
    cells = {}
    for surface in SURFACES:
        pkey = MATRIX_SURFACE_KEYS[surface]
        if pkey in ui_only:
            cells[surface] = (UI_ONLY, gap_reason(cap, passport, surface))
        elif pkey in surfaces:
            cells[surface] = (AVAILABLE, None)
        else:
            cells[surface] = (NOT_IMPL, gap_reason(cap, passport, surface))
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
    "webmcp_pass": (
        "PASS — frontend/tests/webmcp-real-session.spec.ts (TASK-794 real "
        "browser CDP WebMCP.invokeTool vs GUI and shared golden "
        "tests/fixtures/rig-webmcp-golden.json, proved equal to service/CLI/MCP "
        "by tests/rig_parity.rs)"
    ),
    "webmcp": "NOT_RUN — no WebMcp passport surface (declared exception)",
    "codemode": (
        "allowlist PASS (derived_codemode_tools; code_mode gate); "
        "execution NOT_RUN — OpenSandbox provider unreachable, "
        "runner fails closed (provider_unavailable)"
    ),
}
# TASK-238 audit of the remaining Studios: declared gaps only.
# Nothing here claims PASS; each row cites the code that exists
# and the surface(s) with no adapter or no inventory entry.
STUDIO_AUDIT = [
    ("Rigging Studio", "RigService (editor-application) + RigOp contract (editor-model) + Bevy runtime (TASK-237)",
     "inventoried TASK-238 (13 rig.* entries); CLI/MCP/CodeMode executed, GUI bridge partial; WebMCP TASK-794 on exactly 3 ops (rig.get, rig.edit_clip_rotation_key, rig.set_instance_bone_rotation) via real-browser spec + shared golden; remaining 10 ops declared exception"),
    ("Sprite Studio", "wasm_sprite_studio bridge; sprite_cli sidecar library; scene-cli sprite-* subcommands exist",
     "partially inventoried TASK-798: sprite.compose_export (1 entry) executed on CLI/SDK/MCP/CodeMode (tests/sprite_compose_export.rs, mcp_stdio, sdk_persistent_server, code_mode); WebMCP declared NOT_RUN (native project files delivered to host, no browser FS capability); remaining sprite-* verbs still uninventoried"),
    ("Atlas Studio", "wasm_atlas_studio bridge; atlas_cli library; scene-cli atlas-* subcommands exist",
     "partially inventoried TASK-799: atlas.pack (1 entry) executed on CLI/SDK/MCP/CodeMode (tests/atlas_case_799.rs); WebMCP host-delivered (no WebMcp surface, native project files); remaining atlas-* verbs still uninventoried"),
    ("World Workspace", "editor-bevy WASM world bridge (create_world_wasm et al.) + WorldWorkspace GUI panel + editor-model world_studio generator + editor-application world-generate scene-cli subcommand",
     "partially inventoried TASK-804: world.generate (1 entry) executed on CLI/SDK/MCP/CodeMode (tests/world_case_804.rs); WebMCP declared NOT_RUN (canonical artifact delivered to host --out, no browser FS capability); WASM bridge fns and TopologyIssue/WorldSummary DTOs still uninventoried"),
    ("Logic Graph / Animation", "SceneService logic/animation ops (TASK-193)",
     "covered: inventoried logic.*/anim.*, CLI/SDK/MCP/CodeMode; WebMCP exception declared (TASK-196). No new gap"),
    ("Physics Studio", "editor-model physics types; SetPhysicsStudioState processor arm (editor-bevy); physics-* scene-cli verbs",
     "partially inventoried TASK-800: physics.simplify_rebake (1 entry) executed on CLI/SDK/MCP/CodeMode (tests/physics_simplify_rebake.rs, mcp_stdio, sdk_persistent_server, code_mode); WebMCP declared NOT_RUN (native project files delivered to host, no browser FS capability); physics-get/set/move-vertex verbs still uninventoried"),
    ("Audio Synth", "editor-model audio_synth (SoundRecipe/render_audio) + editor-application audio-render scene-cli subcommand + gen.audio.synth generator",
     "partially inventoried TASK-803: audio.render (1 entry) executed on CLI/SDK/MCP/CodeMode (tests/audio_case_803.rs); WebMCP declared NOT_RUN (WAV export delivered to host, no browser FS capability); audible listening NOT_RUN (synthesis to WAV is not playback, LISTENING_STATUS)"),
    ("Localization", "editor-model localization + LocalizationService (editor-application)",
     "GAP: service only; no inventory entries, no CLI/MCP surface — NOT_RUN"),
    ("Character Blueprint / Gameplay Lab", "editor-model character_blueprint / gameplay_lab",
     "GAP: model types only; no inventory entries, no CLI/MCP surface — NOT_RUN"),
]


# TASK-271 PG parity audit: per-group execution evidence for the
# evolutivo surfaces (selection TASK-247, ChangeSets TASK-248,
# discovery TASK-249, gallery TASK-255, playground TASK-256/269,
# playtest TASK-254/267/268). PASS means the adapter executed in
# the named gate; "wired" means a handler exists in code and its
# dedicated execution gate is NOT_RUN (declared, never upgraded
# by passport presence). Generation aborts if an inventoried PG
# capability has no evidence entry or a PASS/"wired" cell names a
# surface its passport does not grant.
PG_EVIDENCE = {
    "selection": {
        "prefixes": ("selection.",),
        "gui": "NOT_RUN — no browser bridge handler (declared gap)",
        "cli": "PASS — tests/selection_service.rs (selection-resolve/annotate dispatch)",
        "sdk": "PASS via persistent-transport args dispatch (= CLI core); typed client methods NOT_RUN (none exist; NDJSON dispatch only)",
        "mcp": "NOT_RUN — no handler wired in editor-mcp-server (TASK-271 declared gap; passport corrected to Cli/Sdk)",
        "webmcp": "NOT_RUN — not a graphic-session dispatcher op (declared exception)",
        "codemode": "NOT_RUN — no MCP tool to forward to (TASK-271 declared gap)",
    },
    "change_set": {
        "prefixes": ("change_set.",),
        "gui": "NOT_RUN — GUI approval rides the existing ChangeWorkbench lane; no browser bridge for the native ops (declared gap)",
        "cli": "PASS — tests/changeset_service.rs (change-set-preview/apply/reject dispatch)",
        "sdk": "PASS via persistent-transport args dispatch (= CLI core); typed client methods NOT_RUN (none exist; NDJSON dispatch only)",
        "mcp": "NOT_RUN — no handler wired in editor-mcp-server (TASK-271 declared gap; passport corrected to Cli/Sdk)",
        "webmcp": "NOT_RUN — not a graphic-session dispatcher op (declared exception)",
        "codemode": "NOT_RUN — no MCP tool to forward to (TASK-271 declared gap)",
    },
    "discovery": {
        "prefixes": ("discovery.",),
        "gui": "NOT_RUN — no GUI discovery panel/bridge handler wired (declared gap)",
        "cli": "PASS — tests/discovery.rs (discovery-query/plan dispatch)",
        "sdk": "PASS — tests/discovery.rs sdk_and_cli_discovery_agree (discover_at/plan_at + persistent transport); typed client methods NOT_RUN (none exist; NDJSON dispatch only)",
        "mcp": "PASS — tests/discovery.rs mcp_discovery_query_and_plan_match_cli_envelopes (real stdio binary)",
        "webmcp": "NOT_RUN — not a graphic-session dispatcher op (declared exception)",
        "codemode": "allowlist PASS (derived_codemode_tools); execution NOT_RUN — OpenSandbox provider unreachable, runner fails closed",
    },
    "gallery": {
        "prefixes": ("gallery.",),
        "gui": "NOT_RUN — no GUI gallery panel/bridge handler wired (declared gap, tests/gallery.rs passport gate)",
        "cli": "PASS — tests/gallery.rs (gallery-list/describe/preview/instantiate/remix dispatch)",
        "sdk": "PASS via persistent-transport args dispatch (= CLI core, tests/gallery.rs SDK route); typed client methods NOT_RUN (none exist; NDJSON dispatch only)",
        "mcp": "wired — GENERIC_OPS gallery-* ops forward to the shared scene-CLI dispatch; dedicated stdio execution NOT_RUN",
        "webmcp": "NOT_RUN — not a graphic-session dispatcher op (declared exception)",
        "codemode": "allowlist PASS (derived_codemode_tools); execution NOT_RUN — OpenSandbox provider unreachable, runner fails closed",
    },
    "playground": {
        "prefixes": ("playground.",),
        "gui": "PASS — PlaygroundPanel + WASM playground_bridge over the open document (TASK-269 browser run, Playwright/CDP)",
        "cli": "PASS — tests/playground.rs (playground-run/snapshot dispatch)",
        "sdk": "PASS via persistent-transport args dispatch (= CLI core); typed client methods NOT_RUN (none exist; NDJSON dispatch only)",
        "mcp": "wired — GENERIC_OPS playground-run/snapshot forward to the shared dispatch; dedicated stdio execution NOT_RUN",
        "webmcp": "PASS — webmcp-adapter playground.run/snapshot over the graphic gateway (frontend tests + TASK-269 browser run)",
        "codemode": "allowlist PASS (derived_codemode_tools); execution NOT_RUN — OpenSandbox provider unreachable, runner fails closed",
    },
    "playtest": {
        "prefixes": ("editor-playtest.",),
        "gui": "PASS — WASM playground_playtest_verify/inspect/diagnose bridge + PlaygroundPanel visor (TASK-369 browser spec); Lab-world verify only, DocumentPlayback stays native, replay paste is the advanced escape (no selector)",
        "gui_gap": "NOT_RUN — no GUI bridge staging op for this op (diagnose stages nothing; correction staging rides the playground flow playtest step)",
        "cli": "PASS — tests/playtest.rs (editor-playtest-cli verify/inspect/propose-correction)",
        "sdk": "PASS — editor-sdk-server playtest.* methods over the shared replay core (tests/playtest.rs); typed client methods NOT_RUN (none exist; NDJSON dispatch only)",
        "mcp": "PASS — tests/mcp_stdio.rs mcp_stdio_playtest_tools (real stdio binary)",
        "webmcp": "NOT_RUN — native Bevy playback, not a browser session op (declared exception)",
        "codemode": "allowlist PASS (derived_codemode_tools); execution NOT_RUN — OpenSandbox provider unreachable, runner fails closed",
    },
}
PG_SURFACE_KEYS = {
    "GUI": "gui", "CLI": "cli", "SDK server": "sdk",
    "MCP": "mcp", "WebMCP": "webmcp", "Code Mode": "codemode",
}

# TASK-271 audit of the non-inventoried PG cores: real code with
# zero inventory entries. Every surface is NOT_RUN with its cause
# named; nothing here claims PASS. Inventoring any of these cores
# later must add its inventory entry (literal effect/surfaces) + evidence row.
PG_UNINVENTORIED_AUDIT = [
    ("Experiments (TASK-250)", "ExperimentService core (editor-application::experiments): variants via execute_candidate, publish staged as PendingChangeSet",
     "reachable only inside playground flows (native playground.run steps; graphic-lane run_experiment steps are typed not_run on wasm32); no direct CLI subcommand, MCP tool, typed SDK-server method, GUI or WebMCP surface — NOT_RUN (declared in the module doc)"),
    ("Remix core (TASK-251)", "pure editor-model core (remix.rs): linked-variant/independent-copy derivation with provenance",
     "no surface wired (GUI/SDK/DSL/CLI/MCP/WebMCP/CodeMode NOT_RUN, declared in the module doc); only gallery.remix (a different, inventoried op) is surfaced"),
    ("Semantic Canvas (TASK-252)", "pure editor-model core (semantic_canvas.rs) + mirroring TS pure helpers in CanvasEntityDrag.tsx",
     "browser gesture capture → WASM bridge NOT_RUN (declared in the module doc); no inventory entry on any surface"),
    ("Sketch interpretation (TASK-253)", "pure editor-model core (sketch_interpretation.rs): strokes → uncertain candidates → ChangeSets; NoSketchImageProvider seam",
     "pure-core only: no viewport capture UI, SDK/CLI/MCP/WASM wiring (declared NOT_RUN); image input NOT_RUN (no provider wired)"),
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
        # TASK-287 integrity (not classification): the entry's literal
        # `surfaces` must equal its passport surfaces, and every
        # `ui_only_surfaces` entry must be an applicable surface.
        entry_surfaces = set(cap.get("surfaces", []))
        passport_surfaces = set(passport["surfaces"])
        if entry_surfaces != passport_surfaces:
            undeclared.append(
                f"{cap['id']}: entry surfaces diverge from passport "
                f"(entry={sorted(entry_surfaces)}, passport={sorted(passport_surfaces)})"
            )
        if not set(cap.get("ui_only_surfaces", [])) <= entry_surfaces:
            undeclared.append(f"{cap['id']}: ui_only_surfaces not a subset of surfaces")
        # TASK-290 integrity: the passport evidence must be an
        # EvidenceStatus wire name and must not claim more than
        # its predicates back (`pass` requires verified).
        evidence = passport.get("evidence")
        if evidence not in EVIDENCE_VOCABULARY:
            undeclared.append(f"{cap['id']}: passport evidence {evidence!r} outside EvidenceStatus vocabulary")
        elif evidence == "pass" and not passport["verified"]:
            undeclared.append(f"{cap['id']}: pass evidence without verified predicate")
        elif evidence == "not-implemented" and passport["implemented"]:
            undeclared.append(f"{cap['id']}: not-implemented evidence but implemented")
        cells = render_cells(cap, passport)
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
        "# Agentic parity matrix (TASK-185, TASK-187 passports, TASK-238 rigging evidence, TASK-271 PG parity audit)",
        "",
        "Generated by `python3 scripts/generate-parity-matrix.py` from",
        "`crates/editor-protocol/capabilities.json` (TASK-171 inventory).",
        "Do not edit by hand; fix the inventory and re-run.",
        "",
        "Surfaces: GUI (frontend session) / CLI (`editor-scene-cli`, TASK-172) /",
        "SDK server (`editor-sdk-server` NDJSON; TS SDK retired TASK-629) / MCP (`editor-mcp-server` stdio, TASK-176+181) /",
        "WebMCP (browser tools derived from the passports, TASK-196) / Code Mode (`editor-code-mode` bridge, TASK-177).",
        "Cell vocabulary is the inventory's: `available`, `ui-only`, `not-implemented`.",
        "Every non-available cell carries its declared reason in Notes.",
        "",
        "TASK-287: cells are rendered purely from the golden fields",
        "(`capabilities[].surfaces` / `ui_only_surfaces`); the classification",
        "lives as literal fields of each inventory entry in Rust.",
        "",
        "TASK-290: cell and evidence status words are the Rust",
        "`editor_protocol::EvidenceStatus` vocabulary (`available` / `ui-only` /",
        "`not-implemented` cells; `pass` / `not-run` / `wired` evidence), validated",
        "against each passport's derived `evidence` field; per-cell cause texts",
        "(named gates, declared gaps) stay literal in the generator.",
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
        gui_ev = (
            RIG_EVIDENCE["gui_bridge"]
            if "gui" in passport["surfaces"]
            else RIG_EVIDENCE["gui_gap"]
        )
        # TASK-794: the three rig ops carrying a WebMcp passport
        # declare their real-browser evidence; the remaining rig
        # ops keep the declared exception.
        webmcp_ev = (
            RIG_EVIDENCE["webmcp_pass"]
            if "web-mcp" in passport["surfaces"]
            else RIG_EVIDENCE["webmcp"]
        )
        cells = {
            "GUI": gui_ev,
            "CLI": RIG_EVIDENCE["cli"],
            "SDK": RIG_EVIDENCE["sdk"],
            "MCP": RIG_EVIDENCE["mcp"],
            "WebMCP": webmcp_ev,
            "Code Mode": RIG_EVIDENCE["codemode"],
        }
        # No evidence cell may claim PASS on a surface the passport
        # does not grant (except the declared NOT_RUN cells).
        granted = {
            ("SDK" if PASSPORT_SURFACE_NAMES[s] == "SDK server" else PASSPORT_SURFACE_NAMES[s])
            for s in passport["surfaces"]
        }
        for surface, text in cells.items():
            if not vocabulary_words_in(text):
                undeclared.append(f"{cid} x {surface}: evidence cell outside EvidenceStatus vocabulary: {text!r}")
            if evidence_status_word(text) == "pass" and surface not in granted:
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

    # TASK-271: PG parity audit (inventoried evolutivo surfaces).
    # Fails closed: every inventoried PG capability needs an
    # evidence entry, and no PASS/"wired" cell may name a surface
    # its passport does not grant.
    def pg_group(cid):
        for group, ev in PG_EVIDENCE.items():
            if cid.startswith(ev["prefixes"]):
                return group, ev
        return None, None

    pg_caps = [
        c for c in caps
        if pg_group(c["id"])[0] is not None
    ]
    lines += [
        "## TASK-271 PG parity audit (declared vs real, per surface)",
        "",
        "Declared = TASK-187 passport surfaces (cross-checked against the",
        "matrix rows above). Real = handler/executable path per surface.",
        "PASS means the adapter executed in the named gate; \"wired\" means",
        "a handler exists in code and its dedicated execution gate is",
        "NOT_RUN. Every NOT_RUN cell names its cause. TASK-271 corrected",
        "the selection/change_set passports to [Cli, Sdk]: the MCP server",
        "wired no handler for them, so the derived tools/list advertised",
        "dead tools (and discovery offered them for the MCP surface).",
        "",
        "| Capability | declared | implemented | authorized | verified | GUI | CLI | SDK | MCP | WebMCP | Code Mode |",
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
    ]
    for cap in pg_caps:
        cid = cap["id"]
        _, ev = pg_group(cid)
        passport = passports[cid]
        granted = {PASSPORT_SURFACE_NAMES[s] for s in passport["surfaces"]}
        cells = {}
        for surface in SURFACES:
            text = ev[PG_SURFACE_KEYS[surface]]
            # TASK-374: a group may declare a gui_gap for ops its
            # passport does not grant Gui (playtest propose_correction:
            # diagnose stages nothing), mirroring RIG_EVIDENCE above.
            if (
                surface == "GUI"
                and "gui" not in passport["surfaces"]
                and "gui_gap" in ev
            ):
                text = ev["gui_gap"]
            cells[surface] = text
            if not vocabulary_words_in(text):
                undeclared.append(f"{cid} x {surface}: evidence cell outside EvidenceStatus vocabulary: {text!r}")
            claims_path = claims_executed_path(text)
            if claims_path and surface not in granted:
                undeclared.append(
                    f"{cid} x {surface}: evidence claims a path the passport does not grant"
                )
        lines.append(
            f"| `{cid}` | {','.join(passport['surfaces'])} | {str(passport['implemented']).lower()} "
            f"| {str(passport['authorized']).lower()} | {str(passport['verified']).lower()} "
            f"| {cells['GUI']} | {cells['CLI']} | {cells['SDK server']} | {cells['MCP']} "
            f"| {cells['WebMCP']} | {cells['Code Mode']} |"
        )
    if undeclared:
        print("UNDECLARED GAPS (refusing to emit matrix):", file=sys.stderr)
        for gap in undeclared:
            print(f"  {gap}", file=sys.stderr)
        return 1
    lines += [
        "",
        "## TASK-271 non-inventoried PG cores — declared gaps",
        "",
        "| Core | What exists | Gap (no PASS claimed) |",
        "| --- | --- | --- |",
    ]
    for core, exists, gap in PG_UNINVENTORIED_AUDIT:
        lines.append(f"| {core} | {exists} | {gap} |")
    lines.append("")

    OUTPUT.write_text("\n".join(lines))
    print(f"wrote {OUTPUT.relative_to(ROOT)} ({len(caps)} capabilities)")
    for surface in SURFACES:
        c = counts[surface]
        print(f"  {surface}: available={c[AVAILABLE]} ui-only={c[UI_ONLY]} not-implemented={c[NOT_IMPL]}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
