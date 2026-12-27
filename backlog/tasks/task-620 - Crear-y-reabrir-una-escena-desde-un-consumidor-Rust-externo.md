---
id: TASK-620
title: Crear y reabrir una escena desde un consumidor Rust externo
status: To Do
assignee: []
created_date: '2026-12-27T20:16:49Z'
labels: []
dependencies: []
priority: high
ordinal: 620000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
RS-01 · Usar tipos y servicios públicos. Extraer una operación compartida con GUI solo donde haya duplicación real.
editor-model y editor-application
Una entrega aislada y verificación independiente antes de retirar el consumidor anterior.
Antecedentes TASK-192, TASK-392, TASK-506
R22 · consumidores.md y sustitucion.csv. Comparar resultados con la versión congelada.
Fuente: Bevy-2D-R22-Rust.zip (RS-01), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Crear, editar, guardar y reabrir sin Node, sin proceso hijo y sin render.
- [ ] #2 Un cambio con revisión antigua no escribe nada. El mismo caso por GUI conserva semántica y deshacer.
- [ ] #3 Comparar las 75 entradas y clasificar cada una como cubierta, por verificar o retirada con razón.
<!-- AC:END -->
