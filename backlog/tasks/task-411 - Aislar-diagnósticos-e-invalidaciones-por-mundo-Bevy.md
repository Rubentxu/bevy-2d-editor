---
id: TASK-411
title: Aislar diagnósticos e invalidaciones por mundo Bevy
status: In Progress
assignee: []
created_date: '2026-12-25T14:53:15Z'
updated_date: '2026-12-25T15:34:21Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:preview
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: high
type: task
ordinal: 411000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Migrar estado thread-local de diagnósticos de imágenes e invalidaciones a recursos ECS con propietario explícito.
Reserva: PREVIEW
Referencias: crates/editor-bevy/src/preview_runtime.rs
Antecedentes: TASK-278, TASK-339, TASK-382
Verificación: Test headless dos mundos y smoke GUI focal
Sucesora residual de TASK-278, TASK-339, TASK-382 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Dos mundos en mismo hilo no mezclan diagnósticos ni invalidaciones.
- [ ] #2 Hot reload, limpieza y preview conservan comportamiento.
- [ ] #3 Puente WASM consulta instancia correcta; no segundo registro global.
<!-- AC:END -->
