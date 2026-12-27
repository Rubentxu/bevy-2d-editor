---
id: TASK-637
title: Acreditar los ocho niveles y un grafo de usuario en el paquete entregado
status: To Do
assignee: []
created_date: '2026-12-27T20:19:44Z'
labels: []
dependencies:
  - TASK-634
  - TASK-598
  - TASK-617
  - TASK-614
  - TASK-630
  - TASK-636
  - TASK-635
priority: high
ordinal: 637000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
QA-01 · Verificar la misma revisión de proyecto y jugador, sin copiar scripts QA al paquete. Añadir a LUMI una escena externa que use un grafo con identificador propio.
campaña, Build/Export, ventana, WASM y trazas
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-579, TASK-584, TASK-590
R16 TASK-590 y R17 logs, R19 y matriz Logic-Bricks.md.
Fuente: Bevy-2D-R22-Rust.zip (QA-01), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 WASM y juego nativo superan ocho niveles, siete cambios, 26 semillas, reinicio y reapertura. Registrar por separado teclado, inyección y recorrido humano.
- [ ] #2 El grafo creado por el usuario se carga y actúa en el paquete intacto. Si falta, señalar su ID antes de exportar.
- [ ] #3 Confirmar audio, animación, foco y controles con evidencia separada. Repetir Forest Adventure y descartar regresión de juego sin campaña.
<!-- AC:END -->
