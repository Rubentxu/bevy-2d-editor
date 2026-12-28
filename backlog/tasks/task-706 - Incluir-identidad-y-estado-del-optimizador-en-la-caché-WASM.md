---
id: TASK-706
title: Incluir identidad y estado del optimizador en la caché WASM
status: Done
assignee: []
created_date: '2026-12-28T21:42:18Z'
updated_date: '2026-12-28T22:06:34Z'
labels:
  - r26
  - r26-b43
  - gates
dependencies: []
priority: medium
ordinal: 706000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b43 · P1 · fuentes: R26-30
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Optimizer se resuelve después del hit; stamp no distingue no-opt, disponibilidad o versión.

Propietario funcional: gates. Alcance candidato: tools/wasm-build/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-188, TASK-243, TASK-306, TASK-514.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/tools/wasm-build/wasm-build.mjs#L244

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- node --test tools/wasm-build/wasm-build.test.mjs; build focal real.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Resolver PackagingProfile/optimizer antes de comparar; huella incluye versión, modo, flags y estado.
- [x] #2 Missing→available, cambio versión/flags y no-opt→optimizado invalidan; legado conservador, no-opt no certifica release óptima.
- [x] #3 Pruebas de hash, cache hit válido y cold/warm con artefacto real; NOT_RUN explícito si falta binario.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; commit c0fbd31 ya en origin/main (verificado por supervisor). Stamp WASM v2 con identidad del optimizador (estado/fuente/modo/versión/flags) resuelta antes de comparar; legado v1 nunca verifica y fuerza un reempaquetado; --no-opt nunca certifica release óptima. Evidencia: wasm-build.test.mjs 23 pass/0 fail; ensure/verify reales frío y caliente reproducidos por el worker con wasm-opt 133. INCIDENCIA índice compartido: el commit barrió además world_studio.rs+test del worker b04 (contenido íntegro, ya publicado; TASK-708 referenciará el resto de su wave). No se reescribe historial publicado.
<!-- SECTION:FINAL_SUMMARY:END -->
