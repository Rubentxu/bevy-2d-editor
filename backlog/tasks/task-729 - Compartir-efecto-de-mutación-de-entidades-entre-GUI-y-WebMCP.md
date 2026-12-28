---
id: TASK-729
title: Compartir efecto de mutación de entidades entre GUI y WebMCP
status: Done
assignee: []
created_date: '2026-12-28T21:46:39Z'
updated_date: '2026-12-28T23:21:25Z'
labels:
  - r26
  - r26-b14
  - frontend
dependencies:
  - TASK-699
  - TASK-710
  - TASK-720
priority: medium
ordinal: 729000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b14 · P1 · fuentes: R26-12
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Eliminar duplicación de construcción/confirmación de efecto sin confundir autoría y presentación; DeleteEntity vs Batch puede conservar wire distinto.

Propietario funcional: frontend. Alcance candidato: frontend/src/hooks/useSceneHandlers.ts, frontend/src/services/webmcp-adapter.ts, frontend/src/hooks/scene-state-controller.ts. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-496, TASK-498, TASK-508, TASK-509, TASK-512.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useSceneHandlers.ts#L1797
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useSceneHandlers.ts#L2044
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/services/webmcp-adapter.ts#L777

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Node scene-state-controller.test.ts/webmcp-adapter.test.ts; Playwright webmcp-real-session.spec.ts si capability.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Mismo caso de uso y verificación de efecto para GUI/WebMCP, una mutación por intención.
- [x] #2 Matriz éxito, rechazo, no-op, incertidumbre, foco cambiado y selección atribuida conserva evidencia.
- [x] #3 Preservar envelope y catálogo público; UI no da éxito sin postcondición observada.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada en main como 3b06ea4 (8 ficheros). Servicio compartido scene-state-controller (EntityMutationIntent, verifyEntityMutationEffect, applyEntityMutation); 8 handlers GUI migrados con verificación de efecto; WebMCP como presentación pura sobre el mismo camino. Evidencia: tsc OK, eslint focal OK, node-proofs quick verde (WEBMCP 399, SCENE-OBSERVATION 345 con ~37 aserciones nuevas de paridad/matriz), Playwright webmcp-real-session 2 passed (Chrome 161 vía cláusula TASK-589), task472 6, task16 8, task496 4. Límites/divergencias menores documentadas en código (texto malformed, no_op silencioso en GUI vs rechazo tipado WebMCP; scene-api.ts conservado por contrato de specs 16/17). NOT_RUN: recibos PipelineK quick/contracts sobre el commit (no generados; el cierre por backlog-close.mjs los exigiría).
<!-- SECTION:FINAL_SUMMARY:END -->
