---
id: TASK-760
title: Editar IK y pesos con el ámbito del rig siempre visible
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:55Z'
updated_date: '2026-12-29T19:31:45Z'
labels:
  - estudios-2d
  - rig
  - agent-first
dependencies:
  - TASK-758
references:
  - frontend/src/components/RigStudioPanel.tsx
  - crates/editor-bevy/src/wasm_rig_studio.rs
priority: high
ordinal: 760000
workflow_history:
  - at: '2026-12-29T10:45:56Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Una pose local puede confundirse con la definición compartida al trabajar con dos instancias.

Reutilizar TASK-211, TASK-213, TASK-234, TASK-235. Punto de entrada en frontend/src/components/RigStudioPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cambiar entre dos instancias muestra su identificador, el efector, la piel activa y las influencias del vértice seleccionado. Distinguir los controles de definición y los locales.
- [ ] #2 Contrastar rig.set_ik_target, rig.set_vertex_weight y rig.set_active_skin con rig.get. Un peso inválido conserva el estado.
- [ ] #3 Aplicar rig.set_instance_bone_rotation en A deja B intacta. Guardar y abrir preserva la separación y el deshacer revierte solo la edición esperada.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T19:31:45Z

---

Reserva mcode-goal: worktree /var/tmp/mcode-760 rama mcode/task-760 desde 412c020; worker paralelo TASK-759 con ficheros disjuntos (RigStudioPanel.tsx, wasm_rig_studio.rs reservados aqui). No duplicar.

---
<!-- COMMENTS:END -->
