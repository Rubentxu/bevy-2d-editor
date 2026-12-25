---
id: TASK-11
title: Caracterizar lectura/escritura de los globals activos antes de migrarlos
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:54Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-2
dependencies:
  - TASK-8
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H2.01
type: task
ordinal: 11000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Sabemos qué familias de estado tienen dos dueños y cuáles solo son cachés derivados.

## Evidencia real requerida
Test aislado de reinit y HMR; consultar usos de thread_local/OnceLock mediante búsqueda estructural.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-model/src/ports.rs#EDITOR_SESSION
- crates/editor-bevy/src/state.rs#state

Clave de migración: H2.01 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Una prueba de dos sesiones detecta filtración o deja constancia del límite actual como FAIL medido.
- [x] #2 Cada global candidato se clasifica como autoridad de dominio; caché; runtime o test-only; se propone slice primero.
- [x] #3 El resultado se registra en la tarea/decisión Backlog y no origina otro inventario perpetuo.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre (PR #211, merge ff553cc, CI 12/12; único cambio: test de caracterización). AC#1: nuevo test ports::tests::reregistering_ports_overwrite_previous_registrations (ports.rs) fija la semántica último-escritor-gana de las celdas thread_local de puertos (store/sesión/importer registry vía lectores públicos, sensibilidad verificada por mutación primer-gana con exit 101). LÍMITE/FAIL MEDIDO (wasm, no ejecutable en nativo): un segundo init_project_store crea sesión/store nuevos y sobrescribe EDITOR_SESSION/PROJECT_STORE/registries, pero SESSION y OPFS_STORE (OnceLock, `let _ = .set(...)`) conservan los primeros — split-brain real tras re-init (exports wasm operan la sesión 1 vía session(); Bevy ve la 2 vía EDITOR_SESSION; rehydrate hidrata el store 1 mientras with_project_store sirve el 2). Lo enmascara hoy el single-flight frontend (TASK-5), no el Rust. Comentarios stale que lo ocultan: «Panics if called more than once» (lib.rs:51) y «existing session is reused» (:1125) contradicen el código. AC#2 clasificación: autoridad de dominio — EDITOR_SESSION (canónica ADR-0057; segundo dueño junto a SESSION OnceLock de editor-wasm); autoridad delegada/espejo de campos de EditorSession — PROJECT_STORE, EXTENSION_REGISTRY, IMPORTER_REGISTRY, USER_SCHEMA_REGISTRY; runtime sesión-primero con fallback solo sin sesión — PLAY_MODE_REQUEST_FALLBACK (wasm escribe solo el fallback) y buses fallback COMMAND/EVENT/HOT_RELOAD (etiqueta YAML «dual-write» matizada: no es doble escritura simultánea); test-only — OPFS_STORE (intención test-only, pero export wasm_bindgen y bridge sin gate: alcanzable en bundle) y ADAPTERS (muerto en prod, único init en test y panica al segundo uso: tercera semántica); resto del inventario (30 entradas) fuera del path store/session. Primer slice propuesto para TASK-12: unificar SESSION/EDITOR_SESSION (y PROJECT_STORE/OPFS_STORE) bajo el AppContainer eliminando el split-brain primero-vs-último. AC#3: este registro en la tarea; sin documento ni inventario nuevos (el perpetuo existente es tools/archcheck-globals/globals-inventory.yaml). Ratchet: 30 declarations match inventory (30 entries) por NOMBRE — el 30/30 no valida kind ni declared_at: hay drift invisible (11 declared_at desfasados p. ej. EXTENSION_REGISTRY inv:243 vs real ports.rs:258; SESSION/ADAPTERS figuran thread_local siendo OnceLock). Límites del test: no cubre EXTENSION/USER_SCHEMA (mismo patrón por lectura) ni otros hilos. Revisión goldfish: fondo CONFIRMADO; pidió declarar estos matices, recogidos aquí.
<!-- SECTION:NOTES:END -->
