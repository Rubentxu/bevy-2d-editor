---
id: TASK-767
title: Editar clips de Sprite2D sin mezclarlos con las pistas del esqueleto
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:58Z'
updated_date: '2026-12-29T22:39:04Z'
labels:
  - estudios-2d
  - animación
  - agent-first
dependencies:
  - TASK-758
references:
  - frontend/src/components/Inspector/AnimationClipSection.tsx
  - frontend/src/components/InspectorPanel.tsx
priority: high
ordinal: 767000
workflow_history:
  - at: '2026-12-29T10:45:58Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Los clips regulares del inspector tienen asignaciones y marcadores diferentes a las claves de hueso.

Reutilizar TASK-59, TASK-60, TASK-66, TASK-120, TASK-169. Punto de entrada en frontend/src/components/Inspector/AnimationClipSection.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Abrir el clip desde una entidad Sprite2D con atlas regular. Mostrar fotogramas y marcas, asignar, renombrar y volver con la selección intacta.
- [ ] #2 Comparar anim.clip_upsert, anim.assign, anim.marker_add y anim.clip_rename con la edición visual usando dos entidades. Las referencias sobreviven al guardado.
- [ ] #3 Una marca por cruce y actor. Al detener se ve un fotograma, no la hoja entera. Un rango inválido no corrompe el clip.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T21:10:39Z

---

Reserved by mcode-goal child (muse-ember-1.1) in worktree /var/tmp/mcode-767 branch mcode/task-767 from origin/main 6d7d2ac; implements Sprite2D clip editing AC1-3, no push/close.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 9d9cb6ea74b0 tree 412cf1f7d4ac; closed via scripts/backlog-close.mjs 2026-12-29. TASK-767 rebased onto origin/main 9b667ae HEAD=9d9cb6e tree=412cf1f7d4ac72059a85282fbfbad193c43e17675872507494c27930610a8787; inventory measured specs 296/296 configs 101/85 node 33 union 205; budget --check PASS; inventory.test.mjs 126/126; WASM dev rebuilt + editor-scene-cli rebuilt (alsa shim); focal playwright task767 1 passed 38.1s; logic_animation_cli 5 passed; quick+contracts receipts PASS (opensandbox-provider-tests NOT_RUN 0/16); push ff 9b667ae..9d9cb6e verified
<!-- SECTION:FINAL_SUMMARY:END -->
