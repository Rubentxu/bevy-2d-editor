---
id: TASK-7
title: Añadir fitness del grafo Cargo con allowlist decreciente
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:58Z'
labels:
  - area:rust
  - clase:feature
  - oleada:roadmap-v1
milestone: m-1
dependencies:
  - TASK-1
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H1.01
type: feature
ordinal: 7000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Nuevas dependencias prohibidas fallan CI sin bloquear deuda heredada conocida.

## Evidencia real requerida
Ejecutar checker contra workspace real, fixture de arista prohibida y target wasm32.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- tools/archcheck/check.ts#assertions

Clave de migración: H1.01 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El checker analiza cargo metadata (incluidas dependencias target-specific); no solo regex de imports.
- [x] #2 Regla de modelo puro y application→adapters detecta violaciones nuevas; baseline de excepciones tiene responsables/condición de eliminación en tarea.
- [x] #3 Una violación sintética causa exit != 0 y mensajes señalan crate y arista.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre (PR #206, merge 01812a5, 12/12 checks): la herramienta tools/archcheck-cargo y las reglas D1-D6 ya existían en CI (job cargo-graph); TASK-7 cierra la evidencia que faltaba. Hallazgo de la fixture: el CLI descartaba el retorno de main() (check.ts) — las violaciones se imprimían pero el proceso salía 0 y nunca tumbaban CI; fix de una línea `process.exitCode = main()`. Nueva fixture cli.test.ts: workspace temporal con editor-model -> editor-bevy solo bajo cfg(wasm32) exige exit 1 con [D2] y la arista en stderr, más control sin arista exit 0; npm test la encadena. AC1: parseCargoMetadata ignora el campo target e incluye aristas target-specific (demostrado por la fixture). AC2: baseline VACÍA (`exceptions: []` tras #182/#183), sin excepciones vivas que asignar ni condición de eliminación pendiente; la pureza de dependencias externas (editor-model -> js-sys en wasm32) queda en TASK-10 para no duplicar. Evidencia: npm test exit 0 (unitarias + CLI), npm run check exit 0 contra el workspace real, revisión goldfish independiente CONFIRMADO (pregunta falsable arista solo-wasm32 => CI falla) y recomendación ACEPTAR. Diferido fuera de alcance: `tsc --noEmit` exit 2 preexistente en check.ts:138 (sin gate de typecheck en CI).
<!-- SECTION:NOTES:END -->
