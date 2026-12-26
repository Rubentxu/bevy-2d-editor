---
id: TASK-463
title: Consultar la revisión sin copiar el documento
status: Done
assignee: []
created_date: '2026-12-26T01:00:02Z'
updated_date: '2026-12-26T01:38:02Z'
labels:
  - deuda-tecnica
  - consolidacion-r8
  - area:session
  - clase:task
  - oleada:consolidacion-r8
dependencies: []
priority: medium
type: task
ordinal: 463000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R8-E · TASK-438, TASK-436. scene_session.rs:318. La lectura escalar solo necesita revision_token.
Origen: revision R8 (auditoria sobre 6ae2700, sondas en el paquete); hallazgos reproducidos por el auditor, no por ejecucion propia al integrar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Demostrar paridad de token al cargar, editar, deshacer y cambiar escena
- [x] #2 Acreditar cero clones de documento en lectura escalar y conservar la observación completa
- [x] #3 Comparar 1000 lecturas con 10 y 10000 entidades en release, registrar resultados y actualizar rustdoc
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: task463_revision_scalar 4/4 (1 ignored bench) sobre 5fc15cb. scene_revision_token ahora es escalar via try_with_scene+revision_token sin clonar; paridad con la observacion completa en carga/edicion/undo/cambio de escena fijada por test y cero clones por construccion asertada sobre el cuerpo real. Medido en release: 1000 lecturas 2128.6ms->0.114ms a 10000 entidades y plano entre tamanos. Consumidor WASM en navegador no verificado: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
