---
id: TASK-776
title: Diseñar y escuchar un efecto de recogida reproducible
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:00Z'
updated_date: '2026-12-29T13:41:08Z'
labels:
  - estudios-2d
  - audio
  - agent-first
dependencies:
  - TASK-758
references:
  - crates/editor-model/src/audio_synth.rs
  - crates/editor-application/src/extension/generator/audio_synth.rs
priority: medium
ordinal: 776000
workflow_history:
  - at: '2026-12-29T10:46:00Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Se dispone de síntesis procedural y muestras de campaña. Es preciso distinguir generación de audio, programación del evento y escucha.

Reutilizar TASK-226, TASK-569, TASK-640. Punto de entrada en crates/editor-model/src/audio_synth.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En Sonido a ventana completa escoger un preset y semilla, editar la envolvente y reproducir o detener una muestra. Vincular el resultado a una recogida de prueba.
- [ ] #2 El generador Rust y el agente producen el mismo PCM con la misma receta. Comparar canales, frecuencia, muestras y huella tras exportar WAV.
- [ ] #3 Probar una recogida, un reinicio y dispositivo ausente. Registrar tick y una sola emisión. Sin salida física no afirmar escucha.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T13:41:08Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 3; worktree aislado /var/tmp/mcode-776; no duplicar.

---
<!-- COMMENTS:END -->
