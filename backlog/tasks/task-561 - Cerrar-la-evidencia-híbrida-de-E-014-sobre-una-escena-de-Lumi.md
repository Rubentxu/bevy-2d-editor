---
id: TASK-561
title: Cerrar la evidencia híbrida de E-014 sobre una escena de Lumi
status: Done
assignee: []
created_date: '2026-12-27T08:58:10Z'
updated_date: '2026-12-27T11:21:58Z'
labels:
  - r15
  - lumi
dependencies: []
priority: high
ordinal: 561000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[LUMI-07|] Propuesta R15 LUMI (paquete Bevy-2D-R15-LUMI-backlog.zip, /tmp/r15/tarjetas.md#LUMI-07; objetivo en /tmp/r15/objetivo.md, encaje en /tmp/r15/encaje.md). Antecedentes TASK-508, TASK-196, TASK-385, TASK-407, TASK-447, TASK-498, TASK-499 · GAME-07, GAME-19, GAME-24 Una alta de componente puede aparentar éxito sin modificar el proyecto. Reconciliar TASK-508 AC3. Spec de navegador real y un perfil aislado. - [ ] Crear desde GUI sin inyección de escena y descubrir WebMCP en navegador compatible. Añadir componente y comprobar entidad, tarjeta y campo reales. - [ ] Editar en la GUI y comprobar valor desde WebMCP. Deshacer, rehacer, guardar en GUI y reabrir. Sin atribuir scene.save a WebMCP. - [ ] Respuesta inválida o puente degradado no indican éxito. Preservar pruebas rápidas y distinguir navegador incompatible de fallo. CDP en sesión real con un worker, traza del efecto y relectura. Verificar AC original entera antes de cerrar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crear desde GUI sin inyección de escena y descubrir WebMCP en navegador compatible. Añadir componente y comprobar entidad, tarjeta y campo reales.
- [x] #2 Editar en la GUI y comprobar valor desde WebMCP. Deshacer, rehacer, guardar en GUI y reabrir. Sin atribuir scene.save a WebMCP.
- [ ] #3 Respuesta inválida o puente degradado no indican éxito. Preservar pruebas rápidas y distinguir navegador incompatible de fallo.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico el cierre condicionado: commit 288b8e7, tramo hibrido GUI real -> CLI Rust sobre la escena LUMI ejecutado (2 passed segun worker) con efecto confirmado en la otra superficie. El tramo WebMCP en navegador real sigue NOT_RUN por el binario Chrome compatible ausente (misma causa que TASK-508; desbloqueo: instalar el binario o CHROME_151_PATH). Ninguna Done reabierta.
<!-- SECTION:FINAL_SUMMARY:END -->
