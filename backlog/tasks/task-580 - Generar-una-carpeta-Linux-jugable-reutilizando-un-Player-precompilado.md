---
id: TASK-580
title: Generar una carpeta Linux jugable reutilizando un Player precompilado
status: Done
assignee: []
created_date: '2026-12-27T14:55:00Z'
updated_date: '2026-12-27T21:07:35Z'
labels: []
dependencies:
  - TASK-575
  - TASK-577
priority: high
ordinal: 580000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-06 · Quien crea un juego con componentes admitidos debe poder construirlo sin instalar Rust.
Build Game nativo, plantilla Linux, launcher bevy2d y receta just de desarrollo.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-520, TASK-521, TASK-522, TASK-526, TASK-531
Construir dos proyectos con la misma plantilla y comprobar arranque offline sin checkout, editor, Rust, Node ni scripts auxiliares.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-06), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Seleccionar plantilla compatible por destino, perfil, capacidades y digest. Ensamblar staging con ejecutable renombrado, datos versionados, imágenes, fuentes, licencias y requisitos de sistema. Resolver datos relativos al ejecutable.
- [x] #2 bevy2d build y build --run prueban juego desde directorio ajeno al repositorio, sin compilar la plantilla por proyecto. Ejecutar requiere permiso separado. Incluir just para desarrolladores y diagnóstico de plantilla ausente.
- [x] #3 Fallo, cancelación o revisión caducada preservan build anterior. Registrar identidad y tamaños de salida. Rechazar colisiones de ruta y no incluir progreso, fuente ni credenciales.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:35Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
editor-build-cli + bevy2d build + just build-game: plantilla play-window precompilada (digest fijable, template ausente = missing_template exit 2 sin compilar por proyecto), carpeta <slug>/player/data con solo lo admitido por game.plan, BUILD-INFO/LICENSES/SYSTEM-REQUIREMENTS, rutas relativas al ejecutable, --run como permiso separado que propaga exit code. Staging atómico con re-verificación de fingerprint (build bloqueado preserva el anterior, BUILD-INFO intacto verificado), denylist progreso/.env. Evidencia: LUMI y Forest con la misma plantilla (sha256 idéntico), arranque offline env -i desde dir ajeno (RESULT playing tick=1); gráfico NOT_RUN declarado (winit sin display en sandbox). Verificado supervisor: game_build 5/5. Commit 0178ed4. Declarado: (a) incluir editor-build-cli en payloads package-release/install-user (fuera de reserva); (b) test vecino capabilities_command 77 vs 76 pinneado por edición concurrente ajena en editor-protocol/inventory.rs — re-pin en la sucesora de inventario de la oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
