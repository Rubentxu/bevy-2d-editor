---
id: TASK-192
title: 'CLI y SDK: authoring de entidades y assets'
status: Done
assignee: []
created_date: '2026-12-23T17:10:46Z'
updated_date: '2026-12-25T09:19:26Z'
labels:
  - agent-first
  - r2
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-191
priority: high
type: task
ordinal: 192000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Exponer operaciones semánticas de proyecto, escena, entidades, componentes, assets, materiales y tilemaps sin reconstruir JSON.

Anclajes: editor-scene-cli.rs; frontend/src/sdk/client.ts.

Sucesora propuesta de TASK-172 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: editor-scene-cli.rs; frontend/src/sdk/client.ts.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B06 de bevy2d-agent-first-r2.zip (proposals/B06.md, intake.json). La clave B06 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Paridad por operación con GUI, resultados y errores equivalentes; importación y edición reales; pruebas de contrato sin navegador.
- [x] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Operaciones semanticas de authoring en SceneService (authoring.rs sobre tipos de editor-model, sin reconstruir JSON desde el cliente: mutate_scene/mutate_asset bajo revision optimista) expuestas en CLI y SDK TS con paridad GUI verificada por operacion: CRUD de entidades (delete reparenta a raiz), reparent con rechazo de ciclos, get/list, add/remove componente (ausente=no-op como GUI, defaults de esquema y claves Sprite2D materializados igual que el procesador), set-field por ruta y multiple, rename de escena, schemas-list, place/remove-instance (gate single-root, id_map y Transform2D de placement), import binario real (resources + sidecar .meta.json con allowlist MIME GUI y texture_profile en reimport), create/list/open de Scene Asset, add-entity-en-asset y paint/erase-tile via el apply del modelo. Errores equivalentes (exit 3/4/5 y codigos SDK discriminados) y conflicto de revision sin overwrite. Evidencia: authoring_cli PASS 5/5 reejecutado por el supervisor con bld (scene_cli/concurrent 5+5 e inventario/pasaporte 9 del worker sin regresion), matriz regenerada sin huecos (96 capacidades), SDK node PASS 28 asserts + legacy ROUNDTRIP tras corregir asercion obsoleta v1->v2. Commit 95dca24 en main local, sin push. Excepciones declaradas en pasaporte: duplicate_entity/get_field del trait sin comando, replace_asset y overrides (contexto de sesion), edicion interna a assets y capas nuevas dentro de asset, validacion por decodificacion en import (solo navegador), MCP/WebMCP/CodeMode de las ops nuevas pendientes de B09. LIMITES: paridad de escena por reexpresion fiel sobre editor-model (el procesador GUI vive en editor-bevy y no es dependencia valida de editor-application); asset-create escribe body antes que catalogo project.json.
<!-- SECTION:FINAL_SUMMARY:END -->
