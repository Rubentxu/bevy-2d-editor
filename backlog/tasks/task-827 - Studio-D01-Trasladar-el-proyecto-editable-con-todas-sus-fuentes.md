---
id: TASK-827
title: Studio D01 | Trasladar el proyecto editable con todas sus fuentes
status: To Do
assignee: []
created_date: '2026-12-31T17:21:43Z'
labels:
  - studio-nativo
  - studio-d01
dependencies:
  - TASK-814
  - TASK-815
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - scripts/package-native-studio.sh
  - crates/editor-application/src/doctor/game_plan.rs
  - docs/studio-consolidacion/paridad/D01.md
priority: high
ordinal: 827000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en empaquetado Linux. Contrastar la selección de package-native-studio.sh con dependencias reales enlazadas. Usar el binario nativo real y separar los recibos de copia del contenido de autoría.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y inventario comparado y prueba de reapertura editable. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Empaquetar una copia con escena reutilizable, grafo y mundo vinculados. Contrastar fuentes, ajustes, vínculos e integridad mediante manifiesto antes y después de extraer.
- [ ] #2 Abrir desde otra ruta sin acceso al origen, modificar y deshacer. Reabrir mantiene identidad y extensiones. Un segundo empaquetado no sobrescribe la primera copia.
- [ ] #3 Control negativo. Una dependencia obligatoria ausente o enlace que sale del proyecto produce error trazable y evita una entrega incompleta. Credenciales y cachés quedan fuera.
- [ ] #4 Abrir en otra carpeta una copia con referencias compartidas. Distinguir identidad editable de ID de ejecución y verificar usos de la fuente y el derivado. Una conversión BSN parcial no reemplaza el original.
- [ ] #5 Verificar en la revisión candidata las filas activas de D01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar inventario comparado y prueba de reapertura editable y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->
