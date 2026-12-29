---
id: TASK-316
title: Crear el paquete npm del SDK TypeScript (frontend/src/sdk publicable)
status: Done
assignee: []
created_date: '2026-12-24T15:49:32Z'
updated_date: '2026-12-25T09:19:40Z'
labels:
  - distribution
  - registry
  - area:tooling
  - clase:feature
  - oleada:legacy
  - sin-hito
dependencies: []
references:
  - docs/distribution-plan.md
priority: low
type: feature
ordinal: 316000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
§5 del plan: frontend/src/sdk no es un paquete publicable (sin package.json propio, sin exports/bin; frontend/package.json es private:true, nombre bevy-2d-editor-spike, 0.0.0). Crear el paquete real (nombre a decidir por el operador, p. ej. @bevy2d/editor-sdk): build tsc a dist/ con exports/types, files mínimo, y nota de que los transportes Node spawnean los binarios nativos de la cartera de Releases. Sondeo npm previo: ningún paquete remoto bajo los nombres actuales.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El paquete SDK se construye a dist/ con exports/types y se instala en un proyecto limpio de prueba (npm pack + install local)
- [x] #2 La publicación en npm queda hecha o bloqueada con causa exacta (cuenta/token del operador), nunca simulada con un ZIP
<!-- AC:END -->
