---
id: TASK-808
title: Abrir la procedencia de una pieza reutilizable desde el resultado
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:09Z'
updated_date: '2026-12-31T06:18:08Z'
labels:
  - estudios-2d
  - procedural
  - agent-first
dependencies:
  - TASK-785
references:
  - frontend/src/components/GalleryPanel.tsx
  - frontend/src/components/ChangeWorkbenchPanel.tsx
  - crates/editor-application/src/extension/generator/character_blueprint.rs
priority: medium
ordinal: 808000
workflow_history:
  - at: '2026-12-29T10:46:10Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La misma instancia puede provenir de una receta o de un recurso editado. El usuario y el agente necesitan reconocer qué se puede regenerar y qué se personalizó.

Reutilizar TASK-215, TASK-219, TASK-228, TASK-232, TASK-239, TASK-597. Punto de entrada en frontend/src/components/GalleryPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde una instancia obtener referencia al prefab o asset, blueprint o receta cuando existan, generador y kit con versión. Abrir la fuente sin reemplazar overrides.
- [ ] #2 Contrastar la consulta de procedencia con el recibo del agente y el artefacto materializado. Resolver conflictos por identidad y versión, sin crear un segundo registro ni exigir todos los niveles LEGO.
- [ ] #3 Si falta una dependencia, señalarla por identidad. Una edición manual no se atribuye al generador y cambiar de vista no regenera ni escribe.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-31T06:18:08Z

---

Claim mcode-goal on mcode/task-808 (worktree /var/tmp/mcode-808) for TASK-808 AC1-3. Reusing TASK-215/219/228/232/239/597; entry GalleryPanel.tsx. No push.

---
<!-- COMMENTS:END -->
