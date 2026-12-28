---
id: TASK-710
title: Cerrar el contrato tipado del gateway y del registro WASM
status: Done
assignee: []
created_date: '2026-12-28T21:43:07Z'
updated_date: '2026-12-28T22:33:13Z'
labels:
  - r26
  - r26-b12
  - frontend
dependencies:
  - TASK-697
  - TASK-700
priority: medium
ordinal: 710000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b12 · P1 · fuentes: R26-13
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
TASK-427 ya tiene WindowWithBridge/BridgeArgs; falta cerrar acceso crudo y disponibilidad, no otro catálogo.

Propietario funcional: frontend. Alcance candidato: frontend/src/services/EditorGateway.ts, frontend/src/engine-bridge.ts, frontend/src/services/bridge-call.ts. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-427, TASK-442, TASK-459, TASK-483.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/services/EditorGateway.ts#L917
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/services/EditorGateway.ts#L1456
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/engine-bridge.ts#L40

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Typecheck con casos negativos de firmas; contract proofs existentes.
- WASM real y handshake en navegador cuando corresponda.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Mapa tipado de exports basado en contratos existentes; argumentos/retornos inferidos, sin getBridgeFn libre en nuevos casos.
- [x] #2 Export ausente no se registra como presente y resultado distingue error/indisponibilidad; conservar handshake y contratos agénticos.
- [x] #3 Segregar registro, arranque, almacenamiento, bus y seam tests donde sean propietarios distintos, manteniendo API pública.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit 3765a00 (verificado por supervisor: 4 ficheros, getBridgeFnTyped presente). Mapa tipado canónico junto a WindowWithBridge, error tipado export_not_available distinguible en ambas lanes, registro que rechaza no-callables; getBridgeFn deprecado (26 usos en componentes quedan para b13-b16). Evidencia: tsc --noEmit exit 0, quick exit 0 (bridge-call 124 + scenes-discard 23 assertions), eslint limpio. NOT_RUN declarado: handshake WASM real en navegador (carga ~26; el rerun de TASK-697 en curso lo cubrirá parcialmente).
<!-- SECTION:FINAL_SUMMARY:END -->
