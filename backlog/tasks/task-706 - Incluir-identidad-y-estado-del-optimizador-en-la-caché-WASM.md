---
id: TASK-706
title: Incluir identidad y estado del optimizador en la caché WASM
status: To Do
assignee: []
created_date: '2026-12-28T21:42:18Z'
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
- [ ] #1 Resolver PackagingProfile/optimizer antes de comparar; huella incluye versión, modo, flags y estado.
- [ ] #2 Missing→available, cambio versión/flags y no-opt→optimizado invalidan; legado conservador, no-opt no certifica release óptima.
- [ ] #3 Pruebas de hash, cache hit válido y cold/warm con artefacto real; NOT_RUN explícito si falta binario.
<!-- AC:END -->
