---
id: TASK-8
title: Invertir ProjectStore sin cambiar formato ni API pública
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
  - TASK-7
  - TASK-5
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H1.02
type: task
ordinal: 8000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
editor-application usa ProjectStore port y no importa el adapter OPFS concreto.

## Evidencia real requerida
Cargo metadata, test InMemoryProjectStore, Playwright guardar/refrescar/reabrir proyecto real.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-application/Cargo.toml#dependencies
- crates/editor-model/src/ports.rs#ProjectStore

Clave de migración: H1.02 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El trait y errors permanecen accesibles sin depender de editor-storage-web.
- [x] #2 Cargo graph elimina application→storage-web; editor-wasm ensambla el adapter mediante constructor.
- [x] #3 JSON; OPFS layout y funcionalidad save/load no cambian.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre por verificación (sin cambio de código en esta tarea): la inversión se integró en PR #182 (commit 3829f66, solo wiring +6/-21 en 9 ficheros: mueve la arista editor-application→editor-storage-web a editor-wasm, sin tocar serialización JSON ni layout OPFS). Hoy: trait ProjectStore y StoreError en editor-model/src/ports.rs con re-export intacto en editor-application; Cargo.toml de application sin storage-web; editor-wasm ensambla OpfsProjectStore por constructor e inyecta Arc<dyn ProjectStore>; regla D5 del archcheck-cargo la vigila con allowlist vacía. Evidencia de este cierre: archcheck-cargo exit 0 (6 reglas) y cargo test -p editor-application -p editor-storage-web 152 passed/0 failed (contrato InMemory + contrato OPFS nativo vía MemoryBridge). HUECO DECLARADO (preexistente, no introducido por #182): el roundtrip en navegador (git-friendly-roundtrip.spec.ts, tag @full) no corre en ningún job de PR (smoke usa testMatch de 4 ficheros; ningún workflow ejecuta el config full), así que su evidencia E2E fresca queda NOT_RUN y descansa en la evidencia histórica de PR #182 más los contratos nativos; saldar el hueco = corrida puntual del spec @full o cablearlo a un job (encaja en TASK-37). Revisión goldfish independiente: ACEPTAR cierre con hueco declarado. Notas fuera de alcance: InMemoryProjectStore duplicado en storage-web (memory_bridge) sin consumidores externos; celda global PROJECT_STORE/OPFS_STORE pertenecen a ADR-0057/H2 (TASK-12+).
<!-- SECTION:NOTES:END -->
