---
id: TASK-750
title: 'fix(game): ignorar subproyectos anidados en el snapshot de game.plan'
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T01:21:18Z'
updated_date: '2026-12-29T01:21:30Z'
labels:
  - quality
  - game
dependencies: []
priority: high
ordinal: 750000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El gate Contracts falla en editor-application-tests: crates/editor-application/tests/game_plan.rs::lumi_campana_resolves_real_project espera 8 escenas (nivel-1..8) para la campana raiz examples/lumi/campana, pero recibe 16 (cada nivel duplicado). Causa: Snapshot::from_store lista recursivamente todo el store y clasifica tambien las escenas del subproyecto anidado examples/lumi/campana/gravedad/project (TASK-590, que tiene su propio project.json y campana.json); ademas path_for_id elige el min() de rutas y prefiere gravedad/project/scenes/... (< scenes/...). Un directorio con project.json propio es un proyecto separado y no debe contaminar el snapshot del proyecto contenedor. Corregir la frontera en el descubrimiento del snapshot (p. ej. excluir cualquier ruta bajo un directorio que contenga project.json) manteniendo el comportamiento para el proyecto anidado cuando se usa como raiz.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 cargo test -p editor-application --test game_plan pasa completo en arbol limpio, incluido lumi_campana_resolves_real_project (8 escenas, start nivel-1, 7 transiciones).
- [ ] #2 Nueva prueba de caracterizacion: un proyecto raiz con un subproyecto anidado (dir/project.json con sus propias escenas de ids solapados) resuelve solo las escenas de la raiz sin diagnosticos DuplicateId ni escenas del subproyecto; el subproyecto como raiz standalone sigue resolviendo sus escenas.
- [ ] #3 Sin regresiones en la suite de editor-application afectada (game_build y demas tests del crate) y sin nuevos warnings de clippy en el fichero tocado.
- [ ] #4 cargo fmt --check limpio en los ficheros modificados.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T01:21:29Z

---

Reserva mcode-goal: fallo del gate Contracts en el stage editor-application-tests (game_plan::lumi_campana_resolves_real_project, 16 escenas vs 8) por contaminacion del subproyecto anidado examples/lumi/campana/gravedad/project. Fix acotado en crates/editor-application/src/doctor/game_plan.rs + test de caracterizacion; worktree aislado /var/tmp/mcode-750. No duplicar.

---
<!-- COMMENTS:END -->
