---
id: TASK-601
title: Impedir que WebMCP entregue o verifique otra revisión
status: Done
assignee: []
created_date: '2026-12-27T20:14:02Z'
updated_date: '2026-12-27T21:01:01Z'
labels: []
dependencies: []
priority: high
ordinal: 601000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-04 · Respetar la revisión pedida incluso si hay edición durante el empaquetado.
frontend/src/services/webmcp-build.ts y sus pruebas
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-589
R17 · webmcp.patch y logs/ui-lumi.mjs. Ejecutar webmcp-adapter.test.ts.
Fuente: Bevy-2D-R22-Rust.zip (L17-04), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Si el ID indicado no existe se comunica el error y no se reutiliza el último. Omitirlo conserva el comportamiento documentado.
- [ ] #2 Cambiar project.json durante prepare con revisión fijada da revision_conflict y cero descargas.
- [ ] #3 Sin host no se ofrece ejecución. Dos preparaciones iguales con las mismas opciones dan los mismos bytes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Stale corregido con revalidación al responder en webmcp-build.ts (sin tocar el builder): prepare fijado con mutación mid-build → revision_conflict tipado y cero descargas (antes descargaba la revisión vieja, rojo reproducido); build.verify/cancel con id desconocido → not_found sin reutilizar el último paquete; status idle replantea en vez de citar lastPlan; doble colecta anti-phantom con revision_conflict si la fuente no se asienta; execute con deriva tampoco se presenta como éxito. Mutar y llamar plan devuelve la revisión nueva coherente (identity.revision==fingerprint, mismo snapshot que el planner directo). Verificado supervisor: node-proofs quick exit 0, WEBMCP PASS 336 aserciones; CDP real 2/2 con Chrome 161 (worker). Commit 1c63ee8.
<!-- SECTION:FINAL_SUMMARY:END -->
