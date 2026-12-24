# Platformer GDD

Documento de diseño enlazado del kit platformer (TASK-232, C26).
Las referencias tipadas resuelven contra este kit y sus recetas:
`asset:` rutas lógicas del kit, `rule:` recetas reutilizadas.

## Personaje

- El héroe es [Player](asset:characters/player): salto con
  [platformer_jump](rule:platformer_jump) y controlador
  [PlayerController](asset:schemas/game.PlayerController).
- El enemigo patrulla con [EnemyPatrol](asset:schemas/game.EnemyPatrol).

## Nivel

- El suelo usa [Ground](asset:environment/ground) y los disparadores
  de proximidad usan [proximity_trigger](rule:proximity_trigger).
- Las recompensas son [Pickup](asset:effects/pickup).

## Referencias

- Kit instalado: [kit.platformer](kit:kit.platformer).
- Enlace externo (no se resuelve): [Bevy](https://bevyengine.org).
