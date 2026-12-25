---
id: TASK-46
title: Compartir escenarios de UAT entre personas, Playwright y agentes sin DSL nuevo
status: Done
assignee: []
created_date: '2026-11-11T20:13:00Z'
updated_date: '2026-12-25T09:18:58Z'
labels:
  - area:testing
  - clase:task
  - oleada:roadmap-v1
milestone: m-9
dependencies:
  - TASK-41
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H9.04
type: task
ordinal: 46000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Una historia del juego demuestra aceptación con los mismos datos de prueba.

## Evidencia real requerida
UAT humano y Playwright desde proyecto vacío con las mismas entradas y expectativas.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- examples/platformer-minimal/README.md#design-rationale

Clave de migración: H9.04 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Dos recorridos UAT reales se traducen a operaciones UI y asserts Playwright sin duplicar fixtures. *(Verificado: UAT-SHARED-001 = spec TASK-41 referenciado (helpers extraidos a canonical-ui.ts, sin copiar); UAT-SHARED-002 nuevo monta el corpus via mountSampleInOpfs compartido y opera por UI — ambos 1 passed.)*
- [x] #2 Escenarios se referencian desde tareas Backlog y tests fuente; no una base de datos/roadmap paralelo. *(Verificado: manifiesto `docs/uat/scenarios.yaml` de solo-referencias (validado yaml.safe_load); referencias anadidas en TASK-41, TASK-6, TASK-46 y README del corpus. Sin DSL ni codegen.)*
- [x] #3 Evidencia del fallo permite reproducir en un comando local. *(Verificado: comando unico por escenario en el manifiesto; falsacion TASK46_FALSIFY=1 -> fallo legible que nombra UAT-SHARED-002 con expected/received.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-46)**: manifiesto YAML junto a los casos UAT adoptados en docs/uat/ (no existian CERTIFICATIONS.md/UAT-MATRIX.md en raiz). Solo referencia activos existentes; nada lo ejecuta.
- **Evidencia**: task41 spec 1 passed (51.7 s, prueba la extraccion de helpers segura); task46 spec 1 passed (33.9 s); falsacion legible. Ambos @full — ningun job de PR los ejecuta (declarado).
- **Residuales**: capas tras reload NOT_RUN (heredado de TASK-41); quirk save_scene por scene_id vs nombre visible (Main crea paralela, main sobreescribe) documentado en el manifiesto, fix de producto fuera de alcance.
- **Merge**: PR #233 squash `d0d99f6` en `origin/main`; CI 12/12 pass.

## Escenarios UAT compartidos

Registro único en `docs/uat/scenarios.yaml` (sin DSL ni base paralela):

- `UAT-SHARED-001` — crear desde proyecto vacío → play → save → reopen. Spec: `frontend/tests/task41-canonical-game.spec.ts` (TASK-41).
- `UAT-SHARED-002` — cargar platformer-minimal → play → edit → save → reload. Spec: `frontend/tests/task46-shared-uat-scenarios.spec.ts` (corpus TASK-6).
