---
id: TASK-590
title: >-
  Validar los ocho niveles con gravedad y entradas jugables de la campaña
  exportada
status: Done
assignee: []
created_date: '2026-12-27T14:56:26Z'
updated_date: '2026-12-27T21:07:42Z'
labels: []
dependencies:
  - TASK-579
  - TASK-582
  - TASK-583
  - TASK-584
priority: medium
ordinal: 590000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-15 · El solver original solo asciende. Los scripts previos acreditan únicamente el perfil legacy.
Revisión TASK-569. Mantener campañas históricas y añadir caso nuevo solo si su alcance excede la tarea.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-569, TASK-555, TASK-559, TASK-565, TASK-566, TASK-568, TASK-571
Ocho resultados con hashes y primera divergencia. Reconciliar AC antiguos sin sustituirlos por esta propuesta.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-15), integración 2026-12-27 sobre a896843. Revisión/sucesora de TASK-569 (Done, no reabrir): reconciliar sus AC originales con esta propuesta y conservar la ficha histórica.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Fijar escena, recursos y controlador de cada nivel. Recalcular rutas y ajustar geometría con semilla y motivo si es necesario. Preservar fixtures de los ocho recorridos históricos.
- [ ] #2 Jugar los ocho niveles en el mismo paquete sin runner externo. Comparar Play, SDK, nativo y replay con entradas por tick. Una persona prueba salto, fallo, reinicio y transición sin scripts.
- [ ] #3 Probar pérdida por enemigo y puerta bloqueada sin todas las semillas. Verificar que cambiar un recurso invalida solo la evidencia afectada. Registrar tiempos y fallos antes de ampliar campaña.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:42Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN. AC2-AC3 sin marcar: partida humana sin scripts NOT_RUN declarada y plantilla auditada pre-TASK-583; invalidación selectiva solo evidenciada en nivel-3. No reabrir: seguimiento UAT humano creado. Reconciliación TASK-608.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Campaña gravedad nueva (examples/lumi/campana/gravedad/, fixtures TASK-569 intactos): PlayerController+PlatformProfile+PlatformCollider por nivel, escenas regenerables byte-idénticas (generar.py --check), ajustes de geometría con motivo (n2, n5). PASS en 4 rutas x8 niveles (sdk/replay/paquete idénticos sin divergencia; ventana viva por timeout; cadena in-engine 8 RESULT+7 ADVANCE+COMPLETE 8/8). Sondas: salto (ápex), lose_enemy, puerta bloqueada 2/3, reinicio; mutación acotada a nivel-3. Play GUI por persona NOT_RUN con equivalente automatizado declarado. Verificado supervisor: node scripts/validar-campana-590.mjs exit 0 verdict=PASS (64.7s, rerun propio). Commit 86a285c. Plantilla usada: target/debug/play-window (release anterior a TASK-583, declarado).
<!-- SECTION:FINAL_SUMMARY:END -->
