---
id: TASK-710
title: Cerrar el contrato tipado del gateway y del registro WASM
status: To Do
assignee: []
created_date: '2026-12-28T21:43:07Z'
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
- [ ] #1 Mapa tipado de exports basado en contratos existentes; argumentos/retornos inferidos, sin getBridgeFn libre en nuevos casos.
- [ ] #2 Export ausente no se registra como presente y resultado distingue error/indisponibilidad; conservar handshake y contratos agénticos.
- [ ] #3 Segregar registro, arranque, almacenamiento, bus y seam tests donde sean propietarios distintos, manteniendo API pública.
<!-- AC:END -->
