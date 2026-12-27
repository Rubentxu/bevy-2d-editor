---
id: TASK-603
title: Mostrar en Export Game cómo obtener el identificador real
status: To Do
assignee: []
created_date: '2026-12-27T20:14:19Z'
labels: []
dependencies: []
priority: medium
ordinal: 603000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-06 · Evitar buscar una propiedad inexistente y distinguir preparar de ejecutar.
BuildExportDialog.tsx
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-586, TASK-582
R17 · export-help.patch, logs/dialogs.mjs y tests/task586-build-export.spec.ts.
Fuente: Bevy-2D-R22-Rust.zip (L17-06), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El texto guía al recibo del build o al SHA-256 de los bytes de BUILD-INFO.json.
- [ ] #2 La orden mostrada exporta ese build y verifica el archivo. Un ID ajeno falla sin sustituir el último export válido.
- [ ] #3 Cuando no hay host, el botón de Build explica que prepara una descarga. Escape devuelve el foco y el teclado permite copiar.
<!-- AC:END -->
