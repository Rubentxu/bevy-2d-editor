---
id: TASK-660
title: Separar catálogo MCP y transporte de sesión
status: To Do
assignee: []
created_date: '2026-12-28T09:37:41Z'
labels:
  - adaptadores
  - r24
  - r24-09b
dependencies: []
priority: medium
ordinal: 660000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-09b · El binario reúne definiciones nativas, esquemas genéricos y transporte.
Extraer el ensamblado del catálogo a un módulo comprobable sin stdio. Mantener los pasaportes existentes y una sola fuente de disponibilidad.
Antecedentes TASK-628
Base 1245cc5 · crates/editor-bevy/src/bin/editor-mcp-server.rs:2643
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Comparar nombres, esquemas y efectos de tools/list antes y después con las mismas opciones.
- [ ] #2 El catálogo rechaza nombres duplicados y no anuncia operaciones deshabilitadas.
<!-- AC:END -->
