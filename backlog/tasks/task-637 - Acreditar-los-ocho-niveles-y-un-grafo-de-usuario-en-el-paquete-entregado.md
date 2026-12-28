---
id: TASK-637
title: Acreditar los ocho niveles y un grafo de usuario en el paquete entregado
status: Done
assignee: []
created_date: '2026-12-27T20:19:44Z'
updated_date: '2026-12-28T01:10:27Z'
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

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Acreditación ejecutada con veredicto honesto: FAIL global por nivel-3, AC2 PARTIAL, AC3 PASS (evidencia en resultados-qa01-637.json y scripts/validar-qa01-637.mjs). Nativo inyección 7/8 (nivel-3 lose_enemy 3/4 ticks=55 en play-scene y replay; resto win con traza consumida); paquete intacto desde tar/dir ajeno sin copiar scripts (scripts embarcados por el plan, hash=repo) muere en nivel-3 (results=3, seeds 9/26); reinicio y reapertura PASS (progreso 2/8 preservado); teclado PASS, humano NOT_RUN (TASK-638). Grafo de usuario lga_usuario_qa01_salto: embarcado y cargado en CLI y ventana, y su ausencia se señala por ID antes de exportar (blocked missing_file, CLI exit 3); su actuación en paquete queda NOT_RUN por la ruta CLI sin evaluación LogicBinding (límite TASK-555/612) — en ruta evaluadora PASS (task579 4/4). Audio (sink real), animación, foco, controles y Forest PASS con evidencia separada. WASM NOT_RUN: Chrome 151 fijado ausente y sin runner de campaña en navegador en el repo. Commit f07f735. CONDICIONES: (1) nivel-3 — regresión atribuida a TASK-636 (f7e88c0) entre 77c103c y 4e8ac06; diagnóstico probado: +1 espera inicial gana 4/4 ticks=76; corrección en sucesora TASK-643. (2) Actuación del grafo en paquete: ruta CLI del jugador con evaluación LogicBinding o harness con wtype. (3) WASM: instalar Chrome 151 fijado y aportar runner de paquete en navegador. Cierre condicionado; el FAIL de nivel-3 no se maquilla.
<!-- SECTION:FINAL_SUMMARY:END -->
