---
id: TASK-582
title: Entregar un juego portable que arranca tras descomprimirlo
status: Done
assignee: []
created_date: '2026-12-27T14:55:17Z'
updated_date: '2026-12-27T21:07:36Z'
labels: []
dependencies:
  - TASK-580
priority: high
ordinal: 582000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-07 · El usuario debe enviar a otra persona exactamente el juego que acaba de probar.
Export Game y prueba de consumidor Linux aislado.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-318, TASK-520, TASK-521, TASK-524, TASK-525, TASK-531
Comparar identidad de ejecutable y assets entre build y extracción. Smoke de Bazzite y plataforma mínima disponible, NOT_RUN explícito por host ausente.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-07), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Exportar por ID de build inmutable en tar.gz para Linux con permisos, icono, controles, dependencias declaradas, licencia y digest. No reconstruir un proyecto distinto ni publicar.
- [x] #2 Probar desde un perfil limpio sin red y ubicación de solo lectura con espacios. Registrar plataforma gráfica y ABI. Abrir ventana, mover, perder, reiniciar, ganar y cerrar. Directorio de datos de usuario separado.
- [x] #3 Si falla integridad, compatibilidad o recurso esencial, mostrar causa antes de empezar. Distinguir paquete creado de verificado en host objetivo. Mantener exportaciones de código y respaldos.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:36Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
editor-build-cli export|verify + scripts/export-game.sh + just export-game: tar determinista por id inmutable (sha256 BUILD-INFO o plan_fingerprint; mismo id=mismo sha256 probado), EXPORT-INFO.json (icono o null declarado, controles, SYSTEM-REQUIREMENTS, licencia, digests), verify con causa nombrada pre-arranque (integridad/compatibilidad), created_not_verified_on_target vs verified_on_this_host. Consumer-test real: perfil limpio sin red (unshare -rn), ruta con espacios solo-lectura, identidad pre/post, probes mover/restart/lose/win/cierre y ventana real en Bazzite 45 (timeout_exit=124, Vulkan RTX4060Ti); host_minimal_linux NOT_RUN declarado. Verificado supervisor: game_build 10/10. Commit bb799a1.
<!-- SECTION:FINAL_SUMMARY:END -->
