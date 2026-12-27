---
id: TASK-558
title: Crear El despertar con SDK y verificarlo desde la CLI
status: Done
assignee: []
created_date: '2026-12-27T08:57:44Z'
updated_date: '2026-12-27T09:55:04Z'
labels:
  - r15
  - lumi
dependencies: []
priority: high
ordinal: 558000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[LUMI-04|] Propuesta R15 LUMI (paquete Bevy-2D-R15-LUMI-backlog.zip, /tmp/r15/tarjetas.md#LUMI-04; objetivo en /tmp/r15/objetivo.md, encaje en /tmp/r15/encaje.md). Antecedentes TASK-174, TASK-175, TASK-194, TASK-200, TASK-201 · GAME-02, GAME-03, GAME-05, GAME-07, GAME-08, GAME-10, GAME-11, GAME-16, GAME-19 Contrastar la autoría pública con la GUI, evitando la preparación privada de datos. Ejemplo de autoría agéntica en proyecto temporal y lectura CLI. - [ ] Desde vacío descubrir contratos y construir la especificación por SDK. CLI lee esa ruta exacta tras cerrar el servidor. No editar JSON ni copiar la escena terminada. - [ ] Comparar roles, posiciones, relaciones, referencias, reglas y persistencia. Conservar IDs en reaperturas del mismo proyecto. Entre proyectos independientes usar correspondencia de roles. - [ ] Repetir en directorio limpio y probar valor inválido sin cambio parcial. Registrar operaciones, duración y cualquier paso manual obligatorio. Recibo del servidor, consulta CLI, hashes y cierre de procesos. Contar escritura directa de fix
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Desde vacío descubrir contratos y construir la especificación por SDK. CLI lee esa ruta exacta tras cerrar el servidor. No editar JSON ni copiar la escena terminada.
- [x] #2 Comparar roles, posiciones, relaciones, referencias, reglas y persistencia. Conservar IDs en reaperturas del mismo proyecto. Entre proyectos independientes usar correspondencia de roles.
- [x] #3 Repetir en directorio limpio y probar valor inválido sin cambio parcial. Registrar operaciones, duración y cualquier paso manual obligatorio.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: escena f6fb7f77 en disco sobre be20630 (worker: 52 ops SDK en 3.5s, CLI tras cerrar servidor con win/lose/playing/RESTART correctos, 4 construcciones limpias byte-identicas, invalidos sin cambio parcial). Huecos de superficie publica documentados H1-H10 en examples/lumi/sdk/README.md (marcadores por nombre exacto, schemas game.* invisibles, sin op de tiles ni restart en SDK, set-component-field acepta abc). Comparacion con GUI: pendiente de TASK-557 (correspondencia de roles propuesta en el README).
<!-- SECTION:FINAL_SUMMARY:END -->
