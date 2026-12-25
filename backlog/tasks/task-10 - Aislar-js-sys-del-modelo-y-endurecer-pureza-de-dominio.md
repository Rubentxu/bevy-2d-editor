---
id: TASK-10
title: Aislar js-sys del modelo y endurecer pureza de dominio
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:56Z'
labels:
  - area:rust
  - clase:enhancement
  - oleada:roadmap-v1
milestone: m-1
dependencies:
  - TASK-7
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H1.04
type: enhancement
ordinal: 10000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
editor-model compila sin APIs JS/Bevy y contiene solo tipos/invariantes.

## Evidencia real requerida
cargo test -p editor-model y cargo check -p editor-model --target wasm32-unknown-unknown.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-model/Cargo.toml#dependencies

Clave de migración: H1.04 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cargo metadata no detecta js-sys/wasm-bindgen/web-sys ni reexports de servicios concretos en editor-model.
- [x] #2 Adaptar únicamente el uso real de reloj/IDs para mantener semantics idénticas.
- [x] #3 Se ejecutan pruebas nativas y wasm32 sin alterar serialización.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre (PR #210, merge bd0bd97, CI 12/12): js-sys en editor-model era dependencia huérfana (cero usos en src/tests; el reloj ya usa el trait Clock inyectado y las impls JsSysClock viven fuera del modelo desde septiembre). AC1: fuera el bloque target wasm32 de crates/editor-model/Cargo.toml y su línea en Cargo.lock (única línea del lock; el paquete js-sys permanece por otros crates); metadata de editor-model solo lista rand/serde/serde_json/thiserror. AC2: nada que adaptar — no había uso real que mover; IDs puros sin reloj/rand en ids.rs. AC3: cargo test -p editor-model exit 0 y checks wasm32 de model y bevy exit 0, sin tocar serialización. Gates endurecidos en el mismo slice: B1 de tools/archcheck suma wasm-bindgen/web-sys/js-sys para editor-model casando cualquier sección (con fixture negativa «B1 (Cargo target)» que exige el fallo) y el awk del job editor-model-purity deja de eximir las secciones target (simulado: pasa el manifiesto real y detecta js-sys bajo target). Revisión goldfish: CONFIRMADO/ACEPTAR; residuo menor no bloqueante — la sintaxis TOML con comillas ("js-sys" = ...) evade ambos gates de texto (la canónica queda cubierta). Fuera de alcance por decisión registrada: command.rs current_timestamp_ms (wasm=0, sin js-sys; cambiar su firma es otra tarea) y las cinco deps wasm32 huérfanas de editor-application (riesgo uuid/js, no tocadas).
<!-- SECTION:NOTES:END -->
