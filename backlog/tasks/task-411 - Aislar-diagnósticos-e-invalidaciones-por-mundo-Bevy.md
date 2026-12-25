---
id: TASK-411
title: Aislar diagnósticos e invalidaciones por mundo Bevy
status: Done
assignee: []
created_date: '2026-12-25T14:53:15Z'
updated_date: '2026-12-25T15:46:57Z'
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
- [x] #1 Dos mundos en mismo hilo no mezclan diagnósticos ni invalidaciones.
- [x] #2 Hot reload, limpieza y preview conservan comportamiento.
- [x] #3 Puente WASM consulta instancia correcta; no segundo registro global.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: test dos mundos mismo hilo ok sobre 6c11f88; sin estaticos de diagnostico residuales (solo comentario historico). Propietario: recurso ECS SpriteDiagnostics por mundo junto a SpriteImageCache; WASM lee snapshot publicado por el mundo dueno en la sesion (sin segundo registro global); animation thread-local intacto fuera de alcance. Smoke GUI con wasm reconstruido NOT_RUN declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
