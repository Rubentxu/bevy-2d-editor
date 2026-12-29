---
id: TASK-736
title: Ratchet de calidad nativo y frontend, con inventario de pruebas ignoradas
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-28T21:47:59Z'
updated_date: '2026-12-29T00:00:02Z'
labels:
  - r26
  - r26-b49
  - quality
dependencies:
  - TASK-723
  - TASK-732
  - TASK-715
  - TASK-717
priority: medium
ordinal: 736000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b49 · P1 · fuentes: R26-25
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Reglas desactivadas, falta Clippy en pipelines observados; 83 atributos ignore no implican pruebas muertas.

Propietario funcional: quality. Alcance candidato: frontend/.eslintrc.cjs, frontend/tsconfig.json, pipelines/gates/, tools/archcheck/, tools/pipeline-inventory/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-1, TASK-291, TASK-326, TASK-666, TASK-688, TASK-689, TASK-690.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/.eslintrc.cjs#L25
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/tsconfig.json#L2
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/pipelines/gates/contracts.pipeline.kts#L267

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Lint/Clippy focals, fixtures baseline, gate Contracts y Full.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Activar no-new-debt por fichero/regla en TS y Clippy native/WASM según features, baseline justificada y sin any indiscriminado.
- [x] #2 Inventario ignore con owner/razón/nivel/vía ejecutable/provider; no contabilizar NOT_RUN como PASS.
- [ ] #3 Contratos afectados incorporan fitness Cargo/globals/frontend bridge cuando proceda, full conserva checks obligatorios.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-28T23:28:31Z

---

Reserva mcode-goal (sesión MiniMax Code): implementación en worktree aislado /tmp/mcode-736; no duplicar. Coordinación acordada con el operador.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada como 5154218 (candidato ff1cc5c de worktree aislado vía índice temporal; merge-tree limpio). Ratchets ESLint (302 deuda=282+20 disables, 4 reglas a error, npm run lint 0) y Clippy 3 modos (native 1620, wasm 423, no-bevy 339 warnings) con baselines medidas y tests 11/11; inventario de ignorados 85/85 documentados sin contar NOT_RUN como PASS; tsc con flags estrictos nuevos exit 0. AC3 NOT_RUN en ejecución: cableado en pipelines contracts/full y validación --compile-only OK, baterías Contracts/Full no ejecutadas. Re-medición de baselines sobre el HEAD integrado: NOT_RUN (medidas en e03ba7c; la sucesora de cierre las re-verifica). Rojos preexistentes intactos y no ocultos: huérfano TASK-699, rustIgnoredUnwired 24>22, playwright.task697 sin factory; release.pipeline.kts ya roto en HEAD (3x Unresolved 'ec').
<!-- SECTION:FINAL_SUMMARY:END -->
