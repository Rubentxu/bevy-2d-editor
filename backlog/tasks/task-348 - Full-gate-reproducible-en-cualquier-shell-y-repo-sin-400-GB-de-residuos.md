---
id: TASK-348
title: Full gate reproducible en cualquier shell y repo sin 400 GB de residuos
status: Done
assignee: []
created_date: '2026-12-24T19:31:58Z'
updated_date: '2026-12-25T09:37:16Z'
labels:
  - area:ci
  - clase:infra
  - oleada:post-merge
milestone: m-12
dependencies: []
references:
  - docs/distribution-plan.md
priority: medium
type: task
ordinal: 348000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
En una shell limpia de la máquina de desarrollo, cargo test --workspace falla: alsa-sys necesita alsa-lib-devel, que no está instalado; los builds solo han funcionado enlazando contra un rodeo efímero en /tmp (alsa-shim.TD0FKx, creado a mano por otra sesión). En el repo hay 122 worktrees registrados (.muse ocupa 271 GB, casi todos de tareas ya cerradas) y target/ ocupa 120 GB. Y el nombre de crate ai-proxy ya está tomado en crates.io por otro proyecto (consultado el 24-dic-2026), así que los 9 crates no son publicables con sus nombres actuales; los demás (editor-model, editor-protocol…) están libres pero sin marca.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 #1 En una shell nueva, sin variables manuales, bld rust cargo test --workspace --all-targets --locked compila (shim ALSA versionado en tools/ o dependencia declarada) y el paso está documentado
- [ ] #2 #2 Worktrees de ramas ya integradas eliminados; git worktree list solo deja worktrees vivos y el espacio liberado queda registrado
- [x] #3 #3 Decisión registrada sobre los nombres de publicación (familia bevy2d-* u otra) antes de cualquier cargo publish
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: shim versionado + compilacion env -i --no-run exit 0 (202 ejecutables); equivalencia de parche git cherry verificada en una rama borrada (sigue existiendo, recreable); nombres bevy2d-* registrados con sondeo crates.io. AC2 condicionada: 43 worktrees integrados eliminados (~20GB), quedan 64 detached sin rama (252G en .muse) sin criterio de integracion aplicable -> sucesora.
<!-- SECTION:FINAL_SUMMARY:END -->
