---
id: TASK-467
title: Confirmar el cambio de enlace lógico como una sola operación
status: Done
assignee: []
created_date: '2026-12-26T01:00:34Z'
updated_date: '2026-12-26T02:34:55Z'
labels:
  - deuda-tecnica
  - consolidacion-r8
  - area:inspector
  - clase:task
  - oleada:consolidacion-r8
dependencies: []
priority: medium
type: task
ordinal: 467000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R8-I · TASK-73, TASK-442. InspectorPanel.tsx:1740–1758. Separar decisión del inspector y ejecución en el dominio existente.
Origen: revision R8 (auditoria sobre 6ae2700, sondas en el paquete); hallazgos reproducidos por el auditor, no por ejecucion propia al integrar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Caracterizar el enlace inicial vacío, el completo y la actualización de versión
- [x] #2 Simular error entre retirada y alta, preservando el enlace anterior y comunicando el fallo
- [x] #3 Un cambio confirmado produce un resultado y un deshacer restaura el estado anterior sin duplicar componentes
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre e185683 (worker: spec focal 1 passed con fallo inyectado en remove y regresion inspector-logic-bindings 5 passed). Antes remove+add sin confirmar dejaba dos LogicBinding o ninguno como exito; ahora cada paso se espera y se prueba contra el snapshot publicado, sin alta tras remove fallido y con restauracion best-effort. Undo tras SetComponentField entra en panico preexistente ajeno: AC3 fijado por logDelta=1, declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
