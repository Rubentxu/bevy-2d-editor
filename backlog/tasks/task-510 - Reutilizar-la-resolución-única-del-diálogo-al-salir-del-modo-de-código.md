---
id: TASK-510
title: Reutilizar la resolución única del diálogo al salir del modo de código
status: Done
assignee: []
created_date: '2026-12-26T18:06:17Z'
updated_date: '2026-12-26T18:25:57Z'
labels:
  - deuda-tecnica
  - r12-backlog
  - area:frontend
  - clase:task
  - oleada:r12-backlog
dependencies: []
priority: high
type: task
ordinal: 510000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
AppShell.tsx:750–756 y useSceneHandlers.ts:1821–1841 conservan continuación tras await y diálogo sin busy; CodeEditor ya tiene PendingIntentGate. Usar el mismo seam para salida de modo/tabs, no nuevo estado paralelo. Evidencia y alcance completo: paquete Bevy-2D-R12-backlog.zip, plan.md apartado R12-G y anexos del area. Auditoria sobre revision posterior a R11 (TASK-490..503 Done).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cancelar/Escape durante guardado impide navegación ya solicitada, aunque termine escritura; doble intento no navega dos veces.
- [x] #2 Fallo mantiene diálogo, borrador y destino; botón muestra espera y permite política explícita de cancelación.
- [x] #3 Matriz de promesas del gate existente y un viaje real de salida de modo, manteniendo 492.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre el arbol con 239111a (worker: proof 65 aserciones, Playwright focal 4 passed, regresion 492 verde). Escape durante el guardado diferido NO impedia salir: la continuacion capturada en clausura navegaba igual, y AppShell no pasaba busy. El trio handleCode* reutiliza el PendingIntentGate de TASK-492 sin segundo mecanismo; el arbol combinado con los hunks de TASK-504 compila (tsc de supervision). Cancel en vuelo de discard solo en matriz pura: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
