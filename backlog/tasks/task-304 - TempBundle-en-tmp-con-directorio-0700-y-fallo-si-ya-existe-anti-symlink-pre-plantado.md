---
id: TASK-304
title: >-
  TempBundle en /tmp con directorio 0700 y fallo si ya existe (anti symlink
  pre-plantado)
status: Done
assignee: []
created_date: '2026-12-24T15:47:15Z'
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
ordinal: 304000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Baja: TempBundle en /tmp compartido con nombre predecible (pid+contador+nanos) y create_dir_all sin O_EXCL (crates/editor-application/src/extension/generator/sandbox.rs:298): un symlink pre-plantado redirige la escritura del bundle. Crear el directorio con modo 0700 y fallar si ya existe (create_dir en vez de create_dir_all).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Un TempBundle pre-plantado (directorio o symlink) hace fallar la preparación en vez de redirigir la escritura
- [x] #2 El camino feliz de sandbox/code-mode focal sigue en verde
<!-- AC:END -->
