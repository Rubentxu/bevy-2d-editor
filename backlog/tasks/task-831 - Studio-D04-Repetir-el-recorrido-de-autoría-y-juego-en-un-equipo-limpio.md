---
id: TASK-831
title: Studio D04 | Repetir el recorrido de autoría y juego en un equipo limpio
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:22:37Z'
updated_date: '2027-01-01T19:09:50Z'
labels:
  - studio-nativo
  - studio-d04
dependencies:
  - TASK-829
  - TASK-828
  - TASK-830
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - docs/distribution-plan.md
  - docs/studio-consolidacion/ROADMAP.md
  - docs/studio-consolidacion/paridad/D04.md
priority: high
ordinal: 831000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en validación independiente. Ejecutar sobre un solo candidato Linux optimizado sin cambiar código. Aplicar los recorridos E1–E4 completos y registrar los fallos en su tarea de origen. Sin certificación o publicación automática.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y informe por recorrido y destino con huellas de artefactos. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En equipo limpio crear sala, soltar PNG, colocar suelo y colisión, guardar, reabrir, jugar, detener y exportar sin terminal. Medir tiempo, pasos externos y ayuda. Abrir la copia editable en otro equipo.
- [ ] #2 Repetir E1–E4 con Islas y LUMI antes y después de reabrir. Comparar IDs, estado e imagen a pasos iguales en Play, arnés y juego cuando proceda. Contrastar fotogramas, evento y anclaje en el ejecutable real.
- [ ] #3 Separar arranque y calentamiento. En la misma GPU física, controlador, resolución y entradas, medir tres pasadas de 60 s por modo con paneles visibles, ocultos y juego solo. Informar mediana, p95, p99, tardíos, CPU, GPU y memoria.
- [ ] #4 Control negativo. Desconectar el clip, omitir rig o ignorar grafo en copias de control debe impedir un veredicto global positivo. Una ruta no ejecutada no se declara verificada.
- [ ] #5 Exigir resultados por criterio de interfaz, efecto, destino y revisión sin promediar fallos. Reproducir la primera divergencia con misma cámara y entrada. Un test de HTML no certifica el producto nativo.
- [ ] #6 Verificar en la revisión candidata las filas activas de D04 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar informe por recorrido y destino con huellas de artefactos y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T19:09:50Z

---

Claim mcode/task-831 base d7dea85: recorrido D04 en equipo limpio (perfiles desechables, canal nativo D03, empaquetado D01, export F9/gate D02, jugador separado). Solo consumo; huecos de produccion se documentan sin parchear.

---
<!-- COMMENTS:END -->
