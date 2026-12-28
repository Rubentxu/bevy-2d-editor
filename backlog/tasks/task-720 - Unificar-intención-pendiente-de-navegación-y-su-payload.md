---
id: TASK-720
title: Unificar intención pendiente de navegación y su payload
status: Done
assignee: []
created_date: '2026-12-28T21:44:58Z'
updated_date: '2026-12-28T23:07:20Z'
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
- [x] #1 PendingIntent discriminado contiene destino, payload y generación atómicos; sin centinelas mágicos nuevos.
- [x] #2 Doble clic, cancelar durante save, nuevo destino y respuesta vieja no duplican ni navegan indebidamente.
- [x] #3 Save/Discard/Cancel, sample, backup y native launch mantienen contratos; no reimplementar BuildExportDialogController.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada en main como a3e36de (9 ficheros frontend + pin en node-proofs). Intents discriminados atómicos (destino+payload+generación) vía PendingIntentGate; eliminados centinelas sample:/import-backup/play-window-581 y refs separadas de payload. Evidencia: tsc OK, eslint focal OK, node-proofs quick verde (proof nuevo 32 aserciones), Playwright task538 4/4 y task510 4/4 en puertos propios (un timeout de arranque en frío clasificado flake con pase en caliente en rama y baseline). NOT_RUN honesto: task138 @full por timeout sin fallo de aserción en máquina compartida.
<!-- SECTION:FINAL_SUMMARY:END -->
