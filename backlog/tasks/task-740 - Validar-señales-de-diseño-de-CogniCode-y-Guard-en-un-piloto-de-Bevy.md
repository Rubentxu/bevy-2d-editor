---
id: TASK-740
title: Validar señales de diseño de CogniCode y Guard en un piloto de Bevy
status: To Do
assignee: []
created_date: '2026-12-28T21:48:43Z'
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
- [ ] #1 Ejecutar proveedor real solo si identidad/coverage/fixtures externos acreditados; conservar pin hasta comparación explicada, reportar NOT_RUN/limitación si no hay agente/proveedor.
- [ ] #2 Salida por señal rule/path/span/symbol/evidence/confidence/coverage y contraejemplo; revisar 7 fixtures piloto y ejemplos Bevy antes/después, no tratar candidatos como equivalencia.
- [ ] #3 Verificación de Bevy por tests/fitness nativos; informe Verified Change Review orientativo con diagrama de owners/dependencias y resultados atribuidos; ningún hallazgo crea tarea/cierra gate automáticamente.
<!-- AC:END -->
