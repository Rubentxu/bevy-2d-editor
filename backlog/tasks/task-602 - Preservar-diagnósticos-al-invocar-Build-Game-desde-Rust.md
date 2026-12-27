---
id: TASK-602
title: Preservar diagnósticos al invocar Build Game desde Rust
status: To Do
assignee: []
created_date: '2026-12-27T20:14:11Z'
labels: []
dependencies: []
priority: high
ordinal: 602000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-05 · Un agente necesita saber si debe recalcular el plan o si ya hay una sesión real.
editor-application/src/doctor, casos de uso públicos
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-587
Portar los casos negativos de GameSdk a Rust como pruebas del servicio y la CLI. No ampliar el paquete npm.
Fuente: Bevy-2D-R22-Rust.zip (L17-05), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Los campos de revisión reflejan A/B desde identity y conservan el formato anterior.
- [ ] #2 Una respuesta vacía, operación cruzada o sesión sin identificador produce un error tipado.
- [ ] #3 Las ocho operaciones reales o sus contratos mantienen el formato. Un plan bloqueado con salida 1 conserva sus diagnósticos.
<!-- AC:END -->
