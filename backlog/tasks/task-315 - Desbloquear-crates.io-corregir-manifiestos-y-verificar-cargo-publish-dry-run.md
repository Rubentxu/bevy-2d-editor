---
id: TASK-315
title: >-
  Desbloquear crates.io: corregir manifiestos y verificar cargo publish
  --dry-run
status: Done
assignee: []
created_date: '2026-12-24T15:49:24Z'
updated_date: '2026-12-24T19:34:40Z'
labels:
  - distribution
  - registry
dependencies:
  - TASK-314
references:
  - docs/distribution-plan.md
priority: medium
ordinal: 315000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
§5 del plan: las 9 librerías Rust están bloqueadas para crates.io — faltan license/description/repository en ai-proxy, editor-protocol, editor-storage-web y editor-wasm; SPDX inválido "MIT OR Apache-2.2" (debe ser Apache-2.0) en examples-bevy-harness y gameplay-runtime; versiones 0.1.0 incoherentes con el tren v0.110.x. Aplicar las correcciones de manifiesto y verificar con cargo publish --dry-run por crate (resolución remota real). La publicación efectiva exige cuenta/token del operador: no se simula.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 cargo publish --dry-run pasa por crate en el orden del grafo, sin errores de manifiesto ni de resolución
- [x] #2 La publicación real queda hecha con cuenta del operador o registrada como bloqueada con la causa exacta
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Auditoría 2026-12-24 (consultado crates.io): el nombre de crate ai-proxy ya está tomado por otro proyecto (v0.0.2-rc.17); los otros 8 nombres están libres pero sin marca. AC#1 sigue sin marcar. Decisión pendiente en TASK-348.
<!-- SECTION:NOTES:END -->
