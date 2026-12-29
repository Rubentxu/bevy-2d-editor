---
id: TASK-747
title: >-
  Dejar en verde los fitness checkers del gate Contracts (archcheck,
  cargo-graph, globals)
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T00:20:09Z'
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
- [ ] #1 archcheck B8 ignora comentarios y detecta imports/atributos reales; npm test y npm run check PASS en tools/archcheck
- [ ] #2 archcheck-cargo D4/D5 fiel a DEPENDENCY_RULES (distinguir dev-dependencies o excepción documentada con owner/reason/expires_when); npm test y npm run check PASS
- [ ] #3 archcheck-globals corrige el crash, inventario reconciliado con owner/reason reales y sin entradas obsoletas; npm test y npm run check PASS
- [ ] #4 Stages architecture-fitness, cargo-graph y globals-inventory del gate Contracts pasan sobre main con evidencia literal
<!-- AC:END -->
