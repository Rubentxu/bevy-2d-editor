---
id: TASK-606
title: Evitar una lectura completa de más al preparar LUMI
status: To Do
assignee: []
created_date: '2026-12-27T20:14:45Z'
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
