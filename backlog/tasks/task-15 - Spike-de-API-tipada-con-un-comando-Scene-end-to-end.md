---
id: TASK-15
title: Spike de API tipada con un comando Scene end-to-end
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:54Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-3
dependencies:
  - TASK-5
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H3.01
type: task
ordinal: 15000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Se selecciona el backend TS–WASM mínimo sin incremento injustificado del bundle.

## Evidencia real requerida
Prueba WASM real: Renombrar entidad con error tipado de ID inexistente; medir build:check.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/engine-bridge.ts#initEngine

Clave de migración: H3.01 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Comparar wrapper manual tipado; tipos wasm-bindgen y generación con un comando real. *(Verificado: tres rutas ejercitadas con WASM real sobre `scene_rename` — (a) wrapper manual, (b) wasm-bindgen tipado con objeto de error, (c) tsify 0.5.8 generado y revertido; tabla comparativa en el PR #214.)*
- [x] #2 Registrar cambio bundle gzip; serializaciones/call; manejo de error y experiencia de compilación. *(Verificado: ruta (b) +1,00 KB gzip por `build:check` (JS inicial 142,90 a 142,98 KB, WASM 22,68 MB dentro de presupuesto); ruta (c) +10,60 KB raw. Error: baseline string JSON sin `.code` → objeto `{code,message}` sin parse. Serializaciones del camino de éxito sin cambio.)*
- [x] #3 ADOPT/ADAPT/KEEP_AS_IS con evidencia y decisión en Backlog; no desplegar marco genérico vacío. *(Verificado: **ADOPT ruta (b)** cableada para `scene_rename` — `SceneRegistryError::to_js_object()` + `SceneRenameError` en TS; sin framework ni implementaciones paralelas; andamiaje tsify revertido.)*
<!-- AC:END -->

## Notas de implementación

- **Decision (2026-12-12, TASK-15): ADOPT ruta (b)** — firmas wasm-bindgen directas con objeto de error tipado, cableada end-to-end para `scene_rename`. La prueba del error de ID inexistente es falsable: baseline lanzaba un string JSON (`e.code === undefined`, probe Node contra glue real); la ruta adoptada lanza el objeto `{code: "NOT_FOUND", message}` y TS lo normaliza a `SceneRenameError`.
- **Mediciones (perfil dev, mismo por ruta)**: (a) baseline 23,62 MB WASM, error string+parse; (b) +1,00 KB gzip (build:check PASS, JS 142,90 a 142,98 KB / 380 KB, WASM 22,68 MB / 25 MB), 1 `to_value` en error y 0 JSON; (c) tsify 0.5.8 +10,60 KB raw, DX pobre (sin atributo en funciones) — ejercitado y revertido, sin restos en el árbol.
- **Cableado**: binding y tipo de error viven en `crates/editor-bevy` (`scene_rename`, `SceneRegistryError::to_js_object`); `engine-bridge.ts` sin cambios. Spec durable `frontend/tests/task15-typed-api.spec.ts` con doble tag (`@persistence`+`@domain`) añadida al paso domain de CI por integración del supervisor.
- **Evidencia**: `cargo check -p editor-wasm --target wasm32-unknown-unknown` limpio; `tsc --noEmit` exit 0; `build:check` PASS; spec nuevo 2 passed en local (config persistence); `capabilities-smoke` scene registry 1 passed; `multi-scene` 4 passed. NOT_RUN declarado: suite Playwright completa y build WASM optimizado (deltas en perfil dev entre rutas).
- **Riesgos residuales**: las ops hermanas (`scene_create/switch/delete`) aún lanzan strings JSON (follow-up de bajo riesgo); `rename(id,id)` sin chequeo de existencia preexistente; `code` en TS es `string` abierto, no unión cerrada.
- **Merge**: PR #214 squash `e4e6b46` en `origin/main`; CI 12/12 pass.
