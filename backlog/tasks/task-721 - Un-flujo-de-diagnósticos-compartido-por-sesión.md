---
id: TASK-721
title: Un flujo de diagnósticos compartido por sesión
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-28T21:45:08Z'
updated_date: '2026-12-28T22:53:51Z'
labels:
  - r26
  - r26-b17
  - frontend
dependencies:
  - TASK-701
  - TASK-710
priority: medium
ordinal: 721000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b17 · P1 · fuentes: R26-16
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Tres componentes y panel consultan fuentes globales de forma periódica. Aplicar observación por sesión, revisión y single-flight.

Propietario funcional: frontend. Alcance candidato: frontend/src/components/ComponentCard.tsx, frontend/src/components/SpriteAssetField.tsx, frontend/src/components/TextureProfileControl.tsx, frontend/src/hooks/useProblems.ts. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-44, TASK-53, TASK-340, TASK-675.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/components/ComponentCard.tsx#L286
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/components/SpriteAssetField.tsx#L99
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/components/TextureProfileControl.tsx#L61

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Proof con reloj/eventos y multi-subscriber; UI de diagnóstico real.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Compartir lecturas/in-flight por capability e invalidar por evento/revisión; fallback lento para cambios no observados.
- [ ] #2 Montaje/desmontaje limpia listeners, fallo conserva stale correctamente y nueva revisión invalida caché.
- [ ] #3 Medir llamadas WASM por minuto, p95 y pérdida de eventos en escenario fijo antes/después, sin prometer speedup previo.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-28T22:53:51Z

---

Reserva mcode-goal (sesión MiniMax Code): implementación en worktree aislado; no duplicar. Coordinación acordada con el operador.

---
<!-- COMMENTS:END -->
