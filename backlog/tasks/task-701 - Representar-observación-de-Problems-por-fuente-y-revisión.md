---
id: TASK-701
title: Representar observación de Problems por fuente y revisión
status: To Do
assignee: []
created_date: '2026-12-28T21:41:21Z'
labels:
  - r26
  - r26-b10
  - frontend
dependencies: []
priority: high
ordinal: 701000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b10 · P0 · fuentes: R26-15, PILOTO-PANEL
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
TASK-675 ya distingue observación; quedan catch→[], Math.max por fuentes y carreras general/sprite; piloto reprodujo retirada de aviso.

Propietario funcional: frontend. Alcance candidato: frontend/src/services/validation-center.ts, frontend/src/hooks/useProblems.ts. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-675.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/services/validation-center.ts#L603
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useProblems.ts#L191
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useProblems.ts#L221

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Proofs Node validation-center.test.ts y useProblems.test.ts (Quick existente).
- Playwright validation-center-inbox.spec.ts.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Primaria/override/dirty/sprite preservan estado available/invalid/absent, revisión/generación y última lectura válida separadas.
- [ ] #2 Consulta tardía no pisa información nueva; [] válido borra solo su porción, fallo conserva stale marcado y no anuncia todo fresco.
- [ ] #3 Mantener proofs validation-center/useProblems que ya están en Quick, añadir casos de error parcial y desorden.
<!-- AC:END -->
