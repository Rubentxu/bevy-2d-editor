---
id: TASK-427
title: Gateway tipado y decodificación fiable
status: Done
assignee: []
created_date: '2026-12-25T17:38:00Z'
updated_date: '2026-12-25T19:15:14Z'
labels:
  - deuda-tecnica
  - consolidacion-r6
  - area:frontend
  - clase:task
  - oleada:consolidacion-r6
dependencies: []
priority: high
type: task
ordinal: 427000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
DT-R6-08/09/10: inferir argumentos y retornos de WindowWithBridge; consolidar invocación y decodificación sin borrar diferencias legítimas de formatos. Caracterizar consumidores legacy antes de migrar.
Reconciliar por responsabilidad y AC con tablero/ramas activas; si equivalente ya verificado, omitir; si parcial, refinar por CLI sin reducir aceptación.
Reserva: Frontend Gateway
Referencias: frontend/src/services/bridge-call.ts:22-49, frontend/src/services/EditorGateway.ts:911-974, frontend/src/services/EditorGateway.ts:1162-1232
Antecedentes: TASK-336, TASK-403
Verificación: TypeScript, Node y testigo WASM focal
Sucesora residual de TASK-336, TASK-403 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Pruebas de compilación rechazan argumentos y retornos incompatibles; migrar un flujo representativo y conservar API pública.
- [x] #2 Respuestas JSON inválidas o de forma incompatible producen error explícito; texto y objetos JS válidos conservan contrato.
- [x] #3 Runner Node existente verifica errores y paridad WebMCP; sin segundo catálogo de contratos.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 errores y node-proofs PASS (WebMCP 136 + bridge-call 33 aserciones) sobre 9b546f0. BridgeArgs/retornos inferidos desde WindowWithBridge (inferencia completa viable, @ts-expect-error reales en el proof); lane Playground migrada con API publica intacta; decodeBridgeResult unico con formatos json/json-or-js/text/void y error explicito ante JSON invalido o forma incompatible (nunca vacio silencioso). Residuales declarados: seams dinamicos asset/logic con cast confinado, get_scene_snapshot string, WebMCP real NOT_RUN (fake modelContext), enterPlayMode void sin consumidores.
<!-- SECTION:FINAL_SUMMARY:END -->
