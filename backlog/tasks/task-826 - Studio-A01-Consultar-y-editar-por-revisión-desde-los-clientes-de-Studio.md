---
id: TASK-826
title: Studio A01 | Consultar y editar por revisión desde los clientes de Studio
status: To Do
assignee: []
created_date: '2026-12-31T17:21:29Z'
labels:
  - studio-nativo
  - studio-a01
dependencies:
  - TASK-813
  - TASK-815
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-protocol/src/inventory.rs
  - crates/editor-protocol/tests/capability_passport.rs
  - docs/studio-consolidacion/paridad/A01.md
priority: medium
ordinal: 826000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en adaptadores Rust. Usar inventario y permisos de los clientes existentes. Sin servidor obligatorio, agente en FixedUpdate ni operación por gesto.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y respuestas y lecturas independientes de los clientes. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Consultar proyecto, selección y destino en SDK, CLI y MCP bajo demanda. Ejecutar el mismo cambio autorizado sobre copias equivalentes. El SDK local funciona sin GUI.
- [ ] #2 Devolver ID, revisión, cambios, dependencias invalidadas y diagnóstico. Una lectura independiente comprueba persistencia y deshacer compartido con Studio. Adjuntar captura o replay por referencia si se midió.
- [ ] #3 Control negativo. Una sesión caducada, permiso ausente o revisión antigua rechaza el cambio sin sobrescribir. Un efecto sin observar queda expresamente sin verificar.
- [ ] #4 Filtrar capacidades por operación, destino, selección y permiso antes de entregar contexto. Devolver revisión, delta, persistencia, cumplimiento geométrico y evidencia por separado. Cargar imágenes o trazas bajo demanda.
- [ ] #5 Verificar en la revisión candidata las filas activas de A01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar respuestas y lecturas independientes de los clientes y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->
