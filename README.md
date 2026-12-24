# Info del Servidor (Horizon)

Plugin **solo de servidor** para Horizon: los jugadores no instalan nada.

- Scoreboard por jugador (rango, clan, dinero, ping, online, K/M, K/D, tiempo).
- Tab con título, ping y TPS. Rangos sobre la cabeza, en el Tab y en el chat.
- Economía: `/dinero`, `/pagar`, `/baltop`, `/tienda`, subasta `/ah` con buzón.
- **Modo Factions estilo HCF**: claims del clan con azada, DTR, raids, Safezone y Warzone.
- **7 rangos**: Owner, Admin, Mod, Helper, MVP, VIP y Usuario.
- **Clanes** con banco, chat propio y sin fuego amigo.
- **/home, /tpa, /rtp, /spawn y /f home** con cuenta atrás y bloqueo en combate.
- Todo se guarda sin perder nada (ver abajo).

## Factions (estilo HCF) — 1.8.0

El terreno es **del clan**. Se reclama con el **Marcador de claim** (una azada de oro), como en los servidores HCF.

1. `/f crear <nombre> <etiqueta>` y metéis dinero en el banco con `/f depositar <cantidad>`.
2. El líder usa `/f claim` y recibe el Marcador: **clic izquierdo** = esquina 1, **clic derecho** = esquina 2.
3. **Agachado + clic izquierdo** compra el claim (se paga del banco del clan). **Agachado + clic derecho** borra la selección. También vale `/f claim confirmar`.

Reglas del terreno:

- Solo en el Overworld, fuera de la **Warzone** (300 bloques alrededor de 0,0) y a 5 bloques o más de otros clanes. 3 claims por clan, lados de 5 a 150.
- Dentro de un claim **se recibe daño, hay PvP, nacen monstruos y se puede pegar a los animales**, como afuera. Lo que protege es que nadie de fuera rompe, pone, abre cofres ni vacía cubos, y las explosiones no rompen.
- `/zona confiar <jugador>` deja construir a alguien que no es del clan.

### DTR (Deaths Till Raidable)

- DTR del clan = **1.1 por miembro**, máximo **5.5**.
- Cada muerte de un miembro resta **1.0** y **congela** la recuperación **45 min**. Luego sube **0.1 cada 3 min**. Mínimo **-3**.
- Con **0 o menos** el clan está **RAIDEABLE**: cualquiera rompe, abre y las explosiones rompen en todos sus claims. Se anuncia a todo el servidor.
- `/f dtr` muestra el DTR y cuánto falta. `/f who [clan]` muestra miembros, banco, DTR y claims.

### Comandos /f

| Comando | Qué hace |
|---|---|
| `/f claim` · `/f claim confirmar` | Marcador de claim · comprar lo marcado |
| `/f unclaim` | Quita el claim donde estás (líder). Vuelve el 50 % al banco |
| `/f map` | Terreno a menos de 200 bloques |
| `/f dtr` · `/f who [clan]` | DTR · información del clan |
| `/f sethome` · `/f home` | Casa del clan (dentro del claim, líder) · ir (10 s quieto, no desde terreno enemigo ni en combate) |

`/f` es lo mismo que `/clan`, así que también funcionan `/f invitar`, `/f aceptar`, `/f salir`, `/f expulsar`, `/f lider`, `/f disolver`, `/f depositar`, `/f retirar` y `/c <mensaje>`.

### Zonas del servidor (staff)

| Comando | Qué hace |
|---|---|
| `/zona servidor <nombre>` | **Safezone** (spawn): nadie recibe daño, nadie construye |
| `/zona warzone <nombre>` | **Warzone** marcada: PvP y daño, nadie construye |
| `/zona opciones` · `/zona opcion <opción> <si\|no>` | Opciones de una zona del servidor (`dano`, `pvp`, `monstruos`, `explosiones`, `animales`) |
| `/zona dtr <número\|max>` | Pone el DTR del clan del claim donde estás |
| `/zona borrar` · `/zona todas` | Borrar cualquier zona · listar todas |

Se marcan con el mismo Marcador (`/zona` te lo da). Todo se ajusta en `zonas/ajustes.txt` (`dtr_por_miembro`, `dtr_maximo`, `dtr_por_muerte`, `dtr_minimo`, `dtr_congelado_minutos`, `dtr_regen_cantidad`, `dtr_regen_minutos`, `warzone_radio`, `warzone_construir`, `separacion`, `solo_overworld`…). Si ya tenías el archivo, las líneas nuevas se añaden solas.

**Zonas de antes:** pasan solas al clan de su dueño en cuanto el dueño tiene clan. Los claims de un clan disuelto se borran. Las opciones de daño, PvP, monstruos y animales ya no cuentan en los claims de jugador.

## Casas y teletransportes

| Comando | Qué hace |
|---|---|
| `/sethome [nombre]` · `/home [nombre]` · `/delhome <nombre>` · `/homes` | Casas: 3 (Usuario), 5 (VIP y Helper), 8 (MVP), 10 (staff) |
| `/tpa <jugador>` · `/tpahere <jugador>` | Pide ir a él o que venga a ti |
| `/tpaccept [jugador]` · `/tpdeny` · `/tpcancel` | Aceptar, rechazar o cancelar (vencen al minuto) |
| `/tptoggle` | No recibir solicitudes |
| `/rtp` (o `/wild`) | Te lleva a un sitio seguro al azar del Overworld, de 500 a 5000 bloques del centro, fuera de claims. Cada 5 min |
| `/spawn` · `/setspawn` | Ir al spawn · ponerlo (Owner/Admin) |

- Cuenta atrás de 3 s: si te mueves o te pegan, se cancela. El staff viaja al instante.
- No se puede viajar 15 s después de recibir un golpe de otro jugador (nada de huir de una pelea).
- No se pueden poner casas dentro del terreno de otro clan.
- Ajustes en `tp/ajustes.txt`; datos en `tp/homes.txt` y `tp/spawn.txt` (con copia `.bak` y respaldos como lo demás).

## Clanes

| Comando | Qué hace |
|---|---|
| `/clan crear <nombre> <etiqueta>` | Crea el clan (precio en `clanes/ajustes.txt`) |
| `/clan invitar <jugador>` · `/clan aceptar` · `/clan rechazar` | Invitaciones (vencen a los 5 min) |
| `/clan salir` · `/clan expulsar <jugador>` · `/clan lider <jugador>` · `/clan disolver` | Miembros y mando |
| `/clan info [nombre]` · `/clan lista` | Datos y ranking |
| `/clan depositar <cantidad>` · `/clan retirar <cantidad>` | Banco del clan (retira solo el líder) |
| `/clan fuegoamigo <si\|no>` | Si los del clan se pueden pegar (por defecto no) |
| `/clan color <color>` | Color de la etiqueta |
| `/c <mensaje>` o `/clan chat <mensaje>` | Chat solo del clan |

La etiqueta `[TAG]` sale en el chat y en el scoreboard.

## Subasta

Desde la 1.6.0 lo que se pone en `/ah` **ya no se anuncia en el chat**; solo lo ve quien vende. Para volver a anunciarlo: `anunciar_subastas=true` en `economia/ajustes.txt`.

## Guardado: que nada se pierda

Todo vive en `horizon-mod-data/infoservidor/`:

- `economia/` saldos, subastas, buzón, avisos, reloj · `zonas/zonas.txt` · `clanes/clanes.txt` · `zonas/dtr.txt` · `tp/homes.txt` · `tp/spawn.txt` · `tp/fhomes.txt` · `rangos.txt`.
- Cada archivo de datos tiene una copia `.bak` idéntica. Si el principal aparece vacío, se usa la copia.
- Si un archivo no se puede leer (por ejemplo, el mundo aún no abrió), el plugin **no lo da por cargado y nunca guarda encima**: lo reintenta. Antes de la 1.6.0 eso podía borrar los saldos.
- Las escrituras van a una cola: se escribe un archivo por tick, para no frenar el servidor. Si una falla, se reintenta.
- Se guarda todo al apagar el servidor y cada vez que el juego guarda el mundo.
- Copias rotativas cada 15 minutos en `respaldos/1` a `respaldos/4` (la última hora). Para recuperar algo, copia el archivo de ahí a su carpeta con el servidor apagado.
- Los avisos de ventas para jugadores desconectados ya no se pierden al reiniciar.

## Instalación

Pon `infoservidor-1.8.2.hmod` (de Releases) en la carpeta `horizon-mods` del **servidor**. Quita la versión anterior. Hecho para Horizon Nightly 2026-12-20 (SDK `c666da0`).

## Créditos

Dinorap4009 y Hark. Licencia MIT.

## Rangos

`/rango poner <jugador> <owner|admin|mod|helper|mvp|vip|usuario>` · `/rango quitar <jugador>` · `/rango lista`.

| Rango | Qué tiene |
|---|---|
| Owner, Admin, Mod | Staff: construyen en cualquier zona, comandos de staff, viajan al instante, 10 casas |
| Helper | Etiqueta azul, 5 casas |
| MVP | Etiqueta rosa, 8 casas |
| VIP | Etiqueta verde, 5 casas |
| Usuario | 3 casas |
