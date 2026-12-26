---
id: TASK-475
title: Alinear validación y aplicación de edición múltiple en Rust
status: Done
assignee: []
created_date: '2026-12-26T09:49:44Z'
updated_date: '2026-12-26T10:48:12Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:rust
  - clase:task
  - oleada:r9-mantenibilidad
dependencies:
  - TASK-474
priority: medium
type: task
ordinal: 475000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-G · TASK-31, TASK-434. editor-bevy/src/processor.rs. Contrato de destinos prefiltrados de editor-model. Mantener la semántica de los comandos. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado G y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Validar y aplicar coinciden sobre un destino sin componente, un campo ausente y duplicados. Conservar causas e índices públicos
- [x] #2 Eliminar el segundo barrido cuadrático tras validar y comparar con 1, 100 y 1000 destinos sin variar el orden
- [x] #3 Separar rechazo previo de restauración tras escritura. Verificar documento, revisión, historial e inversa con valores divergentes
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: multi_select_command 14 passed sobre f89e392. Divergencia medida: destino sin componente validaba Ok y fallaba en apply (BatchFailed indice 3); campo ausente y duplicados ya coincidian. Ahora validacion produce la misma causa e indice publico, segundo barrido cuadratico eliminado, restauracion tras escritura separada del rechazo previo con documento/revision/historial/inversa verificados. Sin bench de tiempos (escala por conteo y orden) y divergencia TS!=Rust en propietario sin hoja x anotada: declarado. Cardinalidad sigue en TASK-486.
<!-- SECTION:FINAL_SUMMARY:END -->
