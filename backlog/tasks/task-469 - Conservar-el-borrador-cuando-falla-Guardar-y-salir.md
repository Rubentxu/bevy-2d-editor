---
id: TASK-469
title: Conservar el borrador cuando falla Guardar y salir
status: Done
assignee: []
created_date: '2026-12-26T09:48:57Z'
updated_date: '2026-12-26T10:03:05Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:frontend
  - clase:task
  - oleada:r9-mantenibilidad
dependencies: []
priority: high
type: task
ordinal: 469000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-A · TASK-28, TASK-122. useCodeFiles.save, CodeEditor y App. La continuación solo se autoriza tras confirmar el borrador activo. Revisar guardar.patch. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado A y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Un rechazo, una excepción o editor no registrado mantienen diálogo, texto y destino con una causa visible
- [x] #2 Un cambio durante la escritura impide salir y conserva la diferencia frente al texto realmente guardado. Probar también el retorno al texto anterior y dos guardados solapados
- [x] #3 Guardar correctamente navega una vez y conserva el texto al reabrir. Ctrl+S informa de fallos sin rechazo sin tratar. Verificar en navegador
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre a55d1d5 (worker: spec focal 6 passed con inyeccion real en write_source_file, regresion journey TASK-28 verde). Causa raiz: useCodeFiles.save resolvia siempre (setError sin lanzar) y App envolvia con ?. opcional, asi el guard de salida nunca frenaba; ahora save estricto confirma foto escrita y texto vivo por contenido, solapados serializados con dedup, tipo compartido CodeEditorActions una vez. Editor no registrado no alcanzable por UI: cubierto por guard en App e inspeccion, declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
