---
id: TASK-741
title: Compartir lectura de actores y trazado común solo cuando sean equivalentes
status: To Do
assignee: []
created_date: '2026-12-28T21:48:54Z'
labels:
  - r26
  - r26-b39
  - player
dependencies:
  - TASK-713
  - TASK-735
priority: low
ordinal: 741000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b39 · P2 · fuentes: R26-19
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Duplicación de lectura Name/Transform y bucle de trazas residual después de advance_action.

Propietario funcional: player. Alcance candidato: crates/editor-bevy/src/bin/play-window.rs, crates/editor-bevy/src/bin/play-scene.rs, crates/editor-bevy/src/adapter_impls/playtest_app.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-684, TASK-659.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/bin/play-window.rs#L1905
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/adapter_impls/playtest_app.rs#L57
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/bin/play-window.rs#L2836
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/bin/play-scene.rs#L395

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Unitarios lectura, play-script y comparar trazas.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Extraer solo lectura/proyección de actor común con fixtures de valores ausentes y custom.
- [ ] #2 Contrastar bucles de traza; si equivalentes compartir observación sin reextraer advance_action; si no, documentar diferencia.
- [ ] #3 Golden salida y paridad headless idénticas; no unificar formatos distintos legítimos.
<!-- AC:END -->
