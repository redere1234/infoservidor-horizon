# Info del Servidor (Horizon)

Plugin **solo de servidor** para Horizon: los jugadores no instalan nada.

- Scoreboard por jugador (rango, clan, dinero, ping, online, K/M, K/D, tiempo).
- Tab con título, ping y TPS. Rangos Owner, Admin y Usuario sobre la cabeza, en el Tab y en el chat.
- Economía: `/dinero`, `/pagar`, `/baltop`, `/tienda`, subasta `/ah` con buzón.
- Zonas protegidas que se compran con el Marcador de zona, **con opciones**.
- **Clanes** con banco, chat propio y sin fuego amigo.
- Todo se guarda sin perder nada (ver abajo).

## Zonas

`/zona` te da el Marcador: clic izquierdo = esquina 1, clic derecho = esquina 2. Luego `/zona crear <nombre>`.

| Comando | Qué hace |
|---|---|
| `/zona opciones` | Muestra las opciones de la zona donde estás |
| `/zona opcion <opción> <si\|no>` | Cambia una opción (solo el dueño, Owner o Admin) |
| `/zona confiar <jugador>` / `/zona quitar <jugador>` | Quién puede construir |
| `/zona renombrar <nombre>` | Cambia el nombre |
| `/zona info`, `/zona lista`, `/zona borrar`, `/zona cancelar` | Lo de siempre |
| `/zona servidor <nombre>` | Zona del servidor, gratis y sin límites (spawn, tiendas…). Owner/Admin |
| `/zona todas` | Todas las zonas del servidor. Owner/Admin |

Opciones de cada zona (por defecto en `zonas/ajustes.txt`, `defecto_...`):

| Opción | Por defecto | Si está en **no** |
|---|---|---|
| `dano` | no | Nadie recibe daño dentro: caídas, mobs, fuego, lava, flechas, jugadores |
| `pvp` | no | Los jugadores no se pueden pegar dentro |
| `monstruos` | no | No nacen mobs hostiles dentro |
| `explosiones` | no | Las explosiones no rompen bloques dentro |
| `animales` | no | Solo el dueño y sus confiados pueden lastimar animales, aldeanos y mascotas |
| `clan` | sí | (en **sí**) los de tu clan construyen sin `/zona confiar` |

Las zonas creadas antes de la 1.6.0 toman las opciones por defecto.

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

- `economia/` saldos, subastas, buzón, avisos, reloj · `zonas/zonas.txt` · `clanes/clanes.txt` · `rangos.txt`.
- Cada archivo de datos tiene una copia `.bak` idéntica. Si el principal aparece vacío, se usa la copia.
- Si un archivo no se puede leer (por ejemplo, el mundo aún no abrió), el plugin **no lo da por cargado y nunca guarda encima**: lo reintenta. Antes de la 1.6.0 eso podía borrar los saldos.
- Si una escritura falla, se reintenta cada 10 segundos.
- Se guarda todo al apagar el servidor y cada vez que el juego guarda el mundo.
- Copias rotativas cada 15 minutos en `respaldos/1` a `respaldos/4` (la última hora). Para recuperar algo, copia el archivo de ahí a su carpeta con el servidor apagado.
- Los avisos de ventas para jugadores desconectados ya no se pierden al reiniciar.

## Instalación

Pon `infoservidor-1.6.0.hmod` (de Releases) en la carpeta `horizon-mods` del **servidor**. Quita la versión anterior. Hecho para Horizon Nightly 2026-12-20 (SDK `c666da0`).

## Créditos

Dinorap4009 y Hark. Licencia MIT.
