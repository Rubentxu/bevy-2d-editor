---
id: TASK-305
title: Decidir identidad por caller en MCP stdio y allowlist mínima de Code Mode
status: Done
assignee: []
created_date: '2026-12-24T15:47:23Z'
updated_date: '2026-12-24T19:34:36Z'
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
- [x] #1 La decisión queda registrada: qué identidad exige MCP stdio y qué tools external-write salen de la allowlist por defecto de Code Mode para programas no confiables
- [x] #2 Si se implementa, los tests focales de ambos binarios reflejan el nuevo contrato
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Auditoría 2026-12-24 (ejecutado): el campo allow_external_write añadido aquí no se reflejó en el inicializador de Cli del test cli_debug_redacts_provider_key (crates/editor-application/src/bin/editor-code-mode.rs:2582): error E0063. Desde 2fea50a cargo test --all-targets no compila y los 2 tests de seguridad de TASK-301 no se pueden ejecutar. Corrección en TASK-325.
<!-- SECTION:NOTES:END -->
