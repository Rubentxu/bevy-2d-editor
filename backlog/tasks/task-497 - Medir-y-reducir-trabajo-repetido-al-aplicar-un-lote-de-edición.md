---
id: TASK-497
title: Medir y reducir trabajo repetido al aplicar un lote de edición
status: In Progress
assignee: []
created_date: '2026-12-26T14:05:16Z'
updated_date: '2026-12-26T14:48:30Z'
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
- [ ] #1 Benchmark de 1/100/1000 destinos sobre misma escena, mediana,p95 y número de clones/pasadas si observable; describir herramienta y revisión.
- [ ] #2 Si el perfil justifica cambio, compartir resolución y reducir pasadas conservando errores, índices, inversa, orden y rollback; si no, no alterar diseño.
- [ ] #3 Lote validado/simulado no escribe en store externo, tests nativos existentes pasan y comentario sobre inversa parcial refleja comportamiento vigente.
<!-- AC:END -->
