---
id: TASK-485
title: Aplicar el cambio de enlace lógico como un comando de dominio
status: Done
assignee: []
created_date: '2026-12-26T10:02:13Z'
updated_date: '2026-12-26T11:40:49Z'
labels:
  - deuda-tecnica
  - r10-backlog
  - area:frontend
  - clase:task
  - oleada:r10-backlog
dependencies:
  - TASK-486
priority: high
type: task
ordinal: 485000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R10-E · TASK-467 y R8-I. InspectorPanel.tsx:886–901,1804–1955. Pasos separados, observación renderizada y reparación best-effort. Evidencia y alcance completo: paquete Bevy-2D-R10-backlog.zip, plan.md apartado R10-E y anexos. Oleada consolidada R9+R10: las 12 de R9 ya estan en el tablero como TASK-469..480.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cambiar asset_id y version juntos y enlazar desde componente vacío con una sola entrada de historial. No alterar otros campos
- [x] #2 Forzar fallo después del primer paso dentro del dominio y comprobar documento completo, revisión e historial intactos. Sin compensaciones o esperas por render en la vista
- [x] #3 Confirmar mediante resultado de la misma operación; Undo real restaura ambos valores y Redo reaplica. Reusar lote local existente si satisface contrato R9-K
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre d65cbdc+2824600 (worker: Rust 4 passed con fallo tras primera escritura dejando documento identico, GUI real Batch unico con Undo/Redo reales). La vista dejo de sondear el render (120x25ms) y compensar: un Batch de dominio confirmado por su propio resultado, una entrada de historial. Su proof Node solo esta en --profile all: el cableado quick va en la sucesora TASK-489.
<!-- SECTION:FINAL_SUMMARY:END -->
