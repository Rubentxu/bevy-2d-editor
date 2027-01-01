---
id: TASK-821
title: Studio E2-02 | Reempaquetar el atlas y conservar referencias de clips
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:20:16Z'
updated_date: '2027-01-01T06:22:40Z'
labels:
  - studio-nativo
  - studio-e2-02
dependencies:
  - TASK-820
  - TASK-799
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - frontend/src/components/AtlasStudioPanel.tsx
  - crates/editor-application/src/scene_cli/atlas_sprite.rs
  - docs/studio-consolidacion/prototipos/index.html#arte
  - docs/studio-consolidacion/paridad/E2-02.md
priority: medium
ordinal: 821000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en atlas. Dentro de E2 reutilizar atlas.pack, pivotes y dependencias de B05. Probar con dos piezas y un clip ya existente, sin exigir interfaz de clips.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y mapa de celdas, referencias y hashes tras deshacer. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cambiar dimensiones y pivote de la mano muestra recorte, relleno, página, usos y clips afectados antes de confirmar. Reempaquetar conserva IDs, tiempos y eventos.
- [ ] #2 En Correr editar un píxel y mover +2 px el pivote X de la celda 24. Reubicar la celda y deshacer solo el empaquetado conserva ambas ediciones. Un recorte inválido deja la última salida válida.
- [ ] #3 Una única acción deshace fuente gestionada, pivote, páginas y referencias. Rehacer y reabrir produce los mismos rectángulos y textura visible en escena.
- [ ] #4 Control negativo. Un clip editado por otro cliente entre vista previa y confirmación fuerza reconciliación. Una pieza que no cabe informa el límite sin escribir páginas parciales.
- [ ] #5 Comparar recorte alfa con margen 0 y 2. Reconstruir cada celda incluido el desplazamiento del pivote, comprobar no solapamiento, ocupación y límites. No exigir un algoritmo de empaquetado concreto.
- [ ] #6 Verificar en la revisión candidata las filas activas de E2-02 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar mapa de celdas, referencias y hashes tras deshacer y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
author: mcode-goal
created: 2027-01-01T06:22:40Z

---

Claimed in worktree /var/tmp/mcode-821 branch mcode/task-821 at dc238f9 (origin/main); implementing AC1-6 E2-02 atlas repack preserving clip references. E2-01/TASK-820 integrating in parallel (mcode-820); implementing against current main, rebase-ready union.

---
<!-- COMMENTS:END -->
