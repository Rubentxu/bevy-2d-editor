---
id: TASK-73
title: Seccion LogicBinding visible y editable en entidades directas
status: Done
assignee: []
created_date: '2026-12-13T08:40:01Z'
updated_date: '2026-12-25T09:19:12Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 73000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX: no hay seccion Logic Bindings en entidades directas (solo instancias); TASK-60 hizo que spawn_entity de autoria parseara editor.LogicBinding, pero la superficie de inspector no la expone para entidades directas, asi que el circuito marcador->logica no se puede montar por GUI en el caso principal. Relacionado: TASK-67 (editor de field_values).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Una entidad directa con Sprite2D puede ver y editar su LogicBinding desde el inspector (crear/asignar grafo si el backend lo permite por esa via)
- [x] #2 El binding creado por GUI se evalua en preview igual que el de instancias (sensor/actuador disparan)
- [x] #3 Si la UI decide no soportarlo en directas, el inspector lo explica en texto en lugar de ocultar la seccion en silencio
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-13, TASK-73)**: el canal de instancias (registro de sesion bind_logic_graph_to_instance) no llega a preview, asi que reutilizarlo dejaria una seccion decorativa. La seccion directa escribe el componente de escena editor.LogicBinding {asset_id, version} por los comandos existentes (AddComponent con valores, SetComponentField, RemoveComponent), el mismo que spawn_entity parsea desde TASK-60 y que persiste. LogicBindingSection gana modo instance|direct sin duplicar superficie; sin Sprite2D hay nota en texto.
- **Evidencia**: spec task73 verde por UI (binding directo creado por GUI persiste; Play cruza el marcador step y el actuador cambia walk->idle, tambien tras guardar/recargar); regresion TASK-67 verde; tsc/eslint/prettier limpios. CI 13/13 en PR #269 (primer intento rojo por identidad del committer tras rebase, corregido con amend --reset-author).
- **Residuales**: publicar el cuerpo del grafo en el registro del evaluador sigue exigiendo register_logic_graph_wasm (residual de TASK-67, igual en instancias y directas: dispatch_logic_command no sincroniza el registro ni persiste el cuerpo en OPFS); la tarjeta generica del componente sigue visible como superficie preexistente.
- **Merge**: PR #269 squash (`ddd31bc`) en `origin/main`.
