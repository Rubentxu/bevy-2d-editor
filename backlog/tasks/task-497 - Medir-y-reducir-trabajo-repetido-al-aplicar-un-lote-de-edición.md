---
id: TASK-497
title: Medir y reducir trabajo repetido al aplicar un lote de edición
status: Done
assignee: []
created_date: '2026-12-26T14:05:16Z'
updated_date: '2026-12-26T15:05:28Z'
labels:
  - deuda-tecnica
  - r11-backlog
  - area:rust
  - clase:task
  - oleada:r11-backlog
dependencies: []
priority: medium
type: task
ordinal: 497000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R11-N3: processor.rs:471–507,752–787,898–958. Varias validaciones/aplicaciones y copias; HashMap acelera validación pero no prueba coste total. Medir antes de decidir una sola publicación de candidato document-only, sin framework nuevo ni debilitar rollback. Evidencia y alcance completo: paquete Bevy-2D-R11-backlog.zip, plan.md apartado R11-H y anexos del area. Auditoria sobre revision 7ea35db (42 commits tras R10; TASK-469..489 Done verificadas 539/539 aserciones Node por el paquete).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Benchmark de 1/100/1000 destinos sobre misma escena, mediana,p95 y número de clones/pasadas si observable; describir herramienta y revisión.
- [x] #2 Si el perfil justifica cambio, compartir resolución y reducir pasadas conservando errores, índices, inversa, orden y rollback; si no, no alterar diseño.
- [x] #3 Lote validado/simulado no escribe en store externo, tests nativos existentes pasan y comentario sobre inversa parcial refleja comportamiento vigente.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: batch_boundary 8 y multi_select_command 14 en verde sobre 6dd15aa. Medicion por fases: a 1000 destinos sobre 10000 entidades el apply costaba ~251 ms porque degradaba a lote generico repitiendo simulacion+snapshot+validacion por hijo pese a validate de 0,75 ms. Refactor acotado a la ruta multi con mismas causas/indices/orden; bench deliberado #[ignore] con numeros literales. Semana de TASK-491 (restauracion exacta) respetada en regresion.
<!-- SECTION:FINAL_SUMMARY:END -->
