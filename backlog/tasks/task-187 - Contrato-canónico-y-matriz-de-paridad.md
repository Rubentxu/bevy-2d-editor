---
id: TASK-187
title: Contrato canónico y matriz de paridad
status: Done
assignee: []
created_date: '2026-12-23T17:09:55Z'
updated_date: '2026-12-25T09:19:25Z'
labels:
  - agent-first
  - r2
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 187000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivar inventario de operaciones reales, tipos, efectos, permisos y perfiles; separar capacidad declarada, implementada, autorizada y verificada.

Anclajes: crates/editor-protocol/src/capabilities.rs; capabilities.json; frontend/src/services/EditorGateway.ts.

Sucesora propuesta de TASK-171 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: crates/editor-protocol/src/capabilities.rs; capabilities.json; frontend/src/services/EditorGateway.ts.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B01 de bevy2d-agent-first-r2.zip (proposals/B01.md, intake.json). La clave B01 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cada operación pública tiene identificador estable y prueba de contrato; el gate falla ante una operación sin adaptador aplicable o un esquema divergente; excepciones de contexto explícitas y justificadas.
- [x] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Capability Passport aditivo sobre el inventario R1 (inventory.rs, envelope v2 con clave passports; CapabilityEntry sin cambios): cada capacidad expone contrato derivado de la fuente (firmas de trait en capabilities.rs o entry point registrado), efecto (read/write/external-write derivado de &self/&mut self y superficie), permiso derivado, superficies aplicables y los cuatro predicados separados — declared (en inventario), implemented (!= not-implemented), authorized (implementada con >=1 superficie), verified (ejercida por test de contrato: dispatch stub en traits, tests de binarios en CLI/MCP/lens/CodeMode, frontend false deliberado). Gate validate_passports con prueba del rojo: sin adaptador ni justificacion, contrato divergente, pasaporte ausente y predicados incoherentes producen Err explicito (tests en memoria, mutaciones nunca aplicadas). Excepciones de contexto declaradas en datos: 19 ops de trait sin adaptador, 5 SceneApi.* via change-set GUI, set_field via WebMCP, 18 ui-only. El generador de matriz cruza superficie contra pasaporte y aborta si divergen; matriz regenerada determinista (verificada por el supervisor: md5 identico, tests editor-protocol PASS). Commit 1b02d6d en main local, sin push. Limites: verified en traits = dispatch contra stub de contrato, no contra adaptador Bevy/WASM real; las 24 not-implemented quedan como excepciones declaradas.
<!-- SECTION:FINAL_SUMMARY:END -->
