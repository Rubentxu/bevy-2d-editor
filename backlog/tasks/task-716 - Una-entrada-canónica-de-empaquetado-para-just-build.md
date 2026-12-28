---
id: TASK-716
title: Una entrada canónica de empaquetado para just build
status: Done
assignee: []
created_date: '2026-12-28T21:44:13Z'
updated_date: '2026-12-28T22:19:39Z'
labels:
  - r26
  - r26-b44
  - gates
dependencies:
  - TASK-706
priority: medium
ordinal: 716000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b44 · P1 · fuentes: R26-21
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
just build ejecuta wasm-release y npm build vuelve a ejecutar wasm-pack; no implica dos compilaciones completas.

Propietario funcional: gates. Alcance candidato: justfile, frontend/package.json, tools/wasm-build/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-54, TASK-183, TASK-188, TASK-306.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/justfile#L25
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/package.json#L7

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Command spy/wasm-build test; just build aislado y verificación de bundle.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Una sola invocación por build release manteniendo acceso dev/releases vigentes.
- [x] #2 Hashes, límites de bundle y salida comparable en iguales flags/toolchain; medir número de procesos y wasm-opt.
- [x] #3 Comando de paquete aislado y `just build` real; no reutilizar perfiles no equivalentes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit d8feb92 (verificado por supervisor: 5 ficheros del alcance; wasm-build.test.mjs re-ejecutado 0 fail). Entrada canónica única wasm-build ensure para just wasm-release/build y npm run build; doble empaquetado eliminado y perfiles equivalentes (pin binaryen 133 + stamp v2). Evidencia del worker: spy PATH real en just build 1x wasm-pack y 1x wasm-opt, hashes idénticos canónica vs aislada, bundle dentro de presupuesto. NOT_RUN declarados: build dev real (solo dry-run) y gates PipelineK (cierre de oleada).
<!-- SECTION:FINAL_SUMMARY:END -->
