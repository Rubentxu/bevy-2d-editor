---
id: TASK-605
title: Conservar el diagnóstico de un plan bloqueado entre CLI, MCP y Code Mode
status: To Do
assignee: []
created_date: '2026-12-27T20:14:36Z'
labels: []
dependencies: []
priority: high
ordinal: 605000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-08 · Un plan válido puede contener impedimentos de distribución. Centralizar la traducción de salida por operación.
editor-mcp-server.rs y contrato game_build_cli.rs
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-588, TASK-587
R17 · logs/agentic-real.py --only blocked con un proyecto temporal incompleto.
Fuente: Bevy-2D-R22-Rust.zip (L17-08), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Mismo plan bloqueado, causas e identidad en CLI, API Rust y MCP. Un fallo de infraestructura sigue siendo error.
- [ ] #2 Composición desde Code Mode con proveedor autorizado registra las llamadas y el resultado. Sin proveedor devuelve no disponible sin ejecutar localmente.
- [ ] #3 Sin autorización de escritura, plan no deja un build y build se rechaza sin efectos.
<!-- AC:END -->
