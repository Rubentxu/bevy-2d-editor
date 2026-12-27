---
id: TASK-566
title: Reducir una regresión procedural hasta obtener su ejemplo mínimo
status: In Progress
assignee: []
created_date: '2026-12-27T08:58:53Z'
updated_date: '2026-12-27T11:31:17Z'
labels:
  - r15
  - lumi
dependencies: []
priority: medium
ordinal: 566000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[LUMI-12|] Propuesta R15 LUMI (paquete Bevy-2D-R15-LUMI-backlog.zip, /tmp/r15/tarjetas.md#LUMI-12; objetivo en /tmp/r15/objetivo.md, encaje en /tmp/r15/encaje.md). Antecedentes TASK-215, TASK-239, TASK-254, TASK-268, TASK-430 · GAME-05, GAME-09, GAME-21, GAME-22 Aumentar variedad sin multiplicar el coste de todas las builds. Casos de prueba generativos acotados del fragmento de plataformas. - [ ] Fijar receta y versión, variar un parámetro cada vez, verificar primero geometría y ruta alcanzable. Separar escena imposible de fallo del editor. - [ ] Reproducir con misma semilla, reducir entradas o entidades preservando causa y guardar la variante mínima. No modificar la referencia para que pase. - [ ] Ejecutar pequeña muestra por impacto y rotar resto en sesión exploratoria presupuestada. Sin bucle activo al agotar presupuesto. Semilla, parámetros, secuencia, primer tick y coste antes/después de reducción.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Fijar receta y versión, variar un parámetro cada vez, verificar primero geometría y ruta alcanzable. Separar escena imposible de fallo del editor.
- [ ] #2 Reproducir con misma semilla, reducir entradas o entidades preservando causa y guardar la variante mínima. No modificar la referencia para que pase.
- [ ] #3 Ejecutar pequeña muestra por impacto y rotar resto en sesión exploratoria presupuestada. Sin bucle activo al agotar presupuesto.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Iteracion LUMI-1 (TASK-558 H3): el generador platformer inalcanzable desde vacio (listGenerators=0, describeGenerator not_found, sin op de ejecutar generador en SDK); la regresion procedural incluye esa inalcanzabilidad como caso.
<!-- SECTION:NOTES:END -->
