---
id: TASK-443
title: Arranque y apertura de menús deterministas
status: Done
assignee: []
created_date: '2026-12-25T22:02:26Z'
updated_date: '2026-12-25T22:47:44Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:frontend-shell
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: high
type: task
ordinal: 443000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
E-001: separar readiness de interacción; medir bloqueo y resolver arbitraje hover/clic sin perder teclado.
Reserva: frontend-shell
Referencias: engine-bridge.ts, AppShell.tsx, componentes de menú (localizar)
Antecedentes: TASK-5, TASK-87, TASK-107, TASK-118
Origen: feedback del curso (R7 ampliado, evidencia E-*/L9 del paquete); sin milestone nuevo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Durante boot las acciones no disponibles están señalizadas; no se pierden clics silenciosamente.
- [x] #2 Hover, clic, Escape y teclado producen transiciones coherentes sin temporizadores competidores.
- [x] #3 Medir arranque antes/después y ejecutar prueba focal; no prometer boot asíncrono sin evidencia.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre c85badb (worker: spec focal 7 passed en puerto propio con puerta de ruta determinista; regresiones menu 51+3, editor-ready 6, engine-init 3). Antes clics en boot ejecutaban handlers sin motor (Undo toast enganoso, Save cerraba sin actuar) y el arbitraje hover robaba foco con temporizador de 200ms; ahora engineReady senaliza aria-disabled+toast sin ejecutar, hover solo cambia entre menus abiertos sin temporizadores, teclado completo. Boot sincrono medido por fases (sin prometer asincrono). Residuales: atajos globales fuera del shell y EditorReadyGate muerto, declarados.
<!-- SECTION:FINAL_SUMMARY:END -->
