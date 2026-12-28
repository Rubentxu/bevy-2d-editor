---
id: TASK-699
title: Atribuir Undo de reversión del inspector a la operación real
status: Done
assignee: []
created_date: '2026-12-28T21:40:58Z'
updated_date: '2026-12-28T21:58:58Z'
labels:
  - r26
  - r26-b08
  - frontend
dependencies: []
priority: high
ordinal: 699000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b08 · P0 · fuentes: R26-28
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
El callback no está conectado y el fallback raw undo puede no ejecutar o afectar una acción posterior.

Propietario funcional: frontend. Alcance candidato: frontend/src/components/InspectorPanel.tsx, frontend/src/hooks/useAppModeController.tsx, frontend/src/services/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-509, TASK-512.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/components/InspectorPanel.tsx#L1241
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useAppModeController.tsx#L414

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Proof de controller/servicio con binding ausente y estado intercalado.
- Playwright focal de overrides Inspector (existente o ampliado).

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Operación de reversión queda ligada a id/revisión de historial; si se intercala otra operación, devuelve conflicto o no disponible.
- [x] #2 Binding ausente no borra aviso ni confirma éxito; éxito restaura override y actualiza selección/observación.
- [x] #3 Usar el mecanismo atribuido existente y probar camino real de inspector.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit 61ccbc3 (verificado en disco por supervisor: 6 ficheros, zonas reservadas de TASK-697/700/701 intactas). El Undo tras revertir override ahora se liga a la identidad de historial (revisión+cursor del OperationLog) vía undoScene atribuido; intercalado -> conflicto sin consumir operación; binding ausente -> error propagado con banner intacto, sin éxito falso. Evidencia: node proof override-revert-undo PASS (31 assertions), Playwright real 3 passed (spec TASK-31 ampliado), tsc limpio en sus ficheros. NOT_RUN: pipelines completos; pin del proof en perfil quick queda para b47/supervisor.
<!-- SECTION:FINAL_SUMMARY:END -->
