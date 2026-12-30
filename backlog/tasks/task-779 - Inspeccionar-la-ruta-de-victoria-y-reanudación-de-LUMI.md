---
id: TASK-779
title: Inspeccionar la ruta de victoria y reanudación de LUMI
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:01Z'
updated_date: '2026-12-30T05:26:15Z'
labels:
  - estudios-2d
  - juego
  - agent-first
dependencies:
  - TASK-770
references:
  - crates/gameplay-runtime/src/campaign.rs
  - examples/lumi/campana/campana.json
priority: medium
ordinal: 779000
workflow_history:
  - at: '2026-12-29T10:46:02Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La campaña jugable y el mapa espacial resuelven relaciones distintas.

Reutilizar TASK-583, TASK-598, TASK-632, TASK-735. Punto de entrada en crates/gameplay-runtime/src/campaign.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde el nivel seleccionado en Mundo inspeccionar la condición de victoria y el destino efectivo de campaña. Identificar cuándo difieren el enlace espacial y la transición jugable.
- [ ] #2 Comparar en los ocho niveles el destino resuelto en Rust y el progreso leído por un agente, incluyendo reinicio del proceso y victoria final.
- [ ] #3 La derrota no desbloquea el siguiente nivel. Una referencia inválida lleva al origen del error sin borrar progreso. Separar el runner externo de la transición interna.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T05:26:15Z

---

Reserved by implementador for TASK-779 in isolated worktree /var/tmp/mcode-779 (branch mcode/task-779). Scope: Rust campaign victory routing + agent-read progress contrast over examples/lumi 8 levels; no push/close here.

---
<!-- COMMENTS:END -->
