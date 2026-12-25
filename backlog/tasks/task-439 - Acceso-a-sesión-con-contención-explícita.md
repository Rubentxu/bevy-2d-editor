---
id: TASK-439
title: Acceso a sesión con contención explícita
status: Done
assignee: []
created_date: '2026-12-25T21:08:41Z'
updated_date: '2026-12-25T22:18:15Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:session
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: high
type: task
ordinal: 439000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Caracterizar spin de 10000 intentos y bloqueo de lectura; eliminar espera inútil sin cambiar garantías.
Reserva: session
Referencias: crates/editor-model/src/ports.rs
Antecedentes: TASK-282, TASK-401
Verificado al integrar: spin de 10000 intentos en ports.rs.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Distinguir ausencia, contención y fallo
- [x] #2 Pruebas focales de reentrada y concurrencia sin bloqueo indefinido
- [x] #3 Medir coste y preservar contratos de adaptadores
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: ports:: 9/9 sobre 7c2ee55 (worker: contract 422 7/7, check editor-bevy OK). Antes mutante giraba 10000 try_lock y lectora bloqueaba/deadlockeaba en reentrada, todo como None indistinguible; ahora SessionAccess{R} con Present/Absent/Contended/Poisoned de un solo try_lock, formas legacy conservadas via into_option. Coste con contencion mutante ~500us-><1us medido por sonda; sin contencion sin cambio. Unico cambio de vivacidad documentado. Runtime bevy completo y wasm NOT_RUN declarados.
<!-- SECTION:FINAL_SUMMARY:END -->
