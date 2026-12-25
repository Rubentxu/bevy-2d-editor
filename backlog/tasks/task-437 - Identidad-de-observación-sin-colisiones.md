---
id: TASK-437
title: Identidad de observación sin colisiones
status: Done
assignee: []
created_date: '2026-12-25T21:08:25Z'
updated_date: '2026-12-25T21:30:40Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:observation
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: high
type: task
ordinal: 437000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evitar reutilización de token al recargar la misma escena; generación propiedad de sesión.
Reserva: observation
Referencias: crates/editor-model/src/scene_focus.rs
Antecedentes: TASK-53, TASK-428
Verificado al integrar: limite de token reutilizado al refocus (contador 1) ya declarado en el cierre de TASK-428; aqui se convierte en trabajo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Refocus y reload de misma escena no reutilizan token
- [x] #2 No cambiar hash de contenido ni CAS
- [x] #3 Pruebas de cambio de escena, sesión y mutaciones
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: scene_focus 24/24 sobre af05d37 (worker: lib modelo 726, cohorte 6, scene_session_contract 13, proofs Node 136+33+71). Generacion de observacion en dos capas (slot Unfocused retiene contador; suelo por path en sesion) sin reutilizar token al recargar la misma escena; formato {contador}:scene intacto, hash/CAS sin tocar. Limites declarados: focus_scene_at crudo sin sello y runtime WASM no ejercitado.
<!-- SECTION:FINAL_SUMMARY:END -->
