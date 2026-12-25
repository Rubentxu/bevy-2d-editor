---
id: TASK-142
title: >-
  Import review y aprobacion: ruta Review en asset-authoring y Approve all
  funcional
status: Done
assignee: []
created_date: '2026-12-16T13:26:28Z'
updated_date: '2026-12-25T09:19:18Z'
labels:
  - ux
  - gui
  - import
  - workbench
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 142000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Defectos TASK-137 (informe S2.4/S2.6): D137-G (media) 'Review in Change Workbench' desde asset-authoring cierra el dialogo sin mostrar el Workbench (no hay dock inferior en ese modo): ruta muerta; D137-H (media) 'Approve all' del ChangeSet del importer falla con 'Invalid op JSON at index 0: missing field entity_id' — la op AddComponent editor.LevelDocument que genera el importer no es aprobable tal como se serializa; reproducido con dos destinos, el asset nunca se crea. Alcance: destino real para Review en asset-authoring (abrir Workbench en ese modo o llevar a modo escena con el pendiente visible) y correccion de la serializacion/aplicacion de la op del importer (capa que construye la op o capa que la aplica al aprobar, segun causa raiz). Verificar E2E por UI: importar .tmj -> Review muestra el pendiente -> Approve all crea el asset y aparece en el navegador.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Review in Change Workbench lleva al pendiente visible desde asset-authoring
- [x] #2 Approve all aplica el import sin error y el asset existe tras la aprobacion
- [x] #3 Specs de workbench/importer en verde
<!-- AC:END -->

## Cierre (supervisor, 2026-12-16)
- Integrado: 8515118 + 26da966.
- Verificado E2E en captura: Approve all materializa el asset (levels/map en navegador). Raiz: aprobacion parseaba ops del importer como Command de escena; ahora AssetCommand + materializacion. Residual honesto: ops World* de LDtk multi-nivel quedan explicit-partial (fuera de alcance, documentado por el worker). Specs import verde en integracion (6 passed).
