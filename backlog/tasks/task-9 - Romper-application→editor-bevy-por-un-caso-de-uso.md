---
id: TASK-9
title: Romper application→editor-bevy por un caso de uso
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:53Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-1
dependencies:
  - TASK-8
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H1.03
type: task
ordinal: 9000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Un caso de uso real accede a preview vía port sin importar Bevy.

## Evidencia real requerida
cargo check native/wasm, prueba de fake y UAT escena→play→stop.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-application/Cargo.toml#target-dependencies

Clave de migración: H1.03 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La arista application→editor-bevy no existe en Cargo para el crate application.
- [x] #2 editor-bevy implementa PreviewRuntimePort donde sea necesario; in-memory fake ejercita el caso.
- [x] #3 Se conserva la salida preview y las exportaciones existentes.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre por verificación (PR #209, merge 57d9933, CI 12/12; único cambio de esta tarea: test nuevo): la arista application→editor-bevy se eliminó en PR #183 (commit 61de3d8, solo-wasm32) y no queda rastro activo (sin use/re-export/dev-deps; solo comentarios). AC1: archcheck-cargo D4 en verde con allowlist vacía; cargo tree nativo y wasm32 sin editor-bevy; cargo check de application en ambos targets exit 0. AC2 — EQUIVALENCIA DECLARADA: no existe un trait nominal PreviewRuntimePort y no se crea, porque duplicaría métodos que ya viven en el puerto del modelo EditorSessionPort (preview_inspector_mut, runtime_play_mode_request_mut), implementado por application y consumido por editor-bevy: esa es la forma funcional del AC, decisión registrada del supervisor. Fake in-memory ejercitado por dos lados: FakeSession de editor-bevy (parity enter/exit, 6 passed) y el test nuevo preview_play_mode_port.rs (sesión real de application como dyn EditorSessionPort: Enter→lectura→limpieza→inspector→Exit, 1 passed, no tautológico). AC3: focalizados en verde (importer_registry 7, builtin_importer_assertions 7, preview_inspector_parity 6, play_mode 4) y exportaciones intactas por compilación. HUECO DECLARADO: la UAT escena→play→stop en navegador (baseline-cycle, tag @full) NO se ejecutó —no corre en ningún job de PR, hueco preexistente de la misma familia que el roundtrip de TASK-8—; TASK-9 no cambia código de producción, así que el riesgo residual es de cobertura de pipeline, no de este cambio. Revisión goldfish independiente: pregunta central CONFIRMADO; pidió declarar esta equivalencia AC2 y el estado NOT_RUN de la UAT, ambos registrados aquí.
<!-- SECTION:NOTES:END -->
