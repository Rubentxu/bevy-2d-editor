---
id: TASK-606
title: Evitar una lectura completa de más al preparar LUMI
status: Done
assignee: []
created_date: '2026-12-27T20:14:45Z'
updated_date: '2026-12-27T21:06:31Z'
labels: []
dependencies:
  - TASK-601
priority: medium
ordinal: 606000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-09 · Reutilizar la primera captura de la misma solicitud para plan y empaquetado. Conservar comprobación de deriva final.
servicios webmcp-build y build-export-handoff
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-585, TASK-589
R17 · logs/ui-lumi.mjs. Medir bytes y duración con la misma fuente de 25 archivos, diez repeticiones en frío y caliente por separado.
Fuente: Bevy-2D-R22-Rust.zip (L17-09), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Con igual revisión y opciones, WebMCP realiza como máximo 50 lecturas de contenido frente a 75 y entrega el ZIP esperado.
- [ ] #2 Una edición intermedia sigue bloqueando la entrega fijada. No mantener caché entre proyectos.
- [ ] #3 Publicar mediana y p95, sin atribuir a los tiempos el porcentaje de bytes ahorrado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
prepare captura una sola vez por solicitud (snapshot local, sin caché entre solicitudes/proyectos): 150→50 lecturas de contenido (captura 25 + relectura verify 25, que sigue siendo la comprobación final de deriva de TASK-601); el 75 de R17 era el slice plan+empaquetado directo, plan sigue en 50. ZIP idéntico al builder directo (mismo sha256/bytes); edición mid-build → revision_conflict con cero descargas. Tiempos n=10 (fake en memoria, sin atribuir ahorro de bytes a tiempos): frío mediana 2.98ms p95 3.53ms; caliente 2.99/3.26ms. Verificado supervisor: node-proofs quick exit 0, WEBMCP PASS 359 aserciones. Commit c4279f5. NOT_RUN: logs/ui-lumi.mjs de R17 no existe en este checkout (reproducida su forma de fuente en el proof); evidencia CDP en navegador real no ejecutada.
<!-- SECTION:FINAL_SUMMARY:END -->
