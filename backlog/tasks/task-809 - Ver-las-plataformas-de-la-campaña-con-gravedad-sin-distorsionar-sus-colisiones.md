---
id: TASK-809
title: Ver las plataformas de la campaña con gravedad sin distorsionar sus colisiones
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T11:07:19Z'
updated_date: '2026-12-29T11:59:50Z'
labels:
  - estudios-2d
  - agent-first
  - validación
dependencies: []
references:
  - examples/lumi/campana/gravedad/generar.py
  - examples/lumi/campana/gravedad/project/scenes/nivel-1.scene.json
  - crates/editor-bevy/src/actor_reading.rs
  - crates/editor-bevy/src/preview_runtime.rs
priority: high
ordinal: 809000
workflow_history:
  - at: '2026-12-29T11:07:19Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Al abrir nivel-1 de gravedad en la distribución 0.110.13 el suelo ocupa el visor completo aun tras Fit. Ground usa escala 800 × 40, mientras el quad de referencia mide 100. Confirmar la causa en el generador y el destino antes de corregir. Complementa TASK-590 y TASK-792. El problema se reprodujo al hidratar los ficheros en memoria.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Reproducir con el almacén real en una copia limpia. Tras encuadrar, jugador, suelo y plataformas son distinguibles. Registrar límites visuales y físicos para cada tipo de actor.
- [ ] #2 Contrastar a través de lectura Rust y agente unidades, pivote y escala entre edición, Play y Player. Conservar trayectoria y ticks de contacto de la cinta de control. Evitar escalar dos veces.
- [ ] #3 Ejecutar los ocho niveles y un sprite heredado de escala 1. Comparar área visible, contactos y huellas antes y después. Si se cambia la serialización, probar migración reversible y documentar la restauración.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T11:59:49Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 1 de ejecucion del backlog importado; worktree aislado /var/tmp/mcode-809; no duplicar.

---
<!-- COMMENTS:END -->
