/**
 * RigStudioPanel (TASK-218, C12) — human Rigging & Animation Studio.
 *
 * Presentation only: every edit is captured as intent (numbers,
 * selections) and sent to the Rust bridges (`rig_studio_*`), which
 * compute the next `RigStudioState` in `editor-model` (template
 * creation, snapping, IK re-solve, weight renormalisation, walk
 * baking, key edits) and commit it through the document command
 * log, so undo/redo/save behave exactly like the rest of the GUI.
 * The viewport draws world positions returned by Rust FK
 * (`rig_studio_fk` / `rig_studio_sample_clip`); the only math here
 * is fitting those points into the SVG viewBox.
 *
 * Controls are numeric (no gizmo handles): rotation/translation
 * pose overrides with optional Rust-side snapping, IK target x/y,
 * per-vertex bone weights, timeline play/scrub with numeric key
 * editing ("editar curva"), skin selector, walk generation,
 * ghosting (previous-sample overlay) and a metrics readout.
 * Graph-editor curve widgets and Bevy-preview rig spawning are
 * NOT_RUN in this slice (declared in the TASK-218 report).
 *
 * TASK-351: instances get a minimal surface here — list the
 * persisted instances, add one of a registered definition (the
 * new instance is auto-selected by the service), re-select any
 * instance, and rotate a bone on a chosen target instance
 * (`rig_studio_add_instance` / `rig_studio_select_instance` /
 * `rig_studio_set_instance_bone_rotation`, the GUI surface the
 * inventory declared missing). Sibling poses stay independent
 * in Rust; this panel only names the target and the number.
 *
 * TASK-760: the rig scope stays always visible — a banner above
 * the workbench names the selected instance (local), its shared
 * definition, the instance's IK effector, its active skin and
 * the selected vertex's influences, and the inspector headings
 * distinguish local controls (pose, IK target, skin selection)
 * from definition controls (shared skinned-mesh weights).
 * Switching the selected instance re-seeds the inspector drafts
 * from the newly selected instance's Rust state so no readout
 * keeps showing the previous instance's values.
 *
 * TASK-260: the panel tracks the rig revision it last observed
 * (from `get_rig_studio` reads and mutation replies) and threads
 * it into every mutation as the CAS token — a rig change by
 * another consumer in between is rejected with the bridge's
 * typed `revision_conflict` instead of silently applying on top.
 * Because this panel renders from the reply state, it also opts
 * into the snapshot explicitly (`includeSnapshot`); delta-only
 * consumers (SDK/CLI/MCP mutators) get revision+delta+fk.
 *
 * TASK-761: an Animation tracks & poses window over the same
 * rig — opened from the timeline without losing the selected
 * bone/instance or the active clip. It renders the typed Rust
 * projection (`rig_studio_animation_tracks`: one row per
 * bone StableId + channel, never parsed from DOM labels),
 * fetched once per clip/state change; playback still samples
 * through `rig_studio_sample_clip` only (no scene re-read per
 * frame), and closing the window or leaving the studio stops
 * playback. The baked walk shows twelve rotation lanes plus
 * the pelvis translation lane marked query-only. Track
 * identity is the bone id, so renaming a bone or switching
 * language cannot retarget a lane; transport controls carry
 * stable accessible names independent of their visible text.
 *
 * TASK-762: a rotation key in the tracks window is selected
 * by identity (clip + bone StableId + key index, with its
 * exact time/value read from the typed projection) — never
 * from the 10 ms scrub cursor, which rounds fractional key
 * times. Rotation keys are real buttons: Tab reaches them,
 * ArrowLeft/ArrowRight move between keys of the lane and
 * ArrowUp/ArrowDown nudge the editor draft; the editor then
 * applies through `rig_studio_edit_key` with the stored
 * identity. The selection expires when the active clip
 * changes (the editor disappears instead of writing the next
 * clip), and query-only lanes (translation/scale) keep plain
 * non-focusable markers with no rotation editor.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { getBridgeFn } from "../services/EditorGateway";

/**
 * TASK-759 (AC1): Rigging's own pane disposition — fold the side
 * panes and swap the inspector side, remembered per studio in
 * localStorage (presentation only: never Rust domain state, never
 * the Scene dock prefs — resetting this cannot change Escena).
 * The viewport pane always stays (it is the FK canvas).
 */
type RigPaneId = "tree" | "inspector";

interface RigStudioLayout {
  hidden: RigPaneId[];
  inspectorLeft: boolean;
}

const RIG_LAYOUT_LS_KEY = "bevy-2d-editor:rig-studio-layout:v1";
const RIG_DEFAULT_LAYOUT: RigStudioLayout = {
  hidden: [],
  inspectorLeft: false,
};

function loadRigStudioLayout(): RigStudioLayout {
  try {
    const raw = localStorage.getItem(RIG_LAYOUT_LS_KEY);
    if (!raw) return { ...RIG_DEFAULT_LAYOUT, hidden: [] };
    const parsed = JSON.parse(raw) as {
      hidden?: unknown;
      inspectorLeft?: unknown;
    };
    const hidden = Array.isArray(parsed.hidden)
      ? parsed.hidden.filter(
          (p): p is RigPaneId => p === "tree" || p === "inspector",
        )
      : [];
    return {
      hidden: [...new Set(hidden)],
      inspectorLeft: parsed.inspectorLeft === true,
    };
  } catch {
    return { ...RIG_DEFAULT_LAYOUT, hidden: [] };
  }
}

interface BoneView {
  id: string;
  name: string;
  parent: string | null;
  role: string;
  side: string;
  x: number;
  y: number;
  /** TASK-758: world rotation from Rust FK (radians, y-up CCW). */
  rotation?: number;
}

interface RigBone {
  id: string;
  name: string;
  parent?: string | null;
  role?: string;
  side?: string;
  rest?: { rotation_rad?: number; translation?: { x: number; y: number } };
}

interface RigClipKey {
  time_ms: number;
  rotation_rad: number;
}

interface RigClip {
  name: string;
  duration_ms: number;
  loop_mode?: string;
  tracks?: Array<{
    bone: string;
    rotation?: RigClipKey[];
    translation?: Array<{
      time_ms: number;
      translation: { x: number; y: number };
    }>;
    scale?: Array<{ time_ms: number; scale: { x: number; y: number } }>;
  }>;
  markers?: Array<{ name: string; time_ms: number }>;
  events?: Array<{ name: string; time_ms: number; payload?: string }>;
}

// TASK-761: typed animation-tracks projection from Rust
// (`rig_studio_animation_tracks`), mirroring
// `AnimationTracksView` in editor-model. Identity is `bone`
// (StableId); `bone_name` is display data only.
interface AnimationTrackKeyView {
  time_ms: number;
  rotation_rad?: number;
  translation?: { x: number; y: number };
  scale?: { x: number; y: number };
}

interface AnimationTrackRowView {
  bone: string;
  bone_name: string;
  channel: string;
  query_only: boolean;
  keys: AnimationTrackKeyView[];
}

interface AnimationTracksView {
  clip_name: string;
  duration_ms: number;
  loop_mode: string;
  tracks: AnimationTrackRowView[];
}

// TASK-762: identity of the rotation key chosen in the
// tracks window. Addressing is (clipName, bone, keyIndex) —
// the same triple `rig_studio_edit_key` consumes — so the
// 10 ms scrub cursor can never retarget the edit to a
// neighbouring key when the chosen key time is fractional.
interface SelectedRigKey {
  clipName: string;
  bone: string;
  keyIndex: number;
  timeMs: number;
  rotationRad: number;
}

interface RigState {
  skeleton: { name: string; bones: RigBone[] };
  active_skin: string;
  slot_rig?: { skins?: Array<{ id: string; name: string }> };
  pose?: {
    overrides?: Record<
      string,
      {
        rotation_rad?: number;
        translation?: { x: number; y: number };
      }
    >;
  };
  ik_goals?: Array<{
    effector: string;
    target: { x: number; y: number };
  }>;
  skinned_mesh?: {
    weights?: Array<{
      influences: Array<{ bone: string; weight: number }>;
    }>;
  } | null;
  clips?: RigClip[];
  active_clip?: string | null;
  // TASK-351 canonical registries (TASK-235/258): definitions are
  // shared structure; instances own pose/skin/clips independently.
  // TASK-760: per-instance active_skin / ik_goals ride along so
  // the scope banner can name the selected instance's own effector
  // and skin straight from its registry entry.
  definitions?: Array<{ id: string }>;
  instances?: Array<{
    id: string;
    definition_id: string;
    active_skin?: string;
    ik_goals?: Array<{
      effector: string;
      target: { x: number; y: number };
    }>;
    pose?: {
      overrides?: Record<string, { rotation_rad?: number }>;
    };
    // TASK-785: origin stamped when this instance was generated
    // from a high-level character recipe.
    character_origin?: {
      gallery_entry_id?: string;
      kit_id: string;
      kit_version: string;
      template: string;
      seed: number;
      size: number;
      segments: number;
      build: number;
      palette?: number;
      output_fingerprint: string;
    } | null;
  }>;
  selected_instance?: string | null;
}

const TEMPLATE_KINDS = [
  "biped",
  "quadruped",
  "serpentine",
  "avian",
  "aquatic",
  "reptile",
  "arthropod",
  "mechanical",
  "vegetation",
] as const;

function parseResult(raw: unknown): Record<string, any> {
  try {
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    if (parsed && typeof parsed === "object")
      return parsed as Record<string, any>;
  } catch {
    // fall through to the loud error below
  }
  return { ok: false, error: "unparsable rig studio bridge result" };
}

function bridgeCall(fnName: string, ...args: unknown[]): Record<string, any> {
  const fn = getBridgeFn(fnName);
  if (typeof fn !== "function") {
    return { ok: false, error: `rig studio bridge unavailable (${fnName})` };
  }
  try {
    return parseResult(fn(...args));
  } catch (e) {
    return { ok: false, error: e instanceof Error ? e.message : String(e) };
  }
}

function KeyRow({
  clipName,
  bone,
  keyIndex,
  keyTime,
  value,
  onEdited,
  mutate,
}: {
  clipName: string;
  bone: string;
  keyIndex: number;
  keyTime: number;
  value: number;
  onEdited: (result: Record<string, any>) => void;
  mutate: (fnName: string, ...args: unknown[]) => Record<string, any>;
}) {
  const [draft, setDraft] = useState(String(value));
  const testId = `rig-key-${bone}-${keyIndex}`;
  return (
    <div data-testid={testId}>
      <span>
        {bone} key {keyIndex} @ {Math.round(keyTime)}ms ={" "}
      </span>
      <input
        type="number"
        step="0.05"
        value={draft}
        data-testid={`${testId}-value`}
        onChange={(e) => setDraft(e.target.value)}
        aria-label={`Rotation value for ${bone} key ${keyIndex}`}
      />
      <button
        type="button"
        data-testid={`${testId}-apply`}
        onClick={() =>
          onEdited(
            mutate(
              "rig_studio_edit_key",
              clipName,
              bone,
              keyIndex,
              Number(draft),
            ),
          )
        }
      >
        Apply key
      </button>
    </div>
  );
}

export default function RigStudioPanel({
  onClose,
  onDraftDirtyChange,
}: {
  onClose: () => void;
  /** TASK-758: reports whether a typed inspector draft differs from the
   * applied Rust pose, so the shared StudioWindow can guard "Volver"
   * without discarding an unapplied change. */
  onDraftDirtyChange?: (dirty: boolean) => void;
}) {
  const [rig, setRig] = useState<RigState | null>(null);
  const [fkBones, setFkBones] = useState<BoneView[]>([]);
  const [ghostBones, setGhostBones] = useState<BoneView[]>([]);
  const [status, setStatus] = useState<string | null>(null);
  const [ikStatus, setIkStatus] = useState<string | null>(null);
  const [selectedBone, setSelectedBone] = useState<string | null>(null);
  const [templateKind, setTemplateKind] = useState<string>("biped");
  const [templateSize, setTemplateSize] = useState("180");
  const [rotationDraft, setRotationDraft] = useState("");
  const [snapEnabled, setSnapEnabled] = useState(false);
  const [rotationSnap, setRotationSnap] = useState("0.25");
  const [transX, setTransX] = useState("");
  const [transY, setTransY] = useState("");
  const [transSnap, setTransSnap] = useState("5");
  const [ikX, setIkX] = useState("");
  const [ikY, setIkY] = useState("");
  // TASK-351 instance controls ("" = follow the persisted selection).
  const [newInstanceId, setNewInstanceId] = useState("");
  const [instanceDefinition, setInstanceDefinition] = useState("");
  const [instanceTarget, setInstanceTarget] = useState("");
  const [instanceRotation, setInstanceRotation] = useState("");
  const [weightVertex, setWeightVertex] = useState("0");
  const [weightValue, setWeightValue] = useState("3");
  const [clipTime, setClipTime] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [ghosting, setGhosting] = useState(false);
  // TASK-759: own disposition (see loadRigStudioLayout). Hidden
  // panes stay mounted with display:none so typed-but-unapplied
  // inspector drafts survive a fold.
  const [rigLayout, setRigLayout] =
    useState<RigStudioLayout>(loadRigStudioLayout);
  useEffect(() => {
    try {
      localStorage.setItem(RIG_LAYOUT_LS_KEY, JSON.stringify(rigLayout));
    } catch {
      // best-effort UI preference (same policy as dock prefs cache)
    }
  }, [rigLayout]);
  // TASK-761: animation tracks & poses window (view state only;
  // the clip, selection and cursor survive open/back because
  // they live in Rust state / this panel's existing state).
  const [animationOpen, setAnimationOpen] = useState(false);
  const [tracksView, setTracksView] = useState<AnimationTracksView | null>(
    null,
  );
  // TASK-762: chosen rotation key by identity + its editor
  // draft (see SelectedRigKey). View state only — the clip
  // itself lives in Rust and is edited through the bridge.
  const [selectedKey, setSelectedKey] = useState<SelectedRigKey | null>(null);
  const [selectedKeyDraft, setSelectedKeyDraft] = useState("");
  const clipTimeRef = useRef(0);
  clipTimeRef.current = clipTime;
  // TASK-260 CAS token: revision this consumer last observed
  // (`""` = observed no rig yet; `null` = not observed yet).
  const revisionRef = useRef<string | null>(null);

  // Every mutation threads the observed revision and opts into
  // the snapshot reply (this panel renders from `state`).
  const mutate = useCallback(
    (fnName: string, ...args: unknown[]): Record<string, any> =>
      bridgeCall(fnName, ...args, revisionRef.current, true),
    [],
  );

  const activeClip =
    rig?.clips?.find((c) => c.name === rig.active_clip) ?? null;
  const activeDuration = activeClip?.duration_ms ?? 0;

  const applyResult = useCallback(
    (result: Record<string, any>, okText?: string) => {
      if (!result.ok) {
        // TASK-236: bridge errors are structured {code, message};
        // older string errors still render verbatim.
        const err = result.error;
        const errText =
          typeof err === "string"
            ? err
            : err && typeof err === "object"
              ? `${err.code ?? "error"}: ${err.message ?? "unknown error"}`
              : "unknown error";
        setStatus(`Rig edit failed: ${errText}`);
        return;
      }
      const rev = result.revision ?? result.delta?.after_revision;
      if (typeof rev === "string") revisionRef.current = rev;
      if (result.state) setRig(result.state as RigState);
      if (result.fk?.bones) setFkBones(result.fk.bones as BoneView[]);
      if (result.ik) {
        setIkStatus(
          `IK ${String(result.ik.status)} error=${Number(result.ik.error).toFixed(3)} achieved=(${Number(result.ik.achieved_x).toFixed(1)}, ${Number(result.ik.achieved_y).toFixed(1)})`,
        );
      }
      setStatus(okText ?? "Rig studio updated");
    },
    [],
  );

  const refreshAll = useCallback(() => {
    const stateResult = bridgeCall("get_rig_studio");
    if (stateResult.ok) {
      setRig((stateResult.state as RigState | null) ?? null);
      revisionRef.current =
        typeof stateResult.revision === "string" ? stateResult.revision : "";
    }
    const fkResult = bridgeCall("rig_studio_fk");
    if (fkResult.ok && fkResult.fk?.bones) {
      setFkBones(fkResult.fk.bones as BoneView[]);
    }
  }, []);

  useEffect(() => {
    refreshAll();
    const onChanged = () => refreshAll();
    window.addEventListener("bevy-scene-changed", onChanged);
    return () => window.removeEventListener("bevy-scene-changed", onChanged);
  }, [refreshAll]);

  // Seed the IK inputs from the stored goal when a rig loads.
  // TASK-760: also on selected-instance changes, so the inputs
  // show the newly selected instance's own goal, not the previous
  // instance's (the flat view already follows the selection).
  const ikGoal = rig?.ik_goals?.[0] ?? null;
  useEffect(() => {
    if (ikGoal) {
      setIkX(String(ikGoal.target.x));
      setIkY(String(ikGoal.target.y));
    }
    // Only on rig/instance identity, not every state refresh.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [rig?.skeleton?.name, rig?.selected_instance]);

  const sampleAt = useCallback(
    (t: number) => {
      const sampled = bridgeCall("rig_studio_sample_clip", t);
      if (sampled.ok && sampled.fk?.bones) {
        setFkBones(sampled.fk.bones as BoneView[]);
      }
      if (ghosting) {
        const ghost = bridgeCall(
          "rig_studio_sample_clip",
          Math.max(0, t - 120),
        );
        setGhostBones(
          ghost.ok && ghost.fk?.bones ? (ghost.fk.bones as BoneView[]) : [],
        );
      } else {
        setGhostBones([]);
      }
    },
    [ghosting],
  );

  // Playback: advance the playhead locally (presentation clock) and
  // ask Rust to sample the clip at each step. TASK-340 audit: this
  // 100 ms tick is a playback sampling clock (each tick samples a NEW
  // playhead time), not a state poll — no unchanged state is
  // re-read, so the sub-second bridge cadence is the playback itself.
  useEffect(() => {
    if (!playing || !activeClip) return undefined;
    const timer = setInterval(() => {
      const next =
        activeDuration > 0
          ? (clipTimeRef.current + 100) % activeDuration
          : clipTimeRef.current;
      clipTimeRef.current = next;
      setClipTime(next);
      sampleAt(next);
    }, 100);
    return () => clearInterval(timer);
  }, [playing, activeClip, activeDuration, sampleAt]);

  // TASK-761 AC3: leaving the studio unmounts this panel; stop
  // playback explicitly so no sampling tick outlives the window
  // (the interval cleanup above already clears the timer).
  useEffect(() => {
    return () => {
      setPlaying(false);
    };
  }, []);

  // TASK-761: fetch the typed tracks projection once per
  // clip/state change while the animation window is open —
  // never per playback frame (playback samples via
  // `rig_studio_sample_clip` only, above).
  const fetchTracks = useCallback(() => {
    const result = bridgeCall("rig_studio_animation_tracks");
    if (result.ok && Array.isArray(result.tracks)) {
      setTracksView(result as unknown as AnimationTracksView);
    } else {
      setTracksView(null);
    }
  }, []);

  useEffect(() => {
    if (animationOpen) fetchTracks();
  }, [animationOpen, activeClip?.name, fetchTracks]);

  const openAnimationWindow = () => {
    setAnimationOpen(true);
    fetchTracks();
    sampleAt(clipTimeRef.current);
  };

  const closeAnimationWindow = () => {
    // Back from the tracks window: stop playback, keep the
    // clip, cursor and bone/instance selection untouched.
    setPlaying(false);
    setAnimationOpen(false);
  };

  const selectBone = (boneId: string) => {
    setSelectedBone(boneId);
    const bone = rig?.skeleton.bones.find((b) => b.id === boneId);
    const override = rig?.pose?.overrides?.[boneId];
    setRotationDraft(
      String(override?.rotation_rad ?? bone?.rest?.rotation_rad ?? 0),
    );
    setTransX(
      String(override?.translation?.x ?? bone?.rest?.translation?.x ?? 0),
    );
    setTransY(
      String(override?.translation?.y ?? bone?.rest?.translation?.y ?? 0),
    );
  };

  // TASK-762: fix the chosen rotation key's identity (clip +
  // bone + index) and seed the editor draft from its typed
  // projection value. Bone selection follows the lane so the
  // pose inspector keeps naming the same bone.
  const selectRotationKey = (
    row: AnimationTrackRowView,
    keyIndex: number,
    key: AnimationTrackKeyView,
  ) => {
    if (row.channel !== "rotation" || key.rotation_rad === undefined) return;
    setSelectedKey({
      clipName: tracksView?.clip_name ?? rig?.active_clip ?? "",
      bone: row.bone,
      keyIndex,
      timeMs: key.time_ms,
      rotationRad: key.rotation_rad,
    });
    setSelectedKeyDraft(String(key.rotation_rad));
    selectBone(row.bone);
  };

  // TASK-762 AC3: the selection expires with its clip. When
  // the active clip changes the editor disappears (see
  // selectedKeyLive below) instead of retargeting the same
  // bone/index at the next clip.
  const activeClipName = rig?.active_clip ?? "";
  useEffect(() => {
    setSelectedKey((prev) =>
      prev && prev.clipName !== activeClipName ? null : prev,
    );
  }, [activeClipName]);

  const applySelectedKey = () => {
    if (!selectedKey) return;
    const activeName = rig?.active_clip ?? "";
    if (
      selectedKey.clipName !== activeName ||
      tracksView?.clip_name !== selectedKey.clipName
    ) {
      setStatus(
        "Selected key expired: the active clip changed; select the key again (nothing written)",
      );
      setSelectedKey(null);
      return;
    }
    const value = Number(selectedKeyDraft);
    if (!Number.isFinite(value)) {
      setStatus("Rotation key value must be a finite number (nothing written)");
      return;
    }
    const result = mutate(
      "rig_studio_edit_key",
      selectedKey.clipName,
      selectedKey.bone,
      selectedKey.keyIndex,
      value,
    );
    applyResult(
      result,
      `Rotation key ${selectedKey.bone}#${selectedKey.keyIndex} set to ${value} rad`,
    );
    if (result.ok) {
      setSelectedKey({ ...selectedKey, rotationRad: value });
      setSelectedKeyDraft(String(value));
      fetchTracks();
    }
  };

  // TASK-351: seed the instance-rotation draft from the target
  // instance's own override for the selected bone (rest value
  // when the instance has no override on it).
  const seedInstanceRotation = (targetId: string, boneId: string | null) => {
    const inst = rig?.instances?.find((i) => i.id === targetId);
    const override = boneId
      ? inst?.pose?.overrides?.[boneId]?.rotation_rad
      : undefined;
    setInstanceRotation(override !== undefined ? String(override) : "");
  };

  // TASK-758: reseed the pose drafts from a committed Rust state so a
  // snapped value (or the first template bone) leaves no false dirty
  // draft behind.
  const syncBoneDrafts = (state: RigState, boneId: string) => {
    const bone = state.skeleton?.bones?.find((b) => b.id === boneId);
    const override = state.pose?.overrides?.[boneId];
    setRotationDraft(
      String(override?.rotation_rad ?? bone?.rest?.rotation_rad ?? 0),
    );
    setTransX(
      String(override?.translation?.x ?? bone?.rest?.translation?.x ?? 0),
    );
    setTransY(
      String(override?.translation?.y ?? bone?.rest?.translation?.y ?? 0),
    );
  };

  const handleSelectInstance = (instanceId: string) => {
    const result = mutate("rig_studio_select_instance", instanceId);
    applyResult(result, `Instance ${instanceId} selected`);
    setInstanceTarget(instanceId);
    // TASK-760: seed from the reply state (the newly selected
    // instance), not the pre-switch render, so no draft keeps
    // showing the previous instance's numbers.
    const state = result.state as RigState | undefined;
    if (result.ok && state) {
      if (selectedBone) syncBoneDrafts(state, selectedBone);
      const override = selectedBone
        ? state.instances?.find((i) => i.id === instanceId)?.pose?.overrides?.[
            selectedBone
          ]?.rotation_rad
        : undefined;
      setInstanceRotation(override !== undefined ? String(override) : "");
    } else {
      seedInstanceRotation(instanceId, selectedBone);
    }
  };

  const handleAddInstance = () => {
    const definitionId =
      instanceDefinition ||
      rig?.instances?.find((i) => i.id === rig.selected_instance)
        ?.definition_id ||
      rig?.definitions?.[0]?.id ||
      "";
    const instanceId = newInstanceId.trim();
    if (!definitionId || !instanceId) return;
    const result = mutate("rig_studio_add_instance", definitionId, instanceId);
    applyResult(result, `Instance "${instanceId}" added`);
    if (result.ok) {
      setNewInstanceId("");
      setInstanceTarget(instanceId);
      // TASK-760: the service auto-selects the new instance;
      // seed its drafts from the reply state (see select above).
      const state = result.state as RigState | undefined;
      if (state) {
        if (selectedBone) syncBoneDrafts(state, selectedBone);
        const override = selectedBone
          ? state.instances?.find((i) => i.id === instanceId)?.pose
              ?.overrides?.[selectedBone]?.rotation_rad
          : undefined;
        setInstanceRotation(override !== undefined ? String(override) : "");
      } else {
        seedInstanceRotation(instanceId, selectedBone);
      }
    }
  };

  const handleCreate = () => {
    const result = mutate(
      "rig_studio_create_template",
      templateKind,
      Number(templateSize),
    );
    applyResult(result, `Rig created from template "${templateKind}"`);
    const state = result.state as RigState | undefined;
    const bones = state?.skeleton?.bones;
    if (result.ok && state && bones && bones.length > 0) {
      setSelectedBone(bones[0].id);
      syncBoneDrafts(state, bones[0].id);
    }
  };

  const handleSave = async () => {
    const saveScene = getBridgeFn("save_scene");
    if (typeof saveScene !== "function") {
      setStatus("Save failed: save_scene bridge unavailable");
      return;
    }
    let sceneName = rig?.skeleton.name ?? "scene";
    try {
      const raw = getBridgeFn("get_scene_snapshot")?.();
      const snap = typeof raw === "string" ? JSON.parse(raw) : raw;
      if (snap?.name) sceneName = String(snap.name);
    } catch {
      // fall back to the rig name above
    }
    try {
      await saveScene(sceneName);
      setStatus(`Saved scene "${sceneName}" (rig persisted in document)`);
    } catch (e) {
      setStatus(`Save failed: ${e instanceof Error ? e.message : String(e)}`);
    }
  };

  const handleUndoRedo = (which: "undo" | "redo") => {
    const fn = getBridgeFn(which);
    if (typeof fn !== "function") {
      setStatus(`${which} failed: bridge unavailable`);
      return;
    }
    fn();
    refreshAll();
    setStatus(which === "undo" ? "Undid rig edit" : "Redid rig edit");
  };

  // SVG viewport geometry: fit Rust FK points into a 400x300 box,
  // flipping rig y-up into svg y-down. Display scaling only.
  const proj = (() => {
    if (fkBones.length === 0) return null;
    const xs = fkBones.map((b) => b.x);
    const ys = fkBones.map((b) => b.y);
    const minX = Math.min(...xs);
    const maxX = Math.max(...xs);
    const minY = Math.min(...ys);
    const maxY = Math.max(...ys);
    const pad = 12;
    const w = 400;
    const h = 300;
    const sx = w / Math.max(1, maxX - minX + pad * 2);
    const sy = h / Math.max(1, maxY - minY + pad * 2);
    const s = Math.min(sx, sy);
    const ox = (maxX - minX) * s < w ? (w - (maxX - minX) * s) / 2 : pad;
    const oy = (maxY - minY) * s < h ? (h - (maxY - minY) * s) / 2 : pad;
    return (b: BoneView) => ({
      x: ox + (b.x - minX) * s,
      y: h - (oy + (b.y - minY) * s),
    });
  })();

  const byId = new Map(fkBones.map((b) => [b.id, b]));
  const ghostById = new Map(ghostBones.map((b) => [b.id, b]));
  const vertexIndex = Number(weightVertex) || 0;
  const influences =
    rig?.skinned_mesh?.weights?.[vertexIndex]?.influences ?? [];
  const effectorFk = ikGoal ? byId.get(ikGoal.effector) : undefined;
  // TASK-351 derived instance values (persisted registries win;
  // the flat fields above stay the selected instance's view).
  const rigDefinitions = rig?.definitions ?? [];
  const rigInstances = rig?.instances ?? [];
  const selectedInstanceId =
    rig?.selected_instance ?? rigInstances[0]?.id ?? null;
  const effectiveDefinition =
    instanceDefinition ||
    rigInstances.find((i) => i.id === selectedInstanceId)?.definition_id ||
    rigDefinitions[0]?.id ||
    "";
  const effectiveInstanceTarget =
    instanceTarget || selectedInstanceId || rigInstances[0]?.id || "";
  const targetInstance = rigInstances.find(
    (i) => i.id === effectiveInstanceTarget,
  );
  const targetBoneRotation = selectedBone
    ? targetInstance?.pose?.overrides?.[selectedBone]?.rotation_rad
    : undefined;
  // TASK-760 scope readouts: the selected instance's registry
  // entry wins; the flat compatibility view is the fallback for
  // legacy states without registries.
  const selectedInstanceEntry =
    rigInstances.find((i) => i.id === selectedInstanceId) ?? null;
  // TASK-785: the selected instance's recipe origin, when it was
  // generated from a character recipe (absent on template rigs).
  const selectedCharacterOrigin =
    selectedInstanceEntry?.character_origin ?? null;
  const selectedDefinitionId = selectedInstanceEntry?.definition_id ?? "";
  const scopeEffector =
    selectedInstanceEntry?.ik_goals?.[0]?.effector ??
    rig?.ik_goals?.[0]?.effector ??
    "(none)";
  const scopeSkin =
    selectedInstanceEntry?.active_skin ?? rig?.active_skin ?? "(none)";
  // TASK-762: the editor reads the selected key's live
  // time/value from the typed tracks projection, so a re-read
  // or undo can never leave a stale value on screen; a row or
  // key that no longer resolves (clip switch) means expired.
  const selectedKeyLive: SelectedRigKey | null =
    selectedKey && tracksView?.clip_name === selectedKey.clipName
      ? (() => {
          const row = tracksView.tracks.find(
            (t) => t.bone === selectedKey.bone && t.channel === "rotation",
          );
          const key = row?.keys[selectedKey.keyIndex];
          return key && key.rotation_rad !== undefined
            ? {
                ...selectedKey,
                timeMs: key.time_ms,
                rotationRad: key.rotation_rad,
              }
            : null;
        })()
      : null;

  // TASK-758: an unapplied inspector draft (typed number differing from
  // the committed Rust pose) is reported upwards so StudioWindow can
  // guard "Volver"; committed edits never count as dirty drafts.
  const selectedBoneDef = selectedBone
    ? rig?.skeleton.bones.find((b) => b.id === selectedBone)
    : undefined;
  const selectedOverride = selectedBone
    ? rig?.pose?.overrides?.[selectedBone]
    : undefined;
  const appliedRotation = selectedBoneDef
    ? (selectedOverride?.rotation_rad ??
      selectedBoneDef.rest?.rotation_rad ??
      0)
    : null;
  const appliedTransX = selectedBoneDef
    ? (selectedOverride?.translation?.x ??
      selectedBoneDef.rest?.translation?.x ??
      0)
    : null;
  const appliedTransY = selectedBoneDef
    ? (selectedOverride?.translation?.y ??
      selectedBoneDef.rest?.translation?.y ??
      0)
    : null;
  const draftDiffers = (draft: string, applied: number | null): boolean => {
    if (applied === null) return false;
    const trimmed = draft.trim();
    if (trimmed === "") return false;
    const value = Number(trimmed);
    if (!Number.isFinite(value)) return false;
    return Math.abs(value - applied) > 1e-6;
  };
  const appliedIk = rig?.ik_goals?.[0];
  const draftDirty =
    draftDiffers(rotationDraft, appliedRotation) ||
    draftDiffers(transX, appliedTransX) ||
    draftDiffers(transY, appliedTransY) ||
    (appliedIk
      ? draftDiffers(ikX, appliedIk.target.x) ||
        draftDiffers(ikY, appliedIk.target.y)
      : false) ||
    draftDiffers(
      instanceRotation,
      targetBoneRotation ?? (targetInstance ? appliedRotation : null),
    );
  useEffect(() => {
    onDraftDirtyChange?.(draftDirty);
  }, [draftDirty, onDraftDirtyChange]);

  // TASK-759: visual pane order/tracks from the studio layout.
  // DOM order (tree → viewport → inspector) stays the reading
  // order; `gridColumn` placement carries the swapped sides to
  // the grid without reordering the focus sequence.
  const rigPaneOrder: Array<"tree" | "viewport" | "inspector"> =
    rigLayout.inspectorLeft
      ? ["inspector", "viewport", "tree"]
      : ["tree", "viewport", "inspector"];
  const rigVisiblePanes = rigPaneOrder.filter(
    (p) => !rigLayout.hidden.includes(p as RigPaneId),
  );
  const rigPaneTrack = (p: "tree" | "viewport" | "inspector"): string =>
    p === "viewport"
      ? "minmax(0, 1fr)"
      : p === "tree"
        ? "minmax(200px, 250px)"
        : "minmax(250px, 320px)";
  const rigPaneColumn = (p: "tree" | "viewport" | "inspector"): number => {
    const idx = rigVisiblePanes.indexOf(p);
    return idx >= 0 ? idx + 1 : 1;
  };
  const toggleRigPane = (pane: RigPaneId) =>
    setRigLayout((prev) => ({
      ...prev,
      hidden: prev.hidden.includes(pane)
        ? prev.hidden.filter((p) => p !== pane)
        : [...prev.hidden, pane],
    }));

  return (
    <section
      data-testid="rig-studio-panel"
      aria-label="Rigging and Animation Studio"
      style={{
        display: "flex",
        flexDirection: "column",
        width: "100%",
        height: "100%",
        minWidth: 0,
        minHeight: 0,
        overflow: "hidden",
        boxSizing: "border-box",
        padding: "10px 14px",
        background: "#1e1e24",
        color: "#eee",
      }}
    >
      <div
        data-testid="rig-studio-toolbar"
        style={{
          display: "flex",
          flexWrap: "wrap",
          alignItems: "center",
          gap: 8,
          flexShrink: 0,
        }}
      >
        <h2 style={{ margin: "4px 0" }}>Rigging &amp; Animation Studio</h2>
        <button type="button" data-testid="rig-studio-close" onClick={onClose}>
          Close
        </button>{" "}
        <button
          type="button"
          data-testid="rig-undo"
          onClick={() => handleUndoRedo("undo")}
        >
          Undo
        </button>{" "}
        <button
          type="button"
          data-testid="rig-redo"
          onClick={() => handleUndoRedo("redo")}
        >
          Redo
        </button>{" "}
        <button
          type="button"
          data-testid="rig-save"
          onClick={() => void handleSave()}
        >
          Save scene
        </button>{" "}
        <span
          data-testid="rig-layout-controls"
          role="group"
          aria-label="Disposición de Rigging"
          style={{ display: "inline-flex", gap: 4, flexWrap: "wrap" }}
        >
          <button
            type="button"
            data-testid="rig-layout-toggle-tree"
            aria-pressed={rigLayout.hidden.includes("tree")}
            onClick={() => toggleRigPane("tree")}
          >
            {rigLayout.hidden.includes("tree")
              ? "Mostrar árbol"
              : "Plegar árbol"}
          </button>
          <button
            type="button"
            data-testid="rig-layout-toggle-inspector"
            aria-pressed={rigLayout.hidden.includes("inspector")}
            onClick={() => toggleRigPane("inspector")}
          >
            {rigLayout.hidden.includes("inspector")
              ? "Mostrar inspector"
              : "Plegar inspector"}
          </button>
          <button
            type="button"
            data-testid="rig-layout-swap"
            aria-pressed={rigLayout.inspectorLeft}
            onClick={() =>
              setRigLayout((prev) => ({
                ...prev,
                inspectorLeft: !prev.inspectorLeft,
              }))
            }
          >
            {rigLayout.inspectorLeft
              ? "Inspector a la derecha"
              : "Inspector a la izquierda"}
          </button>
          <button
            type="button"
            data-testid="rig-layout-reset"
            onClick={() => setRigLayout({ ...RIG_DEFAULT_LAYOUT, hidden: [] })}
          >
            Restablecer disposición
          </button>
        </span>
        <h3>Create rig from template</h3>
        <label>
          Template{" "}
          <select
            data-testid="rig-template-kind"
            value={templateKind}
            onChange={(e) => {
              setTemplateKind(e.target.value);
              const defaults = bridgeCall(
                "rig_studio_template_defaults",
                e.target.value,
              );
              if (defaults.ok && typeof defaults.size === "number") {
                setTemplateSize(String(defaults.size));
              }
            }}
          >
            {TEMPLATE_KINDS.map((kind) => (
              <option key={kind} value={kind}>
                {kind}
              </option>
            ))}
          </select>
        </label>{" "}
        <label>
          Size{" "}
          <input
            type="number"
            data-testid="rig-template-size"
            value={templateSize}
            onChange={(e) => setTemplateSize(e.target.value)}
          />
        </label>{" "}
        <button
          type="button"
          data-testid="rig-create-template"
          onClick={handleCreate}
        >
          Create rig
        </button>
      </div>
      {!rig ? (
        <p data-testid="rig-studio-empty">
          No rig in this document yet. Create one from a template above — it is
          stored in the scene document and reopenable by the SDK.
        </p>
      ) : (
        <>
          <p data-testid="rig-metrics">
            Rig "{rig.skeleton.name}": {rig.skeleton.bones.length} bones,{" "}
            {rig.instances?.length ?? 0} instance(s), {rig.clips?.length ?? 0}{" "}
            clip(s)
            {activeClip
              ? `, active "${activeClip.name}" ${Math.round(activeDuration)}ms`
              : ""}
            {effectorFk
              ? `, effector ${ikGoal?.effector} at (${effectorFk.x.toFixed(1)}, ${effectorFk.y.toFixed(1)})`
              : ""}
          </p>
          <div
            data-testid="rig-scope"
            style={{
              display: "flex",
              flexWrap: "wrap",
              gap: "4px 14px",
              flexShrink: 0,
              border: "1px solid #444",
              borderRadius: 6,
              padding: "6px 10px",
              marginBottom: 10,
              fontSize: 13,
            }}
          >
            <span data-testid="rig-scope-instance">
              Instance (local): {selectedInstanceId ?? "(none)"}
            </span>{" "}
            <span data-testid="rig-scope-definition">
              Definition (shared): {selectedDefinitionId || "(none)"}
            </span>{" "}
            <span data-testid="rig-scope-effector">
              Effector: {scopeEffector}
            </span>{" "}
            <span data-testid="rig-scope-skin">
              Active skin (local): {scopeSkin}
            </span>{" "}
            <span data-testid="rig-scope-vertex">
              Vertex {vertexIndex} influences (definition):{" "}
              {influences.length > 0
                ? influences
                    .map((inf) => `${inf.bone}=${inf.weight.toFixed(4)}`)
                    .join(", ")
                : "(none)"}
            </span>
            {selectedCharacterOrigin && (
              <span
                data-testid="rig-character-origin"
                data-kit-id={selectedCharacterOrigin.kit_id}
                data-kit-version={selectedCharacterOrigin.kit_version}
                data-template={selectedCharacterOrigin.template}
                data-seed={String(selectedCharacterOrigin.seed)}
                data-fingerprint={selectedCharacterOrigin.output_fingerprint}
                data-gallery-entry={
                  selectedCharacterOrigin.gallery_entry_id ?? ""
                }
              >
                Character origin: {selectedCharacterOrigin.kit_id} v
                {selectedCharacterOrigin.kit_version} ·{" "}
                {selectedCharacterOrigin.template} · seed{" "}
                {selectedCharacterOrigin.seed} · size{" "}
                {selectedCharacterOrigin.size} · segments{" "}
                {selectedCharacterOrigin.segments} · fingerprint{" "}
                {selectedCharacterOrigin.output_fingerprint.slice(0, 12)}…
              </span>
            )}
          </div>
          <div
            data-testid="rig-workbench"
            style={{
              display: "grid",
              gridTemplateColumns: rigVisiblePanes.map(rigPaneTrack).join(" "),
              gap: 10,
              flex: 1,
              minHeight: 0,
              minWidth: 0,
              overflow: "hidden",
            }}
          >
            <aside
              data-testid="rig-tree-pane"
              aria-label="Bone tree"
              style={{
                minWidth: 0,
                minHeight: 0,
                overflowY: "auto",
                paddingRight: 4,
                gridColumn: rigPaneColumn("tree"),
                display: rigLayout.hidden.includes("tree") ? "none" : undefined,
              }}
            >
              <h3>Bone tree</h3>
              <ul
                data-testid="rig-bone-tree"
                aria-label="Rig bones"
                style={{ margin: 0 }}
              >
                {rig.skeleton.bones.map((bone) => {
                  const override = rig.pose?.overrides?.[bone.id];
                  const rotation =
                    override?.rotation_rad ?? bone.rest?.rotation_rad ?? 0;
                  return (
                    <li key={bone.id}>
                      <button
                        type="button"
                        data-testid={`rig-bone-${bone.id}`}
                        aria-pressed={selectedBone === bone.id}
                        onClick={() => selectBone(bone.id)}
                        style={
                          selectedBone === bone.id
                            ? { fontWeight: "bold" }
                            : undefined
                        }
                      >
                        {bone.name} ({bone.id}) — {bone.role ?? "generic"}/
                        {bone.side ?? "center"}
                        {bone.parent ? ` parent ${bone.parent}` : " root"}{" "}
                        <span data-testid={`rig-bone-rotation-${bone.id}`}>
                          rot {rotation.toFixed(3)}
                        </span>
                      </button>
                    </li>
                  );
                })}
              </ul>
              <h3>Instances</h3>
              <p data-testid="rig-selected-instance">
                Selected instance: {selectedInstanceId ?? "(none)"}
              </p>
              <ul
                data-testid="rig-instances"
                style={{ maxHeight: 140, overflowY: "auto" }}
              >
                {rigInstances.map((inst) => (
                  <li key={inst.id}>
                    <button
                      type="button"
                      data-testid={`rig-instance-${inst.id}`}
                      onClick={() => handleSelectInstance(inst.id)}
                      style={
                        selectedInstanceId === inst.id
                          ? { fontWeight: "bold" }
                          : undefined
                      }
                    >
                      {inst.id} (definition {inst.definition_id})
                      {selectedInstanceId === inst.id ? " — selected" : ""}
                    </button>
                  </li>
                ))}
              </ul>
              <label>
                Definition{" "}
                <select
                  data-testid="rig-instance-definition"
                  value={effectiveDefinition}
                  disabled={rigDefinitions.length === 0}
                  title={
                    rigDefinitions.length === 0
                      ? "No rig definition in this document yet — create a rig from a template first"
                      : "Definition the new instance will instantiate"
                  }
                  onChange={(e) => setInstanceDefinition(e.target.value)}
                >
                  {rigDefinitions.map((def) => (
                    <option key={def.id} value={def.id}>
                      {def.id}
                    </option>
                  ))}
                </select>
              </label>{" "}
              <label>
                New instance id{" "}
                <input
                  type="text"
                  data-testid="rig-instance-new-id"
                  value={newInstanceId}
                  placeholder="hero_b"
                  onChange={(e) => setNewInstanceId(e.target.value)}
                />
              </label>{" "}
              <button
                type="button"
                data-testid="rig-instance-add"
                disabled={!effectiveDefinition || !newInstanceId.trim()}
                title={
                  !effectiveDefinition
                    ? "No rig definition in this document yet — create a rig from a template first"
                    : !newInstanceId.trim()
                      ? "Name the new instance first"
                      : "Add an instance of the selected definition to the scene (it becomes the selected instance)"
                }
                onClick={handleAddInstance}
              >
                Add instance
              </button>
              <div>
                <label>
                  Instance bone target{" "}
                  <select
                    data-testid="rig-instance-target"
                    value={effectiveInstanceTarget}
                    disabled={rigInstances.length === 0}
                    title={
                      rigInstances.length === 0
                        ? "This rig has no instances yet — add one above"
                        : "Instance whose bone pose will be edited (independent of the selected instance)"
                    }
                    onChange={(e) => {
                      setInstanceTarget(e.target.value);
                      seedInstanceRotation(e.target.value, selectedBone);
                    }}
                  >
                    {rigInstances.map((inst) => (
                      <option key={inst.id} value={inst.id}>
                        {inst.id}
                      </option>
                    ))}
                  </select>
                </label>{" "}
                <span data-testid="rig-instance-rotation-current">
                  {selectedBone
                    ? `${effectiveInstanceTarget || "(no instance)"} ${selectedBone} rotation: ${
                        targetBoneRotation !== undefined
                          ? targetBoneRotation.toFixed(3)
                          : "(rest)"
                      }`
                    : "Select a bone first"}
                </span>{" "}
                <label>
                  Rotation (rad){" "}
                  <input
                    type="number"
                    step="0.05"
                    data-testid="rig-instance-rotation-input"
                    value={instanceRotation}
                    placeholder={rotationDraft}
                    onChange={(e) => setInstanceRotation(e.target.value)}
                  />
                </label>{" "}
                <button
                  type="button"
                  data-testid="rig-instance-rotation-apply"
                  disabled={!effectiveInstanceTarget || !selectedBone}
                  title={
                    !effectiveInstanceTarget
                      ? "This rig has no instances yet — add one above"
                      : !selectedBone
                        ? "Select a bone in the tree or viewport first"
                        : `Rotate ${selectedBone} on instance ${effectiveInstanceTarget}`
                  }
                  onClick={() => {
                    if (!effectiveInstanceTarget || !selectedBone) return;
                    const result = mutate(
                      "rig_studio_set_instance_bone_rotation",
                      effectiveInstanceTarget,
                      selectedBone,
                      Number(instanceRotation || rotationDraft || 0),
                      snapEnabled ? Number(rotationSnap) : 0,
                    );
                    applyResult(
                      result,
                      `Instance rotation applied to ${selectedBone} on ${effectiveInstanceTarget}`,
                    );
                    if (result.ok && result.state) {
                      const state = result.state as RigState;
                      const override = state.instances?.find(
                        (i) => i.id === effectiveInstanceTarget,
                      )?.pose?.overrides?.[selectedBone]?.rotation_rad;
                      setInstanceRotation(
                        override !== undefined ? String(override) : "",
                      );
                    }
                  }}
                >
                  Apply instance rotation
                </button>
              </div>
            </aside>
            <main
              data-testid="rig-viewport-pane"
              aria-label="Rig FK viewport"
              style={{
                minWidth: 0,
                minHeight: 0,
                overflowY: "auto",
                display: "flex",
                flexDirection: "column",
                gap: 6,
                gridColumn: rigPaneColumn("viewport"),
              }}
            >
              <h3>Viewport (Rust FK)</h3>
              <label>
                <input
                  type="checkbox"
                  data-testid="rig-ghosting"
                  checked={ghosting}
                  onChange={(e) => {
                    setGhosting(e.target.checked);
                    if (!e.target.checked) setGhostBones([]);
                  }}
                />{" "}
                Ghosting (previous sample)
              </label>
              {proj && (
                <svg
                  data-testid="rig-viewport"
                  viewBox="0 0 400 300"
                  role="img"
                  aria-label="Rig skeleton viewport"
                  style={{
                    background: "#14141a",
                    display: "block",
                    width: "100%",
                    height: "auto",
                    maxHeight: "min(58vh, 520px)",
                    aspectRatio: "4 / 3",
                    minHeight: 160,
                  }}
                >
                  {ghosting &&
                    ghostBones.map((bone) => {
                      const from = bone.parent
                        ? ghostById.get(bone.parent)
                        : undefined;
                      if (!from) return null;
                      const a = proj(from);
                      const b = proj(bone);
                      return (
                        <line
                          key={`ghost-${bone.id}`}
                          x1={a.x}
                          y1={a.y}
                          x2={b.x}
                          y2={b.y}
                          stroke="#6a6"
                          strokeOpacity={0.4}
                        />
                      );
                    })}
                  {fkBones.map((bone) => {
                    const from = bone.parent
                      ? byId.get(bone.parent)
                      : undefined;
                    if (!from) return null;
                    const a = proj(from);
                    const b = proj(bone);
                    return (
                      <line
                        key={`link-${bone.id}`}
                        x1={a.x}
                        y1={a.y}
                        x2={b.x}
                        y2={b.y}
                        stroke="#8ab"
                      />
                    );
                  })}
                  {fkBones.map((bone) => {
                    const p = proj(bone);
                    const rot =
                      typeof bone.rotation === "number" ? bone.rotation : 0;
                    const axisLen = 14;
                    const ax = p.x + Math.cos(rot) * axisLen;
                    const ay = p.y - Math.sin(rot) * axisLen;
                    const selected = selectedBone === bone.id;
                    return (
                      <g key={bone.id}>
                        <line
                          data-testid={`rig-bone-axis-${bone.id}`}
                          x1={p.x}
                          y1={p.y}
                          x2={ax}
                          y2={ay}
                          stroke={selected ? "#fc3" : "#5c8a6a"}
                          strokeWidth={2}
                          strokeLinecap="round"
                        />
                        <circle
                          data-testid={`rig-joint-${bone.id}`}
                          cx={p.x}
                          cy={p.y}
                          r={selected ? 5 : 3}
                          fill={selected ? "#fc3" : "#8ab"}
                          onClick={() => selectBone(bone.id)}
                          style={{ cursor: "pointer" }}
                        />
                      </g>
                    );
                  })}
                </svg>
              )}
              <h3>Timeline / dopesheet</h3>
              <button
                type="button"
                data-testid="rig-generate-walk"
                onClick={() =>
                  applyResult(
                    mutate("rig_studio_generate_walk", "walk"),
                    'Walk cycle generated and baked to clip "walk"',
                  )
                }
              >
                Generate walk motion
              </button>{" "}
              <label>
                Clip{" "}
                <select
                  data-testid="rig-clip-select"
                  value={rig.active_clip ?? ""}
                  onChange={(e) =>
                    applyResult(
                      mutate("rig_studio_set_active_clip", e.target.value),
                      e.target.value
                        ? `Clip ${e.target.value} loaded`
                        : "Clip unloaded",
                    )
                  }
                >
                  <option value="">(none)</option>
                  {(rig.clips ?? []).map((clip) => (
                    <option key={clip.name} value={clip.name}>
                      {clip.name}
                    </option>
                  ))}
                </select>
              </label>
              {activeClip && (
                <>
                  <div>
                    <button
                      type="button"
                      data-testid="rig-play"
                      aria-label="Play animation"
                      onClick={() => setPlaying(true)}
                    >
                      Play
                    </button>{" "}
                    <button
                      type="button"
                      data-testid="rig-pause"
                      aria-label="Pause animation"
                      onClick={() => setPlaying(false)}
                    >
                      Pause
                    </button>{" "}
                    <label>
                      Scrub (ms){" "}
                      <input
                        type="range"
                        aria-label="Animation playhead cursor"
                        min={0}
                        max={Math.max(0, Math.round(activeDuration))}
                        step={10}
                        data-testid="rig-scrub"
                        value={clipTime}
                        onChange={(e) => {
                          const t = Number(e.target.value);
                          setClipTime(t);
                          sampleAt(t);
                        }}
                      />
                    </label>{" "}
                    <span data-testid="rig-time-readout">
                      {Math.round(clipTime)} / {Math.round(activeDuration)} ms
                    </span>
                  </div>
                  <div data-testid="rig-clip-events">
                    {(activeClip.markers ?? []).map((m) => (
                      <div key={`marker-${m.name}`}>
                        marker {m.name} @ {Math.round(m.time_ms)}ms
                      </div>
                    ))}
                    {(activeClip.events ?? []).map((ev) => (
                      <div key={`event-${ev.name}`}>
                        event {ev.name} @ {Math.round(ev.time_ms)}ms
                        {ev.payload ? ` (${ev.payload})` : ""}
                      </div>
                    ))}
                  </div>
                  <div
                    data-testid="rig-keyframes"
                    style={{ maxHeight: 220, overflowY: "auto" }}
                  >
                    {(activeClip.tracks ?? []).flatMap((track) =>
                      (track.rotation ?? []).map((key, idx) => (
                        <KeyRow
                          key={`${track.bone}-${idx}-${key.rotation_rad}`}
                          clipName={activeClip.name}
                          bone={track.bone}
                          keyIndex={idx}
                          keyTime={key.time_ms}
                          value={key.rotation_rad}
                          onEdited={(result) =>
                            applyResult(
                              result,
                              `Key ${track.bone}#${idx} edited`,
                            )
                          }
                          mutate={mutate}
                        />
                      )),
                    )}
                  </div>
                </>
              )}
              {/* TASK-761: animation tracks & poses window. */}
              <div>
                <button
                  type="button"
                  data-testid="rig-open-animation"
                  aria-label="Open animation tracks window"
                  onClick={openAnimationWindow}
                >
                  Animation tracks
                </button>
              </div>
              {animationOpen && (
                <section
                  data-testid="rig-animation-window"
                  aria-label="Animation tracks and poses"
                  data-clip-name={tracksView?.clip_name ?? ""}
                  style={{
                    border: "1px solid #444",
                    borderRadius: 6,
                    padding: "6px 10px",
                  }}
                >
                  <div
                    style={{
                      display: "flex",
                      flexWrap: "wrap",
                      gap: "4px 12px",
                      alignItems: "center",
                    }}
                  >
                    <strong>Animation — tracks &amp; poses</strong>
                    <button
                      type="button"
                      data-testid="rig-animation-back"
                      aria-label="Back to rig view"
                      onClick={closeAnimationWindow}
                    >
                      Back to rig
                    </button>
                    <span data-testid="rig-animation-cursor">
                      cursor {Math.round(clipTime)} /{" "}
                      {Math.round(tracksView?.duration_ms ?? activeDuration)} ms
                    </span>
                    <span data-testid="rig-animation-loop-mode">
                      loop:{" "}
                      {tracksView?.loop_mode ?? activeClip?.loop_mode ?? "once"}
                    </span>
                    <span data-testid="rig-animation-rotation-count">
                      rotation tracks:{" "}
                      {
                        tracksView?.tracks.filter(
                          (t) => t.channel === "rotation",
                        ).length
                      }
                    </span>
                    <span data-testid="rig-animation-query-count">
                      query tracks:{" "}
                      {tracksView?.tracks.filter((t) => t.query_only).length}
                    </span>
                  </div>
                  {tracksView ? (
                    <div
                      data-testid="rig-animation-tracks"
                      style={{ maxHeight: 260, overflowY: "auto" }}
                    >
                      {tracksView.tracks.map((row) => (
                        <div
                          key={`${row.bone}-${row.channel}`}
                          data-testid={`rig-track-${row.bone}-${row.channel}`}
                          data-bone-id={row.bone}
                          data-channel={row.channel}
                          data-query-only={String(row.query_only)}
                        >
                          <button
                            type="button"
                            aria-label={`Select bone ${row.bone} ${row.channel} track`}
                            onClick={() => selectBone(row.bone)}
                            style={
                              selectedBone === row.bone
                                ? { fontWeight: "bold" }
                                : undefined
                            }
                          >
                            {row.bone_name} ({row.bone}) — {row.channel}
                            {row.query_only ? " (query only)" : ""} ·{" "}
                            {row.keys.length} keys
                          </button>{" "}
                          {row.keys.map((key, idx) =>
                            row.channel === "rotation" && !row.query_only ? (
                              <button
                                key={idx}
                                type="button"
                                data-testid={`rig-track-key-${row.bone}-${row.channel}-${idx}`}
                                data-time-ms={key.time_ms}
                                aria-label={`Select ${row.bone} rotation key ${idx}`}
                                aria-pressed={
                                  selectedKeyLive?.bone === row.bone &&
                                  selectedKeyLive?.keyIndex === idx
                                }
                                title={`${Math.round(key.time_ms)}ms rot ${(key.rotation_rad ?? 0).toFixed(3)}`}
                                onFocus={() => selectRotationKey(row, idx, key)}
                                onClick={() => selectRotationKey(row, idx, key)}
                                onKeyDown={(e) => {
                                  if (
                                    e.key === "ArrowRight" ||
                                    e.key === "ArrowLeft"
                                  ) {
                                    e.preventDefault();
                                    const next =
                                      idx + (e.key === "ArrowRight" ? 1 : -1);
                                    document
                                      .querySelector<HTMLButtonElement>(
                                        `[data-testid="rig-track-key-${row.bone}-rotation-${next}"]`,
                                      )
                                      ?.focus();
                                  } else if (
                                    e.key === "ArrowUp" ||
                                    e.key === "ArrowDown"
                                  ) {
                                    e.preventDefault();
                                    const base = Number(selectedKeyDraft);
                                    const step =
                                      0.05 * (e.key === "ArrowUp" ? 1 : -1);
                                    setSelectedKeyDraft(
                                      String(
                                        Number.isFinite(base)
                                          ? base + step
                                          : step,
                                      ),
                                    );
                                  }
                                }}
                                style={
                                  selectedKeyLive?.bone === row.bone &&
                                  selectedKeyLive?.keyIndex === idx
                                    ? { fontWeight: "bold" }
                                    : undefined
                                }
                              >
                                {"◆"}
                              </button>
                            ) : (
                              <span
                                key={idx}
                                data-testid={`rig-track-key-${row.bone}-${row.channel}-${idx}`}
                                data-time-ms={key.time_ms}
                                title={`${Math.round(key.time_ms)}ms${
                                  key.translation
                                    ? ` x ${key.translation.x.toFixed(1)} y ${key.translation.y.toFixed(1)}`
                                    : key.scale
                                      ? ` sx ${key.scale.x.toFixed(2)} sy ${key.scale.y.toFixed(2)}`
                                      : ""
                                }`}
                              >
                                {"◆"}
                              </span>
                            ),
                          )}
                        </div>
                      ))}
                    </div>
                  ) : (
                    <p data-testid="rig-animation-empty">
                      No active clip loaded. Generate or select a clip above,
                      then open the animation tracks again.
                    </p>
                  )}
                  {selectedKeyLive && (
                    <div data-testid="rig-selected-key-editor">
                      <span data-testid="rig-selected-key-identity">
                        {selectedKeyLive.bone} key {selectedKeyLive.keyIndex} @{" "}
                        {selectedKeyLive.timeMs.toFixed(3)}ms ={" "}
                        {selectedKeyLive.rotationRad.toFixed(3)} rad (clip{" "}
                        {selectedKeyLive.clipName})
                      </span>{" "}
                      <label>
                        Rotation (rad){" "}
                        <input
                          type="number"
                          step="0.05"
                          data-testid="rig-selected-key-value"
                          aria-label={`Rotation value for selected key ${selectedKeyLive.bone} ${selectedKeyLive.keyIndex}`}
                          value={selectedKeyDraft}
                          onChange={(e) => setSelectedKeyDraft(e.target.value)}
                        />
                      </label>{" "}
                      <button
                        type="button"
                        data-testid="rig-selected-key-apply"
                        aria-label="Apply selected rotation key"
                        onClick={applySelectedKey}
                      >
                        Apply rotation key
                      </button>
                    </div>
                  )}
                </section>
              )}
            </main>
            <aside
              data-testid="rig-inspector"
              aria-label="Rig inspector"
              style={{
                minWidth: 0,
                minHeight: 0,
                overflowY: "auto",
                paddingLeft: rigLayout.inspectorLeft ? undefined : 8,
                borderLeft: rigLayout.inspectorLeft
                  ? undefined
                  : "1px solid #333",
                borderRight: rigLayout.inspectorLeft
                  ? "1px solid #333"
                  : undefined,
                gridColumn: rigPaneColumn("inspector"),
                display: rigLayout.hidden.includes("inspector")
                  ? "none"
                  : undefined,
              }}
            >
              <h3>Pose — selected bone (local)</h3>
              <p data-testid="rig-selected-bone">
                Selected:{" "}
                {selectedBone ?? "(none — pick a bone in the tree or viewport)"}
              </p>
              <label>
                <input
                  type="checkbox"
                  data-testid="rig-snap-enabled"
                  checked={snapEnabled}
                  onChange={(e) => setSnapEnabled(e.target.checked)}
                />{" "}
                Snapping
              </label>{" "}
              <label>
                Rotation snap{" "}
                <input
                  type="number"
                  step="0.05"
                  data-testid="rig-rotation-snap"
                  value={rotationSnap}
                  onChange={(e) => setRotationSnap(e.target.value)}
                />
              </label>{" "}
              <label>
                Translation snap{" "}
                <input
                  type="number"
                  step="1"
                  data-testid="rig-translation-snap"
                  value={transSnap}
                  onChange={(e) => setTransSnap(e.target.value)}
                />
              </label>
              <div>
                <label>
                  Rotation (rad){" "}
                  <input
                    type="number"
                    step="0.05"
                    data-testid="rig-rotation-input"
                    value={rotationDraft}
                    onChange={(e) => setRotationDraft(e.target.value)}
                  />
                </label>{" "}
                <button
                  type="button"
                  data-testid="rig-rotation-apply"
                  disabled={!selectedBone}
                  title={
                    selectedBone
                      ? `Apply rotation to ${selectedBone}`
                      : "Select a bone in the tree or viewport first"
                  }
                  onClick={() => {
                    if (!selectedBone) return;
                    const result = mutate(
                      "rig_studio_set_rotation",
                      selectedBone,
                      Number(rotationDraft),
                      snapEnabled ? Number(rotationSnap) : 0,
                    );
                    applyResult(result, `Rotation applied to ${selectedBone}`);
                    if (result.ok && result.state) {
                      syncBoneDrafts(result.state as RigState, selectedBone);
                    }
                  }}
                >
                  Apply rotation
                </button>
              </div>
              <div>
                <label>
                  Translation x{" "}
                  <input
                    type="number"
                    step="1"
                    data-testid="rig-translation-x"
                    value={transX}
                    onChange={(e) => setTransX(e.target.value)}
                  />
                </label>{" "}
                <label>
                  y{" "}
                  <input
                    type="number"
                    step="1"
                    data-testid="rig-translation-y"
                    value={transY}
                    onChange={(e) => setTransY(e.target.value)}
                  />
                </label>{" "}
                <button
                  type="button"
                  data-testid="rig-translation-apply"
                  disabled={!selectedBone}
                  title={
                    selectedBone
                      ? `Apply translation to ${selectedBone}`
                      : "Select a bone in the tree or viewport first"
                  }
                  onClick={() => {
                    if (!selectedBone) return;
                    const result = mutate(
                      "rig_studio_set_translation",
                      selectedBone,
                      Number(transX),
                      Number(transY),
                      snapEnabled ? Number(transSnap) : 0,
                    );
                    applyResult(
                      result,
                      `Translation applied to ${selectedBone}`,
                    );
                    if (result.ok && result.state) {
                      syncBoneDrafts(result.state as RigState, selectedBone);
                    }
                  }}
                >
                  Apply translation
                </button>
              </div>
              <h3>IK goal (local to selected instance)</h3>
              {ikGoal ? (
                <div>
                  <span data-testid="rig-ik-effector">
                    Effector: {ikGoal.effector}
                  </span>{" "}
                  <label>
                    Target x{" "}
                    <input
                      type="number"
                      step="1"
                      data-testid="rig-ik-x"
                      value={ikX}
                      onChange={(e) => setIkX(e.target.value)}
                    />
                  </label>{" "}
                  <label>
                    y{" "}
                    <input
                      type="number"
                      step="1"
                      data-testid="rig-ik-y"
                      value={ikY}
                      onChange={(e) => setIkY(e.target.value)}
                    />
                  </label>{" "}
                  <button
                    type="button"
                    data-testid="rig-ik-apply"
                    onClick={() => {
                      const result = mutate(
                        "rig_studio_set_ik_target",
                        Number(ikX),
                        Number(ikY),
                      );
                      applyResult(result, "IK target applied");
                      const goal = (result.state as RigState | undefined)
                        ?.ik_goals?.[0];
                      if (goal) {
                        setIkX(String(goal.target.x));
                        setIkY(String(goal.target.y));
                      }
                    }}
                  >
                    Apply IK
                  </button>
                  {ikStatus && (
                    <span data-testid="rig-ik-status"> {ikStatus}</span>
                  )}
                </div>
              ) : (
                <p data-testid="rig-ik-none">This rig has no IK goal.</p>
              )}
              <h3>Skin (selection local; skins from definition)</h3>
              <label>
                Active skin{" "}
                <select
                  data-testid="rig-skin-select"
                  value={rig.active_skin}
                  onChange={(e) =>
                    applyResult(
                      mutate("rig_studio_set_active_skin", e.target.value),
                      `Active skin ${e.target.value}`,
                    )
                  }
                >
                  {(rig.slot_rig?.skins ?? []).map((skin) => (
                    <option key={skin.id} value={skin.id}>
                      {skin.name} ({skin.id})
                    </option>
                  ))}
                </select>
              </label>
              <h3>Skin weights (definition — shared by all instances)</h3>
              <label>
                Vertex{" "}
                <input
                  type="number"
                  min="0"
                  step="1"
                  data-testid="rig-weight-vertex"
                  value={weightVertex}
                  onChange={(e) => setWeightVertex(e.target.value)}
                />
              </label>{" "}
              <span data-testid="rig-weight-bone">
                Bone: {selectedBone ?? "(select a bone first)"}
              </span>{" "}
              <label>
                Raw weight{" "}
                <input
                  type="number"
                  step="0.5"
                  min="0"
                  data-testid="rig-weight-value"
                  value={weightValue}
                  onChange={(e) => setWeightValue(e.target.value)}
                />
              </label>{" "}
              <button
                type="button"
                data-testid="rig-weight-apply"
                disabled={!selectedBone || !rig.skinned_mesh}
                title={
                  !selectedBone
                    ? "Select a bone in the tree or viewport first"
                    : !rig.skinned_mesh
                      ? "This rig has no skinned mesh — skin a mesh to this rig first"
                      : `Apply weight to vertex ${vertexIndex} on ${selectedBone}`
                }
                onClick={() =>
                  selectedBone &&
                  applyResult(
                    mutate(
                      "rig_studio_set_vertex_weight",
                      vertexIndex,
                      selectedBone,
                      Number(weightValue),
                    ),
                    `Weight applied to vertex ${vertexIndex} / ${selectedBone} (renormalised in Rust)`,
                  )
                }
              >
                Apply weight
              </button>
              <ul data-testid="rig-weight-influences">
                {influences.map((inf) => (
                  <li key={inf.bone}>
                    {inf.bone}: {inf.weight.toFixed(4)}
                  </li>
                ))}
              </ul>
            </aside>
          </div>
        </>
      )}
      {status && (
        <p data-testid="rig-studio-status" role="status">
          {status}
        </p>
      )}
    </section>
  );
}
