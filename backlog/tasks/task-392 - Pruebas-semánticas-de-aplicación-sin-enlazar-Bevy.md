---
id: TASK-392
title: Pruebas semánticas de aplicación sin enlazar Bevy
status: Done
assignee: []
created_date: '2026-12-25T11:00:17Z'
updated_date: '2026-12-25T11:35:45Z'
labels:
  - deuda-tecnica
  - consolidacion-r4
  - area:testing
  - clase:task
  - oleada:consolidacion-tecnica
dependencies: []
priority: medium
type: task
ordinal: 392000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Dependencia transitiva application→gameplay-runtime→Bevy y dev-dependencies pesadas. Separar ejecución de interpretación usando puertos existentes; no duplicar simulación.
Ámbito: crates/editor-application/Cargo.toml; crates/gameplay-runtime/Cargo.toml; playtest.rs
Referencias: TASK-283, TASK-334, TASK-369
Verificación: cargo tree, cohorte pura y replay diferencial
Sucesora residual de TASK-283, TASK-334, TASK-369 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Medir grafo y coste antes/después; al menos una cohorte semántica compila sin Bevy.
- [x] #2 Replay navegador/nativo y runtime real conservan paridad; si no es viable sin duplicar motor, registrar decisión y alternativa medida.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: cohorte editor-semantic-cohort 7/7 y budget PASS sobre bfc2866. Grafo puro editor-application 546->118 sin bevy; feature bevy2d por defecto en gameplay-runtime (mismo codigo, sin segundo simulador); cohorte en crate propio porque Cargo rechaza dev-deps opcionales (decision medida). Condicion: ejecucion E2E en navegador no corrida (solo compilacion wasm32) -> sucesora.
<!-- SECTION:FINAL_SUMMARY:END -->
