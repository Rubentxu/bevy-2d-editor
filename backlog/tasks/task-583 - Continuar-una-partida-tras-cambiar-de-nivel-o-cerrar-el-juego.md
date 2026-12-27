---
id: TASK-583
title: Continuar una partida tras cambiar de nivel o cerrar el juego
status: Done
assignee: []
created_date: '2026-12-27T14:55:26Z'
updated_date: '2026-12-27T21:07:37Z'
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
- [x] #1 Una victoria abre el siguiente nivel una sola vez y reinicia entidades, cámara, input y score. Derrota conserva progreso anterior. Última meta muestra final y nueva partida.
- [ ] #2 HUD y seguimiento de cámara comparables en Play y Player. Persistir fuera de la instalación por gameId y versión de guardado, recuperar la última copia válida y admitir modo sin escritura.
- [x] #3 Dos juegos no comparten progreso. Excluir progreso.json de desarrollo. Verificar sesión limpia, reanudación, reinicio y actualización de formato.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:37Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN. AC2 sin marcar: HUD de preview no consume HudSnapshot (declarado en el cierre); paridad HUD Player sí probada.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
CampaignRunner exactly-once + SaveStore v2 por gameId (backup/checksum FNV, migración v1, modo sin escritura con aviso). Transición in-engine en play-window (--campaign/--from/--save-dir/--game-id/--no-save/--new-game) con respawn por comandos en cola; cableado TASK-584 (AudioCueBus/resolve_sprite/diagnose) consumiendo API pública + features audio,wav declaradas en editor-bevy/Cargo.toml. Evidencia binaria real: campaña Lumi 8/8 CAMPAIGN_COMPLETE, corrupción→source=backup, aislamiento otro game-id, --no-save sin crear dir, migración v1→v2, derrota preserva progreso. Verificado supervisor: gameplay-runtime 79/79. Commit 9cb04a9. Declarado: HUD preview TASK-568 no consume HudSnapshot (paridad Player sí cableada); cargo check wasm32 -p editor-bevy --lib tiene 1 error preexistente de TASK-584 (import doctor::game_plan cfg-not-wasm) — editor-wasm compila limpio verificado; fix en TASK-591.
<!-- SECTION:FINAL_SUMMARY:END -->
