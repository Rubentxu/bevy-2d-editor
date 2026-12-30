---
id: TASK-789
title: Localizar la primera divergencia entre Play y el Player exportado
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:05Z'
updated_date: '2026-12-30T06:33:34Z'
labels:
  - estudios-2d
  - depuración
  - agent-first
dependencies:
  - TASK-788
references:
  - crates/editor-bevy/tests/replay_preview_differential.rs
  - crates/editor-bevy/tests/task559_lumi_cross.rs
  - frontend/src/components/RuntimePreviewInspector.tsx
priority: high
ordinal: 789000
workflow_history:
  - at: '2026-12-29T10:46:05Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Una comparación entre dos perfiles de prueba no cubre el ejecutable distribuido. Se necesita el mismo escenario bajo reloj controlado.

Reutilizar TASK-231, TASK-578, TASK-611, TASK-752. Punto de entrada en crates/editor-bevy/tests/replay_preview_differential.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito. Usar el reloj y paso de la cinta original, distinguir eventos de mensajes y observar el resultado de FixedUpdate sin duplicar sistemas de juego.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En Depuración sincronizar cinta, tick y estado. Una divergencia inyectada en la gravedad identifica el primer tick, actor, campo, valor esperado y observado.
- [ ] #2 En el mismo proyecto y semilla ejecutar Play, headless y binario exportado con entrada por tick y paso fijo declarado. Comparar posición, velocidad, colisión, gravedad, cámara, animación, eventos, estados, transiciones, recursos y orden observable de sistemas.
- [ ] #3 Igualdad exacta de eventos, conteos y estado discreto. Justificar por campo tolerancias float con precisión y unidades antes de la corrida. Un ejecutable ausente queda NOT_RUN.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
author: mcode-goal
created: 2026-12-30T06:33:34Z

---

Reserved by mcode-goal on branch mcode/task-789 (worktree /var/tmp/mcode-789) at f8c3866; building on TASK-788 tick-inspection/replay without duplicating systems.

---
<!-- COMMENTS:END -->
