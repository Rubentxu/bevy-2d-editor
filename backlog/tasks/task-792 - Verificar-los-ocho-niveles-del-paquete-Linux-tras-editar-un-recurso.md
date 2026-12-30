---
id: TASK-792
title: Verificar los ocho niveles del paquete Linux tras editar un recurso
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:05Z'
updated_date: '2026-12-30T11:52:01Z'
labels:
  - estudios-2d
  - lumi
  - agent-first
dependencies:
  - TASK-789
  - TASK-791
  - TASK-768
references:
  - examples/lumi/campana/gravedad/README.md
  - examples/lumi/campana/run-campana.mjs
  - crates/gameplay-runtime/src/campaign.rs
priority: high
ordinal: 792000
workflow_history:
  - at: '2026-12-29T10:46:06Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El 8/8 del runner encadena procesos externos. La regresión de estudios debe llegar al juego distribuido bajo gravedad sin depender del editor.

Reutilizar TASK-569, TASK-590, TASK-598, TASK-599, TASK-638, TASK-640. Punto de entrada en examples/lumi/campana/gravedad/README.md.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Editar un recurso de nivel por GUI y por agente en copias equivalentes. Construir y descomprimir en una ruta nueva sin editor y comprobar la revisión modificada.
- [ ] #2 Con entradas reproducibles contrastar los ocho niveles y las transiciones internas, salto, plataformas, enemigos o contactos presentes, coleccionables, cámara, animación, sonido, HUD, pausa, derrota, reinicio, victoria y guardado. Registrar ausencias por nivel.
- [ ] #3 Probar restauración tras reiniciar proceso y comparar checkpoints por identidad. Un caso sin evidencia no pasa. La prueba humana de TASK-638 permanece separada.
- [ ] #4 Una comprobación deliberadamente fallida en un nivel debe impedir declarar éxito global aunque exista una victoria local anterior.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T11:52:01Z

---

Claim: mcode/task-792 worktree /var/tmp/mcode-792 reserved by mcode-goal implementer; base origin/main 18a1b1e

---
<!-- COMMENTS:END -->
