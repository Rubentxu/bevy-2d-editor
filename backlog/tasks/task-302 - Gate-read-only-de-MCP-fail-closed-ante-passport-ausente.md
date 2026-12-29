---
id: TASK-302
title: Gate --read-only de MCP fail-closed ante passport ausente
status: Done
assignee: []
created_date: '2026-12-24T15:46:59Z'
updated_date: '2026-12-25T09:19:38Z'
labels:
  - audit-2026-12
  - security
  - area:security
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-security-perf.md
priority: low
type: task
ordinal: 302000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Baja: el gate --read-only de MCP es fail-open (crates/editor-application/src/bin/editor-mcp-server.rs:1070) — si un tool no tiene passport en la derivación, se ejecuta igual. Hoy la derivación cubre todo, pero una regresión de catálogo abriría escritura en modo read-only. Sin passport en modo read-only ⇒ permission_denied (fail-closed), con test de regresión.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Un tool sin passport bajo --read-only recibe permission_denied en vez de ejecutarse
- [x] #2 Los tools con passport de solo lectura siguen funcionando en modo read-only (focal MCP stdio en verde)
<!-- AC:END -->
