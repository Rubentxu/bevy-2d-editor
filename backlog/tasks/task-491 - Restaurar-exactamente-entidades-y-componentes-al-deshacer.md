---
id: TASK-491
title: Restaurar exactamente entidades y componentes al deshacer
status: In Progress
assignee: []
created_date: '2026-12-26T14:04:17Z'
updated_date: '2026-12-26T14:17:26Z'
labels:
  - deuda-tecnica
  - r11-backlog
  - area:rust
  - clase:task
  - oleada:r11-backlog
dependencies: []
priority: high
type: task
ordinal: 491000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R11-N2: processor.rs:821–885 y singleton :291–305. El comando inverso reconstruye en lugar de restaurar, pierde orden y no puede restaurar documentos legacy duplicados. Usar inversa interna acotada o memento compatible con historial, conservando singleton en altas públicas. Evidencia y alcance completo: paquete Bevy-2D-R11-backlog.zip, plan.md apartado R11-B y anexos del area. Auditoria sobre revision 7ea35db (42 commits tras R10; TASK-469..489 Done verificadas 539/539 aserciones Node por el paquete).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Quitar el componente central de tres, Undo y Redo restauran y reaplican igualdad estructural exacta, orden incluido.
- [ ] #2 Eliminar entidad legacy con duplicados y deshacer conserva id, local_id, metadata, padre e hijos; no bloquear cursor por recrear datos previamente existentes.
- [ ] #3 Reconciliación legacy es reversible o explícitamente no reversible por decisión del dominio; alta duplicada pública sigue rechazada sin cambio. Rust y un smoke del inspector.
<!-- AC:END -->
