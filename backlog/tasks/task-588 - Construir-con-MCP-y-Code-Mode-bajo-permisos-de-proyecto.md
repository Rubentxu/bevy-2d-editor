---
id: TASK-588
title: Construir con MCP y Code Mode bajo permisos de proyecto
status: To Do
assignee: []
created_date: '2026-12-27T14:56:09Z'
labels: []
dependencies:
  - TASK-587
priority: high
ordinal: 588000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-11 · Ofrecer composición eficiente sin multiplicar implementaciones ni ampliar permisos implícitos.
Adaptador MCP, allowlist derivada y SDK de Code Mode.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-176, TASK-177, TASK-185, TASK-189, TASK-195, TASK-238, TASK-330, TASK-524
Prueba MCP real en dos proyectos y prueba Code Mode con proveedor. Comparar recibos con CLI y SDK.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-11), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Descubrimiento compacto por intención y capacidad efectiva. Servidor de lectura limita operaciones a consultas admitidas. Permisos separados para generar, lanzar, detener, cancelar y exportar.
- [ ] #2 Una ejecución autorizada de Code Mode compone plan, build y verify mediante MCP dentro de OpenSandbox. Devuelve resumen y referencias, sin transferir binarios al contexto ni ejecutar código en host.
- [ ] #3 Manejo de credenciales ausentes, proyecto equivocado, cancelación y reintento sin duplicar builds. Medir llamadas externas e internas. Sin proveedor registrar NOT_RUN.
<!-- AC:END -->
