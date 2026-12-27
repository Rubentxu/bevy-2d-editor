---
id: TASK-605
title: Conservar el diagnóstico de un plan bloqueado entre CLI, MCP y Code Mode
status: Done
assignee: []
created_date: '2026-12-27T20:14:36Z'
updated_date: '2026-12-27T21:40:52Z'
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

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Diagnóstico de plan bloqueado idéntico en CLI, API Rust, MCP y Code Mode: nueva translate_operation_result en el contrato game_build_cli.rs delegando en el parser único game_operation; el servidor MCP dejó de ramificar por exit code y Code Mode reenvía sin aplanar. Antes: MCP perdía el diagnóstico (store_error, mensaje vacío); después las tres superficies coinciden en causas e identidad (invalid_start_scene, misma fingerprint) y un fallo de infraestructura sigue siendo error distinguible, nunca blocked. AC3: bajo --read-only, plan sin build y game.build rechazado permission_denied sin crear dist-game. Verificado supervisor: suite game_build 8/8. Commit 8f0160b. NOT_RUN: OpenSandbox real (no escucha en 127.0.0.1:18089; 11 tests de sandbox ignored) — la lane real queda para cuando el proveedor esté disponible. Preexistente ajeno: lumi_campana_resolves_real_project rojo también sin este cambio (árbol sucio).
<!-- SECTION:FINAL_SUMMARY:END -->
