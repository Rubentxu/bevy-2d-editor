# Censo y destino de los worktrees detached — TASK-389

Censo completo de los 64 worktrees detached registrados al inicio, con veredicto por
worktree. Eleccion declarada: el censo vive en `docs/` (este fichero).

- Fecha del censo: 2026-12-25T10:59:06.702215+01:00
- `origin/main`: `61ff9dda42bcfef966001222de6f9ee213ed07ec` (identico a HEAD de la rama principal en el acto)
- Registros al inicio: 78 worktrees (64 detached + 14 con rama, incluida la principal).
- Registros tras la limpieza: 60 (46 detached + 14 con rama).

## Metodo (las cuatro condiciones, verificadas en el acto)

Un detached solo se elimino si cumplio las cuatro condiciones a la vez,
re-verificadas inmediatamente antes de su `git worktree remove` (sin `--force`):

1. **Integrado en `origin/main`**: ancestro literal
   (`git merge-base --is-ancestor <HEAD> origin/main` sale 0) o equivalencia de
   parche (`git cherry origin/main <HEAD>` sin ninguna linea `+`; todas `-` o vacio).
2. **Limpio**: `git -C <worktree> status --porcelain` vacio.
3. **Sin proceso vivo**: ningun proceso en `/proc` con `cwd` igual al arbol o bajo el
   arbol en el snapshot previo a cada veredicto (excluido solo el propio pid del censo).
4. **Sin actividad reciente — umbral declarado: 72 h.** La ultima actividad es la mtime
   mas reciente de todo el arbol (incluido `target/`), medida en el acto. Este umbral
   separa limpiamente lo antiguo (>= 208 h) de la actividad de la sesion viva del
   2026-12-24 (<= 35 h) y, ante cualquier duda, se conserva.

Antes de eliminar cada arbol se registro su `du -sb` previo y sus commits unicos
segun `git log origin/main..<HEAD>` (seccion final), para que nada se pierda sin registro.
`git worktree remove` no borra objetos: los commits unicos registrados siguen en el
almacen de objetos aunque el arbol desaparezca.

`git worktree prune --dry-run --verbose` no mostro ningun registro obsoleto ni antes
ni despues; el `prune` ejecutado tras los borrados no tuvo efecto (60 registros antes
y despues).

## Resumen por veredicto

| Veredicto | N | Causa dominante |
|---|---:|---|
| Eliminado | 18 | Cumple las 4 condiciones (integrado por equivalencia de parche, limpio, sin proceso, inactivo >= 72 h) |
| Conservado | 46 | Ver detalle por arbol abajo |

Causas de conservacion (un arbol puede tener varias):

- Actividad reciente (< 72 h): 41 — 40 de la sesion del 2026-12-24
  (`subagent-v2-01a2a356-...`, ultima mtime del 2026-12-24, 19-35 h) y `.wt-264` (19,4 h).
- No integrado en `origin/main` (`git cherry` con linea `+`): 8 — 3 antiguos del
  2026-12-16 y 5 recientes del 2026-12-24 (estos ultimos tambien con actividad reciente).
- Sucio (`status --porcelain` no vacio): 2 antiguos del 2026-12-14/16; uno es el unico
  ancestro literal de todo el censo.
- Proceso vivo con cwd en el arbol: 0 en todos los snapshots.

Espacio liberado: **4516820558 bytes (4.21 GiB)**, suma de los `du -sb` previos de los
18 arboles eliminados. `.muse/worktrees` paso de 252G a 247G (`du -sh`, redondeado).
Espacio aun ocupado por los 46 detached conservados: 264144614460 bytes (246.00 GiB).

## Eliminados (18)

Verificacion en el acto de cada uno: integrado (parche-equivalente, cherry `-` sin `+`),
limpio, 0 procesos con cwd dentro, ultima mtime >= 208 h antes del censo (umbral 72 h).

| Worktree | HEAD | du previo (bytes) | du previo | Commits unicos en HEAD |
|---|---|---:|---:|---:|
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27cdc-f8f1-7bb3-a5a6-93a844bd0352` | `f8776a308228587727254f2281fade28e7086a50` | 438188701 | 0.41 GiB | 4 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27cdc-fe82-73a0-aeb5-1f26a1f9817c` | `7e14eaa6c7ae3fb381506a6d03da2c34e7d21e49` | 438194620 | 0.41 GiB | 8 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27cdd-03fd-7bb1-8095-5d43c4ffcb77` | `4d8e5063e12df5b61b2a5b29100bd7bf544484f3` | 438206341 | 0.41 GiB | 7 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27df3-8393-7741-96f7-d431c2b5efed` | `032ed2715a5abbdd0cee20c238f1b819af06090e` | 438223964 | 0.41 GiB | 1 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27ee0-519a-7401-83a3-25fd78675448` | `9f0dbceddaea2e805c64797779b308fc3ff34fee` | 438250779 | 0.41 GiB | 1 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27ee0-5c93-7220-9606-1f21ea386c29` | `88458f233ace98f13be1a3900d642012feb74c9d` | 13073888 | 0.01 GiB | 1 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27ee0-6790-7343-bd63-bcd88d940a73` | `541b770206358ee04919c3daedbcd8ac904788c3` | 13074922 | 0.01 GiB | 1 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27ef1-6be4-75b0-9f84-a5a198bdf018` | `e8fc26974b4cd0775bd52d9457c61e04e61fe6bd` | 13089587 | 0.01 GiB | 1 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27ef1-76ec-7ca2-a26e-5b87878d96a4` | `32d89899cbc4670b4e517f4a8b22c02a24fa3f0c` | 438265101 | 0.41 GiB | 1 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27f08-deeb-7541-9145-ee8deb541522` | `cdff8180e8b8cc7c4983f2ef6e89d3ef672d90a5` | 448725358 | 0.42 GiB | 1 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27f08-ea72-7593-9b77-1700231a807c` | `9ed355f3940fc1ef9fa7139ef922a87b04e140c4` | 13119366 | 0.01 GiB | 1 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27f08-f571-7d52-9466-1c056a363d89` | `028959731de07327d4ba291dfc8f1bc6397c9a65` | 13123179 | 0.01 GiB | 1 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27f0b-943f-79b1-82db-618cce47c053` | `b71641a4a5e6a589fba0ae1bfb0cff7a288c3178` | 13133149 | 0.01 GiB | 1 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27f0b-9fe1-7f81-9fa1-72de6e19eb49` | `24f1098f0012ffa97c806ed3aea70ecd46d2ef5b` | 438627901 | 0.41 GiB | 2 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27f0b-aac3-7bf3-8a1e-a9d3aa29082d` | `b7922afafcda68b17b7eec16d1d276411b21f0e0` | 13130870 | 0.01 GiB | 1 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27fca-6c5d-7c62-a2c6-b4592a194623` | `eedda9ea8392ca706adce4b6e3fdf4e29d898ddf` | 439121540 | 0.41 GiB | 1 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27fca-7a45-7ff0-8538-dd59826d027f` | `ded2138b869f25f7a860b46eed1ecee5c4585041` | 13575570 | 0.01 GiB | 1 |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27fca-8a6e-7920-96c6-9f4fc56f3e32` | `0cb280487a7f0767798b2741e31e090d559b9445` | 455695722 | 0.42 GiB | 1 |

Total liberado: 4516820558 bytes (4.21 GiB).

## Conservados (46)

| Worktree | HEAD | Integrado | Limpio | Procesos | Ultima mtime (edad) | Commits unicos | Causas |
|---|---|---|---|---:|---|---:|---|
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a2744e-3d02-7bc3-b921-5ddc688f3d83` | `fe69f3902c5b` | ancestro (+0/-0) | no (3 entradas (` M .github/workflows/ci.yml`, `?? frontend/playwright.task92.config.ts`, `?? frontend/tests/task92-menu-undo.spec.ts`)) | 0 | 2026-12-14 12:44:42 +0100 (262.24 h) | 0 | sucio (3 entradas status) |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27ef1-52e2-75f2-967f-bd63dcd3ba7c` | `067147886e81` | no (+1/-0) | si | 0 | 2026-12-16 14:23:45 +0100 (212.59 h) | 1 | no-integrado-en-origin/main |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27ef1-61c7-7c12-9fce-eed6b685aa20` | `7124e1c60771` | no (+1/-0) | si | 0 | 2026-12-16 14:28:24 +0100 (212.51 h) | 1 | no-integrado-en-origin/main |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27f59-2466-7a40-9a20-e1fcbf3f53f9` | `af2075495c2f` | parche-equiv. (+0/-1) | no (1 entradas (`?? frontend/node_modules`)) | 0 | 2026-12-16 16:33:51 +0100 (210.42 h) | 1 | sucio (1 entradas status) |
| `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27fca-6027-75a0-94cc-6a3f1e6f9091` | `08228d55bc1a` | no (+1/-0) | si | 0 | 2026-12-16 18:36:51 +0100 (208.37 h) | 1 | no-integrado-en-origin/main |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a528-266d-7a90-8535-2f4fbf88695f` | `72a2fecf4e29` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 00:13:19 +0100 (34.76 h) | 1 | actividad-reciente (ultima mtime hace 34.8h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a528-2f18-7ec0-8a4f-7119e31fce12` | `502b7369f08f` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 00:23:17 +0100 (34.6 h) | 1 | actividad-reciente (ultima mtime hace 34.6h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a52a-a89c-7a81-b9e3-69a6670a2b2c` | `f17fd185eb7c` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 00:26:10 +0100 (34.55 h) | 1 | actividad-reciente (ultima mtime hace 34.5h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a533-fee9-7992-94ce-94ac34ae095a` | `e657e9744f7c` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 00:32:37 +0100 (34.44 h) | 1 | actividad-reciente (ultima mtime hace 34.4h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a539-0f19-7271-ba43-5167d5eec689` | `fdcebe74e114` | no (+1/-0) | si | 0 | 2026-12-24 00:36:17 +0100 (34.38 h) | 1 | no-integrado-en-origin/main; actividad-reciente (ultima mtime hace 34.4h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a53c-1ddd-7221-9485-2bfa063e5a68` | `d55d3029bb8a` | no (+1/-0) | si | 0 | 2026-12-24 00:51:08 +0100 (34.13 h) | 1 | no-integrado-en-origin/main; actividad-reciente (ultima mtime hace 34.1h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a541-35e9-78b0-bd02-9cf20e2670cb` | `2a23f615f7f7` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 00:49:40 +0100 (34.16 h) | 1 | actividad-reciente (ultima mtime hace 34.2h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a544-ee9e-7740-8df2-adec7ec5d936` | `bbfff6827a54` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 00:47:59 +0100 (34.19 h) | 1 | actividad-reciente (ultima mtime hace 34.2h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a54f-d36e-7252-9991-08a51e44e6e7` | `fdd88564854c` | no (+1/-0) | si | 0 | 2026-12-24 01:03:28 +0100 (33.93 h) | 1 | no-integrado-en-origin/main; actividad-reciente (ultima mtime hace 33.9h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a550-d6ad-7163-aeca-be43ab8e5e50` | `d62363476ef5` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 01:05:34 +0100 (33.89 h) | 1 | actividad-reciente (ultima mtime hace 33.9h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a555-9318-7383-ae06-351807178d15` | `ef0a293a2ac9` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 01:09:38 +0100 (33.82 h) | 1 | actividad-reciente (ultima mtime hace 33.8h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a55e-2791-7850-9d5e-2f6d4186d4e7` | `917beb693be3` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 01:19:46 +0100 (33.66 h) | 1 | actividad-reciente (ultima mtime hace 33.7h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a563-6408-7fe3-8d6d-1eb38e25fb23` | `bb540d93332a` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 01:23:59 +0100 (33.59 h) | 1 | actividad-reciente (ultima mtime hace 33.6h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a563-699e-7632-8cac-dde4103d3052` | `02ff383ea3e6` | no (+1/-0) | si | 0 | 2026-12-24 01:23:31 +0100 (33.59 h) | 1 | no-integrado-en-origin/main; actividad-reciente (ultima mtime hace 33.6h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a74d-3bd6-7bc2-8728-0bd02fe0eea4` | `2426b5d126eb` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 10:19:19 +0100 (24.66 h) | 1 | actividad-reciente (ultima mtime hace 24.7h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a74d-4ba9-7590-b6b3-1013f693166d` | `fa7b6d4dbf4a` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 10:25:28 +0100 (24.56 h) | 1 | actividad-reciente (ultima mtime hace 24.6h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a74d-5c79-7ae3-8cb5-7beae6c12669` | `d951f353a5aa` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 10:21:23 +0100 (24.63 h) | 1 | actividad-reciente (ultima mtime hace 24.6h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a75b-4b60-7463-af18-ac4ab1f73e40` | `9d413b514836` | parche-equiv. (+0/-2) | si | 0 | 2026-12-24 10:26:20 +0100 (24.55 h) | 2 | actividad-reciente (ultima mtime hace 24.5h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a762-0faf-7e31-a434-8b63e544460b` | `cfd7ce3f19a0` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 10:41:49 +0100 (24.29 h) | 1 | actividad-reciente (ultima mtime hace 24.3h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a762-1b86-7b03-8048-13f372e044b7` | `83b203fb4f54` | parche-equiv. (+0/-2) | si | 0 | 2026-12-24 10:38:13 +0100 (24.35 h) | 2 | actividad-reciente (ultima mtime hace 24.3h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a771-ef77-7d22-8c02-c1204db62de1` | `1564280edfe7` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 10:55:42 +0100 (24.06 h) | 1 | actividad-reciente (ultima mtime hace 24.1h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a77b-b8f4-7c42-90d4-85831aea12b8` | `c46f175489ef` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 11:11:10 +0100 (23.8 h) | 1 | actividad-reciente (ultima mtime hace 23.8h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a78b-116b-7cb0-9155-ec677f4609e6` | `936b753fe1c5` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 11:28:14 +0100 (23.51 h) | 1 | actividad-reciente (ultima mtime hace 23.5h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a78b-2193-7553-9bef-fac7c035c95f` | `c7b27a611fda` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 11:23:23 +0100 (23.6 h) | 1 | actividad-reciente (ultima mtime hace 23.6h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a78b-2f85-79b1-a06c-bdd1124b3148` | `ccd53badb8aa` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 11:26:17 +0100 (23.55 h) | 1 | actividad-reciente (ultima mtime hace 23.5h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a79a-ac9a-72e1-a7dc-25fa085fea87` | `03ba09414da6` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 11:43:34 +0100 (23.26 h) | 1 | actividad-reciente (ultima mtime hace 23.3h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a7a8-ffe9-7012-a73e-4edbb7b788b1` | `ae3a1c7f4edd` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 12:02:38 +0100 (22.94 h) | 1 | actividad-reciente (ultima mtime hace 22.9h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a7d6-1d04-70e1-bce3-6986f76d4712` | `05cd5037bbd1` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 12:52:41 +0100 (22.11 h) | 1 | actividad-reciente (ultima mtime hace 22.1h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a7d6-2975-71f1-9980-5ac2ea54b985` | `1907c047d2c2` | parche-equiv. (+0/-2) | si | 0 | 2026-12-24 12:50:13 +0100 (22.15 h) | 2 | actividad-reciente (ultima mtime hace 22.1h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a7d6-3547-78d1-aa88-8a172d63922e` | `26b2d960558b` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 12:42:47 +0100 (22.27 h) | 1 | actividad-reciente (ultima mtime hace 22.3h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a7e8-6dd7-7e53-824b-a6e095fae9ba` | `b333623eb012` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 13:07:21 +0100 (21.86 h) | 1 | actividad-reciente (ultima mtime hace 21.9h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a7e8-7907-7063-9850-c46e77d36e93` | `b6b95ec82023` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 13:12:45 +0100 (21.77 h) | 1 | actividad-reciente (ultima mtime hace 21.8h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a7fa-337e-7982-b08e-52f9e1a61eb5` | `b86699534a87` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 13:26:46 +0100 (21.54 h) | 1 | actividad-reciente (ultima mtime hace 21.5h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a806-d6c3-7b83-9c4a-a43ea4d12c85` | `8f29dc3c513c` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 13:40:48 +0100 (21.31 h) | 1 | actividad-reciente (ultima mtime hace 21.3h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a806-e19d-71f2-8349-d35bcfb4b6b7` | `af64c9cbbc73` | no (+1/-0) | si | 0 | 2026-12-24 13:40:55 +0100 (21.3 h) | 1 | no-integrado-en-origin/main; actividad-reciente (ultima mtime hace 21.3h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a816-1cca-7951-8202-a77b6ec2a774` | `4d0d42309420` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 13:53:16 +0100 (21.1 h) | 1 | actividad-reciente (ultima mtime hace 21.1h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a816-2797-74d2-a980-c8ffce189bce` | `4978a057db6b` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 14:02:41 +0100 (20.94 h) | 1 | actividad-reciente (ultima mtime hace 20.9h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a81e-7103-7690-b324-9993f0626237` | `268dd8311fcd` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 14:03:25 +0100 (20.93 h) | 1 | actividad-reciente (ultima mtime hace 20.9h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a81e-812a-7fc1-8771-2d286a0d2556` | `06f0d1e670f7` | parche-equiv. (+0/-2) | si | 0 | 2026-12-24 14:12:31 +0100 (20.78 h) | 2 | actividad-reciente (ultima mtime hace 20.8h < 72h) |
| `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a829-c9a1-77d0-861c-a4e04f473975` | `72b8715af34d` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 14:13:12 +0100 (20.76 h) | 1 | actividad-reciente (ultima mtime hace 20.8h < 72h) |
| `.wt-264` | `b83408a12eaa` | parche-equiv. (+0/-1) | si | 0 | 2026-12-24 15:32:48 +0100 (19.44 h) | 1 | actividad-reciente (ultima mtime hace 19.4h < 72h) |

## Commits unicos en HEAD (`git log origin/main..<HEAD>`)

Registro previo a cualquier borrado. En los eliminados son los commits cuyo parche
ya existe en `origin/main` (cherry `-`); en los conservados quedan registrados con su
arbol. El ancestro literal no tiene commits unicos.

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a2744e-3d02-7bc3-b921-5ddc688f3d83` — CONSERVADO — HEAD `fe69f3902c5b594eae9a20646f5a896aec9a40a0`

- (ninguno: HEAD ancestro literal de `origin/main`)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27cdc-f8f1-7bb3-a5a6-93a844bd0352` — ELIMINADO — HEAD `f8776a308228587727254f2281fade28e7086a50`

- `f8776a308228587727254f2281fade28e7086a50` test(e2e): harden ux-tier2-panel-polish schema and persistence waits (TASK-125)
- `c1efb8514b7b77f547d4005f679e4d99648d009e` test(e2e): locate portaled menu dropdown by testid in ux-workspaces (TASK-125)
- `5ad83200696cdeed2b5029cd2981986005e66490` test(e2e): expect dock-prefs schemaVersion 4 in floating-panel spec (TASK-125)
- `b35a4fd19318991dc4d9178262217f987bb1a2e1` test(e2e): expect dock-prefs schemaVersion 4 after v3→v4 migration (TASK-125)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27cdc-fe82-73a0-aeb5-1f26a1f9817c` — ELIMINADO — HEAD `7e14eaa6c7ae3fb381506a6d03da2c34e7d21e49`

- `7e14eaa6c7ae3fb381506a6d03da2c34e7d21e49` test(e2e): flag product console noise blocking code-export zero-error assertion (TASK-126)
- `b53b0a19001a19b9be9c91dd675092524c1c34e2` test(e2e): calibrate readiness timeouts to 120s (TASK-126)
- `550a4897d93b2b322f3feec0a91569459ada6b44` test(e2e): canonical engine readiness waits in engine spec (TASK-126)
- `fe5f57263df2d6397d7a3ba386e237caad65db9c` test(e2e): canonical readiness and File-menu route in code-export (TASK-126)
- `b245882dbfc3def14aacce2e3ca9461872545f81` test(e2e): canonical AI panel open and readiness (TASK-126)
- `896762f0930401454faa5bf7155269d61c2d6c24` test(e2e): rehydrate project-store mirror in asset-thumbnails (TASK-126)
- `bc0b66380faa9c2a63bf87ace819e3abd83e9a04` test(e2e): open asset browser via Tools menu in bsn-import (TASK-126)
- `42aac2870417c2a4d7fc43b8c1df0932dd392921` test(e2e): filter console errors by type in export spec (TASK-126)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27cdd-03fd-7bb1-8095-5d43c4ffcb77` — ELIMINADO — HEAD `4d8e5063e12df5b61b2a5b29100bd7bf544484f3`

- `4d8e5063e12df5b61b2a5b29100bd7bf544484f3` test(e2e): rewrite tileset spec against the real Tools menu route (TASK-127)
- `64cb103fc22fe0f3f5886dc053f7c834f7c20c9b` test(e2e): harden no-window-prompts welcome overlay handling (TASK-127)
- `b551999a62ac1448959e68c203ccf07c183084c4` test(e2e): harden rename-inline welcome overlay handling (TASK-127)
- `bf5af53455513df00d0550095cb98371a7b84f3a` test(e2e): harden inspector-logic-actions instance selection (TASK-127)
- `39029184e8b8256ec863a3229643376ad8bed0ed` test(e2e): harden project-asset-browser catalog and seed handling (TASK-127)
- `4fc414235591bdbc34e79900105cff9f12a5a5db` test(e2e): harden scene-instance-placement seeding and contracts (TASK-127)
- `f4bf1ecf6e7931d3c8baaf5b3b14589287472ac1` test(e2e): harden inspector-override seeding and WASM contracts (TASK-127)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27df3-8393-7741-96f7-d431c2b5efed` — ELIMINADO — HEAD `032ed2715a5abbdd0cee20c238f1b819af06090e`

- `032ed2715a5abbdd0cee20c238f1b819af06090e` fix(frontend): stop Transform2D inputs overflowing the inspector card (TASK-128)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27ee0-519a-7401-83a3-25fd78675448` — ELIMINADO — HEAD `9f0dbceddaea2e805c64797779b308fc3ff34fee`

- `9f0dbceddaea2e805c64797779b308fc3ff34fee` fix(frontend): palette contrast, Escape focus and Ctrl+K from inputs (TASK-130)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27ee0-5c93-7220-9606-1f21ea386c29` — ELIMINADO — HEAD `88458f233ace98f13be1a3900d642012feb74c9d`

- `88458f233ace98f13be1a3900d642012feb74c9d` fix(frontend): logic editor occupies center area, recipe rows readable (TASK-131)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27ee0-6790-7343-bd63-bcd88d940a73` — ELIMINADO — HEAD `541b770206358ee04919c3daedbcd8ac904788c3`

- `541b770206358ee04919c3daedbcd8ac904788c3` fix(frontend): hierarchy context menu, Add Component dropdown and row tooltips (TASK-132)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27ef1-52e2-75f2-967f-bd63dcd3ba7c` — CONSERVADO — HEAD `067147886e81c98d333644445b63356fa798892f`

- `067147886e81c98d333644445b63356fa798892f` fix(frontend): validation/AI/tileset/asset-browser legibility and 24px targets (TASK-133)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27ef1-61c7-7c12-9fce-eed6b685aa20` — CONSERVADO — HEAD `7124e1c6077127e66a20e9e9f898e56134cdb122`

- `7124e1c6077127e66a20e9e9f898e56134cdb122` fix(frontend): dock collapse, in-flow banner, Code Editor center portal (TASK-134)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27ef1-6be4-75b0-9f84-a5a198bdf018` — ELIMINADO — HEAD `e8fc26974b4cd0775bd52d9457c61e04e61fe6bd`

- `e8fc26974b4cd0775bd52d9457c61e04e61fe6bd` fix(frontend): compact mode hierarchy, single Play, dialog and status fixes (TASK-135)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27ef1-76ec-7ca2-a26e-5b87878d96a4` — ELIMINADO — HEAD `32d89899cbc4670b4e517f4a8b22c02a24fa3f0c`

- `32d89899cbc4670b4e517f4a8b22c02a24fa3f0c` fix(frontend): export warning bullets and console %c sanitizing (TASK-136)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27f08-deeb-7541-9145-ee8deb541522` — ELIMINADO — HEAD `cdff8180e8b8cc7c4983f2ef6e89d3ef672d90a5`

- `cdff8180e8b8cc7c4983f2ef6e89d3ef672d90a5` fix(guard): real discard, name-preserving guard save, single dirty truth (TASK-138)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27f08-ea72-7593-9b77-1700231a807c` — ELIMINADO — HEAD `9ed355f3940fc1ef9fa7139ef922a87b04e140c4`

- `9ed355f3940fc1ef9fa7139ef922a87b04e140c4` fix(frontend): command palette finds UI-created entities via live scene snapshot (TASK-139)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27f08-f571-7d52-9466-1c056a363d89` — ELIMINADO — HEAD `028959731de07327d4ba291dfc8f1bc6397c9a65`

- `028959731de07327d4ba291dfc8f1bc6397c9a65` fix(frontend): paintable tileset canvas at usable zoom with legible labels (TASK-140)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27f0b-943f-79b1-82db-618cce47c053` — ELIMINADO — HEAD `b71641a4a5e6a589fba0ae1bfb0cff7a288c3178`

- `b71641a4a5e6a589fba0ae1bfb0cff7a288c3178` fix(frontend): import dialog usable file transfer and legibility (TASK-141)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27f0b-9fe1-7f81-9fa1-72de6e19eb49` — ELIMINADO — HEAD `24f1098f0012ffa97c806ed3aea70ecd46d2ef5b`

- `24f1098f0012ffa97c806ed3aea70ecd46d2ef5b` fix(frontend): Review in Change Workbench lands on the visible pending set (TASK-142)
- `f843808822e349de0610f59435be32d8e5cc87c3` fix(importer): materialize LevelDocument payloads on ChangeSet approval (TASK-142)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27f0b-aac3-7bf3-8a1e-a9d3aa29082d` — ELIMINADO — HEAD `b7922afafcda68b17b7eec16d1d276411b21f0e0`

- `b7922afafcda68b17b7eec16d1d276411b21f0e0` fix(frontend): asset-authoring view portals to center, honest prompt validation (TASK-143)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27f59-2466-7a40-9a20-e1fcbf3f53f9` — CONSERVADO — HEAD `af2075495c2f15ca3432da99566cd1065835ac83`

- `af2075495c2f15ca3432da99566cd1065835ac83` feat(demo): playable-platformer demo built with editor GUI (TASK-144)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27fca-6027-75a0-94cc-6a3f1e6f9091` — CONSERVADO — HEAD `08228d55bc1a9036680f34b329f1e6aabcb33ef2`

- `08228d55bc1a9036680f34b329f1e6aabcb33ef2` fix(logic): keyboard movement and jump in Play (TASK-147)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27fca-6c5d-7c62-a2c6-b4592a194623` — ELIMINADO — HEAD `eedda9ea8392ca706adce4b6e3fdf4e29d898ddf`

- `eedda9ea8392ca706adce4b6e3fdf4e29d898ddf` fix(gui): open demo-plataformas example from the GUI (TASK-148)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27fca-7a45-7ff0-8538-dd59826d027f` — ELIMINADO — HEAD `ded2138b869f25f7a860b46eed1ecee5c4585041`

- `ded2138b869f25f7a860b46eed1ecee5c4585041` fix(preview): publish FPS metrics on the held session guard (TASK-153)

### `subagent-v2-01a26923-8db3-7b72-896b-1ddd139d9565-01a27fca-8a6e-7920-96c6-9f4fc56f3e32` — ELIMINADO — HEAD `0cb280487a7f0767798b2741e31e090d559b9445`

- `0cb280487a7f0767798b2741e31e090d559b9445` fix(frontend): remove WASD/gamepad Play entries from cheat sheet (TASK-152)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a528-266d-7a90-8535-2f4fbf88695f` — CONSERVADO — HEAD `72a2fecf4e2915f2b446e40947e8197f473b578d`

- `72a2fecf4e2915f2b446e40947e8197f473b578d` feat(examples): composable technical demo from empty via SDK + OpenSandbox (TASK-205)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a528-2f18-7ec0-8a4f-7119e31fce12` — CONSERVADO — HEAD `502b7369f08f27e95174ef43e18d4e959d7d07e7`

- `502b7369f08f27e95174ef43e18d4e959d7d07e7` feat(editor-model,editor-application,editor-bevy): procedural audio studio C20 (TASK-226)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a52a-a89c-7a81-b9e3-69a6670a2b2c` — CONSERVADO — HEAD `f17fd185eb7c1b23f50f8f020e8d00c6f9766f20`

- `f17fd185eb7c1b23f50f8f020e8d00c6f9766f20` feat(editor-model,editor-application,editor-bevy): advanced atlas and texture sets C15 (TASK-221)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a533-fee9-7992-94ce-94ac34ae095a` — CONSERVADO — HEAD `e657e9744f7c1aaedf72f1c524575acdbf0c7ffa`

- `e657e9744f7c1aaedf72f1c524575acdbf0c7ffa` feat(editor-model): physics editor geometry and authoring C17 (TASK-223)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a539-0f19-7271-ba43-5167d5eec689` — CONSERVADO — HEAD `fdcebe74e114b22b358e8208fea1181e8133c5eb`

- `fdcebe74e114b22b358e8208fea1181e8133c5eb` feat(editor-model,editor-application): localization studio C21 (TASK-227)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a53c-1ddd-7221-9485-2bfa063e5a68` — CONSERVADO — HEAD `d55d3029bb8aa719a9fb3a3564c83dd460988de9`

- `d55d3029bb8aa719a9fb3a3564c83dd460988de9` feat(editor-model,editor-application,editor-bevy,frontend): raster and sprite studio C16 (TASK-222)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a541-35e9-78b0-bd02-9cf20e2670cb` — CONSERVADO — HEAD `2a23f615f7f75641e0e818c87774ed186c842aba`

- `2a23f615f7f75641e0e818c87774ed186c842aba` feat(editor-application): asset factory and AI providers C22 (TASK-228)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a544-ee9e-7740-8df2-adec7ec5d936` — CONSERVADO — HEAD `bbfff6827a545a0f7485780727f1943cd84ebc1b`

- `bbfff6827a545a0f7485780727f1943cd84ebc1b` feat(editor-model,editor-application,editor-bevy): sprite illuminator C18 (TASK-224)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a54f-d36e-7252-9991-08a51e44e6e7` — CONSERVADO — HEAD `fdd88564854c0956c7f84250008005f5eca8b87b`

- `fdd88564854c0956c7f84250008005f5eca8b87b` feat(editor-model,editor-application,editor-bevy): world studio procedural biomes (C19, TASK-225)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a550-d6ad-7163-aeca-be43ab8e5e50` — CONSERVADO — HEAD `d62363476ef567dbbf0449c1022fcafcf7f2d5d5`

- `d62363476ef567dbbf0449c1022fcafcf7f2d5d5` docs: independent acceptance R2 + composable demo (TASK-206)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a555-9318-7383-ae06-351807178d15` — CONSERVADO — HEAD `ef0a293a2ac94dbe9cd97e001084a364a8cdde06`

- `ef0a293a2ac94dbe9cd97e001084a364a8cdde06` feat(gameplay-runtime,editor-model,editor-bevy): gameplay lab behavior composition C23 (TASK-229)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a55e-2791-7850-9d5e-2f6d4186d4e7` — CONSERVADO — HEAD `917beb693be3593d3a3a957c18a49095db1b2f8e`

- `917beb693be3593d3a3a957c18a49095db1b2f8e` feat(doctor): Asset Doctor y Motion Doctor (TASK-230, C24)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a563-6408-7fe3-8d6d-1eb38e25fb23` — CONSERVADO — HEAD `bb540d93332ae398d5c040d7411bb16d7e106da3`

- `bb540d93332ae398d5c040d7411bb16d7e106da3` feat(gameplay-runtime,editor-bevy): replay and level validation C25 (TASK-231)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a563-699e-7632-8cac-dde4103d3052` — CONSERVADO — HEAD `02ff383ea3e61ed4202185c1827bfc4289caf82d`

- `02ff383ea3e61ed4202185c1827bfc4289caf82d` feat(design-lens): GDD enlazado, lentes C26 y descubrimiento paginado (TASK-232)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a74d-3bd6-7bc2-8728-0bd02fe0eea4` — CONSERVADO — HEAD `2426b5d126eb074e678a9a833e2effa4e2bfa895`

- `2426b5d126eb074e678a9a833e2effa4e2bfa895` fix(editor-bevy): make rig pose application atomic (TASK-234)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a74d-4ba9-7590-b6b3-1013f693166d` — CONSERVADO — HEAD `fa7b6d4dbf4a02c6f468daff1f8e1dde8f833128`

- `fa7b6d4dbf4a02c6f468daff1f8e1dde8f833128` feat(rig): separate rig definition, instance and selection (TASK-235/R02)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a74d-5c79-7ae3-8cb5-7beae6c12669` — CONSERVADO — HEAD `d951f353a5aa17e6690d24dfccd303c92c7c3f7b`

- `d951f353a5aa17e6690d24dfccd303c92c7c3f7b` feat(generators): separate sandbox artifact channel with typed receipt (TASK-239, R06)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a75b-4b60-7463-af18-ac4ab1f73e40` — CONSERVADO — HEAD `9d413b5148368983be1d48c134035967b0f20abc`

- `9d413b5148368983be1d48c134035967b0f20abc` refactor(pipelines): invoke tools/wasm-build instead of inline wasm shell (TASK-243)
- `d9b5dbdf4fa578325bd189b8908ce478d8ed9118` feat(wasm-build): extract wasm packaging oracle from pipeline shell (TASK-243)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a762-0faf-7e31-a434-8b63e544460b` — CONSERVADO — HEAD `cfd7ce3f19a07fa77421ed872cdbbdbcdf853339`

- `cfd7ce3f19a07fa77421ed872cdbbdbcdf853339` feat(rigging): shared semantic rig service for native and WASM (TASK-236)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a762-1b86-7b03-8048-13f372e044b7` — CONSERVADO — HEAD `83b203fb4f5465a7bace31f7f6ab547b214d011b`

- `83b203fb4f5465a7bace31f7f6ab547b214d011b` feat(generators): typed derivative receipt lookup and validation (TASK-240/R07)
- `1a067d5df1f432857bddb5dd7d349e1bbece85cb` feat(derivatives): geometry/appearance facets and override conflicts (TASK-240/R07)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a771-ef77-7d22-8c02-c1204db62de1` — CONSERVADO — HEAD `1564280edfe766bfab9caa46ca1863a811745ed2`

- `1564280edfe766bfab9caa46ca1863a811745ed2` feat(rigging): connect Rigging Studio to Bevy preview and offscreen runtime (TASK-237)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a77b-b8f4-7c42-90d4-85831aea12b8` — CONSERVADO — HEAD `c46f175489efdae9e54d05d6d6d02796fa010a60`

- `c46f175489efdae9e54d05d6d6d02796fa010a60` feat(rigging): semantic parity and Capability Passport for rig ops (TASK-238/R05)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a78b-116b-7cb0-9155-ec677f4609e6` — CONSERVADO — HEAD `936b753fe1c5d78fb0ee0f0f36a11eb22e44dcba`

- `936b753fe1c5d78fb0ee0f0f36a11eb22e44dcba` feat(character): composable biped+creature blueprint with physics and shared-rig variants (TASK-241)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a78b-2193-7553-9bef-fac7c035c95f` — CONSERVADO — HEAD `c7b27a611fdab6b93c20360eee493967dd35c8ee`

- `c7b27a611fdab6b93c20360eee493967dd35c8ee` feat(doctor): método tipado, referencias cruzadas y consulta selectiva

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a78b-2f85-79b1-a06c-bdd1124b3148` — CONSERVADO — HEAD `ccd53badb8aa6df00b0f6cde875ead6eb81eb8e0`

- `ccd53badb8aa6df00b0f6cde875ead6eb81eb8e0` test(pyramid): suite inventory without orphans and impact selection (TASK-244/R11)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a79a-ac9a-72e1-a7dc-25fa085fea87` — CONSERVADO — HEAD `03ba09414da6b8de6bd0e8ac009a05da3de3c34a`

- `03ba09414da6b8de6bd0e8ac009a05da3de3c34a` feat(examples): composition lab from empty via SDK with blueprint composition (TASK-245)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a7a8-ffe9-7012-a73e-4edbb7b788b1` — CONSERVADO — HEAD `ae3a1c7f4edd53e9e423ba058f733c18391ffbf7`

- `ae3a1c7f4edd53e9e423ba058f733c18391ffbf7` docs(acceptance): independent R3 acceptance with conditional verdict (TASK-246/R13)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a7d6-1d04-70e1-bce3-6986f76d4712` — CONSERVADO — HEAD `05cd5037bbd196a88010329b539749fd1a3bd4b6`

- `05cd5037bbd196a88010329b539749fd1a3bd4b6` feat(rig): canonical rig authority, derived flat view (TASK-258)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a7d6-2975-71f1-9980-5ac2ea54b985` — CONSERVADO — HEAD `1907c047d2c23f14669cdfede9587a0382ac53e6`

- `1907c047d2c23f14669cdfede9587a0382ac53e6` docs(acceptance): R3 evidence verdict and real-provider validation (TASK-261)
- `7e6cdda6e763446508d27cb0b94e883bd6e322ae` fix(generator): redact provider key in SandboxConfig Debug (TASK-261)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a7d6-3547-78d1-aa88-8a172d63922e` — CONSERVADO — HEAD `26b2d960558be8c94e31a1280aa22a295c1c2abf`

- `26b2d960558be8c94e31a1280aa22a295c1c2abf` test(budget): versioned baseline, shared spec-coverage model (TASK-262)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a7e8-6dd7-7e53-824b-a6e095fae9ba` — CONSERVADO — HEAD `b333623eb0120d8a07b43fc251a3f4e39fe76cc7`

- `b333623eb0120d8a07b43fc251a3f4e39fe76cc7` feat(rig): incremental Bevy runtime reconciliation with last-known-good (TASK-259)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a7e8-7907-7063-9850-c46e77d36e93` — CONSERVADO — HEAD `b6b95ec82023b3b6ab11256f42b75f66d2f88692`

- `b6b95ec82023b3b6ab11256f42b75f66d2f88692` feat(rig): consumer-observed CAS revisions and incremental replies (TASK-260)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a7fa-337e-7982-b08e-52f9e1a61eb5` — CONSERVADO — HEAD `b86699534a870566afd8e5bf5c513de22924b8ce`

- `b86699534a870566afd8e5bf5c513de22924b8ce` feat(selection): semantic intent/selection contract with observed revisions (TASK-247)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a806-d6c3-7b83-9c4a-a43ea4d12c85` — CONSERVADO — HEAD `8f29dc3c513cc44200092d4678d003757f5b451b`

- `8f29dc3c513cc44200092d4678d003757f5b451b` feat(changesets): transactional proposals, preview and atomic apply (TASK-248)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a806-e19d-71f2-8349-d35bcfb4b6b7` — CONSERVADO — HEAD `af64c9cbbc73ac9ae20e16d42183ee71222930e0`

- `af64c9cbbc73ac9ae20e16d42183ee71222930e0` feat(discovery): contextual discovery and composition plans as data (TASK-249)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a816-1cca-7951-8202-a77b6ec2a774` — CONSERVADO — HEAD `4d0d423094206c1f210c4209165dae94895163e9`

- `4d0d423094206c1f210c4209165dae94895163e9` feat(experiments): isolated parametrized variants via ChangeSet (TASK-250)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a816-2797-74d2-a980-c8ffce189bce` — CONSERVADO — HEAD `4978a057db6b2d697898062ab843ace913ca34e2`

- `4978a057db6b2d697898062ab843ace913ca34e2` feat(canvas): semantic viewport gestures to refs and proposals (TASK-252)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a81e-7103-7690-b324-9993f0626237` — CONSERVADO — HEAD `268dd8311fcd58361ccb6ca02012e70bc40b6c1c`

- `268dd8311fcd58361ccb6ca02012e70bc40b6c1c` feat(remix): linked variants and independent copies with provenance (TASK-251)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a81e-812a-7fc1-8771-2d286a0d2556` — CONSERVADO — HEAD `06f0d1e670f7af1fa9e2701ff580eff8937c576e`

- `06f0d1e670f7af1fa9e2701ff580eff8937c576e` feat(editor): playtest CLI SDK MCP surfaces (TASK-254)
- `0d9a3aa6bc4c04d26548e0919e752a9aa3aa5c3f` feat(gameplay-runtime): replay divergence inspection (TASK-254)

### `subagent-v2-01a2a356-1c76-7e53-99ea-17c41033c968-01a2a829-c9a1-77d0-861c-a4e04f473975` — CONSERVADO — HEAD `72b8715af34da212a128ad21bab1ddbb1d0ec276`

- `72b8715af34da212a128ad21bab1ddbb1d0ec276` feat(editor-model): sketch-to-scene/rig interpretation with explicit uncertainty

### `.wt-264` — CONSERVADO — HEAD `b83408a12eaa544146e354786c84ce7a70025d3a`

- `b83408a12eaa544146e354786c84ce7a70025d3a` feat(editor-application): semantic-unit undo/redo of ChangeSets (TASK-264)

## Conservado dudoso (resumen)

- 2 sucios antiguos: `...01a2744e-...` (ancestro literal, 3 entradas: ci.yml modificado y
  dos specs sin trackear) y `...01a27f59-...` (`frontend/node_modules` sin trackear).
- 8 no integrados (cherry `+`): hay que revisar su commit unico antes de poder borrarlos;
  estan listados arriba por arbol.
- 41 con actividad del 2026-12-24 (< 35 h): pertenecen a la sesion aun viva ese dia;
  con el umbral de 72 h ninguno era eliminable en el acto. Cuando envejezcan y sigan
  limpios e integrados, seran candidatos en una pasada posterior.
