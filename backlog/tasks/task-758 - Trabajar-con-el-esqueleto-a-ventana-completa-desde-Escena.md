---
id: TASK-758
title: Trabajar con el esqueleto a ventana completa desde Escena
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:55Z'
updated_date: '2026-12-29T11:59:46Z'
labels:
  - estudios-2d
  - rig
  - agent-first
dependencies: []
references:
  - frontend/src/components/RigStudioPanel.tsx
  - frontend/src/components/AppShell.tsx
  - frontend/src/editorModeBridge.ts
priority: high
ordinal: 758000
workflow_history:
  - at: '2026-12-29T10:45:55Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El panel reúne pose y tiempo en una columna. La primera vista usa el esqueleto como centro y abre la vía de retorno para otros estudios.

Reutilizar TASK-218, TASK-237, TASK-347, TASK-551. Punto de entrada en frontend/src/components/RigStudioPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito. Esta primera ventana establece el acceso y retorno compartido que consumen los demás estudios, sin trasladar el adaptador DOM experimental a producción.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En biped 180 se ven 17 huesos, árbol, visor FK e inspector. Seleccionar hand_left y editar rotación se refleja en árbol y visor. Volver conserva entidad y encuadre.
- [ ] #2 Comparar rig.create, rig.set_bone_rotation y rig.get con la GUI sobre la misma plantilla. Undo recupera la pose previa y un hueso inexistente no muta.
- [ ] #3 Entrar desde menú y teclado. Un cambio sucio cancelado conserva sesión y foco. Probar a 1280 × 720 y 1500 × 960 sin superponer el editor de escena.
- [ ] #4 La ruta de entrada y regreso admite otro estudio en la misma sesión sin duplicar modos ni introducir estado de dominio en TypeScript. Probar un segundo destino con el Atlas existente.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T11:59:46Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 1 de ejecucion del backlog importado; worktree aislado /var/tmp/mcode-758; no duplicar.

---
<!-- COMMENTS:END -->
