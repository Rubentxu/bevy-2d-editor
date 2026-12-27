---
id: TASK-607
title: Reutilizar un único Player por revisión en las pruebas
status: To Do
assignee: []
created_date: '2026-12-27T20:14:54Z'
labels: []
dependencies: []
priority: medium
ordinal: 607000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-10 · Separar contratos TS, física sin pantalla y prueba gráfica final. Elegir la plantilla antes de solicitar una compilación.
tools/pipeline-inventory y scripts/build-game.sh
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-592, TASK-585, TASK-590
R17 · Contrastar selección focal y suite completa. El wrapper comprueba release antes de procesar --template.
Fuente: Bevy-2D-R22-Rust.zip (L17-10), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un --template válido no compila release adicional. Una plantilla no compatible se detecta antes de empaquetar.
- [ ] #2 Cambiar texto dispara prueba del diálogo. Cambiar física dispara los ocho diferenciales y los controles históricos. Modificar entrega ejecuta exportación limpia.
- [ ] #3 Registrar tiempo de cola, compilación y prueba por separado. Ante selección incierta ampliar cobertura. Conservar prueba integral al publicar.
- [ ] #4 Resolver plantilla explícita antes de Cargo. Comparar constructor sin defaults con el actual mediante comparar.sh y CI en instalación limpia.
<!-- AC:END -->
