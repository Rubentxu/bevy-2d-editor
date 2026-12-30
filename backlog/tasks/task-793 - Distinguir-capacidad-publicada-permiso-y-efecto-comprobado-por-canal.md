---
id: TASK-793
title: Distinguir capacidad publicada, permiso y efecto comprobado por canal
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:06Z'
updated_date: '2026-12-30T02:45:58Z'
labels:
  - estudios-2d
  - agentes
  - agent-first
dependencies: []
references:
  - crates/editor-protocol/src/inventory.rs
  - crates/editor-protocol/tests/capability_passport.rs
  - frontend/src/components/PlaygroundPanel.tsx
priority: high
ordinal: 793000
workflow_history:
  - at: '2026-12-29T10:46:06Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El inventario v4 tiene 130 entradas y no acredita por sí solo el despacho ni la equivalencia por canal.

Reutilizar TASK-238, TASK-385, TASK-594, TASK-629. Punto de entrada en crates/editor-protocol/src/inventory.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En Playground consultar un estudio y distinguir contrato publicado, disponibilidad de sesión y último efecto comprobado con revisión y causa. Distinguir acciones solo visuales.
- [ ] #2 Contrastar los pasaportes derivados con descubrimiento real en CLI, servidor SDK, MCP, WebMCP y Code Mode. Ejercitar lectura, mutación y denegación sobre un caso rig y otro de componente.
- [ ] #3 Detectar deliberadamente un ID publicado sin handler y otro con respuesta vacía. Fallar la cobertura sin registrar éxito ni crear un catálogo manual alternativo.
- [ ] #4 Separar servidor SDK y consumidor Rust. El adaptador web conserva el protocolo generado y no reintroduce el SDK TypeScript retirado.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
author: mcode-goal
created: 2026-12-30T02:45:58Z

---

Claimed by mcode-goal on branch mcode/task-793 in /var/tmp/mcode-793 (implementer subagent). Working only in this worktree.

---
<!-- COMMENTS:END -->
