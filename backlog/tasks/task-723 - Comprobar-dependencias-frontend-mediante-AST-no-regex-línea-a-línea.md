---
id: TASK-723
title: Comprobar dependencias frontend mediante AST, no regex línea a línea
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-28T21:45:30Z'
updated_date: '2026-12-28T23:04:45Z'
labels:
  - r26
  - r26-b19
  - architecture
dependencies:
  - TASK-710
priority: medium
ordinal: 723000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b19 · P1 · fuentes: R26-29
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Multiline/reexport/dynamic import pueden escapar; tres cruces actuales según regex requieren clasificación y propietario.

Propietario funcional: architecture. Alcance candidato: tools/archcheck-frontend/, frontend/src/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-329, TASK-689.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/tools/archcheck-frontend/check.ts#L130
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/components/Inspector/AnimationClipSection.tsx#L43
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/services/importers.ts#L18
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/services/validation-center.test.ts#L27

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests tools/archcheck-frontend/check.test.ts y comando del package vigente.
- Full incluye gate existente; comprobar resultado real.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Checker AST TypeScript cubre imports multilínea, alias, reexport, dynamic import y resolución de módulo; test/prod explícitos.
- [x] #2 Clasificar cruces existentes con evidencia; migrar a gateway o justificar excepciones puntuales, no ampliar allowlist global.
- [x] #3 Fixtures positivas/negativas y gate vigente ejecutan ratchet sin falsos PASS.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrada en main como 8bd3213. check.ts usa AST TypeScript + ts.resolveModuleName sobre frontend/tsconfig.json (multilínea, alias/paths, re-export, dynamic import, import type) con scope production/test explícito. Cruces auditados: AnimationClipSection e importers migrados a getEditorGateway().bridge; validation-center.test.ts clasificado test; cruces extra del AST (scenes.ts, useLogicGraph.ts, tests multilínea) migrados o clasificados. Allowlist/baseline intactos (4 conocidos). Evidencia: tools/archcheck-frontend npm test 55 PASS, npm run check exit 0 (11 aristas: 8 prod, 3 test; 0 nuevas), tsc --noEmit exit 0; prettier/eslint focalizados exit 0; node-proofs quick exit 0. NOT_RUN: tsc frontend completo (falta artefacto wasm generado) y Full/E2E.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-28T22:54:18Z

---

Reserva mcode-goal (sesión MiniMax Code): implementación en worktree aislado; no duplicar. Coordinación acordada con el operador.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada en main como 8bd3213. Checker frontend sobre AST TypeScript (imports multilínea, alias/paths, re-export, dynamic import, resolución de módulo) con scope production/test explícito; 3 cruces auditados clasificados/migrados a gateway; allowlist y baseline intactos; npm test 55 PASS, npm run check exit 0, tsc tools exit 0, node-proofs quick exit 0. NOT_RUN: tsc frontend completo (artefacto wasm ausente) y Full/E2E.
<!-- SECTION:FINAL_SUMMARY:END -->
