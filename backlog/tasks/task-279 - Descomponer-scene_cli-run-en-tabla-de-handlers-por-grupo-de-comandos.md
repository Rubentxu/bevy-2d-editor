---
id: TASK-279
title: Descomponer scene_cli::run en tabla de handlers por grupo de comandos
status: Done
assignee: []
created_date: '2026-12-24T15:43:16Z'
updated_date: '2026-12-25T09:19:34Z'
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
priority: medium
type: task
ordinal: 279000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Media 5: scene_cli::run (editor-application/src/scene_cli.rs:2261) es una función de 2195 líneas y CliError tiene ~15 conversiones From dispersas (:1644-1760, exit_code :1771). Añadir un comando es shotgun surgery en tres sitios (connascence de algoritmo/ejecución). Sustituir por tabla de handlers por grupo de comandos y mapa código→exit único para CliError, conservando salida byte-idéntica por comando.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 scene_cli::run desaparece como función monolítica; cada grupo de comandos tiene su handler despachado por tabla
- [x] #2 La salida de los comandos existentes es byte-idéntica (tests de scene_cli en verde) y CliError mapea a exit codes desde un único sitio
<!-- AC:END -->
