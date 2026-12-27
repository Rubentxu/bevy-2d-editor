---
id: TASK-583
title: Continuar una partida tras cambiar de nivel o cerrar el juego
status: To Do
assignee: []
created_date: '2026-12-27T14:55:26Z'
labels: []
dependencies:
  - TASK-578
  - TASK-580
priority: medium
ordinal: 583000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-13 · Mover la transición de escenas desde el script de demostración al juego distribuido.
Runtime de campaña, HUD, cámara y progreso por usuario. Revisar AC de TASK-568 y enlazar sucesora si procede.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-568, TASK-569, TASK-571
Traza de dos escenas del paquete, prueba de último nivel y aislamiento de usuario.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-13), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una victoria abre el siguiente nivel una sola vez y reinicia entidades, cámara, input y score. Derrota conserva progreso anterior. Última meta muestra final y nueva partida.
- [ ] #2 HUD y seguimiento de cámara comparables en Play y Player. Persistir fuera de la instalación por gameId y versión de guardado, recuperar la última copia válida y admitir modo sin escritura.
- [ ] #3 Dos juegos no comparten progreso. Excluir progreso.json de desarrollo. Verificar sesión limpia, reanudación, reinicio y actualización de formato.
<!-- AC:END -->
