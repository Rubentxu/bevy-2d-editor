---
id: TASK-305
title: Decidir identidad por caller en MCP stdio y allowlist mínima de Code Mode
status: In Progress
assignee: []
created_date: '2026-12-24T15:47:23Z'
updated_date: '2026-12-24T17:41:51Z'
labels:
  - audit-2026-12
  - security
dependencies: []
references:
  - docs/audit-2026-12-security-perf.md
priority: low
ordinal: 305000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Baja residual declarado en la auditoría: MCP stdio sin identidad por caller (required_permission es advisory en crates/editor-application/src/bin/editor-mcp-server.rs:61; manda el confinamiento a --project-dir) y allowlist por defecto de Code Mode incluye tools external-write (bin/editor-code-mode.rs:230). Mantener la declaración explítica y decidir: allowlist mínima para programas no confiables y/o identidad por caller en stdio, registrando la decisión (ADR/nota en la tarea) antes de tocar código.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La decisión queda registrada: qué identidad exige MCP stdio y qué tools external-write salen de la allowlist por defecto de Code Mode para programas no confiables
- [ ] #2 Si se implementa, los tests focales de ambos binarios reflejan el nuevo contrato
<!-- AC:END -->
