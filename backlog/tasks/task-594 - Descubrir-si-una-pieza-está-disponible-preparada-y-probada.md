---
id: TASK-594
title: Descubrir si una pieza está disponible, preparada y probada
status: To Do
assignee: []
created_date: '2026-12-27T20:13:02Z'
labels: []
dependencies:
  - TASK-593
priority: high
ordinal: 594000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
AF-01 · Una consulta por intención usa el inventario actual y explica si faltan kit, permiso, host, revisión o evidencia. No registrar operaciones imaginarias.
inventory, discovery, design_lens, gallery y API Rust
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-171, TASK-181, TASK-232, TASK-238, TASK-255
contratos/resultado.json, disponible.json e instalado.json.
Fuente: Bevy-2D-R22-Rust.zip (AF-01), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Reproducir gallery.preview antes y después de instalar en copia. ok y ready se distinguen.
- [ ] #2 Comprobar juego, sensor y actuador por destino. Mostrar dependencia bloqueante sin atribuirse permisos por aparecer en inventario.
- [ ] #3 La misma revisión permite obtener parámetros, ejemplo y prueba corta desde GUI y agente.
- [ ] #4 Anunciar runtime.inspect según su destino verdadero. No anunciar session.inspect solo por completar el inventario.
<!-- AC:END -->
