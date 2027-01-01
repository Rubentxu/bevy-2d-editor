---
id: TASK-822
title: Studio E3-01 | Editar y reproducir un clip con eventos
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:20:29Z'
updated_date: '2027-01-01T07:03:41Z'
labels:
  - studio-nativo
  - studio-e3-01
dependencies:
  - TASK-820
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - frontend/src/components/Inspector/AnimationClipSection.tsx
  - crates/editor-bevy/src/native_sprite_projection.rs
  - docs/studio-consolidacion/prototipos/index.html#animacion
  - docs/studio-consolidacion/paridad/E3-01.md
priority: medium
ordinal: 822000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en animación. Trabajar con una hoja existente, sin exigir el empaquetador. Compartir selección y transporte con Rigging. Separar reproducción previa de Play global.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y secuencia temporal esperada y eventos observados. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Crear y nombrar un clip, ordenar cuadros, ajustar duración, bucle y marcador. Guardar y reabrir mantiene orden y tiempos. Deshacer y rehacer una edición conserva el resto.
- [ ] #2 Con dos actores y Correr en bucle de 12 cuadros de tres ticks observar índices 0, 1, 11, 0 en ticks 0, 3, 35, 36. Verificar paso una vez por cruce y actor. Pausar en un solo cuadro.
- [ ] #3 Inicio, pausa, búsqueda y avance muestran el cuadro correcto. Verificar el primer evento en su tick y una sola emisión por cruce al reproducir. Buscar en pausa no dispara acciones de juego.
- [ ] #4 Control negativo. Un clip corrupto o celda inexistente muestra ID y campo en vez de vaciar la lista. El resto del documento sigue disponible.
- [ ] #5 Dar nueve ticks al primer cuadro de Correr. El ciclo pasa de 36 a 42 ticks a 60 Hz. Distinguir velocidad de vista y tiempo de autoría. Leer clips uniformes antiguos y rechazar la conversión silenciosa a duración media.
- [ ] #6 Verificar en la revisión candidata las filas activas de E3-01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar secuencia temporal esperada y eventos observados y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T07:03:41Z

---

Claim mcode-822: base dc238f9 origin/main. Terreno: dominio clips + RigStudio/animacion y proyeccion nativa; sin tocar studio.rs play-window, atlas/sprite E2 ni loader/game_plan. Objetivo AC1-5 dominio+transporte/eventos/duracion variable por cuadro con compat uniforme; ventanas Bevy vivas NOT_RUN si no inyectables.

---
<!-- COMMENTS:END -->
