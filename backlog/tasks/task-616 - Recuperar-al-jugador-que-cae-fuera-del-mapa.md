---
id: TASK-616
title: Recuperar al jugador que cae fuera del mapa
status: Done
assignee: []
created_date: '2026-12-27T20:16:13Z'
updated_date: '2026-12-27T21:12:27Z'
labels: []
dependencies:
  - TASK-610
priority: high
ordinal: 616000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-15 · En los ocho niveles 80 entradas L mantienen playing con y menor que −6900. El usuario ve la pantalla vacía salvo el jugador.
Reglas de escenario, resultado de partida y ayuda de pantalla
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-583, TASK-590
R17 · logs/caida.log y capturas. Preferir un límite inferior explícito por escena o una zona de derrota ya soportada.
Fuente: Bevy-2D-R22-Rust.zip (L17-15), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Salir por ambos extremos activa derrota y ofrece reinicio o regreso al último punto. Cubrir los ocho niveles y conservar mundos sin límite.
- [ ] #2 Un salto válido y una plataforma baja no se confunden con caída. R restaura marcador, posición y física.
- [ ] #3 Mostrar el motivo en HUD y resultado agéntico. Preservar el avance de los niveles anteriores.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Caída fuera del mapa = derrota: límite inferior por escena derivado en reset_match_state (superficie estática más baja menos FALL_MARGIN_BELOW_SURFACE=480, >3x el ascenso de salto: ningún salto válido ni plataforma baja lo cruza); sin superficies estáticas no hay límite y el mundo conserva su comportamiento. Cable lose_fall fluye sin cambios a HUD, RESULT agéntico y CampaignRunner (RetrySameLevel, progreso intacto); R ya restauraba marcador/posición/física. Verificado supervisor: fall_defeat 5/5 (ambos extremos en los ocho niveles desde JSON real, salto/plataforma baja sin derrota, mundo sin límite intacto, restauración completa). Commit b63cc86. Condición: play-window necesita el brazo LoseFall=>1 en code_for_outcome (E0004 verificado); encargado a TASK-598 (su reserva) por mensaje. NOT_RUN: partida viva en ventana GUI con R real, etiquetado literal en frontend, gates PipelineK.
<!-- SECTION:FINAL_SUMMARY:END -->
