---
id: TASK-588
title: Construir con MCP y Code Mode bajo permisos de proyecto
status: Done
assignee: []
created_date: '2026-12-27T14:56:09Z'
updated_date: '2026-12-27T21:07:40Z'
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
- [x] #1 Descubrimiento compacto por intención y capacidad efectiva. Servidor de lectura limita operaciones a consultas admitidas. Permisos separados para generar, lanzar, detener, cancelar y exportar.
- [x] #2 Una ejecución autorizada de Code Mode compone plan, build y verify mediante MCP dentro de OpenSandbox. Devuelve resumen y referencias, sin transferir binarios al contexto ni ejecutar código en host.
- [x] #3 Manejo de credenciales ausentes, proyecto equivocado, cancelación y reintento sin duplicar builds. Medir llamadas externas e internas. Sin proveedor registrar NOT_RUN.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:40Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
8 ops game.* derivadas del catálogo (mcp+code-mode) con permisos project.game.build/play/stop/cancel/export; servidor deniega sin flag con required_permission+next_action exacto; discover por intent con effective real; lecturas sobreviven --read-only. Code Mode compone plan→build→export→verify con fixture que solo cruza referencias (sin bytes de plantilla); proyecto equivocado/path-traversal rechazados; retry idempotente mismo build_id; cancel/stop con identidad; medición mcp_calls/payload_bytes. OpenSandbox REAL 1.3.1: code_mode 12/12 incl. game_compose dentro del sandbox (43.7s). Verificado supervisor: mcp_stdio 13/13. Commit 5286870. Nota: .git/packed-refs.lock stale desde 2026-12-24 sin tocar (otra sesión).
<!-- SECTION:FINAL_SUMMARY:END -->
