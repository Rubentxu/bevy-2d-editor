---
id: TASK-747
title: >-
  Dejar en verde los fitness checkers del gate Contracts (archcheck,
  cargo-graph, globals)
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T00:20:09Z'
updated_date: '2026-12-29T00:31:12Z'
labels:
  - r26
  - quality
dependencies: []
priority: high
ordinal: 747000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El gate Contracts integra desde TASK-736 los stages architecture-fitness (tools/archcheck), cargo-graph (tools/archcheck-cargo) y globals-inventory (tools/archcheck-globals), pero en origin/main fallan por causas raíz en los propios checkers/inventario: (1) tools/archcheck B8 cuenta menciones de wasm_bindgen/web_sys/js_sys en comentarios de editor-model/src (falso positivo); (2) tools/archcheck-cargo D4/D5 marca editor-bevy/editor-storage-web como dependencias prohibidas de editor-application cuando están en [dev-dependencies] con razón documentada TASK-283; (3) tools/archcheck-globals crash en check.ts:267 por iterar {entry} sobre InventoryEntry[], además de 11 globals sin declarar y 10 entradas obsoletas. Resolver la causa raíz en los checkers/inventarios con tests, sin tocar src Rust salvo imprescindible y sin ocultar deuda.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 archcheck B8 ignora comentarios y detecta imports/atributos reales; npm test y npm run check PASS en tools/archcheck
- [x] #2 archcheck-cargo D4/D5 fiel a DEPENDENCY_RULES (distinguir dev-dependencies o excepción documentada con owner/reason/expires_when); npm test y npm run check PASS
- [x] #3 archcheck-globals corrige el crash, inventario reconciliado con owner/reason reales y sin entradas obsoletas; npm test y npm run check PASS
- [x] #4 Stages architecture-fitness, cargo-graph y globals-inventory del gate Contracts pasan sobre main con evidencia literal
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Revisión integrada: 3c93752 (fix(archcheck): green architecture fitness gate checkers) sobre c8eccce; verificada en árbol limpio d965311 (incluye TASK-746). Cambios: (AC1) tools/archcheck/check.ts strippea comentarios línea/bloque/doc y literales antes de evaluar B8, manteniendo detección de imports/attributes/usos reales wasm_bindgen/web_sys/js_sys; check.test.ts añade fixtures de comentarios ignorados y usos reales detectados. (AC2) tools/archcheck-cargo/rules.ts parseCargoMetadata excluye kind=dev y evalúa D1-D6 sobre grafo enviado (normal+build, target-specific incluido); fixtures en check.test.ts y cli.test.ts para dev-deps permitidas y deps normales prohibidas; docs/architecture/DEPENDENCY_RULES.md documenta que las aristas prohibidas aplican a dependencias no-dev, coherente con TASK-283 (dev-cycle tests legal, shipped library graph adapter-free). (AC3) tools/archcheck-globals/check.ts corrige loop orphanEntries (InventoryEntry[]), rastrea ámbitos por llaves ignorando #[cfg(test)] (COUNTER filesystem.rs:541 y SEQ scene_service.rs:543 quedan fuera por test-only) y clasifica thread_local! real; check.test.ts cubre cfg(test), thread_local con docs largos y render CLI de huérfanos sin crash. globals-inventory.yaml: 10 globals de producción declarados con owner/reason de tareas de origen (TASK-734 LOGIC_GRAPH_GENERATIONS/LOGIC_PLAN_CACHE, TASK-681 ACTUATOR_DELIVERY_PORT, TASK-481 PENDING_DETACHED_FOCUS, TASK-278 COMPOSITION_ROOT, TASK-191 SHADOW_COUNTER, TASK-580 COUNTER, TASK-215 TEMP_COUNTER, TASK-178 RUN_COUNTER, TASK-197 ARTEFACT) y 10 entradas obsoletas verificadas ausentes eliminadas (SPRITE_IMAGE_DIAGNOSTICS, SPRITE_PROFILE_DIAGNOSTICS, SPRITE_IMAGE_INVALIDATIONS, SPRITE_IMAGE_INVALIDATE_ALL, SPRITE_MATERIAL_DIAGNOSTICS, PROJECT_STORE, EDITOR_SESSION, EXTENSION_REGISTRY, IMPORTER_REGISTRY, USER_SCHEMA_REGISTRY); sección retired intacta. (AC4) Evidencia literal en árbol limpio d965311: tools/archcheck npm run check (all assertions pass) + npm test PASS; tools/archcheck-cargo check PASS (6 rules) + tests PASS; tools/archcheck-globals check PASS (30 declarations == 30 entries) + tests PASS; tools/archcheck-frontend check ratchet OK + tests PASS; pipelinek validate --compile-only contracts y full PASS. Límite: ejecución completa pipelinek run contracts NOT_RUN (stages pesados ajenos/wasm-artifact y tmpfs /tmp limitado); los stages afectados validados individualmente con su comando exacto del pipeline. No hubo cambios en crates/**.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Fitness checkers del gate Contracts en verde: archcheck B8 ignora comentarios sin perder detección real, cargo-graph distingue dev-dependencies del grafo enviado (documentado y testeado), y archcheck-globals corrige el crash de huérfanos, excluye cfg(test) y reconcilia inventario (10 declarados, 10 obsoletos fuera). Verificación limpia en d965311 con los 4 checkers check+test PASS y pipelinek validate PASS.
<!-- SECTION:FINAL_SUMMARY:END -->
