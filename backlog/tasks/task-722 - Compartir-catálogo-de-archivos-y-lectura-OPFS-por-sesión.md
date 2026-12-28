---
id: TASK-722
title: Compartir catálogo de archivos y lectura OPFS por sesión
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-28T21:45:19Z'
updated_date: '2026-12-28T23:27:50Z'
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
- [x] #1 Una lectura por capability y vuelo; invalidación en import/delete/rename y recuperación de evento perdido.
- [x] #2 Preservar catálogo al cambiar sesión y liberar listeners; ninguna vista queda obsoleta sin indicación.
- [x] #3 Comparar llamadas OPFS y latencia de actualización con varios consumidores.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Revisión: 65a3921 (fix(frontend): share per-session asset catalog and OPFS reads). Nuevo store framework-free frontend/src/services/asset-files-store.ts + useAssetFiles sobre useSyncExternalStore; Share bytes OPFS con caché LRU 32; invalidación por bus hot-reload-asset y epoch de conexión; stale-on-error; fallback 5s compartido solo con suscriptores; listeners/timer liberados al último unsubscribe. Evidencia: node-proofs --profile quick RC=0 con ASSET-FILES-STORE NODE PROOF (TASK-722): PASS (104 assertions); archcheck-frontend npm test && npm run check ratchet OK (0 nuevas violaciones; importa getLogicConnectionEpoch vía ./bridge-call); eslint --max-warnings 0 y prettier --check RC=0 en 9 ficheros; tsc --noEmit solo error preexistente wasm/editor_application.js ausente. AC3 escenario determinista 60s: catálogo+bytes OPFS 73→17 llamadas/min (-77%), refreshLatencyP95 4000→2000ms, observedEventLatencyP95 4000→0ms, lostEventDeliveries 12→0, eventsWithMissedSurface 3→0. Límites: rename_asset_file no existe (invalidateAssetFiles cubre la ruta); evidencia UI estructural; E2E/Playwright NOT_RUN; --profile all NOT_RUN (política V2).
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-28T22:54:16Z

---

Reserva mcode-goal (sesión MiniMax Code): implementación en worktree aislado; no duplicar. Coordinación acordada con el operador.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Catálogo de archivos y lectura OPFS compartidos por sesión en store framework-free con single-flight, invalidación por eventos/epoch, stale-on-error, fallback 5s compartido y liberación de listeners; useAssetFiles y superficies consumidoras adaptadas; proof TASK-722 PASS (104 aserciones) y escenario de comparación con -77% llamadas OPFS.
<!-- SECTION:FINAL_SUMMARY:END -->
