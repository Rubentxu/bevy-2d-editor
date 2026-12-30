---
id: TASK-790
title: Atribuir el coste de un cambio de estudio y detectar trabajo residual
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:05Z'
updated_date: '2026-12-30T19:28:25Z'
labels:
  - estudios-2d
  - rendimiento
  - agent-first
dependencies:
  - TASK-761
references:
  - frontend/src/components/RuntimePreviewInspector.tsx
  - frontend/src/components/ConsoleTab.tsx
priority: medium
ordinal: 790000
workflow_history:
  - at: '2026-12-29T10:46:05Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Las vistas ocultas pueden mantener listeners, muestreos, renderizado y consultas al puente.

Reutilizar TASK-161, TASK-736, TASK-756. Punto de entrada en frontend/src/components/RuntimePreviewInspector.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En Diagnóstico mostrar solo métricas observables con unidad, intervalo y origen. Separar carga inicial de cambio en caliente.
- [ ] #2 Medir sobre el mismo equipo y escena en dos revisiones el p50 y p95 de apertura, llamadas al puente, tamaño de respuesta y fotogramas lentos durante 30 alternancias. Adjuntar datos legibles por agente.
- [ ] #3 Tras cerrar no quedan suscripciones o muestreos del estudio. Una regresión reproducible se atribuye a una fase antes de aceptar. No afirmar tiempo GPU sin medición.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T07:16:45Z

---

Implementada en mcode/task-790 (7 commits sobre f8c3866, sin push): studio-cost.ts (percentiles p50/p95, fotogramas lentos >50ms, atribucion por fase open/bridge/bytes/slowFrames, ledger de trabajo residual, split inicial/hot), contador typed-lane en bridge-call.ts, pausa de muestreo oculta (display:none) en RuntimePreviewInspector + useLogicActivation.enabled, fix race async hot-reload, tabla Diagnostico (unidad/intervalo/origen, GPU no medida). Medicion real 30 alternancias en dos revisiones: docs/testing/task790-studio-cost.json (base f8c3866 externa hot p50 475/p95 747 ms metodo espejo; candidato 1d15e3c externa hot p50 557/p95 845 ms bajo carga 18-21, in-app hot p50 7.4/p95 8.6 ms n=29, inicial 7.0 ms n=1, bridge/open p50 3 p95 3 n=30, bytes p50 168, lentos 55/64, residual 0; lane puente base NOT_MEASURED por inexistencia del contador). Verificacion: node proof studio-cost 48 aserciones (quick 36, 6.689s), tsc 0, spec focal task790 1 passed, runtime-preview-v2 9 passed, inventory.test 126/126, budget PASS. Sin gates PipelineK ni bateria workspace (fuera de alcance aqui); tarea no cerrada.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD b0a582d7e9ab tree 93d30ec9e4a3; closed via scripts/backlog-close.mjs 2026-12-30. Integrada en origin/main sobre 68821d3: rebased 9 commits + recount medido inventory() (308/308, union full 217, quick 37) + fix prettier; focal re-ejecutada en arbol rebasado: studio-cost proof 48 aserciones, tsc 0, spec task790 1 passed, runtime-preview-v2 9 passed; gates bld quick SUCCESS y contracts SUCCESS con recibos validos HEAD b0a582d7e9ab tree 93d30ec9e4a3 (contracts re-mint tras retirar sello .contracts-start caducado de corrida fallida sin corrida activa); lane opensandbox-provider-tests NOT_RUN 0/16 sin TASK189_TEST_OPENSANDBOX_URL, nunca PASS.
<!-- SECTION:FINAL_SUMMARY:END -->
