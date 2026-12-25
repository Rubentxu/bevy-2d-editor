---
id: TASK-430
title: Esquemas de generadores validados
status: Done
assignee: []
created_date: '2026-12-25T17:38:24Z'
updated_date: '2026-12-25T19:30:53Z'
labels:
  - deuda-tecnica
  - consolidacion-r6
  - area:generators
  - clase:task
  - oleada:consolidacion-r6
dependencies: []
priority: high
type: task
ordinal: 430000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
DT-R6-14: comprobar validación de manifiestos previa; distinguir esquema ausente de malformado. Validar una vez en registro cuando proceda; reutilizar tipos existentes y documentar subconjunto soportado.
Reconciliar por responsabilidad y AC con tablero/ramas activas; si equivalente ya verificado, omitir; si parcial, refinar por CLI sin reducir aceptación.
Reserva: Generadores
Referencias: crates/editor-application/src/extension/generator.rs:911-985
Antecedentes: TASK-406
Verificación: Cohorte pura y contrato de registro
Sucesora residual de TASK-406 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Esquemas malformados no se aceptan silenciosamente; pruebas negativas de properties, required y defaults.
- [x] #2 Semántica actual de required/default y manifiestos válidos preservada; cambios incompatibles requieren decisión explícita.
- [x] #3 Ejemplo ejecutable y pruebas puras; no introducir otro motor JSON Schema sin necesidad demostrada.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: extension::generator 26/26 y generators integracion 14/14 (5 ignored OpenSandbox preexistentes) sobre 38288b9. Antes validate_schema_shape solo comprobaba objetos y required malformado se descartaba en silencio; ahora validate_parameters_schema en la puerta unica GeneratorManifest::validate rechaza malformados (properties/required/defaults/tipos/cotas) distinguiendo ausente de malformado, sin mutar registro si rechaza. required se exige antes de defaults (semantica preservada por test). Sin motor JSON Schema nuevo. Clippy bloqueado por error preexistente ajeno en editor-model: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
