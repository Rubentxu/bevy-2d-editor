---
id: TASK-486
title: Fijar cardinalidad e identidad de componentes del inspector
status: Done
assignee: []
created_date: '2026-12-26T10:02:21Z'
updated_date: '2026-12-26T11:32:26Z'
labels:
  - deuda-tecnica
  - r10-backlog
  - area:rust
  - clase:task
  - oleada:r10-backlog
dependencies: []
priority: high
type: task
ordinal: 486000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R10-F · TASK-451,460. InspectorPanel.tsx:1465–1468 y processor.rs:676–726. La clave UI única no identifica qué componente editan las órdenes. Riesgo por inspección. Evidencia y alcance completo: paquete Bevy-2D-R10-backlog.zip, plan.md apartado R10-F y anexos. Oleada consolidada R9+R10: las 12 de R9 ya estan en el tablero como TASK-469..480.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Con dos componentes del mismo tipo y valores distintos caracterizar edición, borrado e inversa. Acordar singleton por esquema o identidad persistente si el dominio admite múltiples
- [x] #2 Si singleton, alta duplicada rechazada y documentos existentes reciben diagnóstico con reconciliación explícita. Si múltiple, órdenes identifican instancia sin ambigüedad
- [x] #3 Una prueba Rust caracteriza restauración de valor y orden; una prueba GUI confirma tarjeta, campo y destino. Mantener schemas extensibles
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: task486 5 passed y tsc 0 sobre 3907eaf+ecc4087. Caracterizacion ejecutada: editar/borrar desde la segunda tarjeta golpeaba la primera (find-first), deshacer un alta borraba la preexistente. Politica fijada en la capa duena: singleton por type_id (unicidad ECS + export BTreeMap ya singleton), DuplicateComponent tipado sin mutar, duplicados legados con diagnostico y reconciliacion explicita; TASK-485 puede asumir maximo un LogicBinding por entidad. Rechazo del procesador dentro del WASM sin verificar (artefacto no reconstruido) y undo-de-reconciliacion con duplicados restantes falla tipado: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
