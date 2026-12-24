//! Info del Servidor 1.8.2
//! - 1.8.2: las escrituras en disco van a una cola y se escribe un archivo por tick (al guardar
//!   el mundo varias escrituras seguidas pasaban de los 100 ms).
//! - 1.8.1: arregla "epoch deadline: the call ran past its budget": cada 10 s se reescribían
//!   todos los saldos y subastas aunque no cambiaran; ahora solo lo que cambió, el trabajo de
//!   cada segundo va repartido en ticks distintos, las copias de seguridad van de un archivo
//!   por tick y /rtp carga el terreno con un ticket sin bloquear el servidor.
//! - 1.8.0: modo Factions estilo HCF: claims del clan con el Marcador (azada) pagados del banco,
//!   DTR del clan, Safezone/Warzone, sin protecciones de daño en los claims; /rtp, /f home;
//!   sin /back; rangos Mod, Helper, MVP y VIP.
//! - 1.7.0: /home, /sethome, /tpa, /tpahere, /back, /spawn (tp.rs) y DTR en las zonas: cada
//!   muerte de los miembros resta puntos; con 0 la zona queda raideable y se recupera sola.
//! - 1.6.0: zonas con opciones (sin daño, sin PvP, sin monstruos…), zonas del servidor,
//!   clanes, guardado seguro (nunca se guarda encima de lo que no se pudo leer, copia .bak,
//!   respaldos cada 15 min, se guarda al apagar y con cada guardado del mundo) y la subasta
//!   ya no se anuncia en el chat.
//! - 1.5.0: zonas protegidas (zonas.rs), /ah con buzón, orden, búsqueda y vencimiento,
//!   tienda más grande, y optimizado para muchos jugadores (archivos en caché, menos envíos).
//! - 1.4.0: economía, /tienda, /ah (subasta), /dinero, /pagar, /baltop y /eco (ver economia.rs).: un plugin solo de servidor (side = "server").
//!
//! - Scoreboard compacto a la derecha, distinto para cada jugador: rango, ping, online,
//!   kills/muertes, K/D y tiempo jugado.
//! - Tab: título y subtítulo arriba; online, ping y TPS abajo; jugadores ordenados por rango.
//! - Rangos Owner, Admin y Usuario: salen encima de la cabeza, en el Tab y en el chat.
//!   Se guardan en horizon-mod-data/infoservidor/rangos.txt y se cambian con /rango.
//!
//! Los rangos sobre la cabeza y en el Tab son equipos que solo se envían a los clientes
//! (paquetes `set_player_team`): no tocan el scoreboard guardado del mundo ni /team.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use mod_api::*;

mod clanes;
mod economia;
mod tp;
mod zonas;

const ID: &str = "infoservidor";
/// Cada cuántos ticks se refresca (20 ticks = 1 segundo).
const CADA: u64 = 20;
const CONFIG: &str = "config.txt";
const RANGOS: &str = "rangos.txt";

const CONFIG_INICIAL: &str = "\
# Info del Servidor: cambia lo que va después del =
# Colores con & (&6 dorado, &e amarillo, &a verde, &b celeste, &c rojo, &f blanco, &l negrita).
# Los cambios se ven solos en unos segundos (no hace falta reiniciar).

titulo=&6&lMI SERVIDOR

tab_titulo=&6&lMI SERVIDOR
tab_subtitulo=&7¡Bienvenido, diviértete!

# true para mostrar, false para quitar:
scoreboard=true
tab=true
rangos=true
# Chat con rango: [OWNER] Nombre » mensaje
chat=true
";

const RANGOS_INICIAL: &str = "\
# Rangos del servidor: Nombre=rango   (owner, admin, mod, helper, mvp, vip o usuario)
# Owner, Admin y Mod son staff (construyen en cualquier zona). VIP, MVP y Helper tienen casas extra.
# Quien no esté aquí es usuario. También se cambian en el juego con:
#   /rango poner <jugador> <rango>
#   /rango quitar <jugador>
#   /rango lista
DINORAP4009=owner
";

// ---------------------------------------------------------------- rangos

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Rango {
    Owner,
    Admin,
    Mod,
    Helper,
    Mvp,
    Vip,
    Usuario,
}

impl Rango {
    const TODOS: [Rango; 7] = [Rango::Owner, Rango::Admin, Rango::Mod, Rango::Helper, Rango::Mvp, Rango::Vip, Rango::Usuario];

    fn leer(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "owner" | "dueño" | "dueno" => Some(Rango::Owner),
            "admin" | "administrador" => Some(Rango::Admin),
            "mod" | "moderador" => Some(Rango::Mod),
            "helper" | "ayudante" => Some(Rango::Helper),
            "mvp" => Some(Rango::Mvp),
            "vip" => Some(Rango::Vip),
            "usuario" | "user" | "miembro" => Some(Rango::Usuario),
            _ => None,
        }
    }
    fn clave(self) -> &'static str {
        match self {
            Rango::Owner => "owner",
            Rango::Admin => "admin",
            Rango::Mod => "mod",
            Rango::Helper => "helper",
            Rango::Mvp => "mvp",
            Rango::Vip => "vip",
            Rango::Usuario => "usuario",
        }
    }
    fn etiqueta(self) -> &'static str {
        match self {
            Rango::Owner => "OWNER",
            Rango::Admin => "ADMIN",
            Rango::Mod => "MOD",
            Rango::Helper => "HELPER",
            Rango::Mvp => "MVP",
            Rango::Vip => "VIP",
            Rango::Usuario => "USUARIO",
        }
    }
    /// Color de la etiqueta.
    fn color(self) -> &'static str {
        match self {
            Rango::Owner => "dark_red",
            Rango::Admin => "gold",
            Rango::Mod => "dark_aqua",
            Rango::Helper => "blue",
            Rango::Mvp => "light_purple",
            Rango::Vip => "green",
            Rango::Usuario => "gray",
        }
    }
    /// Color del nombre (número de ChatFormatting y nombre).
    fn color_nombre(self) -> (i32, &'static str) {
        match self {
            Rango::Owner => (12, "red"),
            Rango::Admin => (14, "yellow"),
            Rango::Mod => (11, "aqua"),
            Rango::Helper => (9, "blue"),
            Rango::Mvp => (13, "light_purple"),
            Rango::Vip => (10, "green"),
            Rango::Usuario => (15, "white"),
        }
    }
    /// El equipo de cliente: el nombre ordena el Tab (owner arriba).
    fn equipo(self) -> &'static str {
        match self {
            Rango::Owner => "0infoserv_owner",
            Rango::Admin => "1infoserv_admin",
            Rango::Mod => "2infoserv_mod",
            Rango::Helper => "3infoserv_helper",
            Rango::Mvp => "4infoserv_mvp",
            Rango::Vip => "5infoserv_vip",
            Rango::Usuario => "6infoserv_usuario",
        }
    }
    /// 1.8.0: Owner, Admin y Mod: construyen en cualquier zona y usan los comandos de staff.
    fn staff(self) -> bool {
        matches!(self, Rango::Owner | Rango::Admin | Rango::Mod)
    }
    /// 1.8.0: casas extra (/sethome) según el rango.
    fn casas_extra(self) -> usize {
        match self {
            Rango::Mvp => 5,
            Rango::Vip | Rango::Helper => 2,
            _ => 0,
        }
    }
    /// "[OWNER] " con su color y negrita.
    fn prefijo(self) -> Text {
        Text::literal("")
            .append(color("[", "dark_gray"))
            .append(negrita(color(self.etiqueta(), self.color())))
            .append(color("] ", "dark_gray"))
    }
}

fn leer_rangos(texto: &str) -> BTreeMap<String, (String, Rango)> {
    let mut m = BTreeMap::new();
    for linea in texto.lines() {
        let linea = linea.trim_start_matches('\u{feff}').trim();
        if linea.starts_with('#') {
            continue;
        }
        let Some((n, r)) = linea.split_once('=') else { continue };
        let n = n.trim();
        if n.is_empty() {
            continue;
        }
        if let Some(r) = Rango::leer(r) {
            m.insert(n.to_lowercase(), (n.to_string(), r));
        }
    }
    m
}

fn escribir_rangos(m: &BTreeMap<String, (String, Rango)>) -> String {
    let mut s = String::from(
        "# Rangos del servidor: Nombre=rango   (owner, admin, mod, helper, mvp, vip o usuario)\n\
         # Quien no esté aquí es usuario. También: /rango poner, /rango quitar, /rango lista\n",
    );
    let mut v: Vec<_> = m.values().collect();
    v.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    for (n, r) in v {
        s.push_str(&format!("{n}={}\n", r.clave()));
    }
    s
}

// ---------------------------------------------------------------- config

struct Config {
    titulo: String,
    tab_titulo: String,
    tab_subtitulo: String,
    scoreboard: bool,
    tab: bool,
    rangos: bool,
    chat: bool,
}

impl Config {
    fn leer(texto: &str) -> Self {
        let mut c = Config {
            titulo: "&6&lMI SERVIDOR".into(),
            tab_titulo: "&6&lMI SERVIDOR".into(),
            tab_subtitulo: String::new(),
            scoreboard: true,
            tab: true,
            rangos: true,
            chat: true,
        };
        for linea in texto.lines() {
            let linea = linea.trim_start_matches('\u{feff}').trim();
            if linea.starts_with('#') {
                continue;
            }
            let Some((k, v)) = linea.split_once('=') else { continue };
            let v = v.trim().to_string();
            match k.trim() {
                "titulo" => c.titulo = v,
                "tab_titulo" => c.tab_titulo = v,
                "tab_subtitulo" => c.tab_subtitulo = v,
                "scoreboard" => c.scoreboard = v != "false",
                "tab" => c.tab = v != "false",
                "rangos" => c.rangos = v != "false",
                "chat" => c.chat = v != "false",
                _ => {}
            }
        }
        c
    }
}

/// Ticks del servidor desde que cargó el plugin (para la caché de archivos).
pub(crate) static TICK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Caché de archivos: (tick en que se leyó, texto). Se vuelven a leer cada 5 segundos,
/// así editar un .txt se nota solo y ningún hook lee el disco cada vez.
static CACHE: Mutex<BTreeMap<String, (u64, String)>> = Mutex::new(BTreeMap::new());
const CACHE_TICKS: u64 = 100;

/// Archivos de AJUSTES (los edita el dueño): si no existen, se crean con el texto inicial.
/// 1.6.0: solo se crean cuando de verdad no existen (antes, cualquier error de lectura,
/// como arrancar sin mundo abierto, los reescribía).
pub(crate) fn leer_archivo(host: &dyn ServerHost, nombre: &str, inicial: &str) -> String {
    let ahora = TICK.load(std::sync::atomic::Ordering::Relaxed);
    if let Ok(c) = CACHE.try_lock() {
        if let Some((t, texto)) = c.get(nombre) {
            if ahora.saturating_sub(*t) < CACHE_TICKS {
                return texto.clone();
            }
        }
    }
    let Ok(p) = ConfigPath::new(nombre) else { return inicial.to_string() };
    let texto = match host.data_files().read(&p) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(ConfigFileError::NotFound) => {
            if !inicial.is_empty() {
                let _ = host.data_files().write(&p, inicial.as_bytes());
            }
            inicial.to_string()
        }
        // Otro error: no se toca el archivo ni se guarda en caché.
        Err(_) => return inicial.to_string(),
    };
    if let Ok(mut c) = CACHE.try_lock() {
        c.insert(nombre.to_string(), (ahora, texto.clone()));
    }
    texto
}

/// 1.6.0: archivos de DATOS (saldos, zonas, clanes, subastas…). `Some("")` si aún no
/// existen; `None` si no se pudieron leer: entonces el módulo no se da por cargado y lo
/// vuelve a intentar, y nunca guarda encima (así nada se borra por un error de lectura).
/// Si el archivo está vacío pero su copia `.bak` no, se usa la copia.
pub(crate) fn leer_datos(host: &dyn ServerHost, nombre: &str) -> Option<String> {
    let leer = |n: &str| -> Option<Option<String>> {
        let p = ConfigPath::new(n).ok()?;
        match host.data_files().read(&p) {
            Ok(b) => Some(Some(String::from_utf8_lossy(&b).into_owned())),
            Err(ConfigFileError::NotFound) => Some(None),
            Err(_) => None,
        }
    };
    let principal = leer(nombre)?;
    let tiene_datos = |t: &str| t.lines().any(|l| { let l = l.trim(); !l.is_empty() && !l.starts_with('#') });
    match principal {
        Some(t) if tiene_datos(&t) => Some(t),
        otro => {
            let copia = leer(&format!("{nombre}.bak")).flatten().filter(|t| tiene_datos(t));
            Some(copia.unwrap_or_else(|| otro.unwrap_or_default()))
        }
    }
}

/// 1.6.0: guarda un archivo de datos. La escritura de Horizon es atómica (nunca queda a
/// medias); además se deja una copia `.bak` igual, por si el principal se borra a mano.
/// Devuelve false si no se pudo: quien llama lo intenta otra vez más tarde.
/// 1.8.2: ya no escribe en el momento: deja el archivo en la cola de escritura y el tick
/// escribe un archivo por vez (cada escritura en disco puede tardar decenas de ms, y varias
/// juntas pasaban del límite de 100 ms de Horizon, sobre todo al guardar el mundo).
pub(crate) fn escribir_datos(_host: &dyn ServerHost, nombre: &str, texto: &str) -> bool {
    if ConfigPath::new(nombre).is_err() {
        return false;
    }
    encolar(nombre, texto);
    encolar(&format!("{nombre}.bak"), texto);
    true
}

/// Cola de escritura: (archivo, contenido). Si el archivo ya estaba en cola, se cambia el
/// contenido por el nuevo y no se escribe dos veces.
static COLA: Mutex<std::collections::VecDeque<(String, String)>> = Mutex::new(std::collections::VecDeque::new());

fn encolar(nombre: &str, texto: &str) {
    let mut c = COLA.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = c.iter_mut().find(|(n, _)| n == nombre) {
        x.1 = texto.to_string();
    } else {
        c.push_back((nombre.to_string(), texto.to_string()));
    }
}

/// Escribe el siguiente archivo de la cola. Devuelve true si escribió algo.
fn escribir_siguiente(host: &dyn ServerHost) -> bool {
    let Some((nombre, texto)) = COLA.try_lock().ok().and_then(|mut c| c.pop_front()) else { return false };
    let ok = ConfigPath::new(&nombre).map(|p| host.data_files().write(&p, texto.as_bytes()).is_ok()).unwrap_or(true);
    if !ok {
        // Se reintenta más tarde (al final de la cola), salvo que ya haya una versión más nueva.
        let mut c = COLA.lock().unwrap_or_else(|e| e.into_inner());
        if !c.iter().any(|(n, _)| *n == nombre) {
            c.push_back((nombre, texto));
        }
    }
    true
}

/// Al apagar: se escribe todo lo que quede.
fn vaciar_cola(host: &dyn ServerHost) {
    for _ in 0..200 {
        if !escribir_siguiente(host) {
            break;
        }
    }
}

/// Escribe un archivo de ajustes (rangos, config) y actualiza la caché.
pub(crate) fn escribir_archivo(host: &dyn ServerHost, nombre: &str, texto: &str) -> bool {
    let ok = ConfigPath::new(nombre).map(|p| host.data_files().write(&p, texto.as_bytes()).is_ok()).unwrap_or(false);
    let ahora = TICK.load(std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut c) = CACHE.try_lock() {
        c.insert(nombre.to_string(), (ahora, texto.to_string()));
    }
    ok
}

/// 1.6.0: copias de seguridad rotativas: cada 15 minutos (y al apagar) se copian todos los
/// archivos de datos a respaldos/1..4/ (la última hora). Para recuperar algo, copia el
/// archivo de ahí a su carpeta con el servidor apagado.
const DATOS: [&str; 11] = [
    "economia/saldos.txt",
    "economia/subasta.txt",
    "economia/buzon.txt",
    "economia/avisos.txt",
    "zonas/zonas.txt",
    "clanes/clanes.txt",
    "rangos.txt",
    "tp/homes.txt",
    "tp/spawn.txt",
    "tp/fhomes.txt",
    "zonas/dtr.txt",
];
static RESPALDO: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[allow(dead_code)]
pub(crate) fn respaldar(host: &dyn ServerHost) {
    let n = RESPALDO.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 4 + 1;
    for nombre in DATOS {
        respaldar_uno(host, n, nombre);
    }
}

fn respaldar_uno(host: &dyn ServerHost, n: u64, nombre: &str) {
    let Ok(p) = ConfigPath::new(nombre) else { return };
    if let Ok(b) = host.data_files().read(&p) {
        if let Ok(dest) = ConfigPath::new(&format!("respaldos/{n}/{}", nombre.replace('/', "_"))) {
            let _ = host.data_files().write(&dest, &b);
        }
    }
}

/// 1.8.1: copia de seguridad repartida: un archivo por tick, para no pasar del límite.
static RESPALDO_PASO: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

/// Guarda todo (al apagar el servidor).
pub(crate) fn guardar_todo(host: &dyn ServerHost) {
    economia::guardar_todo(host);
    zonas::guardar_si_hace_falta(host);
    clanes::guardar_si_hace_falta(host);
    tp::guardar_si_hace_falta(host);
}

/// 1.8.1: guarda solo lo que cambió (cada 10 s y al guardar el mundo). Antes se reescribían
/// todos los saldos y subastas cada 10 s aunque nada cambiara, y con el tiempo eso pasaba
/// del límite de 100 ms que Horizon da a cada hook.
pub(crate) fn guardar_pendiente(host: &dyn ServerHost) {
    economia::guardar_si_hace_falta(host);
    zonas::guardar_si_hace_falta(host);
    clanes::guardar_si_hace_falta(host);
    tp::guardar_si_hace_falta(host);
}

fn config(host: &dyn ServerHost) -> Config {
    Config::leer(&leer_archivo(host, CONFIG, CONFIG_INICIAL))
}

fn rangos(host: &dyn ServerHost) -> BTreeMap<String, (String, Rango)> {
    leer_rangos(&leer_archivo(host, RANGOS, RANGOS_INICIAL))
}

fn rango_de(m: &BTreeMap<String, (String, Rango)>, nombre: &str) -> Rango {
    m.get(&nombre.to_lowercase()).map(|x| x.1).unwrap_or(Rango::Usuario)
}

// ---------------------------------------------------------------- texto

/// Convierte "&6&lHola" (o con §) en un Text con colores.
fn legacy(host: &dyn ServerHost, s: &str) -> Text {
    let s = s.replace('&', "§");
    host.text_from_legacy(&s).unwrap_or_else(|_| Text::literal(s.replace('§', "")))
}

fn color(t: &str, c: &str) -> Text {
    let mut x = Text::literal(t);
    x.style.color = Some(c.to_string());
    x
}

fn negrita(mut t: Text) -> Text {
    t.style.bold = Some(true);
    t
}

/// Un número de las estadísticas ("minecraft:deaths", ...), 0 si aún no hay.
fn stat(json: &str, clave: &str) -> u64 {
    let aguja = format!("\"{clave}\":");
    let Some(i) = json.find(&aguja) else { return 0 };
    json[i + aguja.len()..]
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse()
        .unwrap_or(0)
}

fn tiempo(ticks: u64) -> String {
    let min = ticks / 20 / 60;
    let (h, m) = (min / 60, min % 60);
    if h >= 24 {
        format!("{}d {}h", h / 24, h % 24)
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

fn color_ping(ms: i32) -> &'static str {
    match ms {
        i32::MIN..=80 => "green",
        81..=150 => "yellow",
        151..=300 => "gold",
        _ => "red",
    }
}

fn color_tps(tps: f64) -> &'static str {
    if tps >= 18.0 {
        "green"
    } else if tps >= 15.0 {
        "yellow"
    } else {
        "red"
    }
}

fn tps(host: &dyn ServerHost) -> f64 {
    let (rate, ms) = host.tick_stats();
    let rate = rate as f64;
    if ms > 0.0 { rate.min(1000.0 / ms) } else { rate }
}

/// Una fila del scoreboard: "» Texto" a la izquierda y el valor a la derecha.
fn fila(etiqueta: &str, c: &str, valor: Text) -> SidebarLine {
    let t = color(etiqueta, c);
    SidebarLine::new(t, Some(valor))
}

// ---------------------------------------------------------------- estado

#[derive(Default)]
struct Estado {
    ticks: u64,
    /// Si el scoreboard estaba puesto (para quitarlo al desactivarlo).
    puesto: bool,
    /// Clientes que ya tienen los tres equipos de rango.
    con_equipos: BTreeSet<u128>,
    /// Rango que cada nombre tiene ya en los clientes.
    enviado: BTreeMap<String, Rango>,
    /// Estadísticas leídas de cada jugador: (tick, (kills, muertes, jugado)).
    /// Se releen cada 10 s, no cada segundo (con muchos jugadores pesa).
    stats: BTreeMap<u128, (u64, (u64, u64, u64))>,
    /// Lo último que se envió de scoreboard y Tab a cada jugador: si no cambió, no se reenvía.
    ultimo_sidebar: BTreeMap<u128, String>,
    ultimo_tab: BTreeMap<u128, String>,
}

static ESTADO: Mutex<Option<Estado>> = Mutex::new(None);

fn con_estado<R>(f: impl FnOnce(&mut Estado) -> R) -> Option<R> {
    let mut g = ESTADO.try_lock().ok()?;
    Some(f(g.get_or_insert_with(Estado::default)))
}

fn paquete_equipo(host: &mut dyn ServerHost, spec: TeamPacketSpec) -> Option<ClientboundPlayPacket> {
    let body = host.team_packet_body(spec).ok()?;
    let id = Identifier::parse("minecraft:set_player_team").ok()?;
    Some(ClientboundPlayPacket::new(id, body))
}

fn parametros(r: Rango) -> TeamParameters {
    let mut p = TeamParameters::new();
    p.display_name = Text::literal(r.etiqueta());
    p.prefix = r.prefijo();
    p.color = Some(r.color_nombre().0);
    p
}

/// Pone los rangos sobre la cabeza y en el Tab de cada cliente.
fn sincronizar_rangos(host: &mut dyn ServerHost, online: &[(PlayerRef, String, Rango)]) {
    let Some((nuevos, cambios)) = con_estado(|e| {
        let uuids: BTreeSet<u128> = online.iter().map(|(p, _, _)| p.uuid()).collect();
        e.con_equipos.retain(|u| uuids.contains(u));
        let nombres: BTreeSet<&str> = online.iter().map(|(_, n, _)| n.as_str()).collect();
        e.enviado.retain(|n, _| nombres.contains(n.as_str()));
        let nuevos: Vec<PlayerRef> = online
            .iter()
            .filter(|(p, _, _)| !e.con_equipos.contains(&p.uuid()))
            .map(|(p, _, _)| *p)
            .collect();
        let cambios: Vec<(String, Rango)> = online
            .iter()
            .filter(|(_, n, r)| e.enviado.get(n) != Some(r))
            .map(|(_, n, r)| (n.clone(), *r))
            .collect();
        (nuevos, cambios)
    }) else {
        return;
    };

    // Clientes nuevos: crean los tres equipos con quienes ya están.
    for p in &nuevos {
        let mut lista = Vec::new();
        for r in Rango::TODOS {
            let miembros: Vec<String> =
                online.iter().filter(|(_, _, x)| *x == r).map(|(_, n, _)| n.clone()).collect();
            if let Some(q) = paquete_equipo(host, TeamPacketSpec::Remove { name: r.equipo().into() }) {
                lista.push(q);
            }
            let spec = TeamPacketSpec::Create { name: r.equipo().into(), parameters: parametros(r), players: miembros };
            if let Some(q) = paquete_equipo(host, spec) {
                lista.push(q);
            }
        }
        let mut ok = true;
        for q in lista {
            ok &= host.player_send_packet(*p, q).is_ok();
        }
        if ok {
            let uuid = p.uuid();
            con_estado(|e| e.con_equipos.insert(uuid));
        }
    }

    // Rangos que cambiaron o jugadores que entraron: a los clientes que ya tenían equipos.
    if cambios.is_empty() {
        return;
    }
    let nuevos: BTreeSet<u128> = nuevos.iter().map(|p| p.uuid()).collect();
    for (nombre, r) in &cambios {
        let Some(q) = paquete_equipo(host, TeamPacketSpec::Join { name: r.equipo().into(), players: vec![nombre.clone()] })
        else {
            continue;
        };
        for (p, _, _) in online {
            if !nuevos.contains(&p.uuid()) {
                let _ = host.player_send_packet(*p, q.clone());
            }
        }
    }
    con_estado(|e| {
        for (n, r) in cambios {
            e.enviado.insert(n, r);
        }
    });
}

/// Quita los equipos de rango de todos los clientes (cuando se pone rangos=false).
fn quitar_rangos(host: &mut dyn ServerHost, online: &[(PlayerRef, String, Rango)]) {
    let Some(tenian) = con_estado(|e| {
        e.enviado.clear();
        std::mem::take(&mut e.con_equipos)
    }) else {
        return;
    };
    for (p, _, _) in online {
        if !tenian.contains(&p.uuid()) {
            continue;
        }
        for r in Rango::TODOS {
            if let Some(q) = paquete_equipo(host, TeamPacketSpec::Remove { name: r.equipo().into() }) {
                let _ = host.player_send_packet(*p, q);
            }
        }
    }
}

// ---------------------------------------------------------------- refresco

fn refrescar(host: &mut dyn ServerHost) {
    let c = config(&*host);
    let mapa = rangos(&*host);
    let online: Vec<(PlayerRef, String, Rango)> = host
        .players()
        .server_players()
        .into_iter()
        .map(|p| {
            let n = p.name(&*host).unwrap_or_default();
            let r = rango_de(&mapa, &n);
            (p, n, r)
        })
        .collect();

    if c.rangos {
        sincronizar_rangos(host, &online);
    } else {
        quitar_rangos(host, &online);
    }

    let n = online.len();
    let max = host.server_max_players();
    let conectados = match max {
        Some(m) => format!("{n}/{m}"),
        None => n.to_string(),
    };
    let tps = tps(&*host);
    let tps_txt = color(&format!("{:.1}", tps.min(20.0)), color_tps(tps));
    let quitar = con_estado(|e| e.puesto).unwrap_or(false);

    for (p, _nombre, rango) in &online {
        let p = *p;
        let ms = p.latency(&*host).unwrap_or(0);
        let ping = color(&format!("{ms}ms"), color_ping(ms));

        economia::cuenta(&*host, p.uuid(), _nombre);
        if c.scoreboard {
            let ahora = TICK.load(std::sync::atomic::Ordering::Relaxed);
            let guardadas = con_estado(|e| e.stats.get(&p.uuid()).copied()).flatten();
            // Cada jugador relee sus estadísticas en un tick distinto, para repartir el trabajo.
            let desfase = (p.uuid() % 200) as u64;
            let (kills, muertes, jugado) = match guardadas {
                Some((t, v)) if ahora.saturating_sub(t) < 600 => v,
                _ => {
                    let stats = p.statistics(&*host).unwrap_or_default();
                    let v = (
                        stat(&stats, "minecraft:player_kills"),
                        stat(&stats, "minecraft:deaths"),
                        stat(&stats, "minecraft:play_time"),
                    );
                    let marca = if guardadas.is_none() { ahora.saturating_sub(desfase) } else { ahora };
                    con_estado(|e| e.stats.insert(p.uuid(), (marca, v)));
                    v
                }
            };
            let kd = if muertes == 0 { kills as f64 } else { kills as f64 / muertes as f64 };
            // 1.3.0: aún más pequeño: 6 filas, sin líneas vacías ni IP.
            let lineas = vec![
                fila("Rango", "gray", negrita(color(rango.etiqueta(), rango.color()))),
                fila(
                    "Clan",
                    "gray",
                    match clanes::etiqueta(p.uuid()) {
                        Some((tag, c)) => color(&tag, &c),
                        None => color("—", "dark_gray"),
                    },
                ),
                fila("Dinero", "gray", color(&economia::corto(economia::saldo_rapido(p.uuid()).unwrap_or(0)), "gold")),
                fila("Ping", "gray", ping.clone()),
                fila("Online", "gray", color(&conectados, "white")),
                fila(
                    "K/M",
                    "gray",
                    Text::literal("")
                        .append(color(&kills.to_string(), "green"))
                        .append(color("/", "dark_gray"))
                        .append(color(&muertes.to_string(), "red")),
                ),
                fila("K/D", "gray", color(&format!("{kd:.2}"), "white")),
                fila("Tiempo", "gray", color(&tiempo(jugado), "white")),
            ];
            let dinero = economia::saldo_rapido(p.uuid()).unwrap_or(0);
            let firma = format!("{}|{}|{dinero}|{ms}|{conectados}|{kills}|{muertes}|{}|{:?}", c.titulo, rango.clave(), jugado / 1200, clanes::etiqueta(p.uuid()));
            let igual = con_estado(|e| e.ultimo_sidebar.get(&p.uuid()) == Some(&firma)).unwrap_or(false);
            if !igual {
                let titulo = legacy(&*host, &c.titulo);
                if p.set_sidebar(host, Some(Sidebar::new(titulo, lineas))).unwrap_or(false) {
                    con_estado(|e| e.ultimo_sidebar.insert(p.uuid(), firma));
                }
            }
        } else if quitar {
            let _ = p.set_sidebar(host, None);
            con_estado(|e| e.ultimo_sidebar.remove(&p.uuid()));
        }

        if c.tab {
            let mut cabeza = legacy(&*host, &c.tab_titulo);
            if !c.tab_subtitulo.is_empty() {
                cabeza = cabeza.append(Text::literal("\n")).append(legacy(&*host, &c.tab_subtitulo));
            }
            let sep = color("  •  ", "dark_gray");
            // 1.3.0: sin Online ni IP en el Tab.
            let pie = Text::literal("")
                .append(color("Tu ping ", "gray"))
                .append(ping)
                .append(sep)
                .append(color("TPS ", "gray"))
                .append(tps_txt.clone());
            let firma = format!("{}|{}|{ms}|{:.1}", c.tab_titulo, c.tab_subtitulo, tps.min(20.0));
            let igual = con_estado(|e| e.ultimo_tab.get(&p.uuid()) == Some(&firma)).unwrap_or(false);
            if !igual && p.tab_list(host, &cabeza, &pie).unwrap_or(false) {
                con_estado(|e| e.ultimo_tab.insert(p.uuid(), firma));
            }
        }
    }
    con_estado(|e| e.puesto = c.scoreboard);
}

// ---------------------------------------------------------------- /rango

fn responder(host: &mut dyn ServerHost, t: Text) {
    let _ = host.commands().feedback(t);
}

fn puede_cambiar(host: &dyn ServerHost, src: &CommandSource, mapa: &BTreeMap<String, (String, Rango)>) -> bool {
    match src {
        CommandSource::Console { .. } => true,
        CommandSource::Player { player, permission } => {
            let nombre = player.name(host).unwrap_or_default();
            rango_de(mapa, &nombre) == Rango::Owner || matches!(permission, PermissionLevel::Admins | PermissionLevel::Owners)
        }
        _ => false,
    }
}

fn texto_arg(cmd: &CommandInvocation, nombre: &str) -> Option<String> {
    match cmd.argument(nombre)? {
        CommandArgumentValue::String(s) => Some(s.clone()),
        CommandArgumentValue::Player(p) => Some(format!("{p:?}")),
        _ => None,
    }
}

fn comando_rango(host: &mut dyn ServerHost, src: &CommandSource, cmd: &CommandInvocation) {
    let mut mapa = rangos(&*host);
    let sub = cmd.literals.get(1).map(String::as_str).unwrap_or("");
    match sub {
        "lista" => {
            let mut t = Text::literal("").append(negrita(color("Rangos del servidor", "gold")));
            for r in Rango::TODOS.into_iter().filter(|r| *r != Rango::Usuario) {
                let mut nombres: Vec<&str> =
                    mapa.values().filter(|(_, x)| *x == r).map(|(n, _)| n.as_str()).collect();
                nombres.sort_by_key(|n| n.to_lowercase());
                let lista = if nombres.is_empty() { "—".to_string() } else { nombres.join(", ") };
                t = t.append(Text::literal("\n")).append(r.prefijo()).append(color(&lista, "white"));
            }
            t = t
                .append(Text::literal("\n"))
                .append(Rango::Usuario.prefijo())
                .append(color("todos los demás", "gray"));
            responder(host, t);
        }
        "poner" | "quitar" => {
            if !puede_cambiar(&*host, src, &mapa) {
                responder(host, color("Solo un Owner (o un operador) puede cambiar rangos.", "red"));
                return;
            }
            let Some(jugador) = texto_arg(cmd, "jugador") else { return };
            let nuevo = if sub == "quitar" {
                Rango::Usuario
            } else {
                match texto_arg(cmd, "rango").and_then(|r| Rango::leer(&r)) {
                    Some(r) => r,
                    None => {
                        responder(host, color("Rango no válido. Usa owner, admin, mod, helper, mvp, vip o usuario.", "red"));
                        return;
                    }
                }
            };
            if nuevo == Rango::Usuario {
                mapa.remove(&jugador.to_lowercase());
            } else {
                mapa.insert(jugador.to_lowercase(), (jugador.clone(), nuevo));
            }
            if let Ok(p) = ConfigPath::new(RANGOS) {
                let _ = host.data_files().write(&p, escribir_rangos(&mapa).as_bytes());
            }
            responder(
                host,
                Text::literal("")
                    .append(color(&jugador, "white"))
                    .append(color(" ahora es ", "gray"))
                    .append(nuevo.prefijo()),
            );
            refrescar(host);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- hooks

#[derive(Default)]
struct InfoServidor;

#[mod_api::horizon_mod]
impl Hooks for InfoServidor {
    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        if !matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) || !host.on(ID) {
            return;
        }
        TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // Nunca bloquear el hook: si el estado está ocupado, se salta este tick.
        let Some(toca) = con_estado(|e| {
            e.ticks += 1;
            e.ticks % CADA == 0
        }) else {
            return;
        };
        let _ = toca;
        // 1.8.1: el trabajo de cada segundo se reparte en ticks distintos (antes todo caía en
        // el mismo tick y, con muchos jugadores y datos, pasaba de los 100 ms).
        let fase = con_estado(|e| e.ticks % CADA).unwrap_or(1);
        match fase {
            0 => refrescar(host),
            4 => economia::segundo(host),
            8 => {
                let admins: BTreeSet<String> = rangos(&*host)
                    .into_iter()
                    .filter(|(_, (_, r))| r.staff())
                    .map(|(k, _)| k)
                    .collect();
                zonas::segundo(host, admins);
            }
            12 => clanes::segundo(&*host),
            16 => tp::segundo(host),
            _ => {}
        }
        // Guarda cada 10 segundos solo lo que cambió (y reintenta lo que no se pudo guardar).
        if con_estado(|e| e.ticks % 200 == 10).unwrap_or(false) {
            guardar_pendiente(&*host);
        }
        // Copias de seguridad cada 15 minutos, un archivo por tick.
        use std::sync::atomic::Ordering::Relaxed;
        if con_estado(|e| e.ticks % 18_000 == 2).unwrap_or(false) {
            RESPALDO.fetch_add(1, Relaxed);
            RESPALDO_PASO.store(0, Relaxed);
        }
        // 1.8.2: como mucho una escritura en disco por tick: primero la cola, luego respaldos.
        if escribir_siguiente(&*host) {
            return;
        }
        let paso = RESPALDO_PASO.load(Relaxed);
        if paso < DATOS.len() {
            let n = (RESPALDO.load(Relaxed).wrapping_sub(1)) % 4 + 1;
            respaldar_uno(&*host, n, DATOS[paso]);
            RESPALDO_PASO.store(paso + 1, Relaxed);
        }
    }

    // Al entrar, se le muestra todo enseguida.
    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        if host.on(ID) {
            economia::al_entrar(host, event.player, event.name);
            clanes::al_entrar(event.player, event.name);
            // Cliente nuevo: hay que mandarle todo otra vez.
            let u = event.player;
            con_estado(|e| {
                e.ultimo_sidebar.remove(&u);
                e.ultimo_tab.remove(&u);
            });
            refrescar(host);
        }
    }

    // Al salir, su cliente ya no tiene los equipos.
    fn player_logged_out(&self, _host: &mut dyn ServerHost, event: &mut PlayerLoggedOutEvent<'_>) {
        let (uuid, nombre) = (event.player, event.name.to_string());
        economia::al_salir(uuid);
        zonas::al_salir(uuid);
        tp::al_salir(uuid);
        con_estado(|e| {
            e.con_equipos.remove(&uuid);
            e.enviado.remove(&nombre);
            e.stats.remove(&uuid);
            e.ultimo_sidebar.remove(&uuid);
            e.ultimo_tab.remove(&uuid);
        });
    }

    // Chat con rango: [OWNER] Nombre » mensaje
    fn server_chat(&self, host: &mut dyn ServerHost, event: &mut ServerChatEvent<'_>) -> Flow {
        if !host.on(ID) {
            return Flow::Continue;
        }
        let c = config(&*host);
        if !c.chat || !c.rangos {
            return Flow::Continue;
        }
        let r = rango_de(&rangos(&*host), event.username);
        // 1.6.0: la etiqueta del clan antes del nombre.
        let clan = host
            .players()
            .server_players()
            .into_iter()
            .find(|p| p.name(&*host).unwrap_or_default() == event.username)
            .filter(|_| clanes::en_chat(&*host))
            .and_then(|p| clanes::prefijo(p.uuid()))
            .unwrap_or_else(|| Text::literal(""));
        let linea = Text::literal("")
            .append(r.prefijo())
            .append(clan)
            .append(color(event.username, r.color_nombre().1))
            .append(color(" » ", "dark_gray"))
            .append(event.message.clone());
        for p in host.players().server_players() {
            let _ = p.tell(host, linea.clone());
        }
        Flow::Cancel
    }

    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new("rango lista"));
        event.commands.push(Command::new("rango poner <jugador:player_name> <rango:word>"));
        event.commands.push(Command::new("rango quitar <jugador:player_name>"));
        economia::comandos(event.commands);
        zonas::comandos(event.commands);
        clanes::comandos(event.commands);
        tp::comandos(event.commands);
    }

    fn run_mod_command(&self, host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
        if event.command.literals.first().map(String::as_str) == Some("rango") {
            comando_rango(host, event.source, event.command);
            return Flow::Cancel;
        }
        let rango = match event.source {
            CommandSource::Player { player, .. } => {
                let n = player.name(&*host).unwrap_or_default();
                rango_de(&rangos(&*host), &n)
            }
            _ => Rango::Usuario,
        };
        let es_owner = rango == Rango::Owner;
        let staff = rango.staff() || matches!(event.source, CommandSource::Console { .. }) || matches!(event.source.permission(), PermissionLevel::Admins | PermissionLevel::Owners);
        if zonas::comando(host, event.source, event.command, staff) {
            return Flow::Cancel;
        }
        if economia::comando(host, event.source, event.command, es_owner) {
            return Flow::Cancel;
        }
        if clanes::comando(host, event.source, event.command, staff) {
            return Flow::Cancel;
        }
        if tp::comando(host, event.source, event.command, staff, rango.casas_extra()) {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    // Clics en los menús de la tienda y la subasta (los menús no dejan sacar nada).
    fn menu_clicked(&self, host: &mut dyn ServerHost, event: &mut MenuClickedEvent) {
        if host.on(ID) {
            economia::menu_clicked(host, event);
        }
    }

    fn menu_closed(&self, _host: &mut dyn ServerHost, event: &mut MenuClosedEvent) {
        economia::menu_closed(event.uuid, event.window);
    }

    // Zonas: romper bloques.
    fn break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        if host.on(ID) && zonas::romper(host, event.pos) {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    // Zonas: con la herramienta, esquina 1.
    fn left_click_block(&self, host: &mut dyn ServerHost, event: &mut LeftClickBlockEvent) -> Flow {
        if host.on(ID) && zonas::clic_izquierdo(host, event.pos) {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    // Zonas: con la herramienta, esquina 2; si no, protege cofres, puertas y poner bloques.
    fn right_click_block(&self, host: HostSide, event: &mut RightClickBlockEvent<'_>) -> Flow {
        let HostSide::Server(host) = host else { return Flow::Continue };
        if !host.on(ID) {
            return Flow::Continue;
        }
        if zonas::clic_derecho(host, event.click.player, event.click.pos, event.click.stack) {
            *event.cancellation_result = InteractionResult::Fail;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    // Zonas: cubos de agua o lava.
    fn bucket_empty(&self, host: &mut dyn ServerHost, event: &mut BucketEmptyEvent<'_>) -> Flow {
        if host.on(ID) && zonas::cubo(host, event.player, event.name, event.pos) {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    // Zonas: las explosiones no rompen bloques protegidos.
    fn explosion_positions(&self, host: &mut dyn ServerHost, event: &mut ExplosionPositionsEvent<'_>) -> Flow {
        if host.on(ID) {
            zonas::explosion(event.blocks);
        }
        Flow::Continue
    }

    // 1.6.0: zonas sin daño, sin PvP, animales protegidos y sin fuego amigo de clan.
    fn living_incoming_damage(&self, _level: &mut dyn LevelRandomHost, event: &mut LivingIncomingDamageEvent<'_>) -> Flow {
        if zonas::cancelar_dano(event.entity, event.kind, event.source.causing, event.victim.position) {
            return Flow::Cancel;
        }
        // 1.7.0: un golpe cancela la cuenta atrás de /home, /tpa, /spawn…
        if event.kind == "minecraft:player" {
            tp::golpe(event.entity);
        }
        Flow::Continue
    }

    // 1.6.0: en las zonas sin "monstruos" no nacen mobs hostiles.
    fn mob_spawn_placement_check(&self, _host: &dyn Host, event: &mut MobSpawnPlacementCheckEvent<'_>) {
        let BlockPos { x, z, .. } = event.pos;
        if zonas::bloquear_monstruo(event.dimension, event.kind, x, z) {
            *event.result = SpawnCheck::Fail;
        }
    }

    // 1.6.0: al apagar el servidor se guarda todo y se deja una copia de seguridad.
    fn server_stopping(&self, host: &mut dyn ServerHost, _event: &mut ServerStoppingEvent) {
        guardar_todo(&*host);
        vaciar_cola(&*host);
    }

    // 1.6.0: cada vez que el juego guarda el mundo (autoguardado, /save-all), también esto.
    // 1.8.2: solo prepara lo que cambió (va a la cola); no escribe nada aquí.
    fn level_save(&self, host: &mut dyn ServerHost, _event: &mut LevelSaveEvent<'_>) {
        guardar_pendiente(&*host);
    }

    // 1.8.1: controlador de tickets para cargar chunks de /rtp sin bloquear el servidor.
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        tp::registrar(r);
    }

    // 1.7.0: al morir, las zonas del jugador pierden DTR y /back recuerda el lugar.
    fn player_died(&self, host: &mut dyn ServerHost, event: &mut PlayerDiedEvent<'_>) {
        if host.on(ID) {
            tp::muerte(host, event.player);
            zonas::muerte(host, event.player);
        }
    }

    // Dinero por matar mobs hostiles.
    fn mob_killed(&self, host: &mut dyn ServerHost, event: &mut MobKilledEvent<'_>) {
        if host.on(ID) {
            economia::mob_muerto(host, event.player, event.kind);
        }
    }
}
