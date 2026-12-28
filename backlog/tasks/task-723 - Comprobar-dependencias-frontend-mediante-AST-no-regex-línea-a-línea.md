---
id: TASK-723
title: Comprobar dependencias frontend mediante AST, no regex línea a línea
status: To Do
assignee: []
created_date: '2026-12-28T21:45:30Z'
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
- [ ] #1 Checker AST TypeScript cubre imports multilínea, alias, reexport, dynamic import y resolución de módulo; test/prod explícitos.
- [ ] #2 Clasificar cruces existentes con evidencia; migrar a gateway o justificar excepciones puntuales, no ampliar allowlist global.
- [ ] #3 Fixtures positivas/negativas y gate vigente ejecutan ratchet sin falsos PASS.
<!-- AC:END -->
