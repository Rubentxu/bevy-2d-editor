---
id: TASK-484
title: Restaurar la verificación real de Undo y Redo
status: Done
assignee: []
created_date: '2026-12-26T10:02:05Z'
updated_date: '2026-12-26T11:11:02Z'
labels:
  - deuda-tecnica
  - r10-backlog
  - area:frontend
  - clase:task
  - oleada:r10-backlog
dependencies: []
priority: high
type: task
ordinal: 484000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R10-D · TASK-456,461,465,467. El fallo unreachable histórico antecede al arreglo perezoso de Instant. Validación prioritaria, no asumir que persiste. Evidencia y alcance completo: paquete Bevy-2D-R10-backlog.zip, plan.md apartado R10-D y anexos. Oleada consolidada R9+R10: las 12 de R9 ya estan en el tablero como TASK-469..480.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ejecutar sobre artefacto exacto el historial vacío, alta, cambio de campo, enlace y reparentado. Comprobar documento, revisión, historial y foco sin trap
- [x] #2 Reemplazar las mitades simuladas de aceptación de TASK-465 y 467 por testigos reales, mantener sus pruebas rápidas. Undo y Redo restauran y reaplican cada cambio
- [x] #3 Si falla, obtener motivo reproducible y derivar al responsable de A o E. No cerrar con delta de historial ni fixture solamente
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 123c583. El trap unreachable historico NO reproduce en el artefacto exacto posterior a TASK-456: nuevo testigo real 5 operaciones (vacio limpio, alta, campo, enlace, reparentado) con documento/revision/log/foco, Undo restaura y Redo reaplica; mitades simuladas de 465/467 sustituidas conservando sus pruebas rapidas. Residuo: historial vacio devuelve mensaje enganoso de sin-escena (Option descartado en lib.rs:1107) derivado a TASK-481 ya existente. Atajo Ctrl+Z GUI y build release no verificados: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
