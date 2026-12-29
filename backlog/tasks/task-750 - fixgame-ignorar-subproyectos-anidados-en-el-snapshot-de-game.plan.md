---
id: TASK-750
title: 'fix(game): ignorar subproyectos anidados en el snapshot de game.plan'
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T01:21:18Z'
updated_date: '2026-12-29T01:27:51Z'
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
- [x] #1 cargo test -p editor-application --test game_plan pasa completo en arbol limpio, incluido lumi_campana_resolves_real_project (8 escenas, start nivel-1, 7 transiciones).
- [x] #2 Nueva prueba de caracterizacion: un proyecto raiz con un subproyecto anidado (dir/project.json con sus propias escenas de ids solapados) resuelve solo las escenas de la raiz sin diagnosticos DuplicateId ni escenas del subproyecto; el subproyecto como raiz standalone sigue resolviendo sus escenas.
- [x] #3 Sin regresiones en la suite de editor-application afectada (game_build y demas tests del crate) y sin nuevos warnings de clippy en el fichero tocado.
- [x] #4 cargo fmt --check limpio en los ficheros modificados.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-750 (bloqueo del gate Contracts en revision 9d8d3dc, stage editor-application-tests: game_plan::lumi_campana_resolves_real_project esperaba 8 escenas y recibia 16). Causa raiz: Snapshot::load listaba recursivamente examples/lumi/campana y clasificaba tambien el subproyecto anidado gravedad/project (TASK-590, con project.json y campana.json propios y las mismas scene_id), y path_for_id preferia las rutas anidadas por min(). Fix en 9d05c4a: Snapshot::load detecta prefijos de subproyecto anidado (entradas \*/project.json a profundidad > 0) y excluye del snapshot todas las rutas bajo esos prefijos (ni clasificacion ni inputs ni diagnosticos), manteniendo el proyecto raiz y el subproyecto standalone; prueba de caracterizacion nested_subproject_is_excluded_from_container_and_resolves_standalone anadida en tests/game_plan.rs. Verificacion en worktree /var/tmp/mcode-750 (entorno CI limpio, target calido): cargo test -p editor-application --test game_plan -> 14 passed, 0 failed (incluye lumi_campana_resolves_real_project); cargo test -p editor-application --test game_build -> 10 passed, 0 failed; cargo test -p editor-application --lib doctor:: -> 33 passed, 0 failed; cargo clippy -p editor-application --all-targets (cap-lints warn) exit 0 sin avisos nuevos (los de game_plan.rs L1043-1044 son preexistentes); rustfmt --edition 2024 --check sobre los dos ficheros tocados exit 0 (cargo fmt --check del crate falla por ficheros ajenos ya sin formatear). Limite: game_build::project_license_files/admit_campaign_scripts siguen listando todo el arbol para admisiones auxiliares; no afectan al snapshot de game.plan. El gate Contracts completo se re-ejecuta como verificacion final.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T01:21:29Z

---

Reserva mcode-goal: fallo del gate Contracts en el stage editor-application-tests (game_plan::lumi_campana_resolves_real_project, 16 escenas vs 8) por contaminacion del subproyecto anidado examples/lumi/campana/gravedad/project. Fix acotado en crates/editor-application/src/doctor/game_plan.rs + test de caracterizacion; worktree aislado /var/tmp/mcode-750. No duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
game.plan ignora subproyectos anidados con project.json propio en su snapshot (TASK-590 gravedad/project ya no contamina la campana raiz): lumi_campana_resolves_real_project pasa con 8 escenas y nueva prueba de caracterizacion cubre contenedor y raiz standalone; game_plan 14/14, game_build 10/10, doctor 33/33.
<!-- SECTION:FINAL_SUMMARY:END -->
