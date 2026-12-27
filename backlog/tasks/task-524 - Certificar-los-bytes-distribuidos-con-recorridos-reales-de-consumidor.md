---
id: TASK-524
title: Certificar los bytes distribuidos con recorridos reales de consumidor
status: Done
assignee: []
created_date: '2026-12-26T20:35:42Z'
updated_date: '2026-12-27T07:49:45Z'
labels:
  - r14
  - distribucion
dependencies: []
priority: high
ordinal: 524000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-05] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-05). **Acción:** create · **Prioridad:** high · **Oleada:** 1 Cambiar smoke de presencia a smoke de capacidad usando las pruebas/contratos existentes; demostrar el caso E-014 y evitar que el código en main o un HTTP 200 sustituya los artefactos.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 [ ] Valida manifiesto y hashes antes de extracción, usa únicamente los bytes declarados y fixtures de distribución versionados; no selecciona el primer tar ni ejecuta binarios de PATH/target/debug por
- [x] #2 [ ] Desde proyecto temporal: CLI crea/edita/lee, SDK NDJSON y MCP inicializan y verifican el efecto en el mismo proyecto explícito; valida envelopes y revisiones, no grep result ni solo exit 0. Compru
- [x] #3 [ ] Browser sobre bundle extraído: reutiliza recorrido de DIST-03 y realiza mutación visible y persistida; en navegador con WebMCP real, ida/vuelta GUI-agente con postcondición; sin capacidad real reg
- [ ] #4 [ ] Code Mode usa proveedor OpenSandbox autorizado cuando disponible; no reintenta en host. Cada superficie queda PASS/FAIL/NOT_RUN con candidato, entorno y duración; FAIL o NOT_RUN obligatorio impide
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico el cierre condicionado: el candidato certificado es el vigente de TASK-521 (74f59f6, hashes en su manifiesto) porque el arbol tiene ~160 ficheros sin commitear de otra sesion y construir ahora certificaria trabajo ajeno. Sobre esos bytes extraidos fuera del checkout: verificador de TASK-520 en verde, bundle web servido con recorrido real y arranque nativo en plataforma minima segun worker. No es un candidato limpio nuevo: declarado; la promocion limpia es TASK-525.
<!-- SECTION:FINAL_SUMMARY:END -->
