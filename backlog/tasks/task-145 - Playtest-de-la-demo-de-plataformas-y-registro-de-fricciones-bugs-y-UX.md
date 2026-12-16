---
id: TASK-145
title: Playtest de la demo de plataformas y registro de fricciones, bugs y UX
status: In Progress
assignee: []
created_date: '2026-12-16T14:54:14Z'
updated_date: '2026-12-16T15:34:20Z'
labels:
  - demo
  - ux
  - qa
dependencies:
  - TASK-144
priority: high
ordinal: 145000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Depende de la demo de TASK-144. Jugar la demo de verdad (Play en el editor y, si el flujo lo permite, exportacion/harness): recorrer el nivel completo, intentar saltos dificiles, caidas, limites del mapa; registrar por friccion/bug/carencia: pasos exactos, evidencia (captura/video frames), severidad y si bloquea terminar el nivel. Evaluar tambien el flujo de vuelta al editor (parar Play, editar tras jugar, guardar/recargar la demo). Salida: registro de playtest en /tmp/demo-plataformas/ con tabla de hallazgos; sin tocar producto.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Recorrido completo intentado con registro de cada friccion/bug con evidencia y severidad
- [ ] #2 Flujo jugar->parar->editar->guardar->recargar verificado con evidencia
- [ ] #3 Cero ediciones de producto
<!-- AC:END -->

## Metodo ux-research (anadido 2026-12-16)
- Primer uso como persona nueva: primer intento solo con la GUI visible (sin leer specs/codigo para saber el camino); conservar primera eleccion, primer desvio, ayudas y resultado. Declarar conocimiento previo.
- Separar intento inicial de intento asistido (diagnostico autorizado despues). Verificar el resultado independientemente del anuncio de exito (persistencia real tras recargar, estado real tras Play).
- Para lienzo/gestos/reproduccion: observar tiempos y respuesta del canvas al jugar (lente de tiempo y lienzo de la skill).
- Entrega: que ayudo y que dificulto conseguir el objetivo, distinguiendo observado/inferido/pendiente; nada inventado para rellenar.
