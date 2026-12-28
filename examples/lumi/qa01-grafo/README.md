# lumi-qa01-grafo — TASK-637 (QA-01) derivative project

External scene for QA-01 accreditation, derived without touching
the closed gravity campaign scenes (TASK-633 migration intact):

- `scenes/externa-grafo.scene.json`: clone of gravedad nivel-7
  geometry (ground-only, 2 pickups, enemy, goal) whose Player
  carries **no** `game.PlayerController`. Its only movement
  route is `editor.LogicBinding` ->
  `logic_graphs/salto-usuario-qa01.logic.json`
  (`asset_id: lga_usuario_qa01_salto`, own identifier,
  `builtin: false`, version 1): Space -> gate -> impulse up;
  ArrowRight/KeyD -> velocity right 220; ArrowLeft/KeyA -> left.
- `project.json` declares `sim-rules-v2-60hz` (TASK-633) and the
  same four `game.*` schemas as the campaign project (copied,
  byte-identical).
- `resources/lumi.png`: copied from the campaign project.

Accreditation: `node scripts/validar-qa01-637.mjs --rust-legs
--audio640` (evidence: `resultados-qa01-637.json`).

Known route limit (declared in the validator): the packaged
player CLI headless route does not evaluate LogicBindings and
its trace requires a PlayerController, so a logic-only actor
shows `player=none` there; the window route evaluates the
graph. See resultados-qa01-637.json `grafo_actua_paquete`.
