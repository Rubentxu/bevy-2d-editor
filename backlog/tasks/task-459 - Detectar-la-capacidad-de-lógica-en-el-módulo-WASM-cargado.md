---
id: TASK-459
title: Detectar la capacidad de lógica en el módulo WASM cargado
status: Done
assignee: []
created_date: '2026-12-26T00:59:26Z'
updated_date: '2026-12-26T01:07:25Z'
labels:
  - deuda-tecnica
  - consolidacion-r8
  - area:frontend
  - clase:task
  - oleada:consolidacion-r8
dependencies: []
priority: high
type: task
ordinal: 459000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R8-A · TASK-442, TASK-429. engine-bridge.ts:1120 y EditorGateway.ts:997. El envoltorio oculta la ausencia del export.
Origen: revision R8 (auditoria sobre 6ae2700, sondas en el paquete); hallazgos reproducidos por el auditor, no por ejecucion propia al integrar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Con módulo incompleto hay un aviso por episodio y se recupera al reconectar
- [x] #2 Con código explícito distinto de ausencia se conserva el rechazo aunque coincida el texto legado
- [x] #3 Playwright sobre el artefacto real cruza lógica presente o ausente con despacho aceptado o rechazado, y comprueba la escena en los cuatro casos
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: proofs PASS (136+43+148) y tsc 0 sobre 83007be (worker: matriz 4 casos en Playwright con artefacto real, aviso unico por episodio y recuperacion por reload). La deteccion de capacidad mira los 11 exports interiores al conectar; sin export el binding no se registra y fluye export_not_available; codigo explicito manda sobre texto legado en ambas direcciones. Build de produccion y spec TASK-442 completa NOT_RUN declarados.
<!-- SECTION:FINAL_SUMMARY:END -->
