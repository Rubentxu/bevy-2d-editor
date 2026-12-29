---
id: TASK-740
title: Validar señales de diseño de CogniCode y Guard en un piloto de Bevy
status: Done
assignee: []
created_date: '2026-12-28T21:48:43Z'
updated_date: '2026-12-29T00:16:08Z'
labels:
  - r26
  - r26-b51
  - agent-first
dependencies:
  - TASK-694
  - TASK-723
  - TASK-736
priority: medium
ordinal: 740000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b51 · P1 · fuentes: GUARD-RULES, PILOTO-PROVEEDORES
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Guard/CogniCode externos tienen limitaciones reproducidas; no gate obligatorio ni tareas autogeneradas. Preparar piloto con reglas SRP/ARCH/SEM-DUP/ONTO/EFFECT/PORT/EXPORT/GATE/TEST y comparar mismo corpus/versión.

Propietario funcional: agent-first. Alcance candidato: tools/, docs/architecture/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-244, TASK-665.
No objetivos: El trabajo de corregir CogniCode/Guard pertenece a sus repos y autoridad; no instalar ni actualizar pin en Bevy por esta tarea.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/tools/archcheck-frontend/check.ts
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/docs/architecture/05-architecture-fitness-functions.md

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Pilot con agentes reales autorizados en ejecución futura y proveedor validado; fixtures de reglas + evidencia nativa Bevy.
- Comparar baseline misma revisión/proveedor; aceptación supervisora independiente.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ejecutar proveedor real solo si identidad/coverage/fixtures externos acreditados; conservar pin hasta comparación explicada, reportar NOT_RUN/limitación si no hay agente/proveedor.
- [x] #2 Salida por señal rule/path/span/symbol/evidence/confidence/coverage y contraejemplo; revisar 7 fixtures piloto y ejemplos Bevy antes/después, no tratar candidatos como equivalencia.
- [x] #3 Verificación de Bevy por tests/fitness nativos; informe Verified Change Review orientativo con diagrama de owners/dependencias y resultados atribuidos; ningún hallazgo crea tarea/cierra gate automáticamente.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con decisión «no adoptar»; integrada como 6508ff5 (candidato 65906e5 de worktree aislado vía índice temporal): informe y packs de medición bajo tools/cogni-guard-pilot/, sin wiring ni gates (Guard queda como asesor manual según política). Evidencia del piloto (CogniCode 0.109.0, Guard 0.27.5, self-cert 6/6+6/6+10/10): capas Guard vacuas en este layout (caller_namespace no acota por crate: 181 FP sobre editor-bevy/src, 34 en el piloto); métricas por símbolo sin señal de tamaño de fichero; CogniCode en fallback tree-sitter partial con audit 0/3 precisión e impact con falso negativo en RuntimeService; SRP cyclomatic_max25: 4 hotspots candidatos, no defectos. Nativo en la misma revisión verde (runtime_batch628 3/3, runtime_inspect627 30/30). NOT_RUN honestos: LSP --trust-workspace, guard check (por política), explain inalcanzable, SEM-DUP/EFFECT/TEST sin detector, ONTO 0 aristas.
<!-- SECTION:FINAL_SUMMARY:END -->
