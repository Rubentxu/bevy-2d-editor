---
id: TASK-145
title: Playtest de la demo de plataformas y registro de fricciones, bugs y UX
status: Done
assignee: []
created_date: '2026-12-16T14:54:14Z'
updated_date: '2026-12-25T09:19:18Z'
labels:
  - demo
  - ux
  - qa
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-144
priority: high
type: task
ordinal: 145000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Depende de la demo de TASK-144. Jugar la demo de verdad (Play en el editor y, si el flujo lo permite, exportacion/harness): recorrer el nivel completo, intentar saltos dificiles, caidas, limites del mapa; registrar por friccion/bug/carencia: pasos exactos, evidencia (captura/video frames), severidad y si bloquea terminar el nivel. Evaluar tambien el flujo de vuelta al editor (parar Play, editar tras jugar, guardar/recargar la demo). Salida: registro de playtest en /tmp/demo-plataformas/ con tabla de hallazgos; sin tocar producto.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Recorrido completo intentado con registro de cada friccion/bug con evidencia y severidad
- [x] #2 Flujo jugar->parar->editar->guardar->recargar verificado con evidencia
- [x] #3 Cero ediciones de producto
<!-- AC:END -->

## Metodo ux-research (anadido 2026-12-16)
- Primer uso como persona nueva: primer intento solo con la GUI visible (sin leer specs/codigo para saber el camino); conservar primera eleccion, primer desvio, ayudas y resultado. Declarar conocimiento previo.
- Separar intento inicial de intento asistido (diagnostico autorizado despues). Verificar el resultado independientemente del anuncio de exito (persistencia real tras recargar, estado real tras Play).
- Para lienzo/gestos/reproduccion: observar tiempos y respuesta del canvas al jugar (lente de tiempo y lienzo de la skill).
- Entrega: que ayudo y que dificulto conseguir el objetivo, distinguiendo observado/inferido/pendiente; nada inventado para rellenar.

## Cierre (supervisor, 2026-12-16)
- Registro: /tmp/demo-plataformas/playtest/PLAYTEST.md (capturas initial/assisted, sondas, logs). Solo lectura, cero commits.
- Intento inicial ciego a FRICTION/codigo: Play y animaciones al primer intento; NINGUN input (flechas, WASD, Space, arrastre) movio al jugador; Load Project no abre el proyecto del repo ("project.json not found", sin selector) — no hay ruta GUI para abrir la demo.
- Fase asistida: confirmadas las 4 causas del constructor en codigo; matiz nuevo: platformer_jump solo escucha Space (ni siquiera hay grafo lateral); Cheat Sheet promete WASD en Play inerte; Open Logic abre Choose a Recipe en vez del grafo enlazado; FPS/metricas 0 en Play (rAF real 3.22fps SwiftShader; GPU pendiente). Persistencia verificada por snapshot (editar/deshacer/guardar/recargar: real).
- Contaminacion declarada: leyo README de la demo antes del primer intento.
