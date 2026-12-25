---
id: TASK-346
title: 'Capa de guía sincronizada con el código: docs rancias, tablero y manifiesto'
status: Done
assignee: []
created_date: '2026-12-24T19:31:34Z'
updated_date: '2026-12-25T09:22:10Z'
labels:
  - audit-2026-12-r2
  - docs
  - area:docs
  - clase:docs
  - oleada:audit-r2
milestone: m-12
dependencies: []
references:
  - USER_GUIDE.md
priority: low
type: docs
ordinal: 346000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Un recién llegado tropieza con guías que mienten: 69 referencias al crate inexistente editor-core en código de producción (editor-application/src/lib.rs:104, session.rs:126 y 519, ai-proxy/src/openai/function_calling.rs:9 y 29); USER_GUIDE.md:266 manda a cd crates/editor-core; los comentarios de full.pipeline.kts:1 y contracts.pipeline.kts:12 prometen una CI remota que no existe (no hay .github/workflows); AGENTS.md (raíz, sin trackear) afirma al menos 5 cosas falsas (CERTIFICATIONS.md, UAT-MATRIX.md, recetas e2e-run y gradlew inexistentes); permissions.yaml no lo lee ningún código; crates/editor-bevy/Cargo.toml:13 conserva wasm-opt = false. En el tablero: 276 de 323 tareas no tienen hito (los 11 hitos solo cubren TASK-1 a 47), type solo está puesto en 1 tarea y las etiquetas mezclan oleada (agent-first, r2), dimensión (ux, tests) y clase (delivery:core). En Cargo.toml, version dentro de [workspace] es una clave ignorada: cargo avisa «unused manifest key: workspace.version» en cada invocación.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 #1 Cero referencias a editor-core y a la CI remota inexistente en código, justfile y guías; permissions.yaml y wasm-opt = false eliminados o con consumidor
- [x] #2 #2 AGENTS.md trackeado y con cada afirmación comprobada, o retirado
- [ ] #3 #3 Toda tarea del tablero tiene hito (o «sin hito» deliberado), type y etiquetas de tres ejes: área, clase de trabajo y oleada
- [x] #4 #4 Los crates heredan la versión de [workspace.package] y cargo no emite «unused manifest key»
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
TASK-346 (implementacion delegada): AC1 grep editor-core/editor_core en crates+justfile+USER_GUIDE+README+CONTRIBUTING+pipelines = 0 tras el arreglo (122 reemplazos en 33 ficheros .rs; prefijo de log [editor-core] -> [editor-bevy]; ruta command.rs de ai-proxy -> crates/editor-model/src/command.rs, enum Command verificado alli); cabeceras de pipelines sin promesas de ci.yml/policy-guard remotos (quedan negaciones verdaderas, como en README); permissions.yaml eliminado (sin consumidor en codigo/tools/pipelines); bloques wasm-opt=false eliminados de editor-application/editor-bevy (inertes: el cdylib es editor-wasm, cuyo bloque wasm-opt -Oz se conserva y lee tools/wasm-build). AC2 AGENTS.md se trackea en este cambio corrigiendo solo afirmaciones falsas (CERTIFICATIONS/UAT-MATRIX inexistentes en este repo, CURRENT/STATE/JOURNAL inexistentes, CI remota -> PipelineK local, ejemplos gradlew/e2e-run -> just test); instrucciones del usuario intactas salvo esas correcciones declaradas. AC4 [workspace.package] version=0.110.13 y 9 crates con version.workspace=true; cargo check sin unused manifest key (baseline: warning workspace.version). AC3 taxonomia aplicada solo via CLI oficial (backlog task edit en 49 grupos): ejes area:{frontend,rust,testing,docs,tooling,architecture,security}, clase:{bug,feature,enhancement,task,docs,spike} espejo del type, oleada:{roadmap-v1,legacy,agent-first,creative-composition,audit-2026-12,audit-r2,consolidation,ux-mision,post-audit}; hito conservado donde existia, TASK-388 -> m-12 (unica abierta sin hito), resto Done con etiqueta deliberada sin-hito; type por reglas deterministicas titulo/etiquetas (defecto task). Pendientes fuera del bulk: TASK-203,264,293,295,297,305,309,315,317,323 (sucias en el arbol, otra sesion) y TASK-348 (sin trackear, otra sesion; ya tiene m-12 y type, sin etiquetas de ejes). Conteo: antes 387 tareas/67 con hito/21 con type/117 sin etiquetas; despues 68 con hito + 309 sin-hito deliberado, 377 con type (10 pendientes = las excluidas sucias), ejes en 376. Cambios backlog/ quedan sin commitear para la supervision.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: git grep editor-core en alcance = 0, AGENTS.md trackeado (19e07e8), cargo check sin unused manifest key. AC3 condicionada: 377/387 con type y 376 con ejes; quedan 10 ficheros de otra sesion (203,264,293,295,297,305,309,315,317,323) por clasificar cuando se liberen — TASK-348 ya clasificada por supervision.
<!-- SECTION:FINAL_SUMMARY:END -->
