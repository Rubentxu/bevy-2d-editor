---
id: TASK-737
title: Segregar acciones de entidades y composición de paneles de useSceneHandlers
status: To Do
assignee: []
created_date: '2026-12-28T21:48:10Z'
labels:
  - r26
  - r26-b16
  - frontend
dependencies:
  - TASK-729
  - TASK-733
priority: medium
ordinal: 737000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b16 · P1 · fuentes: R26-11
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Tras compartir mutación y lifecycle, separar acciones de entidades y docks solo donde exista razón de cambio distinta.

Propietario funcional: frontend. Alcance candidato: frontend/src/hooks/useSceneHandlers.ts, frontend/src/hooks/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-692.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useSceneHandlers.ts#L1797
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useSceneHandlers.ts#L3379

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Proofs de operaciones de entidades y paneles; journeys edición/undo, docks.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Casos de uso de entidades y composición visual no dependen de mega-contexto; conservar callbacks públicos y selección.
- [ ] #2 Mover tests al dueño de la regla; navegación y Delete/Batch no cambian de comportamiento.
- [ ] #3 Sin duplicar scene-state-controller ni dividir por contador de líneas.
<!-- AC:END -->
