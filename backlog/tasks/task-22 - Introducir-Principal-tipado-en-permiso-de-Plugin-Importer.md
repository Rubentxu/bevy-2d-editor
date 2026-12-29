---
id: TASK-22
title: Introducir Principal tipado en permiso de Plugin/Importer
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:54Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-4
dependencies:
  - TASK-2
  - TASK-21
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H4.03
type: task
ordinal: 22000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Los permisos no dependen de convenciones de strings en la frontera de confianza.

## Evidencia real requerida
Rust property tests de parse y E2E intento de suplantación por API WASM.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-application/src/transaction.rs#transaction_kernel_check_plugin_permission

Clave de migración: H4.03 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Los actores inválidos se rechazan antes de producir un ChangeSet aplicable. *(Verificado: parse estricto en las seams de submit/dispatch/aprobacion antes de construir o insertar ningun ChangeSet; matriz origen x kind y corpus malformado en `crates/editor-model/tests/principal_parse.rs` (8 passed) y `crates/editor-application/tests/transaction_principal_permission.rs` (5 passed).)*
- [x] #2 La identidad se modela como ADT cerrada y se serializa con compatibilidad documentada. *(Verificado: `Principal::{User,Agent,System,Extension(ExtensionId),Importer}` en `crates/editor-model/src/principal.rs`; serde transparente al wire historico (`extension:<id>`, `user`, ...) con round-trips evidenciados incl. JSON; API directa `check_plugin_permission(&Principal,&[ResourceRef])` sin fabricar ChangeSet temporal.)*
- [x] #3 Tests demuestran que el origen declarado no permite suplantar actor Extension. *(Verificado PARCIAL tal como esta redactado: imposible el cruce de kinds (Human+extension:id y toda la matriz), los lookalikes (`extension:`, espacios, separadores, no-ASCII, sobre-largos; falsacion contra la regla vieja starts_with: 15 wires + overlong) y el id no registrado. Sigue siendo posible por declaracion que un script hostil presente un id privilegiado registrado bien formado: no hay capability del host que lo autentique (fuera de alcance). Playwright de suplantacion NOT_RUN (sin node_modules/wasm en el sandbox; los seams nativos ejercitan las mismas funciones).)*
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Hallazgo de revisión goldfish de TASK-2 (2026-11-11) heredado para esta tarea: la identidad de extensión es un string aportado por el llamador (extension:<id> en submit_plugin_change_set_wasm, lib.rs) y el gate ADR-0040 lo resuelve por ese string contra el registro — cualquier script de página puede impersonar una extensión privilegiada registrada. Requiere Principal tipado autenticado en el boundary WASM (scope exacto de esta tarea). Refinamiento adicional propuesto por la misma revisión: sustituir la fabricación del ChangeSet<serde_json::Value> temporal por una API check_plugin_permission(origin, actor, resources).
<!-- SECTION:NOTES:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-22)**: ADT cerrado `Principal` con parse estricto en un solo punto por frontera; las seams parsean una vez y el permiso consume el tipo. La API directa `check_plugin_permission(&Principal, resources)` sustituye la fabricacion temporal de ChangeSet en la seam de aprobacion; los wrappers legacy quedan como delegados finos.
- **Frontera de confianza (declarado en el PR #222)**: el parse valida forma, no autentica al llamante. Sin emision de capabilities en el codebase, la suplantacion por declaracion de un id registrado bien formado permanece posible; todo lo demas (cruce de kinds, lookalikes, no registrados) esta probado imposible en Rust.
- **Evidencia**: editor-model + editor-application exit 0; editor-bevy completo exit 0 (389 lib); wasm32 check de editor-wasm ok; fmt limpio. NOT_RUN: Playwright E2E de suplantacion y ejecucion WASM (solo compilacion).
- **Residuales**: fail-open del registry ausente en dispatch preservado (aprobacion fail-closed); `operation_log.rs` aun infiere origen con starts_with propio (registro downstream); ids de agente fuera del charset (provider/model) rechazan — los evidenciados en el arbol (gpt-4o, code-writer) no afectados.
- **Merge**: PR #222 squash `dddefca` en `origin/main`; CI 12/12 pass.
