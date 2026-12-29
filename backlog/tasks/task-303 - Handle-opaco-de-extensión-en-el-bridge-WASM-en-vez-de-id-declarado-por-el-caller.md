---
id: TASK-303
title: >-
  Handle opaco de extensión en el bridge WASM en vez de id declarado por el
  caller
status: Done
assignee: []
created_date: '2026-12-24T15:47:07Z'
updated_date: '2026-12-25T09:19:38Z'
labels:
  - audit-2026-12
  - security
  - area:security
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-security-perf.md
priority: low
type: task
ordinal: 303000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Baja: el bridge WASM no autentica al caller (crates/editor-wasm/src/lib.rs:1189, :1142, :240): el JS de la página declara extension_id/origin/actor y puede impersonar otra extensión registrada; lo contiene hoy la aprobación humana y los checks al aprobar (:702). Sustituir el id declarado por un handle opaco ligado al registro en el momento de la aprobación.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El caller no puede declarar la identidad de otra extensión: las operaciones usan el handle ligado al registro
- [x] #2 Los checks Plugin/Importer en aprobación WASM siguen en verde (focal editor-wasm)
<!-- AC:END -->
