---
id: TASK-139
title: 'Command palette: encontrar entidades por nombre como hace la pestana Search'
status: Done
assignee: []
created_date: '2026-12-16T13:26:10Z'
updated_date: '2026-12-25T09:19:17Z'
labels:
  - ux
  - gui
  - search
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 139000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Defecto TASK-137 D137-D (media): buscando una entidad creada y guardada por UI, la palette devuelve 'No matching commands or results.' (07-palette-entity-result.png, 52-palette-saved-entity.png) mientras la pestana Search si la encuentra con la misma consulta (15-globalsearch-entity.png). TASK-95 AC1 afirma que la palette encuentra entidades; en el recorrido real no se cumple. Alcance: indice de resultados de la palette (entidades del proyecto/escena actual con el mismo ranking que Search), seleccion lleva a la entidad (selecciona y enfoca en jerarquia/inspector). Verificar: entidad creada por UI encontrada en palette en sucio y tras guardar; specs task95/palette en verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La palette encuentra la entidad creada por UI (sucio y guardada) y al seleccionarla la enfoca
- [x] #2 Specs de palette/task95 en verde
<!-- AC:END -->

## Cierre (supervisor, 2026-12-16)
- Integrado: 79faa2a.
- Verificado en captura por el supervisor: palette encuentra entidad creada por UI (sucio y guardada) y la enfoca; causa raiz: indice leia copia del registro no sincronizada, ahora snapshot vivo. Specs task95 4/4 + 21/21 (worker).
