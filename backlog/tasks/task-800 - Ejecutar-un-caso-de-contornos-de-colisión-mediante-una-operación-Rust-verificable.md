---
id: TASK-800
title: >-
  Ejecutar un caso de contornos de colisión mediante una operación Rust
  verificable
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:07Z'
updated_date: '2026-12-31T07:15:49Z'
labels:
  - estudios-2d
  - agentes
  - agent-first
dependencies: []
references:
  - crates/editor-model/src/physics.rs
  - crates/editor-bevy/tests/physics_studio_command.rs
  - crates/editor-protocol/src/inventory.rs
  - crates/editor-protocol/tests/capability_passport.rs
priority: medium
ordinal: 800000
workflow_history:
  - at: '2026-12-29T10:46:08Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Falta una garantía común de extremo a extremo para simplificar un contorno y recalcular la geometría. Aprovechar las órdenes, generadores o lotes existentes antes de añadir identificadores.

Reutilizar TASK-223, TASK-238, TASK-625. Punto de entrada en crates/editor-model/src/physics.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un consumidor Rust puede simplificar un contorno y recalcular la geometría sin conducir la GUI. Descubrimiento describe entrada, efecto, permisos y restricciones. Una solicitud de dominio por lote y una lectura bastan en la ruta normal.
- [ ] #2 Con el mismo caso comparar piezas convexas y huella entre servicio Rust, CLI, servidor SDK, MCP y Code Mode. En WebMCP verificar la sesión compatible o la entrega al host cuando requiere archivos. Acreditar por separado cada canal aplicable.
- [ ] #3 Repetir con entrada inválida, revisión caducada cuando proceda y permisos insuficientes. Sin escrituras parciales ni nuevas capacidades de filesystem en navegador. Rechazos equivalentes y lectura posterior independiente.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-31T07:15:49Z

---

Implementada en rama mcode/task-800 (worktree /var/tmp/mcode-800, base origin/main ebef5c5): commits 92c68fc (claim), ed455fe feat, d938d87 test. Operación: PhysicsStudioState::simplify_and_rebake + ColliderFootprint (editor-model physics) atómica; verbo CLI physics-simplify-rebake; inventario physics.simplify_rebake (CLI/SDK/MCP/CodeMode, WebMCP host-delivery NOT_RUN); op MCP genérica. Verificación focal: editor-model physics_authoring 46/46; editor-application physics_simplify_rebake 2/2, physics_cli 1/1, mcp_stdio 17/17 (nuevo 1/1), sdk_persistent_server 6/6 (nuevo 1/1), code_mode 15 passed 11 ignored (nuevo 1/1); editor-protocol completo ok; editor-bevy bin editor-mcp-server 11/11; capability_channels_793 CLI discovery ok. Code Mode plan ejecutado además con proveedor OpenSandbox local (health 200, plan real exit 0, huella = oráculo); lane guest --program no aplica a ops tipadas (TASK-625). NOT_RUN declarado: WebMCP navegador real (sin superficie; entrega al host verificada por passport channel view). Sin gates PipelineK de cierre en esta lane.

---
<!-- COMMENTS:END -->
