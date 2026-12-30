---
id: TASK-793
title: Distinguir capacidad publicada, permiso y efecto comprobado por canal
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:06Z'
updated_date: '2026-12-30T09:54:09Z'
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

author: mcode-goal
created: 2026-12-30T03:11:21Z

---

Implementation evidence (branch mcode/task-793, worktree /var/tmp/mcode-793, base fcb2065): commits 7bc98b1 claim, 7013cdf protocol channel view+coverage validator, 0ab81cf MCP handler coverage, 5b7c318 channel tests CLI/MCP/SDK/CodeMode, 0cef715 SDK rig case, bacb294 Playground consultation+generated catalog+node proof, bcf640a focal Playwright wiring. Focal verification green: editor-protocol 28 tests, capability_channels_793 4/4, MCP catalog 7/7, mcp_stdio 2/2, code_mode allowlist 3/3, authoring_cli 1/1, node quick(34) PASS incl webmcp-adapter rig lane + capability-consultation 2267 assertions, Playwright task793 1 passed (14.9s, real revision cited), inventory.test 126/126, budget --check PASS, capability-coverage --check PASS, tsc+prettier+eslint-ratchet OK. NOT_RUN honest: CodeMode sandbox execution (no OpenSandbox provider; fail-closed discovery contrasted), real-browser CDP WebMCP (Chromium 1234 absent; adapter node proof exercised instead). Task left In Progress for supervisor verification/closure.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD d2881bf675a0 tree 2e660370e937; closed via scripts/backlog-close.mjs 2026-12-30. head=d2881bf675a0fd2957d38ac245143059b11e168b tree=2e660370e937: rebase sobre origin/main 39610a6 (PlaygroundPanel union 786+793, node-proofs quick 36, full union 213, budget specs304/rust251/node36/configs109 medidos); focal re-verificado en arbol rebasado: capability_channels_793 4/4, editor-protocol 12+4+11+1, Playwright task793 1 passed (revision 777ecaee citada), inventory.test 126/126, budget --check PASS, capability-coverage --check PASS; fix clippy-ratchet d2881bf (bool_assert_comparison+collapsible_if en source); receipts bld rust pipelinek quick+contracts SUCCESS para HEAD+tree (NOT_RUN opensandbox-provider-tests 0/16 sin TASK189_TEST_OPENSANDBOX_URL); push ff HEAD:main verificado origin/main=d2881bf
<!-- SECTION:FINAL_SUMMARY:END -->
