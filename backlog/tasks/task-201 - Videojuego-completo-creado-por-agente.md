---
id: TASK-201
title: Videojuego completo creado por agente
status: Done
assignee: []
created_date: '2026-12-23T17:12:05Z'
updated_date: '2026-12-25T09:19:26Z'
labels:
  - agent-first
  - r2
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-195
  - TASK-196
  - TASK-197
  - TASK-198
  - TASK-200
priority: high
type: task
ordinal: 201000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Desde proyecto vacío crear Forest Adventure de tres niveles con SDK/DSL en OpenSandbox, usando solo interfaces públicas; guardar, corregir, exportar y abrir en GUI.

Anclajes: examples/demo-plataformas; scripts/agent-journey-mcp.py.

Sucesora propuesta de TASK-185 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: examples/demo-plataformas; scripts/agent-journey-mcp.py.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B15 de bevy2d-agent-first-r2.zip (proposals/B15.md, intake.json). La clave B15 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Juego real con movimiento, salto, colisiones, enemigos, animación, coleccionables, cámara, HUD, victoria/derrota/reinicio; partida completa y caminos negativos automatizados; assets y código del juego reproducibles; no editar core durante UAT ni sustituir comportamiento por fixtures.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
