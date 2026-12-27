---
id: TASK-622
title: Instanciar un nivel editable con héroe, tres semillas y salida
status: Done
assignee: []
created_date: '2026-12-27T20:17:07Z'
updated_date: '2026-12-27T23:14:08Z'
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

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Nivel editable desde blueprint con slots (héroe=Character Blueprint, arte=atlas+tileset World Studio, recorrido=fragmento+World Studio, objetivo=Gameplay Lab semillas×3+Door coste 3), reutilizando recetas existentes y la superficie TASK-620 sin tocar core. Verde: regenerar 2× con semilla 42 preserva ajustes manuales (tintes, accesorios, skin, clip idle, celda pintada) con bytes idénticos; tras guardar/reabrir, atlas/rig/clips/tilemap válidos; rutas de victoria (win 3/3 ticks 36) y derrota (lose_hazard, exit 1) repetibles en galería y en play-scene con RESULT idéntico; salida con gate por conjunto de ids (duplicado cuenta 1, respuesta única, reintentos YaAbierta). Verificado supervisor: nivel622 5/5. Commit 2a3059e (incluye pins de corpus gallery 4→5). NOT_RUN: ventana interactiva/play-window y panel web de galería (ruta ejercitada in-process); terreno World Studio no cableado a colliders (referencia tilemap); muestreo de atlas en pantalla (placeholder C14); R20/ENTREGA.md no existe en el repo.
<!-- SECTION:FINAL_SUMMARY:END -->
