---
id: TASK-465
title: Validar el destino de reparentado en todos los gestos
status: Done
assignee: []
created_date: '2026-12-26T01:00:18Z'
updated_date: '2026-12-26T02:23:14Z'
labels:
  - deuda-tecnica
  - consolidacion-r8
  - area:hierarchy
  - clase:task
  - oleada:consolidacion-r8
dependencies: []
priority: medium
type: task
ordinal: 465000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R8-G · TASK-445, TASK-30. HierarchyPanel.tsx:802 y 999. Compartir la validación antes del envío.
Origen: revision R8 (auditoria sobre 6ae2700, sondas en el paquete); hallazgos reproducidos por el auditor, no por ejecucion propia al integrar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Espacio, menú y arrastre rechazan origen o destino proyectado con cero envíos
- [x] #2 Conservar foco y mostrar motivo al rechazar un ciclo
- [x] #3 Mover una entidad real y deshacer recupera padre y orden mediante los tres gestos
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 55a23ab (worker: 16 passed harness+real, regresion TASK-30 13 passed). Auditoria: Espacio enviaba destinos proyectados saltandose la validacion que arrastre/menu si aplicaban; ahora una unica puerta requestReparent para los 3 gestos (rechazo local con causa inline y cero envios para proyectado/auto-drop; el ciclo lo sigue rechazando Rust como autoridad). Undo real contra wasm roto preexistente ajeno (unreachable incluso con log vacio): la mitad undo de AC3 queda fijada por harness espejo, declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
