---
id: TASK-628
title: Ejecutar el mismo recorrido desde MCP, WebMCP y Code Mode
status: To Do
assignee: []
created_date: '2026-12-27T20:18:14Z'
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
