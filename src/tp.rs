//! 1.7.0: casas y teletransportes.
//!
//! - `/sethome [nombre]`, `/home [nombre]`, `/delhome <nombre>`, `/homes`.
//! - `/tpa <jugador>` (tú vas a él), `/tpahere <jugador>` (él viene a ti), `/tpaccept`,
//!   `/tpdeny`, `/tpcancel`, `/tptoggle` (no recibir solicitudes).
//! - `/spawn` y `/setspawn` (staff).
//! - 1.8.0: sin `/back`. `/rtp` te lleva a un sitio al azar del Overworld, fuera de la
//!   Warzone y de los claims. `/f sethome` y `/f home`: la casa del clan (dentro de su claim).
//!
//! Antes de viajar hay una cuenta atrás (por defecto 3 s): si te mueves o te pegan, se
//! cancela. No se puede viajar en combate (15 s desde el último golpe de otro jugador) y
//! no se pueden poner casas dentro de zonas ajenas (así nadie se cuela en una base).
//! Ajustes en `tp/ajustes.txt`; casas en `tp/homes.txt` y el spawn en `tp/spawn.txt`.

use std::collections::BTreeMap;
use std::sync::Mutex;

use mod_api::*;

const HOMES: &str = "tp/homes.txt";
const SPAWN: &str = "tp/spawn.txt";
const AJUSTES: &str = "tp/ajustes.txt";
const FHOMES: &str = "tp/fhomes.txt";

const AJUSTES_INICIAL: &str = "\
# Casas y teletransportes
# Casas por jugador (Usuario) y por Owner/Admin:
max_homes=3
max_homes_admin=10
# Segundos quieto antes de viajar (0 = al instante). Owner y Admin siempre al instante:
espera=3
# Segundos entre un viaje y el siguiente:
enfriamiento=10
# No se puede viajar estos segundos después de recibir un golpe de otro jugador:
combate=15
# Segundos que dura una solicitud de /tpa:
tpa_expira=60
";

/// 1.8.0: se añade solo a un archivo de ajustes viejo.
const AJUSTES_RTP: &str = "\
# 1.8.0 /rtp: distancia al centro (0,0) mínima y máxima, y segundos entre usos:
rtp_min=500
rtp_max=5000
rtp_enfriamiento=300
# Segundos quieto antes de /f home:
espera_fhome=10
";

#[derive(Clone)]
struct Lugar {
    dim: String,
    pos: [f64; 3],
    rot: [f32; 2],
}

impl Lugar {
    fn texto(&self) -> String {
        format!("{}\t{:.2}\t{:.2}\t{:.2}\t{:.1}\t{:.1}", self.dim, self.pos[0], self.pos[1], self.pos[2], self.rot[0], self.rot[1])
    }
    fn leer(p: &[&str]) -> Option<Lugar> {
        let f = |i: usize| p.get(i).and_then(|v| v.parse::<f64>().ok());
        Some(Lugar { dim: p.first()?.to_string(), pos: [f(1)?, f(2)?, f(3)?], rot: [f(4).unwrap_or(0.0) as f32, f(5).unwrap_or(0.0) as f32] })
    }
}

struct Ajustes {
    max_homes: usize,
    max_homes_admin: usize,
    espera: u64,
    enfriamiento: u64,
    combate: u64,
    tpa_expira: u64,
    rtp_min: i32,
    rtp_max: i32,
    rtp_enfriamiento: u64,
    espera_fhome: u64,
}

/// Una solicitud de /tpa: `de` pide; si `aqui`, el otro viene hacia `de`.
#[derive(Clone)]
struct Solicitud {
    de: u128,
    nombre_de: String,
    aqui: bool,
    vence: u64,
}

/// Un viaje esperando su cuenta atrás.
struct Viaje {
    destino: Lugar,
    que: String,
    desde: [f64; 3],
    quedan: u64,
}

#[derive(Default)]
struct Estado {
    cargado: bool,
    sucio: bool,
    homes: BTreeMap<u128, BTreeMap<String, Lugar>>,
    spawn: Option<Lugar>,
    /// Solicitudes recibidas por cada jugador (la más nueva al final).
    solicitudes: BTreeMap<u128, Vec<Solicitud>>,
    viajes: BTreeMap<u128, Viaje>,
    ultimo_viaje: BTreeMap<u128, u64>,
    /// 1.8.0: casa de cada clan.
    fhomes: BTreeMap<u64, Lugar>,
    /// 1.8.0: último /rtp de cada jugador (segundo).
    ultimo_rtp: BTreeMap<u128, u64>,
    /// 1.8.1: tickets de chunk de /rtp por soltar (ticket, segundo).
    soltar: Vec<(ChunkRequestTicket, u64)>,
    sin_tpa: std::collections::BTreeSet<u128>,
    /// Golpes recibidos durante una cuenta atrás (ids de entidad).
    golpeados: std::collections::BTreeSet<i32>,
    segundos: u64,
}

static T: Mutex<Option<Estado>> = Mutex::new(None);

fn con<R>(f: impl FnOnce(&mut Estado) -> R) -> R {
    let mut g = T.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Estado::default))
}

fn probar<R>(f: impl FnOnce(&mut Estado) -> R) -> Option<R> {
    let mut g = T.try_lock().ok()?;
    Some(f(g.get_or_insert_with(Estado::default)))
}

fn ajustes(host: &dyn ServerHost) -> Ajustes {
    let inicial = format!("{AJUSTES_INICIAL}{AJUSTES_RTP}");
    let texto = crate::leer_archivo(host, AJUSTES, &inicial);
    if !texto.is_empty() && !texto.contains("rtp_min") {
        crate::escribir_archivo(host, AJUSTES, &format!("{}\n{AJUSTES_RTP}", texto.trim_end()));
    }
    let mut a = Ajustes { max_homes: 3, max_homes_admin: 10, espera: 3, enfriamiento: 10, combate: 15, tpa_expira: 60, rtp_min: 500, rtp_max: 5000, rtp_enfriamiento: 300, espera_fhome: 10 };
    for l in texto.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        let Some((k, v)) = l.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "max_homes" => a.max_homes = v.parse().unwrap_or(3),
            "max_homes_admin" => a.max_homes_admin = v.parse().unwrap_or(10),
            "espera" => a.espera = v.parse().unwrap_or(3),
            "enfriamiento" => a.enfriamiento = v.parse().unwrap_or(10),
            "combate" => a.combate = v.parse().unwrap_or(15),
            "tpa_expira" => a.tpa_expira = v.parse().unwrap_or(60).max(10),
            "rtp_min" => a.rtp_min = v.parse().unwrap_or(500).max(0),
            "rtp_max" => a.rtp_max = v.parse().unwrap_or(5000).max(1),
            "rtp_enfriamiento" => a.rtp_enfriamiento = v.parse().unwrap_or(300),
            "espera_fhome" => a.espera_fhome = v.parse().unwrap_or(10),
            _ => {}
        }
    }
    a
}

fn cargar(host: &dyn ServerHost) {
    if con(|e| e.cargado) {
        return;
    }
    let (Some(h), Some(s), Some(f)) = (crate::leer_datos(host, HOMES), crate::leer_datos(host, SPAWN), crate::leer_datos(host, FHOMES)) else { return };
    con(|e| {
        if e.cargado {
            return;
        }
        e.cargado = true;
        for l in h.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let p: Vec<&str> = l.split('\t').collect();
            if p.len() < 6 {
                continue;
            }
            let (Ok(u), Some(lugar)) = (u128::from_str_radix(p[0], 16), Lugar::leer(&p[2..])) else { continue };
            e.homes.entry(u).or_default().insert(p[1].to_lowercase(), lugar);
        }
        for l in f.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let p: Vec<&str> = l.split('\t').collect();
            if let (Some(Ok(id)), Some(lugar)) = (p.first().map(|v| v.parse::<u64>()), Lugar::leer(&p[1.min(p.len())..])) {
                e.fhomes.insert(id, lugar);
            }
        }
        e.spawn = s.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).and_then(|l| Lugar::leer(&l.split('\t').collect::<Vec<_>>()));
    });
}

fn guardar(host: &dyn ServerHost) {
    let Some((h, s, f)) = con(|e| {
        if !e.cargado {
            return None;
        }
        e.sucio = false;
        let mut h = String::from("# uuid\tcasa\tdimensión\tx\ty\tz\tyaw\tpitch (no editar con el servidor encendido)\n");
        for (u, casas) in &e.homes {
            for (n, l) in casas {
                h.push_str(&format!("{u:032x}\t{n}\t{}\n", l.texto()));
            }
        }
        let mut s = String::from("# dimensión\tx\ty\tz\tyaw\tpitch\n");
        if let Some(l) = &e.spawn {
            s.push_str(&l.texto());
            s.push('\n');
        }
        let mut f = String::from("# clan\tdimensión\tx\ty\tz\tyaw\tpitch\n");
        for (id, l) in &e.fhomes {
            f.push_str(&format!("{id}\t{}\n", l.texto()));
        }
        Some((h, s, f))
    }) else {
        return;
    };
    if !(crate::escribir_datos(host, HOMES, &h) && crate::escribir_datos(host, SPAWN, &s) && crate::escribir_datos(host, FHOMES, &f)) {
        con(|e| e.sucio = true);
    }
}

pub fn guardar_si_hace_falta(host: &dyn ServerHost) {
    if T.try_lock().ok().and_then(|g| g.as_ref().map(|e| e.sucio)).unwrap_or(false) {
        guardar(host);
    }
}

// ---------------------------------------------------------------- texto

fn t(s: &str, c: &str) -> Text {
    let mut x = Text::literal(s);
    x.style.color = Some(c.into());
    x
}

fn decir(host: &mut dyn ServerHost, uuid: u128, linea: Text) {
    if let Some(p) = host.player(uuid) {
        let mut pre = t("TP » ", "light_purple");
        pre.style.bold = Some(true);
        let _ = p.tell(host, Text::literal("").append(pre).append(linea));
    }
}

fn lugar_de(host: &dyn ServerHost, p: PlayerRef) -> Option<Lugar> {
    Some(Lugar {
        dim: p.dimension(host)?.to_string(),
        pos: p.entity().position(host)?,
        rot: p.entity().rotation(host).unwrap_or([0.0, 0.0]),
    })
}

fn buscar(host: &dyn ServerHost, nombre: &str) -> Option<PlayerRef> {
    let n = nombre.to_lowercase();
    host.players().server_players().into_iter().find(|p| p.name(host).unwrap_or_default().to_lowercase() == n)
}

fn mover(host: &mut dyn ServerHost, p: PlayerRef, l: &Lugar) -> bool {
    p.entity().teleport_to_level(host, &l.dim, l.pos, Some(l.rot))
}

/// Empieza un viaje (con cuenta atrás si hace falta). `admin` viaja al instante.
fn viajar(host: &mut dyn ServerHost, p: PlayerRef, destino: Lugar, que: &str, admin: bool) {
    let espera = ajustes(&*host).espera;
    viajar_con(host, p, destino, que, admin, espera);
}

fn viajar_con(host: &mut dyn ServerHost, p: PlayerRef, destino: Lugar, que: &str, admin: bool, espera: u64) {
    let uuid = p.uuid();
    let mut a = ajustes(&*host);
    a.espera = espera;
    if !admin && crate::zonas::en_combate(uuid, a.combate * 20) {
        decir(host, uuid, t(&format!("Estás en combate: espera {} s sin recibir golpes de jugadores.", a.combate), "red"));
        return;
    }
    let seg = con(|e| e.segundos);
    let ultimo = con(|e| e.ultimo_viaje.get(&uuid).copied());
    if let Some(u) = ultimo.filter(|_| !admin) {
        if seg < u + a.enfriamiento {
            decir(host, uuid, t(&format!("Espera {} s para volver a viajar.", u + a.enfriamiento - seg), "red"));
            return;
        }
    }
    if admin || a.espera == 0 {
        if mover(host, p, &destino) {
            con(|e| e.ultimo_viaje.insert(uuid, seg));
            decir(host, uuid, t(&format!("Viajaste a {que}."), "green"));
        } else {
            decir(host, uuid, t("No se pudo viajar a ese lugar.", "red"));
        }
        return;
    }
    let desde = p.entity().position(&*host).unwrap_or([0.0; 3]);
    let id = p.entity().id() as i32;
    con(|e| {
        e.golpeados.remove(&id);
        e.viajes.insert(uuid, Viaje { destino, que: que.to_string(), desde, quedan: a.espera });
    });
    decir(host, uuid, t(&format!("Viajando a {que} en {} s. No te muevas.", a.espera), "yellow"));
}

// ---------------------------------------------------------------- hooks

/// Cada segundo: cuentas atrás, solicitudes vencidas.
pub fn segundo(host: &mut dyn ServerHost) {
    cargar(&*host);
    let seg = con(|e| {
        e.segundos += 1;
        e.segundos
    });
    // Solicitudes vencidas.
    let vencidas: Vec<(u128, String)> = con(|e| {
        let mut v = Vec::new();
        for (para, lista) in e.solicitudes.iter_mut() {
            lista.retain(|s| {
                let viva = s.vence > seg;
                if !viva {
                    v.push((*para, s.nombre_de.clone()));
                }
                viva
            });
        }
        e.solicitudes.retain(|_, l| !l.is_empty());
        v
    });
    for (para, de) in vencidas {
        decir(host, para, t(&format!("La solicitud de {de} venció."), "gray"));
    }
    avanzar_rtp(host);
    soltar_tickets(host);
    // Cuentas atrás.
    let uuids: Vec<u128> = con(|e| e.viajes.keys().copied().collect());
    for u in uuids {
        let Some(p) = host.player(u) else {
            con(|e| e.viajes.remove(&u));
            continue;
        };
        let pos = p.entity().position(&*host).unwrap_or([0.0; 3]);
        let id = p.entity().id() as i32;
        let estado = con(|e| {
            let golpe = e.golpeados.remove(&id);
            let v = e.viajes.get_mut(&u)?;
            let d = ((pos[0] - v.desde[0]).powi(2) + (pos[1] - v.desde[1]).powi(2) + (pos[2] - v.desde[2]).powi(2)).sqrt();
            if golpe || d > 1.0 {
                e.viajes.remove(&u);
                return Some(Err(if golpe { "te golpearon" } else { "te moviste" }));
            }
            v.quedan = v.quedan.saturating_sub(1);
            if v.quedan == 0 {
                return e.viajes.remove(&u).map(Ok);
            }
            None
        });
        match estado {
            Some(Ok(v)) => {
                if mover(host, p, &v.destino) {
                    con(|e| e.ultimo_viaje.insert(u, seg));
                    decir(host, u, t(&format!("Viajaste a {}.", v.que), "green"));
                } else {
                    decir(host, u, t("No se pudo viajar a ese lugar.", "red"));
                }
            }
            Some(Err(por)) => decir(host, u, t(&format!("Viaje cancelado: {por}."), "red")),
            None => {
                let q = con(|e| e.viajes.get(&u).map(|v| v.quedan));
                if let Some(q) = q {
                    let _ = p.action_bar(host, t(&format!("Viajando en {q}…"), "yellow"));
                }
            }
        }
    }
}

/// Un golpe a quien está en cuenta atrás la cancela. Sin host (gancho de daño).
pub fn golpe(entity: i32) {
    let _ = probar(|e| {
        if !e.viajes.is_empty() {
            e.golpeados.insert(entity);
        }
    });
}

/// Al morir se cancela el viaje pendiente.
pub fn muerte(_host: &mut dyn ServerHost, uuid: u128) {
    let _ = probar(|e| e.viajes.remove(&uuid));
}

pub fn al_salir(uuid: u128) {
    let _ = probar(|e| {
        e.viajes.remove(&uuid);
        e.solicitudes.remove(&uuid);
        for l in e.solicitudes.values_mut() {
            l.retain(|s| s.de != uuid);
        }
    });
}

// ---------------------------------------------------------------- comandos

pub fn comandos(lista: &mut Vec<Command>) {
    lista.push(Command::new("sethome"));
    lista.push(Command::new("sethome <nombre:word>"));
    lista.push(Command::new("home"));
    lista.push(Command::new("home <nombre:word>"));
    lista.push(Command::new("delhome <nombre:word>"));
    lista.push(Command::new("homes"));
    lista.push(Command::new("tpa <jugador:player_name>"));
    lista.push(Command::new("tpahere <jugador:player_name>"));
    lista.push(Command::new("tpaccept"));
    lista.push(Command::new("tpaccept <jugador:player_name>"));
    lista.push(Command::new("tpdeny"));
    lista.push(Command::new("tpcancel"));
    lista.push(Command::new("tptoggle"));
    lista.push(Command::new("rtp").alias("wild"));
    lista.push(Command::new("spawn"));
    lista.push(Command::new("setspawn"));
}

fn arg(cmd: &CommandInvocation, n: &str) -> Option<String> {
    match cmd.argument(n)? {
        CommandArgumentValue::String(s) => Some(s.clone()),
        _ => None,
    }
}

const RAICES: [&str; 13] = ["sethome", "home", "delhome", "homes", "tpa", "tpahere", "tpaccept", "tpdeny", "tpcancel", "tptoggle", "rtp", "wild", "spawn"];

pub fn comando(host: &mut dyn ServerHost, src: &CommandSource, cmd: &CommandInvocation, es_admin: bool, casas_extra: usize) -> bool {
    let raiz = cmd.literals.first().map(|s| s.trim_start_matches('/').to_lowercase()).unwrap_or_default();
    if !RAICES.contains(&raiz.as_str()) && raiz != "setspawn" {
        return false;
    }
    cargar(&*host);
    let CommandSource::Player { player: p, .. } = src else { return true };
    let p = *p;
    let uuid = p.uuid();
    let nombre = p.name(&*host).unwrap_or_default();
    if !con(|e| e.cargado) {
        decir(host, uuid, t("Aún cargando los datos; prueba en unos segundos.", "red"));
        return true;
    }
    match raiz.as_str() {
        "sethome" => {
            let casa = arg(cmd, "nombre").unwrap_or_else(|| "casa".into()).to_lowercase().chars().take(16).collect::<String>();
            let Some(l) = lugar_de(&*host, p) else { return true };
            if let Err(dueno) = crate::zonas::puede_construir(uuid, &nombre, &l.dim, l.pos[0].floor() as i32, l.pos[2].floor() as i32) {
                decir(host, uuid, t(&format!("No puedes poner una casa en la zona de {dueno}."), "red"));
                return true;
            }
            let a = ajustes(&*host);
            let max = if es_admin { a.max_homes_admin } else { a.max_homes + casas_extra };
            let (tiene, existe) = con(|e| e.homes.get(&uuid).map(|h| (h.len(), h.contains_key(&casa))).unwrap_or((0, false)));
            if !existe && tiene >= max {
                decir(host, uuid, t(&format!("Ya tienes {tiene} casas (máximo {max}). Borra una con /delhome <nombre>."), "red"));
                return true;
            }
            con(|e| {
                e.homes.entry(uuid).or_default().insert(casa.clone(), l);
            });
            guardar(&*host);
            decir(host, uuid, t(&format!("Casa «{casa}» guardada aquí. Vuelve con /home {casa}."), "green"));
        }
        "home" => {
            let casas = con(|e| e.homes.get(&uuid).cloned().unwrap_or_default());
            let casa = match arg(cmd, "nombre") {
                Some(n) => n.to_lowercase(),
                None if casas.len() == 1 => casas.keys().next().cloned().unwrap_or_default(),
                None => "casa".into(),
            };
            match casas.get(&casa) {
                Some(l) => viajar(host, p, l.clone(), &format!("tu casa «{casa}»"), es_admin),
                None if casas.is_empty() => decir(host, uuid, t("No tienes casas. Ponte donde quieras y usa /sethome.", "red")),
                None => {
                    let lista: Vec<&str> = casas.keys().map(String::as_str).collect();
                    decir(host, uuid, t(&format!("No tienes la casa «{casa}». Tus casas: {}", lista.join(", ")), "red"));
                }
            }
        }
        "delhome" => {
            let casa = arg(cmd, "nombre").unwrap_or_default().to_lowercase();
            let ok = con(|e| e.homes.get_mut(&uuid).map(|h| h.remove(&casa).is_some()).unwrap_or(false));
            if ok {
                guardar(&*host);
                decir(host, uuid, t(&format!("Casa «{casa}» borrada."), "yellow"));
            } else {
                decir(host, uuid, t(&format!("No tienes la casa «{casa}»."), "red"));
            }
        }
        "homes" => {
            let casas = con(|e| e.homes.get(&uuid).cloned().unwrap_or_default());
            if casas.is_empty() {
                decir(host, uuid, t("No tienes casas. Usa /sethome [nombre].", "gray"));
            } else {
                let mut l = t(&format!("Tus casas ({}):", casas.len()), "aqua");
                for (n, c) in &casas {
                    l = l.append(Text::literal("\n")).append(t(&format!(" • {n} ", ), "white")).append(t(
                        &format!("{} ({:.0}, {:.0}, {:.0})", c.dim.trim_start_matches("minecraft:"), c.pos[0], c.pos[1], c.pos[2]),
                        "gray",
                    ));
                }
                decir(host, uuid, l);
            }
        }
        r @ ("tpa" | "tpahere") => {
            let Some(j) = arg(cmd, "jugador") else { return true };
            let Some(otro) = buscar(&*host, &j) else {
                decir(host, uuid, t(&format!("{j} no está conectado."), "red"));
                return true;
            };
            if otro.uuid() == uuid {
                decir(host, uuid, t("No puedes mandarte una solicitud a ti mismo.", "red"));
                return true;
            }
            if con(|e| e.sin_tpa.contains(&otro.uuid())) && !es_admin {
                decir(host, uuid, t(&format!("{j} no acepta solicitudes ahora."), "red"));
                return true;
            }
            let aqui = r == "tpahere";
            let vence = con(|e| e.segundos) + ajustes(&*host).tpa_expira;
            con(|e| {
                let l = e.solicitudes.entry(otro.uuid()).or_default();
                l.retain(|s| s.de != uuid);
                l.push(Solicitud { de: uuid, nombre_de: nombre.clone(), aqui, vence });
            });
            let n_otro = otro.name(&*host).unwrap_or(j);
            decir(host, uuid, t(&format!("Solicitud enviada a {n_otro}. /tpcancel para cancelarla."), "green"));
            let que = if aqui { format!("{nombre} quiere que vayas a donde está.") } else { format!("{nombre} quiere ir a donde estás.") };
            decir(host, otro.uuid(), t(&que, "yellow").append(t(" /tpaccept", "green")).append(t(" o ", "gray")).append(t("/tpdeny", "red")));
        }
        "tpaccept" => {
            let quien = arg(cmd, "jugador").map(|s| s.to_lowercase());
            let s = con(|e| {
                let l = e.solicitudes.get_mut(&uuid)?;
                let i = match &quien {
                    Some(q) => l.iter().position(|s| s.nombre_de.to_lowercase() == *q)?,
                    None => l.len().checked_sub(1)?,
                };
                Some(l.remove(i))
            });
            let Some(s) = s else {
                decir(host, uuid, t("No tienes solicitudes pendientes.", "red"));
                return true;
            };
            let Some(pide) = host.player(s.de) else {
                decir(host, uuid, t(&format!("{} ya no está conectado.", s.nombre_de), "red"));
                return true;
            };
            decir(host, uuid, t(&format!("Aceptaste la solicitud de {}.", s.nombre_de), "green"));
            decir(host, s.de, t(&format!("{nombre} aceptó tu solicitud."), "green"));
            if s.aqui {
                let Some(l) = lugar_de(&*host, pide) else { return true };
                viajar(host, p, l, &s.nombre_de, es_admin);
            } else {
                let Some(l) = lugar_de(&*host, p) else { return true };
                viajar(host, pide, l, &nombre, false);
            }
        }
        "tpdeny" => {
            let s = con(|e| e.solicitudes.get_mut(&uuid).and_then(|l| l.pop()));
            match s {
                Some(s) => {
                    decir(host, uuid, t(&format!("Rechazaste la solicitud de {}.", s.nombre_de), "yellow"));
                    decir(host, s.de, t(&format!("{nombre} rechazó tu solicitud."), "red"));
                }
                None => decir(host, uuid, t("No tienes solicitudes pendientes.", "red")),
            }
        }
        "tpcancel" => {
            let n = con(|e| {
                let mut n = 0;
                for l in e.solicitudes.values_mut() {
                    let antes = l.len();
                    l.retain(|s| s.de != uuid);
                    n += antes - l.len();
                }
                if e.viajes.remove(&uuid).is_some() {
                    n += 1;
                }
                n
            });
            decir(host, uuid, t(if n > 0 { "Cancelado." } else { "No tenías nada pendiente." }, "gray"));
        }
        "tptoggle" => {
            let ahora = con(|e| {
                if e.sin_tpa.remove(&uuid) {
                    false
                } else {
                    e.sin_tpa.insert(uuid);
                    true
                }
            });
            decir(host, uuid, t(if ahora { "Ya no recibes solicitudes de /tpa." } else { "Vuelves a recibir solicitudes de /tpa." }, "yellow"));
        }
        "rtp" | "wild" => rtp(host, p, es_admin),
        "spawn" => {
            let l = con(|e| e.spawn.clone());
            match l {
                Some(l) => viajar(host, p, l, "el spawn", es_admin),
                None => decir(host, uuid, t("El spawn no está puesto. Un Owner o Admin lo pone con /setspawn.", "red")),
            }
        }
        "setspawn" => {
            if !es_admin {
                decir(host, uuid, t("Solo Owner y Admin.", "red"));
                return true;
            }
            let Some(l) = lugar_de(&*host, p) else { return true };
            con(|e| e.spawn = Some(l));
            guardar(&*host);
            decir(host, uuid, t("Spawn puesto aquí.", "green"));
        }
        _ => {}
    }
    true
}

// ---------------------------------------------------------------- 1.8.0: /rtp y casa del clan

/// Número al azar sencillo (xorshift) a partir del reloj y del jugador.
fn azar(semilla: &mut u64) -> u64 {
    let mut x = *semilla;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *semilla = x;
    x
}

static CONTROLADOR: std::sync::OnceLock<TicketController> = std::sync::OnceLock::new();

pub fn registrar(r: &mut dyn Registrar) {
    let c = r.register_ticket_controller("rtp", false);
    let _ = CONTROLADOR.set(c);
}

/// 1.8.1: un /rtp esperando que cargue su chunk (sin bloquear el tick).
struct Rtp {
    ticket: Option<ChunkRequestTicket>,
    x: i32,
    z: i32,
    intentos: u32,
    espera: u32,
    semilla: u64,
}

static RTPS: Mutex<BTreeMap<u128, Rtp>> = Mutex::new(BTreeMap::new());

fn rtp(host: &mut dyn ServerHost, p: PlayerRef, es_admin: bool) {
    let uuid = p.uuid();
    let a = ajustes(&*host);
    let dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
    if dim != "minecraft:overworld" {
        decir(host, uuid, t("/rtp solo funciona en el Overworld.", "red"));
        return;
    }
    if RTPS.lock().map(|m| m.contains_key(&uuid)).unwrap_or(false) {
        decir(host, uuid, t("Ya estoy buscando un sitio para ti.", "yellow"));
        return;
    }
    let seg = con(|e| e.segundos);
    if !es_admin {
        if let Some(u) = con(|e| e.ultimo_rtp.get(&uuid).copied()) {
            if seg < u + a.rtp_enfriamiento {
                decir(host, uuid, t(&format!("Espera {} para volver a usar /rtp.", tiempo(u + a.rtp_enfriamiento - seg)), "red"));
                return;
            }
        }
        if crate::zonas::en_combate(uuid, a.combate * 20) {
            decir(host, uuid, t(&format!("Estás en combate: espera {} s.", a.combate), "red"));
            return;
        }
    }
    if CONTROLADOR.get().is_none() {
        decir(host, uuid, t("/rtp no está disponible en este servidor.", "red"));
        return;
    }
    let semilla = (crate::TICK.load(std::sync::atomic::Ordering::Relaxed) ^ (uuid as u64) ^ ((uuid >> 64) as u64)) | 1;
    if let Ok(mut m) = RTPS.lock() {
        m.insert(uuid, Rtp { ticket: None, x: 0, z: 0, intentos: 0, espera: 0, semilla });
    }
    con(|e| e.ultimo_rtp.insert(uuid, seg));
    decir(host, uuid, t("Buscando un sitio seguro…", "yellow"));
}

/// Elige coordenadas libres (fuera de claims y Warzone).
fn elegir(host: &dyn ServerHost, uuid: u128, r: &mut Rtp, a: &Ajustes) -> Option<(i32, i32)> {
    let nombre = host.player(uuid).and_then(|p| p.name(host)).unwrap_or_default();
    let (min, max) = (a.rtp_min.min(a.rtp_max - 1).max(0), a.rtp_max);
    for _ in 0..20 {
        let mut coord = || {
            let v = min + (azar(&mut r.semilla) % (max - min).max(1) as u64) as i32;
            if azar(&mut r.semilla) % 2 == 0 { v } else { -v }
        };
        let (x, z) = (coord(), coord());
        if matches!(crate::zonas::lugar(uuid, &nombre, "minecraft:overworld", x, z), crate::zonas::Lugar::Libre) {
            return Some((x, z));
        }
    }
    None
}

/// Cada segundo: avanza los /rtp pendientes. Un paso pequeño por jugador.
fn avanzar_rtp(host: &mut dyn ServerHost) {
    let uuids: Vec<u128> = RTPS.lock().map(|m| m.keys().copied().collect()).unwrap_or_default();
    if uuids.is_empty() {
        return;
    }
    let a = ajustes(&*host);
    let Some(ctl) = CONTROLADOR.get().copied() else { return };
    for uuid in uuids {
        let Some(mut r) = RTPS.lock().ok().and_then(|mut m| m.remove(&uuid)) else { continue };
        let Some(p) = host.player(uuid) else {
            if let Some(tk) = r.ticket {
                tk.release(host);
            }
            continue;
        };
        let Some(nivel) = p.level(&*host) else { continue };
        let mut fin: Option<Result<Lugar, &str>> = None;
        match r.ticket {
            None => match elegir(&*host, uuid, &mut r, &a) {
                Some((x, z)) => {
                    r.x = x;
                    r.z = z;
                    r.espera = 0;
                    r.ticket = nivel.request_chunk(host, [x.div_euclid(16), z.div_euclid(16)], ctl, true);
                    if r.ticket.is_none() {
                        fin = Some(Err("el servidor no pudo cargar el terreno"));
                    }
                }
                None => fin = Some(Err("no encontré terreno libre")),
            },
            Some(tk) => match tk.state(&*host) {
                Some(ChunkTicketState::Pending) => {
                    r.espera += 1;
                    if r.espera > 30 {
                        tk.release(host);
                        fin = Some(Err("el terreno tardó demasiado en cargar"));
                    }
                }
                Some(ChunkTicketState::Ready) => {
                    let (x, z) = (r.x, r.z);
                    let alturas = nivel.chunk_ref(&*host, [x.div_euclid(16), z.div_euclid(16)]).and_then(|c| c.heightmap(&*host, Heightmap::MotionBlocking));
                    let i = (x.rem_euclid(16) + z.rem_euclid(16) * 16) as usize;
                    let y = alturas.and_then(|h| h.get(i).map(|v| *v as i32));
                    let suelo = y.and_then(|y| nivel.block(&*host, [x, y - 1, z])).map(|b| b.id(&*host)).unwrap_or_default();
                    let malo = ["water", "lava", "magma", "cactus", "fire", "powder_snow", "ice"].iter().any(|m| suelo.contains(m));
                    match y {
                        Some(y) if y > 62 && !malo => {
                            let rot = p.entity().rotation(&*host).unwrap_or([0.0, 0.0]);
                            fin = Some(Ok(Lugar { dim: "minecraft:overworld".into(), pos: [x as f64 + 0.5, y as f64, z as f64 + 0.5], rot }));
                            // El ticket se suelta unos segundos después, cuando el jugador ya está allí.
                            con(|e| e.soltar.push((tk, e.segundos + 10)));
                        }
                        _ => {
                            tk.release(host);
                            r.ticket = None;
                            r.intentos += 1;
                            if r.intentos >= 6 {
                                fin = Some(Err("no encontré un sitio seguro"));
                            }
                        }
                    }
                }
                _ => {
                    tk.release(host);
                    r.ticket = None;
                    r.intentos += 1;
                    if r.intentos >= 6 {
                        fin = Some(Err("no encontré un sitio seguro"));
                    }
                }
            },
        }
        match fin {
            Some(Ok(destino)) => {
                let que = format!("({:.0}, {:.0}, {:.0})", destino.pos[0], destino.pos[1], destino.pos[2]);
                let admin = false;
                viajar_con(host, p, destino, &que, admin, a.espera);
            }
            Some(Err(por)) => {
                con(|e| e.ultimo_rtp.remove(&uuid));
                decir(host, uuid, t(&format!("/rtp falló: {por}. Prueba otra vez."), "red"));
            }
            None => {
                if let Ok(mut m) = RTPS.lock() {
                    m.insert(uuid, r);
                }
            }
        }
    }
}

/// Suelta los tickets de /rtp que ya no hacen falta.
fn soltar_tickets(host: &mut dyn ServerHost) {
    let seg = con(|e| e.segundos);
    let listos: Vec<ChunkRequestTicket> = con(|e| {
        let (l, q): (Vec<_>, Vec<_>) = e.soltar.drain(..).partition(|(_, s)| *s <= seg);
        e.soltar = q;
        l.into_iter().map(|(t, _)| t).collect()
    });
    for tk in listos {
        tk.release(host);
    }
}

fn tiempo(s: u64) -> String {
    if s >= 60 { format!("{} min {} s", s / 60, s % 60) } else { format!("{s} s") }
}

/// /f sethome y /f home.
pub fn comando_f(host: &mut dyn ServerHost, src: &CommandSource, cmd: &CommandInvocation, es_admin: bool) {
    cargar(&*host);
    let CommandSource::Player { player: p, .. } = src else { return };
    let p = *p;
    let uuid = p.uuid();
    let nombre = p.name(&*host).unwrap_or_default();
    let Some((clan, cnombre, lider, _)) = crate::clanes::clan_de(uuid) else {
        decir(host, uuid, t("No estás en ningún clan.", "red"));
        return;
    };
    let Some(l) = lugar_de(&*host, p) else { return };
    let (x, z) = (l.pos[0].floor() as i32, l.pos[2].floor() as i32);
    match cmd.literals.get(1).map(String::as_str) {
        Some("sethome") => {
            if lider != uuid && !es_admin {
                decir(host, uuid, t("Solo el líder pone la casa del clan.", "red"));
                return;
            }
            if !matches!(crate::zonas::lugar(uuid, &nombre, &l.dim, x, z), crate::zonas::Lugar::Claim(c, _) if c == clan) {
                decir(host, uuid, t("La casa del clan tiene que estar dentro de vuestro claim.", "red"));
                return;
            }
            con(|e| e.fhomes.insert(clan, l));
            guardar(&*host);
            decir(host, uuid, t(&format!("Casa de «{cnombre}» puesta aquí. Id con /f home."), "green"));
        }
        Some("home") => {
            let Some(casa) = con(|e| e.fhomes.get(&clan).cloned()) else {
                decir(host, uuid, t("Tu clan no tiene casa. El líder la pone con /f sethome.", "red"));
                return;
            };
            if let crate::zonas::Lugar::Claim(c, false) = crate::zonas::lugar(uuid, &nombre, &l.dim, x, z) {
                if c != clan && !es_admin {
                    decir(host, uuid, t("No puedes usar /f home desde el terreno de otro clan.", "red"));
                    return;
                }
            }
            let espera = ajustes(&*host).espera_fhome;
            viajar_con(host, p, casa, &format!("la casa de «{cnombre}»"), es_admin, espera);
        }
        _ => {}
    }
}
