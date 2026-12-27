---
id: TASK-630
title: Navegar por menú, pausa y ajustes sin perder el nivel
status: To Do
assignee: []
created_date: '2026-12-27T20:18:35Z'
labels: []
dependencies:
  - TASK-626
priority: high
ordinal: 630000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
SES-02 · Usar estados de Bevy para fases estables y una pila de pantallas configurable. El HUD observa. Solo CampaignRunner decide el avance.
flujo declarativo, pantallas y foco
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-583, TASK-551
R20/flujo/flujo.json y test_flujo.py.
Fuente: Bevy-2D-R22-Rust.zip (SES-02), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Portar los seis casos R20 al producto y probar Escape, teclado y recuperación del foco.
- [ ] #2 Ajustes sobre pausa conserva el mundo congelado. HUD no intercepta el salto. Al cerrar ajustes se vuelve a pausa.
- [ ] #3 Rechazar rutas imposibles o ciclos automáticos. Una victoria repetida no avanza dos niveles.
<!-- AC:END -->
