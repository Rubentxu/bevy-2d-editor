---
id: TASK-824
title: Studio E4-01 | Editar la pose del guardián mediante RigService
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:21:00Z'
updated_date: '2027-01-01T07:54:08Z'
labels:
  - studio-nativo
  - studio-e4-01
dependencies:
  - TASK-822
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-application/src/rig_service.rs
  - frontend/src/components/RigStudioPanel.tsx
  - examples/lumi/animacion-567.md
  - docs/studio-consolidacion/prototipos/index.html#rig
  - docs/studio-consolidacion/paridad/E4-01.md
priority: medium
ordinal: 824000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en rigging. Abrir rig_studio del guardián en E4. Reutilizar RigService, jerarquía, ranuras y transporte compartido. Conservar pesos, IK y pieles ya presentes.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y comparación de transformaciones locales y globales por instante. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Seleccionar un hueso en árbol o lienzo identifica la misma pieza. Separar pose base y clave. Cambiar rotación, traslación y escala en un instante actualiza la pose evaluada.
- [ ] #2 En Correr verificar pelvis (−1, −26), muñecas derecha (−17, −38) e izquierda (29, −32). Mover solo la derecha dos unidades, comprobar la izquierda al girar y volver a E3 en el mismo instante sin convertir la pista.
- [ ] #3 Cancelar descarta la previsualización. Confirmar una modificación, deshacer, rehacer y reabrir conserva los demás huesos, pesos, ranuras, restricciones y pieles.
- [ ] #4 Control negativo. Un ciclo de parentesco o referencia rota identifica el hueso e impide aplicar la operación sin corromper la pose válida.
- [ ] #5 Diferenciar reposo de clave local, invertir flexión y verificar longitudes en las cuatro cadenas. Ante un objetivo obligatorio fuera del alcance, informar distancia y no persistir la aproximación sin aceptación.
- [ ] #6 Verificar en la revisión candidata las filas activas de E4-01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar comparación de transformaciones locales y globales por instante y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T07:54:08Z

---

Claim mcode-824 (worktree /var/tmp/mcode-824, branch mcode/task-824, base origin/main ae8a69b). Terrain: RigStudio/domain rig + RigService; native studio window rows NOT_RUN until E1-03 surface integrates. Depends on E3-01 (TASK-822, pending on main; implementing against main, union on rebase).

---
<!-- COMMENTS:END -->
