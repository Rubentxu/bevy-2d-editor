---
id: TASK-807
title: Repetir una edición de nivel y lógica de LUMI por todos los canales aplicables
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:09Z'
updated_date: '2026-12-30T12:14:50Z'
labels:
  - estudios-2d
  - agentes
  - agent-first
dependencies:
  - TASK-768
  - TASK-780
  - TASK-796
  - TASK-797
references:
  - scripts/task619-agent-loop.mjs
  - frontend/tests/task619-ux-loop.spec.ts
  - crates/editor-bevy/tests/runtime_sidecar628.rs
priority: high
ordinal: 807000
workflow_history:
  - at: '2026-12-29T10:46:09Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Aprovechar los recorridos existentes para detectar si el salto a estudios modifica efectos o multiplica el coste de crear el mismo cambio.

Reutilizar TASK-560, TASK-619, TASK-628, TASK-673, TASK-754. Punto de entrada en scripts/task619-agent-loop.mjs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Sobre copias de un nivel de LUMI autorizado elegir una celda y una regla vinculada al actor. Ejecutar por GUI y por servicio Rust, CLI, servidor SDK, MCP, WebMCP y Code Mode. Revelar el objeto modificado al volver.
- [ ] #2 Comparar celda, grafo, identidad, revisión y primer efecto en replay con lectura independiente. Registrar operaciones semánticas, viajes por transporte, bytes y tiempo por canal en frío y caliente. Comparar lote y paso a paso.
- [ ] #3 Una sesión caducada y la cancelación de un lote conservan el estado acordado. Ninguna ejecución de agente entra en FixedUpdate. Sin host o sandbox registrar NOT_RUN y mantener el hueco visible.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T12:14:50Z

---

Reserved by mcode-goal child agent (worktree /var/tmp/mcode-807, branch mcode/task-807). Implementing cross-channel repeat-edit comparison per AC 1-3.

---
<!-- COMMENTS:END -->
