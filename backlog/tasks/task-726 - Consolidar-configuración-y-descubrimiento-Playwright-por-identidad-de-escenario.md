---
id: TASK-726
title: >-
  Consolidar configuración y descubrimiento Playwright por identidad de
  escenario
status: To Do
assignee: []
created_date: '2026-12-28T21:46:03Z'
labels:
  - r26
  - r26-b47
  - gates
dependencies:
  - TASK-717
priority: medium
ordinal: 726000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b47 · P1 · fuentes: R26-23
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
74 configuraciones focales; full ya coalesció procesos. Métrica cantidad de archivos impide limpiar factory.

Propietario funcional: gates. Alcance candidato: frontend/playwright*.config.ts, tools/pipeline-inventory/playwright-discovery.mjs, tools/pipeline-inventory/budget.mjs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-297, TASK-335, TASK-478, TASK-500, TASK-609.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/tools/pipeline-inventory/playwright-discovery.mjs#L68
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/tools/pipeline-inventory/budget.mjs#L146
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/playwright.full.config.ts#L3

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Inventory/discovery tests; --list por proyecto + recorridos reales representativos y Full obligatorio.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Factory declarativa conserva IDs/proyectos, puertos y multi-origen; discovery incluye smoke/persistence/a11y/dedicados.
- [ ] #2 Comparar identidad semántica de casos y vías antes/después, detectar caso ausente/vacío; --list no sustituye ejecución.
- [ ] #3 Solo ajustar budget si cobertura idéntica demostrada; preservar perfiles y 14 invocaciones full donde proceda.
<!-- AC:END -->
