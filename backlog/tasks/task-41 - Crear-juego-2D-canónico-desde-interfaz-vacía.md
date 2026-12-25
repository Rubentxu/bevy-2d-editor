---
id: TASK-41
title: Crear juego 2D canónico desde interfaz vacía
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:58Z'
labels:
  - area:rust
  - clase:feature
  - oleada:roadmap-v1
milestone: m-9
dependencies:
  - TASK-25
  - TASK-5
  - TASK-38
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H9.01
type: feature
ordinal: 41000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Un desarrollador novato termina un platformer sin editar JSON/BSN a mano.

## Evidencia real requerida
UAT humano guiado + Playwright E2E de creación desde proyecto vacío (no solo montaje de fixture).

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- examples/platformer-minimal/README.md#design-rationale

Clave de migración: H9.01 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Desde proyecto nuevo crea scene; 2 actores; layer; sprites; lógica básica; play y save. *(Verificado: E2E @full 1 passed x2 — scene, 2 actores renombrados, Sprite2D en ambos, capa creada visible en level asset, receta logica abierta (3 nodos), play/stop, save con toast. Parcial: asignar entidades de escena a capas no tiene UI; persistencia de contenidos de capa tras reload bloqueada (set_asset_document_wasm solo-memoria) — declarado.)*
- [x] #2 Puede cerrar pestaña/reabrir el proyecto y seguir editando sin perder IDs ni references. *(Verificado para entidades/sprites/refs: reload + Load Project restaura ids/nombres/refs exactos, 3er actor anadido y re-guardado OK. NO probado para contenidos de capa tras reload — bloqueado por semantica dirty/write-through de Rust, fuera de slice fino.)*
- [x] #3 La prueba no monta el fixture final previamente: recorre controles UI y verifica comportamiento visible. *(Verificado: spec nuevo sin montaje de fixture ni sample-loader; todo por controles con aserciones visibles; page.evaluate solo lee para asertar.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-41)**: E2E de viaje completo desde proyecto vacio. La caracterizacion por paso destapo 4 defectos reales corregidos al minimo: crash de AssetAuthoringView con relationships omitido por serde, LayersPanel que nunca refrescaba, recetas builtin de logic inabribles desde wasm (solo OPFS), y save sin confirmacion visible.
- **Limites declarados**: contenidos de capa no sobreviven reload (mutacion solo-memoria en Rust; fix exige semantica dirty/write-through, no slice fino); sin UI para asignar entidades a capas ni para autorizar assets desde AssetAuthoringView (activeEntityId perpetuamente null).
- **Evidencia**: spec 1 passed (45.1 s) x2 sobre el arbol final; logic_recipes 5; hermanas 4+1+4 verdes; build:check PASS. Spec @full — ningun job de PR lo ejecuta (declarado). Fallos preexistentes ajenos probados: ui-entity-creation (welcome overlay), inspector-override (project.json not found en perfil fresco).
- **Merge**: PR #232 squash en `origin/main`; CI 12/12 pass.
- **Escenario UAT compartido (TASK-46)**: este spec es `UAT-SHARED-001` en `docs/uat/scenarios.yaml` (pasos humanos ↔ asserts + comando único de reproducción).
