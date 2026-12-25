---
id: TASK-189
title: Code Mode con OpenSandbox efectivo
status: Done
assignee: []
created_date: '2026-12-23T17:10:20Z'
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
ordinal: 189000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Integrar proveedor OpenSandbox mediante API/SDK oficial, conservar presupuestos y autorización del dominio; eliminar ejecución no confiable directa en host.

Anclajes: crates/editor-application/src/bin/editor-code-mode.rs.

Sucesora propuesta de TASK-177 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: crates/editor-application/src/bin/editor-code-mode.rs.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B03 de bevy2d-agent-first-r2.zip (proposals/B03.md, intake.json). La clave B03 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Proveedor real probado con límites de recursos, aislamiento de datos y red, cancelación y limpieza; ausencia del proveedor rechaza ejecución; credenciales de control fuera del sandbox; pruebas defensivas con recursos sintéticos y sin servicios externos.
- [x] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Code Mode ejecuta programas no confiables DENTRO de OpenSandbox real (servidor local 1.3.1 desde cache uv + imagenes execd/egress 1.3.0 ya presentes, cero descargas; procedimiento reproducible en docs/code-mode-opensandbox.md): el binario reescrito es cliente HTTP std-only de la API oficial, crea un sandbox por ejecucion con limites CPU/memoria, TTL, egress deny-all y entorno vacio, ejecuta Node dentro y puentea por ficheros al MCP del host conservando allowlist, confinamiento de rutas y presupuestos en el host. El camino Node-directo en host queda ELIMINADO: sin proveedor configurado/alcanzable la ejecucion se rechaza (provider_unavailable exit 9, probado siempre-activo). Verificacion del supervisor: reejecutados fail_closed PASS 2/2 y, levantando su propio servidor local en 18089 segun el runbook, composed_program_creates_and_validates_scene PASS 1/1 con GET /sandboxes vacio despues; servidor parado, puerto libre y cero contenedores residuales (diff antes/despues vacio, ajenos intactos). Commit 89a0bdf en main local, sin push. LIMITES: cliente HTTP plano loopback (rechaza no-http); despliegue multi-tenant/remoto NOT_RUN fuera de alcance; agent-journey marca modify-codemode NOT_RUN sin URL de proveedor.
<!-- SECTION:FINAL_SUMMARY:END -->
