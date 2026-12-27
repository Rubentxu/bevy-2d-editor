---
id: TASK-618
title: Evitar reconstrucciones por preferencias visuales del editor
status: To Do
assignee: []
created_date: '2026-12-27T20:16:30Z'
labels: []
dependencies: []
priority: medium
ordinal: 618000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-17 · Dos entradas iguales salvo la mención de dock-prefs.json en la lista de excluidos generaron huellas de plan distintas. El recibo de entrega está dentro de data.
game_plan.rs, game_build.rs y build-export-handoff.ts
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-585, TASK-586, TASK-589
R17 · logs/identidad.json y GUI frente a API Rust. Separar procedencia de datos consumidos al jugar.
Fuente: Bevy-2D-R22-Rust.zip (L17-17), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Excluir el recibo de transferencia del plan jugable y del paquete. Conservar su trazabilidad externa.
- [ ] #2 Mismas escenas y opciones con o sin preferencias de panel generan la misma identidad jugable. Cambiar una escena la invalida.
- [ ] #3 Reportar si Play usó una instantánea normalizada o la última escena guardada. Verificar los valores físicos tras normalizar.
<!-- AC:END -->
