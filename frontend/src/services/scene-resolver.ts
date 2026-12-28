/**
 * TASK-672 (R25-02): the one scene-token resolver shared by the
 * Play (`play-window-handoff`) and Build/Export
 * (`build-export-handoff`) handoffs.
 *
 * Documented category order (first category with a match
 * decides; the result never depends on candidate input order):
 *
 * 1. `id` — exact `scene_id` match.
 * 2. `path` — exact store-path match.
 * 3. `alias` — scene `name` or file stem, only when unique.
 *
 * A category matching more than one distinct scene path is a
 * collision *within* that category: the token is rejected as
 * `ambiguous` (the matching paths, sorted bytewise) and
 * resolution does NOT fall through to a lower category — a
 * collision is never masked by a lower-priority match, and the
 * first candidate in input order is never picked.
 *
 * Rust parity: the first two categories mirror the host plan's
 * start-scene lookup in `doctor/game_plan.rs`
 * (`scene.scene_id == declared || scene.path == declared`) and
 * its `path_for_id` ID lookup for `project.json scenes[]`, so
 * an unambiguous ID/path token resolves to the same scene the
 * Rust `game.plan` start scene names. Two deliberate
 * differences, both mandated by TASK-672: category order is
 * applied across the whole candidate set (Rust scans its
 * already-ordered scene list), and a same-category collision
 * is rejected instead of Rust's first/minimum pick. The
 * `alias` category (name/file stem) has no Rust counterpart —
 * it is frontend-only legacy compatibility, applied last and
 * only when unique.
 */

/** Minimal scene identity a token can resolve against. */
export interface SceneResolutionCandidate {
  readonly path: string;
  readonly sceneId: string | null;
  readonly name: string | null;
}

export type SceneResolutionVia = "id" | "path" | "alias";

export type SceneResolution<T extends SceneResolutionCandidate> =
  | {
      readonly kind: "resolved";
      readonly candidate: T;
      readonly via: SceneResolutionVia;
    }
  | {
      readonly kind: "ambiguous";
      readonly via: SceneResolutionVia;
      /** Colliding candidates, one per distinct path, sorted by path. */
      readonly candidates: readonly T[];
    }
  | { readonly kind: "not-found" };

/**
 * File stem of a `.scene.json` store path (`scenes/A.scene.json`
 * → `A`); for any other path, the final path segment.
 */
export function sceneFileStem(path: string): string {
  const base = path.split("/").pop() ?? path;
  return base.endsWith(".scene.json")
    ? base.slice(0, -".scene.json".length)
    : base;
}

const CATEGORIES: readonly {
  readonly via: SceneResolutionVia;
  readonly label: string;
  readonly matches: (
    candidate: SceneResolutionCandidate,
    token: string,
  ) => boolean;
}[] = [
  {
    via: "id",
    label: "scene_id",
    matches: (c, token) => c.sceneId !== null && c.sceneId === token,
  },
  {
    via: "path",
    label: "path",
    matches: (c, token) => c.path === token,
  },
  {
    via: "alias",
    label: "alias (scene name or file stem)",
    matches: (c, token) =>
      (c.name !== null && c.name === token) ||
      sceneFileStem(c.path) === token,
  },
];

/** Human label of a resolution category, for diagnostics. */
export function sceneResolutionViaLabel(via: SceneResolutionVia): string {
  return CATEGORIES.find((c) => c.via === via)?.label ?? via;
}

/**
 * Resolve one declared token (`active_scene`, a `scenes[]`
 * entry, or a current-scene identity) against the candidate
 * scenes, in the documented category order above. The result
 * is invariant under candidate reordering: a unique match
 * resolves to that scene, and an ambiguous category lists its
 * colliding candidates sorted by path.
 */
export function resolveSceneToken<T extends SceneResolutionCandidate>(
  candidates: readonly T[],
  token: string,
): SceneResolution<T> {
  if (!token) return { kind: "not-found" };
  for (const category of CATEGORIES) {
    const byPath = new Map<string, T>();
    for (const candidate of candidates) {
      if (!category.matches(candidate, token)) continue;
      if (!byPath.has(candidate.path)) byPath.set(candidate.path, candidate);
    }
    if (byPath.size === 0) continue;
    const matches = [...byPath.values()].sort((a, b) =>
      a.path < b.path ? -1 : a.path > b.path ? 1 : 0,
    );
    if (matches.length === 1) {
      return { kind: "resolved", candidate: matches[0], via: category.via };
    }
    return { kind: "ambiguous", via: category.via, candidates: matches };
  }
  return { kind: "not-found" };
}
