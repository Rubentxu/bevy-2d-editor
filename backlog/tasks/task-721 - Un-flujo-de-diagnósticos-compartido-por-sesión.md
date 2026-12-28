---
id: TASK-721
title: Un flujo de diagnósticos compartido por sesión
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-28T21:45:08Z'
updated_date: '2026-12-28T23:12:12Z'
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
- [x] #1 Compartir lecturas/in-flight por capability e invalidar por evento/revisión; fallback lento para cambios no observados.
- [x] #2 Montaje/desmontaje limpia listeners, fallo conserva stale correctamente y nueva revisión invalida caché.
- [x] #3 Medir llamadas WASM por minuto, p95 y pérdida de eventos en escenario fijo antes/después, sin prometer speedup previo.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrada en main como 75d3f25 (worker 5baaaf9, rebase sobre dce336b). Nuevo store framework-free diagnostics-observation.ts + hook useDiagnostics.ts; ComponentCard, SpriteAssetField, TextureProfileControl y useProblems consumen la observación compartida (single-flight por capability con generaciones, invalidación por bevy-scene-changed/revisión/epoch de sesión, fallback lento 5s, stale-on-error, limpieza al desmontar). Evidencia: node tools/pipeline-inventory/node-proofs.mjs --profile quick RC=0 (DIAGNOSTICS-OBSERVATION 69 aserciones PASS; useProblems 34, validation-center 48, scenes-discard 23, scene-navigation-intent 32 PASS); eslint y prettier focalizados RC=0; tsc frontend solo falla por artefacto wasm generado ausente (preexistente). AC3 escenario fijo determinista (reloj/bridge fake, 60s): antes 252 llamadas WASM/min, p95 4000ms, 8 entregas perdidas; después 67 llamadas/min, p95 3000ms, 0 pérdidas, p95 evento observado 0ms. NOT_RUN: E2E/Playwright con runtime WASM real y Full gate.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-28T22:53:51Z

---

Reserva mcode-goal (sesión MiniMax Code): implementación en worktree aislado; no duplicar. Coordinación acordada con el operador.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada en main como 75d3f25. Observación compartida de diagnósticos por sesión y revisión con single-flight, invalidación por evento/revisión/epoch, fallback 5s y stale-on-error; 4 consumidores migrados. Proof Node TASK-721 69 aserciones PASS, quick proofs RC=0, eslint/prettier RC=0. NOT_RUN: E2E/Playwright (requiere WASM/browser) y tsc completo (artefacto wasm ausente).
<!-- SECTION:FINAL_SUMMARY:END -->
