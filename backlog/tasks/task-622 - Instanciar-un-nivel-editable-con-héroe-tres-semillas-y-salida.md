---
id: TASK-622
title: Instanciar un nivel editable con héroe, tres semillas y salida
status: To Do
assignee: []
created_date: '2026-12-27T20:17:07Z'
labels: []
dependencies:
  - TASK-621
  - TASK-613
priority: medium
ordinal: 622000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
KIT-03 · Derivar un blueprint parametrizado con slots para héroe, arte, recorrido y objetivo. Combinar generadores y prefabs mediante las recetas actuales.
Gallery, CharacterBlueprint, WorldStudio y Gameplay Lab
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-219, TASK-225, TASK-229, TASK-241, TASK-255
Caso de entrenamiento y R20/ENTREGA.md.
Fuente: Bevy-2D-R22-Rust.zip (KIT-03), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cambiar apariencia y regenerar con semilla fija no borra ajustes manuales. Validar referencias de atlas, rig, animación y tilemap tras guardar.
- [ ] #2 El nivel incluye una ruta de victoria y otra de derrota. Las dos se pueden repetir en la galería y el ejecutable.
- [ ] #3 La salida responde una vez al total confirmado de semillas. No contar dos veces el mismo evento.
<!-- AC:END -->
