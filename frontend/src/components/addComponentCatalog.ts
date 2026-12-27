/**
 * addComponentCatalog — pure catalog helpers for the Add Component
 * picker (TASK-570).
 *
 * The backend registry seeds 6 editor.* built-ins plus the gameplay-kit
 * schemas game.PlayerController / game.EnemyPatrol, so an empty project
 * discovers them without installing the platformer kit. This module
 * holds the picker-side presentation of that catalog: one-line purposes,
 * ordering, text search (id or purpose) and the match-marker hint.
 * Collectible/goal/hazard have no typed schema — the match runtime
 * seeds those markers from the entity name (gameplay-runtime name
 * rules) — so the hint names that requirement where components are
 * created instead of leaving it as external oracle knowledge (H1).
 */

export const SCHEMA_DESCRIPTIONS: Record<string, string> = {
  "editor.Sprite2D":
    "Draws the entity on the canvas as an image — a white quad until you assign one.",
  "editor.Transform2D": "Moves, rotates and scales the entity on the canvas.",
  "editor.Name": "Sets the entity's display name.",
  "editor.Visible": "Shows or hides the entity in the editor.",
  "editor.Locked":
    "Marks the entity as locked so it isn't changed by accident.",
  "editor.LogicBinding":
    "Connects the entity to a logic graph that drives its behaviour.",
  "game.PlayerController":
    "Player movement: in Play, moves and jumps the entity (speed, jump_force).",
  "game.EnemyPatrol":
    "Enemy patrol: in Play, walks back and forth within patrol_range. Name the entity exactly \u201cEnemy\u201d so Play starts its patrol.",
};

export const SCHEMA_DESCRIPTION_FALLBACK =
  "A component you defined — its fields come from its schema.";

/**
 * What draws/moves comes first; everything else follows alphabetically.
 * Nothing is hidden — the full catalog stays reachable by scrolling or
 * searching. The gameplay-kit schemas follow the draw/move pair so
 * player movement and enemy patrol are visible without scrolling.
 */
export const PRIORITY_SCHEMAS = [
  "editor.Sprite2D",
  "editor.Transform2D",
  "game.PlayerController",
  "game.EnemyPatrol",
];

export function sortSchemas(list: string[]): string[] {
  const rank = (s: string) => {
    const i = PRIORITY_SCHEMAS.indexOf(s);
    return i === -1 ? PRIORITY_SCHEMAS.length : i;
  };
  return [...list].sort((a, b) => rank(a) - rank(b) || a.localeCompare(b));
}

/**
 * Filter by search text against the type id or its one-line purpose,
 * so words like "player", "movement" or "enemy" find the gameplay-kit
 * schemas by what they do.
 */
export function filterSchemas(schemas: string[], search: string): string[] {
  const q = search.trim().toLowerCase();
  if (!q) return schemas;
  return schemas.filter(
    (s) =>
      s.toLowerCase().includes(q) ||
      (SCHEMA_DESCRIPTIONS[s] ?? "").toLowerCase().includes(q),
  );
}

/** TASK-570 (H1): the name-marker rule for schema-less match roles. */
export const MARKER_HINT_TEXT =
  "Collectible, goal or hazard? They need no component: name the entity exactly Pickup, Goal or Hazard (a hazard name may continue, e.g. HazardB) and Play treats it as such.";
