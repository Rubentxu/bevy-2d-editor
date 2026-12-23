---
id: TASK-227
title: Localization Studio
status: In Progress
assignee: []
created_date: '2026-12-23T20:45:25Z'
updated_date: '2026-12-23T23:24:54Z'
labels: []
dependencies:
  - TASK-207
  - TASK-191
priority: medium
ordinal: 227000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Port funcional BabelEdit: catálogo, locales, contexto, placeholders, plurales, fallback, revisión, búsqueda, batch, JSON/YAML/PO/XLIFF y pseudolocalización. [Propuesta C21 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Roundtrip y detección de placeholders ausentes; fallback y plurales; preview de HUD y overflow; separar idiomas del editor y juego.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
