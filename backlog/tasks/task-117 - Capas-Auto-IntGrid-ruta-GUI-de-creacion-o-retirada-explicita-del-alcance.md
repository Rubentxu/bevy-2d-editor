---
id: TASK-117
title: 'Capas Auto/IntGrid: ruta GUI de creacion o retirada explicita del alcance'
status: In Progress
assignee: []
created_date: '2026-12-14T22:21:22Z'
labels:
  - ux
  - gui
dependencies:
  - TASK-99
priority: medium
ordinal: 117000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
TASK-98 lista y renderiza capas Auto/IntGrid (probadas en Rust) pero sin E2E ni ruta GUI: TASK-96 no creo camino para crearlas desde la interfaz. Hoy son capacidad interna sin recorrido de usuario.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 O se crean capas auto e int-grid por GUI con gate E2E en verde (crear, ver en Layers, persistir)
- [ ] #2 O se retiran de lo expuesto por UI y de toda afirmacion de cobertura, con nota en la matriz
- [ ] #3 Ninguna afirmacion del veredicto incluye Auto/IntGrid sin la evidencia anterior
<!-- AC:END -->


## Estado (2026-12-15)

Worker asignado en worktree aislado (fase 1: diagnostico + implementacion sin E2E mientras corre la corrida de gate en esta maquina; las focales E2E van tras senal del supervisor). TASK-116 ya integrada en local, sin solape de ficheros abierto.
