---
id: TASK-286
title: >-
  Higiene: borrar wasm.rs huérfano y extraer fases de funciones largas
  residuales
status: Done
assignee: []
created_date: '2026-12-24T15:44:14Z'
updated_date: '2026-12-25T09:19:35Z'
labels:
  - audit-2026-12
  - architecture
  - area:architecture
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-architecture.md
priority: low
type: task
ordinal: 286000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Baja 18: editor-application/src/wasm.rs re-exporta editor_wasm::* sin estar declarado en lib.rs (módulo muerto que sugiere un ciclo app→wasm→app). Funciones largas residuales: run de CodeMode de 552 líneas (bin/editor-code-mode.rs:1777) y validate_plan/discover de >200 líneas (editor-application/src/discovery.rs:784,408). Borrar wasm.rs y extraer fases con nombre propio en CodeMode/discovery, sin cambio de comportamiento.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 wasm.rs ya no existe y ningún fichero lo referencia; la compilación focal pasa
- [x] #2 CodeMode run y discovery quedan descompuestos en fases nombradas con los tests focales en verde
<!-- AC:END -->
