---
id: TASK-299
title: >-
  Canonicalizar rutas en FilesystemProjectStore::resolve contra escape por
  symlink
status: In Progress
assignee: []
created_date: '2026-12-24T15:46:35Z'
updated_date: '2026-12-24T15:53:26Z'
labels:
  - audit-2026-12
  - security
dependencies: []
references:
  - docs/audit-2026-12-security-perf.md
priority: high
ordinal: 299000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo ALTA de seguridad: resolve() en crates/editor-application/src/adapters/filesystem.rs:237 rechaza `..` y absolutos pero nunca canonicaliza; un proyecto no confiable con un symlink interior permite leer/escribir fuera de la raíz vía paths lógicos (p. ej. asset.open, scene.save) desde MCP/CLI. Canonicalizar destino o padre en resolve() y exigir starts_with(root), con test de regresión con symlink interior que apunte fuera.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un symlink interior que apunta fuera de la raíz es rechazado en lectura y escritura por resolve()
- [ ] #2 Test de regresión con symlink en la suite focal del store; paths legítimos (incl. inexistentes bajo raíz) siguen funcionando
<!-- AC:END -->
