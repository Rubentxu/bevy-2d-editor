---
id: TASK-700
title: Recuperar inicialización del gateway tras timeout sin romper single-flight
status: Done
assignee: []
created_date: '2026-12-28T21:41:10Z'
updated_date: '2026-12-28T21:56:18Z'
labels:
  - r26
  - r26-b09
  - frontend
dependencies: []
priority: high
ordinal: 700000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b09 · P0 · fuentes: PILOTO-ARRANQUE
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Piloto con reloj controlado: la promesa rechazada se retiene y el segundo intento recibe timeout anterior.

Propietario funcional: frontend. Alcance candidato: frontend/src/services/EditorGateway.ts, frontend/tests/engine-init-recovery.spec.ts. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-5, TASK-443.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/services/EditorGateway.ts#L1836
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/tests/engine-init-recovery.spec.ts

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Proof Node con reloj controlado (reintento.cjs anterior como diagnóstico).
- Playwright engine-init-recovery.spec.ts.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Promesas concurrentes comparten vuelo vigente; tras rechazo, solo se invalida ese vuelo y el segundo intento llega al motor.
- [x] #2 Una respuesta antigua no limpia vuelo más reciente; reintento éxito y fallo verificables.
- [x] #3 Conservar recuperación OPFS y comportamiento del arranque existente.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit 3fd9d72 (verificado en disco por supervisor: único fichero EditorGateway.ts, guarda sharedReadyPromise===flight en línea 1847). La promesa de readiness rechazada ya no se retiene: el reintento crea vuelo nuevo. Evidencia del worker: proof Node 14 checks PASS (pre-fix FAIL reproducido), quick exit 0, tsc exit 0, spec focal engine-init-recovery 3 passed en Vite propio 53713. Límite: el solape de AC2 se fabrica vía __resetEditorGatewayForTests; no se commiteó test nuevo (proof en TMPDIR).
<!-- SECTION:FINAL_SUMMARY:END -->
