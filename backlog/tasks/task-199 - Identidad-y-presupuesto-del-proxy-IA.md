---
id: TASK-199
title: Identidad y presupuesto del proxy IA
status: Done
assignee: []
created_date: '2026-12-23T17:11:47Z'
updated_date: '2026-12-25T09:19:26Z'
labels:
  - agent-first
  - r2
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 199000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Conservar hardening existente y validar identidad de sesión y consumo acumulado.

Anclajes: crates/ai-proxy/src/server.rs; handlers/propose.rs.

Sucesora propuesta de TASK-184 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: crates/ai-proxy/src/server.rs; handlers/propose.rs.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B13 de bevy2d-agent-first-r2.zip (proposals/B13.md, intake.json). La clave B13 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Pruebas con proveedor falso demuestran autorización y límites; sin llamadas de pago; configuración restrictiva y errores estructurados.
- [x] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Identidad de sesion real en el proxy IA resolviendo la tension TASK-184: token efimero de sesion (256 bits, solo memoria, nunca persistido ni logueado) emitido por GET /v1/session exigiendo cabecera que fuerza preflight CORS, presentado en X-AI-Session; la GUI lo obtiene perezosamente y lo cachea con reintento tras 401 (mismo endpoint/puerto; typecheck frontend PASS reejecutado por el supervisor). El modo solo-loopback+Host queda como opt-in explicito AI_PROXY_ALLOW_ANONYMOUS_LOCAL=1, nunca default. Presupuesto acumulado por sesion y global (llamadas reservadas antes del proveedor; tokens cuando el proveedor devuelve usage, con nuevo parseo en el cliente) con topes fail-closed configurables (200/sesion, 1000 globales, 2M/10M tokens, TTL 12h, vida del proceso sin capa de estado reutilizable que persistir). Evidencia con proveedor falso reejecutada por el supervisor con bld: cargo test -p ai-proxy PASS 104/104 — sin token/forjado 401 con hits=0, presupuesto de llamadas y de tokens 429 sin tocar proveedor, global entre sesiones 429, emision sin cabecera 403, opt-in anonimo 200 local/403 Host extranjero, centinela fuera de respuestas; sin regresion en 413/429-concurrencia/timeout/redaccion. Commit 4511aee en main local, sin push. LIMITES declarados en codigo: un proceso local no-navegador puede acunar sesion (mismo limite de confianza que loopback, acotado por presupuesto); el tope de tokens puede excederse en el usage de la ultima llamada en curso; e2e frontend NOT_RUN por recursos.
<!-- SECTION:FINAL_SUMMARY:END -->
