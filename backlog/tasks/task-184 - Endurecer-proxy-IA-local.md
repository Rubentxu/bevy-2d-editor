---
id: TASK-184
title: Endurecer proxy IA local
status: Done
assignee: []
created_date: '2026-12-23T14:41:16Z'
updated_date: '2026-12-25T09:19:30Z'
labels:
  - agent-first
  - delivery:core
  - area:rust
  - clase:enhancement
  - oleada:agent-first
  - sin-hito
dependencies: []
priority: high
type: enhancement
ordinal: 184000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Validar configuración restrictiva, identidad local, límites de consumo y concurrencia; conservar loopback y secretos en servidor.
Anclajes: crates/ai-proxy/src/server.rs; config.rs; main.rs.
Reconciliar antes de crear: TASK-55. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A14 de bevy2d-agent-first-backlog.zip (proposals/A14.md, intake.json). La clave A14 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Pruebas locales con proveedor falso demuestran configuración inválida rechazada y límites efectivos; ninguna llamada de pago.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Endurecimiento del proxy IA local tras auditoria: la config pasa a fail-closed estricta (rechaza clave ausente/vacia, puerto 0/invalido, origenes vacios o *, modelo vacio, URL sin esquema y bind no-loopback salvo opt-in explicito; antes varios valores invalidos caian a defaults silenciosos y CORS podia caer a Any). Nuevos limites con defaults sanos: cuerpo 4MiB (413), concurrencia 4 con semaforo (429 sin encolar llamadas de pago), timeout upstream configurable; errores upstream redactados y truncados (secreto centinela nunca aparece en respuestas); guarda de Host local anti DNS-rebinding como segunda barrera tras el bind loopback, sin token para no romper el contrato del frontend local. Evidencia reejecutada por el supervisor con bld: cargo test -p ai-proxy PASS 92/92 (71 lib + 7 hardening + 14 integracion) con proveedor falso en loopback efimero, cero llamadas reales; arranque con PORT=0 rechazado. Commit e871ad4 en main local, sin push. Limites: 413 JSON solo con Content-Length (chunked lo corta axum en texto plano); la guarda de Host no autentica procesos locales no-navegador.
<!-- SECTION:FINAL_SUMMARY:END -->
