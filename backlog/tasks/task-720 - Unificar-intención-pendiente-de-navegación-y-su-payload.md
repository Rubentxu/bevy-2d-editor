---
id: TASK-720
title: Unificar intención pendiente de navegación y su payload
status: To Do
assignee: []
created_date: '2026-12-28T21:44:58Z'
labels:
  - r26
  - r26-b13
  - frontend
dependencies:
  - TASK-697
  - TASK-709
  - TASK-710
priority: medium
ordinal: 720000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b13 · P1 · fuentes: R26-14
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Prefijos sample/import/native y payloads separados crean estados imposibles. Reusar DocumentTarget y PendingIntentGate.

Propietario funcional: frontend. Alcance candidato: frontend/src/hooks/useSceneHandlers.ts, frontend/src/hooks/, frontend/src/services/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-492, TASK-470, TASK-538.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useSceneHandlers.ts#L400
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useSceneHandlers.ts#L790
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useSceneHandlers.ts#L2386

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Proofs de PendingIntentGate/scene-state y navegación; specs focales TASK-138/538/581/586.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 PendingIntent discriminado contiene destino, payload y generación atómicos; sin centinelas mágicos nuevos.
- [ ] #2 Doble clic, cancelar durante save, nuevo destino y respuesta vieja no duplican ni navegan indebidamente.
- [ ] #3 Save/Discard/Cancel, sample, backup y native launch mantienen contratos; no reimplementar BuildExportDialogController.
<!-- AC:END -->
