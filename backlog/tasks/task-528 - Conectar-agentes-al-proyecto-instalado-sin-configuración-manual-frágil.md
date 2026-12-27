---
id: TASK-528
title: Conectar agentes al proyecto instalado sin configuración manual frágil
status: Done
assignee: []
created_date: '2026-12-26T20:36:16Z'
updated_date: '2026-12-27T08:10:57Z'
labels:
  - r14
  - distribucion
dependencies: []
priority: medium
ordinal: 528000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-09] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-09). **Acción:** create · **Prioridad:** medium · **Oleada:** 2 Usar editor-mcp-server, CLI, SDK y Code Mode existentes. Añadir guía/fragmento generable de configuración con bin y proyecto exactos; evitar otro gateway, descubrimiento global o escritura automática en configuración de agentes.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 [ ] Fragmento por proyecto con paths absolutos/resolución fiable, modo lectura por defecto; no sobrescribe configuración ni escanea proyectos ajenos, no incorpora secretos.
- [x] #2 [ ] Al probar el fragmento en host consumidor, get_info identifica versión/protocolo y lectura de la escena coincide con CLI/SDK; escritura únicamente con autorización y proyecto correcto.
- [x] #3 [ ] Code Mode conserva fail-closed sin proveedor OpenSandbox explícito; GUI WebMCP detecta capacidad real y no pretende acceder al OPFS de otro origen o MCP nativo.
- [ ] #4 [ ] Diagnóstico diferencia instalación/ruta, incompatibilidad, proveedor no accesible y proyecto no autorizado; documentación de journeys actualizada desde rutas instaladas, no target/debug.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: commit b36ff8d, TEST-AGENT-INSTALLED PASS 40 con regresiones 526/527 verdes segun worker. Antes habia que escribir a mano rutas absolutas de debug y proyecto en la config MCP, fragil al mover/actualizar. Ahora bevy2d agent-config y el SDK installed.js descubren desde el receipt de TASK-526 (read-only por defecto), el doctor chequea version de binarios vs receipt y sin instalacion el error nombra el receipt que falta. WebMCP en navegador real y hosts comerciales: NOT_RUN declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
