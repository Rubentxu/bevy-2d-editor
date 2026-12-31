---
id: TASK-829
title: Studio D03 | Instalar, actualizar y revertir Studio y agentes
status: To Do
assignee: []
created_date: '2026-12-31T17:22:10Z'
labels:
  - studio-nativo
  - studio-d03
dependencies:
  - TASK-827
  - TASK-826
  - TASK-817
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - scripts/install-user.sh
  - scripts/package-native-studio.sh
  - docs/studio-consolidacion/paridad/D03.md
priority: high
ordinal: 829000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en instalación Linux x86-64. Aprovechar install-user.sh, recibos, doctor y rollback. Separar la web. Trabajar en perfiles desechables sin publicar ni tocar instalaciones del usuario.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y recibos, versiones e inventario de datos de cada perfil. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Probar Studio por defecto, agentes solos y ambos juntos. Studio abre un ejemplo sin Node, navegador, Cargo, checkout ni conexión. CLI y SDK funcionan sin GUI. MCP solo arranca al solicitarlo.
- [ ] #2 Editar una copia fuera de la instalación, actualizar, ejecutar doctor, revertir y desinstalar. Proyectos y preferencias se conservan. Se distingue cada versión instalada.
- [ ] #3 Control negativo. Una actualización con hash incorrecto deja operativa la anterior y rechaza el artefacto. Eliminar herramientas opcionales no rompe la apertura de Studio.
- [ ] #4 Repetir la instalación en perfil de usuario limpio y sin conexión con el paquete local. Actualizar y volver atrás, verificar hashes y conservar proyectos con las herramientas de agentes desactivadas.
- [ ] #5 Verificar en la revisión candidata las filas activas de D03 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar recibos, versiones e inventario de datos de cada perfil y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->
