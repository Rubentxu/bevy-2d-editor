---
id: TASK-161
title: >-
  Sensores posicionales reales: productor Bevy, snapshot y evaluadores (decision
  TASK-149)
status: In Progress
assignee: []
created_date: '2026-12-16T17:26:39Z'
updated_date: '2026-12-16T17:40:33Z'
labels: []
dependencies: []
priority: medium
ordinal: 161000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Implementa la decision del spike TASK-149 (examples/demo-plataformas/feedback/spike-sensores-task149.md): productor Bevy edge-triggered en Play+Edit que escribe snapshot Resource por (entity_bits, node_id) y dispara SensorEvent solo en flanco 0->1; sensor.collision = 1.0 si la AABB del dueno solapa (bordes inclusivos) algun objetivo emparejado (0.0 sin snapshot); sensor.proximity = gap borde-a-borde (0.0 tocando/solapando, f32::MAX sin objetivo; distance obsoleto e ignorado; threshold 2.0 de la receta builtin conserva significado como 'a 2px de tocar'); target_tag empareja nombre efectivo (editor.Name si existe, si no Entity.name insertado como Name Bevy en el spawn: fallback en preview_runtime), ASCII case-insensitive con trim, dueno excluido, vacio/ausente inerte fail-closed, multiples=any/minimo. Geometria: custom_size -> rect de clip -> imagen -> 100x100, por escala y Anchor, expansion conservadora por rotacion. Incluye: campo target_tag en la GUI (logicNodeFields.ts hoy no lo expone), binding de sensor.collision en Coin de la demo, y actualizacion de recetas/tests T18/T19 que hoy fijan el stub. Reutilizar el despacho dirty-only e idle-skip existentes (logic_dispatch.rs); nada de polling siempre-dirty ni thread-locals.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En Play, sensor.collision vale 1.0 exactamente cuando la AABB del dueno solapa un objetivo con el tag, y 0.0 en caso contrario (incluido sin snapshot del productor)
- [ ] #2 sensor.proximity devuelve el gap borde-a-borde entre AABBs (0.0 tocando) y f32::MAX sin objetivo emparejado; la receta builtin de proximity sigue compilando con su threshold 2.0
- [ ] #3 target_tag se puede escribir desde la GUI del editor de logica y empareja por nombre efectivo case-insensitive con trim, excluyendo al dueno y siendo inerte si esta vacio
- [ ] #4 SensorEvent solo se emite en el flanco 0->1 (sin spam por frame) en Play y Edit
- [ ] #5 La demo-plataformas enlaza sensor.collision en Coin y el recorrido teleport-sobre-meta del PoC del spike se comporta igual en la GUI real
- [ ] #6 Coste acotado: test de coste con 500 entidades <1ms por pasada de sensores o el valor medido queda registrado en la tarea si no se alcanza
- [ ] #7 Specs GUI focalizadas (nuevo config playwright) y tests Rust de los crates tocados en verde SOLO bajo bld
<!-- AC:END -->
