---
id: TASK-722
title: Compartir catálogo de archivos y lectura OPFS por sesión
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-28T21:45:19Z'
updated_date: '2026-12-28T22:54:17Z'
labels:
  - r26
  - r26-b18
  - frontend
dependencies:
  - TASK-710
priority: medium
ordinal: 722000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b18 · P1 · fuentes: R26-16
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Cada uso del hook crea polling; reutilizar invalidación y revisión existentes sin un global multi-sesión.

Propietario funcional: frontend. Alcance candidato: frontend/src/hooks/useAssetFiles.ts, frontend/src/components/AssetNavigator.tsx, frontend/src/components/SpriteAssetField.tsx, frontend/src/hooks/useGlobalSearch.ts. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-44, TASK-53, TASK-471.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useAssetFiles.ts#L19

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Proof de múltiples consumidores y cambios externos; journey importar/buscar asset.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una lectura por capability y vuelo; invalidación en import/delete/rename y recuperación de evento perdido.
- [ ] #2 Preservar catálogo al cambiar sesión y liberar listeners; ninguna vista queda obsoleta sin indicación.
- [ ] #3 Comparar llamadas OPFS y latencia de actualización con varios consumidores.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-28T22:54:16Z

---

Reserva mcode-goal (sesión MiniMax Code): implementación en worktree aislado; no duplicar. Coordinación acordada con el operador.

---
<!-- COMMENTS:END -->
