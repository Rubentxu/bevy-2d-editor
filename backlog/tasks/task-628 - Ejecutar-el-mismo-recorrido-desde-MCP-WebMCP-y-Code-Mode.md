---
id: TASK-628
title: Ejecutar el mismo recorrido desde MCP, WebMCP y Code Mode
status: Done
assignee: []
created_date: '2026-12-27T20:18:14Z'
updated_date: '2026-12-27T23:16:29Z'
labels: []
dependencies:
  - TASK-627
  - TASK-601
  - TASK-605
priority: high
ordinal: 628000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
AF-03 · Traducir el contrato de sesión a adaptadores finos y lotes limitados. Mantener código de agente fuera del bucle de juego.
adaptadores de sesión y permisos efectivos
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-588, TASK-589
R17 logs/agentic-real.log y prueba conectada por superficie.
Fuente: Bevy-2D-R22-Rust.zip (AF-03), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ejercicio de lectura, acción, espera y cancelación en cada host disponible con recibo final equivalente.
- [ ] #2 Sin host local o proveedor autorizado se informa del bloqueo sin simular éxito ni ampliar permisos.
- [ ] #3 Guardar revisión y coste de llamadas. El usuario ve la operación del agente, puede detenerla y recuperar el foco.
- [ ] #4 Operaciones ordinarias por lotes de datos validados en Rust, sin arrancar Node. Separar ejecución de código aislado de los lotes. Mantener permisos, cancelación y presupuestos.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
El mismo recorrido (lectura→acción→espera→cancelación) corre en MCP, WebMCP y Code Mode sobre el contrato único de TASK-627, con adaptadores finos: catálogo con 7 runtime.* (golden regenerado 123→130), runtime.batch validado en Rust antes de ejecutar (≤100 ops, ≤10k ticks, parada por error/cancel/presupuesto) y call_cost persistido en sesión e inspect; MCP deriva herramientas del catálogo con hilo ejecutor propio y la sidecar gana POST /v1/runtime/dispatch (runtime.export→400); WebMCP con ejecutor HTTP perezoso y host_unavailable tipado sin host. Antes: MCP sin runtime.* (unknown tool) y Code Mode en exit 8. Después: snapshots idénticos en los tres hosts (revision 3, tick_count 4, focus Player, coste registrado); sin host/proveedor, bloqueo tipado sin simular éxito ni ampliar permisos; lotes en Rust sin Node, separados de la ejecución aislada. Verificado supervisor: node-proofs quick exit 0 (WebMCP 392) y runtime_batch628 3/3. Commit 68611f7. NOT_RUN: OpenSandbox real (proveedor no escuchando; lane intacta y separada), WebMCP en Chrome 151 real (proof de socket real + sonda HTTP vivos en su lugar), cableado App.tsx del runtimeHostExecutor (seam listo, fuera de reserva).
<!-- SECTION:FINAL_SUMMARY:END -->
