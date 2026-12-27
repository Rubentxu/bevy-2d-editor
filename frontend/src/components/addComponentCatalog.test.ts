/**
 * TASK-570 node proof for the Add Component picker catalog.
 *
 * Compiled and run by the shared TASK-403 Node runner
 * (`node tools/pipeline-inventory/node-proofs.mjs --profile all`,
 * pinned in quick). Exercises the exact pure helpers the picker
 * renders through: gameplay-kit ordering, search by id and by
 * purpose wording, and the name-marker hint for schema-less roles.
 */

import {
  MARKER_HINT_TEXT,
  SCHEMA_DESCRIPTIONS,
  filterSchemas,
  sortSchemas,
} from "./addComponentCatalog";

let assertions = 0;
function check(label: string, condition: boolean): void {
  assertions += 1;
  if (!condition) {
    throw new Error(`assertion failed: ${label}`);
  }
}

const EMPTY_PROJECT_CATALOG = [
  "editor.Sprite2D",
  "editor.Transform2D",
  "editor.Locked",
  "editor.LogicBinding",
  "editor.Name",
  "editor.Visible",
  "game.PlayerController",
  "game.EnemyPatrol",
];

function main(): void {
  // ── ordering: draw/move + gameplay kit first, rest alphabetical ────
  const sorted = sortSchemas(EMPTY_PROJECT_CATALOG);
  check(
    "priority order Sprite, Transform, PlayerController, EnemyPatrol",
    sorted.slice(0, 4).join(",") ===
      "editor.Sprite2D,editor.Transform2D,game.PlayerController,game.EnemyPatrol",
  );
  check(
    "remaining schemas stay reachable after the priority block",
    sorted.slice(4).join(",") ===
      "editor.Locked,editor.LogicBinding,editor.Name,editor.Visible",
  );

  // ── search by type id (the TASK-557 pure attempt) ──────────────────
  check(
    "'patrol' finds game.EnemyPatrol",
    filterSchemas(EMPTY_PROJECT_CATALOG, "patrol").includes("game.EnemyPatrol"),
  );
  check(
    "'player' finds game.PlayerController",
    filterSchemas(EMPTY_PROJECT_CATALOG, "player").includes(
      "game.PlayerController",
    ),
  );

  // ── search by purpose wording (no id knowledge needed) ─────────────
  check(
    "'movement' finds game.PlayerController via its purpose",
    filterSchemas(EMPTY_PROJECT_CATALOG, "movement").includes(
      "game.PlayerController",
    ),
  );
  check(
    "'enemy' finds game.EnemyPatrol via its purpose",
    filterSchemas(EMPTY_PROJECT_CATALOG, "enemy").includes("game.EnemyPatrol"),
  );
  check(
    "empty search returns the whole catalog",
    filterSchemas(EMPTY_PROJECT_CATALOG, "  ").length ===
      EMPTY_PROJECT_CATALOG.length,
  );
  check(
    "unknown term matches nothing",
    filterSchemas(EMPTY_PROJECT_CATALOG, "zzz-no-match").length === 0,
  );

  // ── purposes + marker hint name the exact-name rules (H1) ──────────
  check(
    "EnemyPatrol purpose names the exact 'Enemy' requirement",
    (SCHEMA_DESCRIPTIONS["game.EnemyPatrol"] ?? "").includes("Enemy"),
  );
  for (const marker of ["Pickup", "Goal", "Hazard"]) {
    check(`marker hint names ${marker}`, MARKER_HINT_TEXT.includes(marker));
  }

  console.log(
    `ADD-COMPONENT-CATALOG NODE PROOF (TASK-570): PASS (${assertions} assertions)`,
  );
}

main();
