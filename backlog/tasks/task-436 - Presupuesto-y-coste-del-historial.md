---
id: TASK-436
title: Presupuesto y coste del historial
status: In Progress
assignee: []
created_date: '2026-12-25T21:08:18Z'
updated_date: '2027-01-01T23:05:47Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:history
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: medium
type: task
ordinal: 436000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Precisar límite de tamaño serializado y política de entrada grande; medir contador sin vector.
Reserva: history
Referencias: crates/editor-model/src/bounded_history.rs
Antecedentes: TASK-344, TASK-410
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Documentar límite flexible o estricto y fallback
- [ ] #2 Preservar historial sin expulsiones silenciosas nuevas
- [x] #3 Comparar asignaciones y tiempo, adoptar optimización solo con beneficio
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Reapertura de AC2 sobre 3a99883. La suma de usize::MAX y 1 desbordaba el contador antes de aplicar el presupuesto. El piloto 11 expulsa las entradas antiguas antes de sumar y conserva la excepción de la entrada grande única. Regresión byte_budget_evicts_oldest_when_sum_overflows_usize. El benchmark del cierre anterior corresponde al contador original. Pendientes la verificación integral y los recibos de esta revisión.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: bounded_history 15/15 sobre e99eafc (worker: lib modelo 739 y logs consumidores 106+35+39). Politica documentada: entradas estricto, bytes flexible solo para la mas nueva; entrada gigante se conserva sola y cede ante la siguiente; sin expulsiones nuevas. Conteo sin materializar (writer descartable) mas rapido medido (348-451 vs 590-663 ns/it); contador paralelo mantenido porque recalcular midio peor. Bench reproducible commiteado.
<!-- SECTION:FINAL_SUMMARY:END -->
