---
id: TASK-443
title: Arranque y apertura de menús deterministas
status: In Progress
assignee: []
created_date: '2026-12-25T22:02:26Z'
updated_date: '2026-12-25T22:27:14Z'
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
- [ ] #1 Durante boot las acciones no disponibles están señalizadas; no se pierden clics silenciosamente.
- [ ] #2 Hover, clic, Escape y teclado producen transiciones coherentes sin temporizadores competidores.
- [ ] #3 Medir arranque antes/después y ejecutar prueba focal; no prometer boot asíncrono sin evidencia.
<!-- AC:END -->
