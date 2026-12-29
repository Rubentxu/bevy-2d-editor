---
id: TASK-765
title: Pasar un fotograma de Sprite a Atlas conservando su procedencia
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:57Z'
updated_date: '2026-12-29T13:30:20Z'
labels:
  - estudios-2d
  - atlas
  - agent-first
dependencies:
  - TASK-763
  - TASK-764
references:
  - frontend/src/components/SpriteStudioPanel.tsx
  - frontend/src/components/AtlasStudioPanel.tsx
  - crates/editor-application/src/scene_cli/atlas_sprite.rs
priority: high
ordinal: 765000
workflow_history:
  - at: '2026-12-29T10:45:57Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hoy se vuelven a introducir dimensiones a mano. Una fuente debe conservar el vínculo con sus píxeles y revisión.

Reutilizar TASK-221, TASK-222, TASK-385. Punto de entrada en frontend/src/components/SpriteStudioPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde un sprite con dos fotogramas enviar el segundo al atlas y volver al fotograma original. Un cambio posterior identifica la fuente desactualizada.
- [ ] #2 Repetir la selección por referencia y revisión en Rust y lote nativo. Comparar dimensiones y bytes decodificados del recorte resultante con el cuadro elegido.
- [ ] #3 Reintentar no duplica fuentes. Rechazar origen retirado o salida fuera del proyecto sin sobrescribir el último resultado válido. En web distinguir plan y escritura delegada.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T13:30:20Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 3; worktree aislado /var/tmp/mcode-765; no duplicar.

---
<!-- COMMENTS:END -->
