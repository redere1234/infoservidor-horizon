//! 1.6.0: clanes.
//!
//! `/clan crear <nombre> <etiqueta>` (cuesta lo que diga clanes/ajustes.txt), invitar,
//! aceptar, salir, expulsar, líder, disolver, banco del clan (depositar y retirar),
//! fuego amigo, chat del clan (`/c <mensaje>`) y la etiqueta [TAG] en el chat y el
//! scoreboard. Los del clan pueden construir en las zonas de sus compañeros (si la zona
//! tiene la opción "clan").
//!
//! Se guarda en horizon-mod-data/infoservidor/clanes/clanes.txt (con copia .bak y
//! respaldos rotativos). Los ganchos de daño leen la memoria sin esperar al candado.

use std::collections::BTreeMap;
use std::sync::Mutex;

use mod_api::*;

use crate::economia;

const CLANES: &str = "clanes/clanes.txt";
const AJUSTES: &str = "clanes/ajustes.txt";

const AJUSTES_INICIAL: &str = "\
# Clanes
# Lo que cuesta crear un clan:
precio_crear=500
# Máximo de miembros por clan (con el líder):
max_miembros=10
# Largo de la etiqueta [TAG]:
etiqueta_min=2
etiqueta_max=5
# Mostrar la etiqueta del clan en el chat y en el scoreboard:
etiqueta_chat=true
";

#[derive(Clone)]
pub struct Clan {
    pub id: u64,
    pub nombre: String,
    pub tag: String,
    pub lider: u128,
    /// uuid → nombre
    pub miembros: BTreeMap<u128, String>,
    pub banco: i64,
    /// true = los del clan pueden pegarse entre ellos.
    pub fuego_amigo: bool,
    pub color: String,
}

struct Ajustes {
    precio: i64,
    max_miembros: usize,
    tag_min: usize,
    tag_max: usize,
    en_chat: bool,
}

#[derive(Default)]
struct Estado {
    cargado: bool,
    sucio: bool,
    clanes: Vec<Clan>,
    siguiente: u64,
    /// Invitaciones: jugador invitado → (clan, segundo en que vence).
    invitaciones: BTreeMap<u128, (u64, u64)>,
    segundos: u64,
}

static C: Mutex<Option<Estado>> = Mutex::new(None);

fn con<R>(f: impl FnOnce(&mut Estado) -> R) -> R {
    let mut g = C.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Estado::default))
}

fn probar<R>(f: impl FnOnce(&mut Estado) -> R) -> Option<R> {
    let mut g = C.try_lock().ok()?;
    Some(f(g.get_or_insert_with(Estado::default)))
}

fn centavos(s: &str) -> Option<i64> {
    let v: f64 = s.trim().replace(',', ".").parse().ok()?;
    (v.is_finite() && v >= 0.0).then(|| (v * 100.0).round() as i64)
}

fn ajustes(host: &dyn ServerHost) -> Ajustes {
    let mut a = Ajustes { precio: 50_000, max_miembros: 10, tag_min: 2, tag_max: 5, en_chat: true };
    for l in crate::leer_archivo(host, AJUSTES, AJUSTES_INICIAL).lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        let Some((k, v)) = l.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "precio_crear" => a.precio = centavos(v).unwrap_or(a.precio),
            "max_miembros" => a.max_miembros = v.parse().unwrap_or(10).max(1),
            "etiqueta_min" => a.tag_min = v.parse().unwrap_or(2).max(1),
            "etiqueta_max" => a.tag_max = v.parse().unwrap_or(5).clamp(1, 12),
            "etiqueta_chat" => a.en_chat = v != "false",
            _ => {}
        }
    }
    a
}

fn cargar(host: &dyn ServerHost) {
    if con(|e| e.cargado) {
        return;
    }
    let Some(texto) = crate::leer_datos(host, CLANES) else { return };
    con(|e| {
        if e.cargado {
            return;
        }
        e.cargado = true;
        for l in texto.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let p: Vec<&str> = l.split('\t').collect();
            if p.len() < 8 {
                continue;
            }
            let (Ok(id), Ok(lider), Ok(banco)) = (p[0].parse::<u64>(), u128::from_str_radix(p[3], 16), p[5].parse::<i64>()) else {
                continue;
            };
            let mut miembros = BTreeMap::new();
            for m in p[4].split(',').filter(|m| !m.is_empty()) {
                if let Some((u, n)) = m.split_once(':') {
                    if let Ok(u) = u128::from_str_radix(u, 16) {
                        miembros.insert(u, n.to_string());
                    }
                }
            }
            e.siguiente = e.siguiente.max(id + 1);
            e.clanes.push(Clan {
                id,
                nombre: p[1].into(),
                tag: p[2].into(),
                lider,
                miembros,
                banco,
                fuego_amigo: p[6] == "1",
                color: p[7].into(),
            });
        }
    });
}

fn guardar(host: &dyn ServerHost) {
    let Some(texto) = con(|e| {
        if !e.cargado {
            return None;
        }
        e.sucio = false;
        let mut t = String::from("# id\tnombre\tetiqueta\tlíder\tmiembros (uuid:nombre,…)\tbanco (centavos)\tfuego amigo\tcolor (no editar con el servidor encendido)\n");
        for c in &e.clanes {
            let m: Vec<String> = c.miembros.iter().map(|(u, n)| format!("{u:032x}:{}", n.replace([',', ':', '\t'], ""))).collect();
            t.push_str(&format!("{}\t{}\t{}\t{:032x}\t{}\t{}\t{}\t{}\n", c.id, c.nombre, c.tag, c.lider, m.join(","), c.banco, u8::from(c.fuego_amigo), c.color));
        }
        Some(t)
    }) else {
        return;
    };
    if !crate::escribir_datos(host, CLANES, &texto) {
        con(|e| e.sucio = true);
    }
}

pub fn guardar_si_hace_falta(host: &dyn ServerHost) {
    if C.try_lock().ok().and_then(|g| g.as_ref().map(|e| e.sucio)).unwrap_or(false) {
        guardar(host);
    }
}

// ---------------------------------------------------------------- consultas (sin esperar)

/// ¿Son del mismo clan?
#[allow(dead_code)]
pub fn mismo_clan(a: u128, b: u128) -> bool {
    probar(|e| e.clanes.iter().any(|c| c.miembros.contains_key(&a) && c.miembros.contains_key(&b))).unwrap_or(false)
}

/// ¿Se cancela un golpe entre estos dos por ser del mismo clan sin fuego amigo?
pub fn sin_fuego_amigo(a: u128, b: u128) -> bool {
    probar(|e| e.clanes.iter().any(|c| !c.fuego_amigo && c.miembros.contains_key(&a) && c.miembros.contains_key(&b))).unwrap_or(false)
}

/// 1.8.0 (Factions): el clan de un jugador: (id, nombre, líder, nº de miembros).
pub fn clan_de(uuid: u128) -> Option<(u64, String, u128, usize)> {
    probar(|e| e.clanes.iter().find(|c| c.miembros.contains_key(&uuid)).map(|c| (c.id, c.nombre.clone(), c.lider, c.miembros.len()))).flatten()
}

/// 1.8.0: datos de un clan por id: (nombre, líder, miembros).
pub fn por_id(id: u64) -> Option<(String, u128, Vec<u128>)> {
    probar(|e| e.clanes.iter().find(|c| c.id == id).map(|c| (c.nombre.clone(), c.lider, c.miembros.keys().copied().collect()))).flatten()
}

/// 1.8.0: ¿existe el clan? None si los clanes aún no cargaron (o están ocupados).
pub fn existe(id: u64) -> Option<bool> {
    probar(|e| e.cargado.then(|| e.clanes.iter().any(|c| c.id == id))).flatten()
}

/// 1.8.0: ¿es este jugador miembro del clan `id`?
pub fn es_de(id: u64, uuid: u128) -> bool {
    probar(|e| e.clanes.iter().any(|c| c.id == id && c.miembros.contains_key(&uuid))).unwrap_or(false)
}

/// 1.8.0: cobra del banco del clan (para los claims). False si no alcanza.
pub fn cobrar_banco(host: &dyn ServerHost, id: u64, c: i64) -> bool {
    let ok = con(|e| match e.clanes.iter_mut().find(|x| x.id == id) {
        Some(x) if x.banco >= c => {
            x.banco -= c;
            true
        }
        _ => false,
    });
    if ok {
        guardar(host);
    }
    ok
}

/// 1.8.0: devuelve dinero al banco del clan (al quitar un claim).
pub fn dar_banco(host: &dyn ServerHost, id: u64, c: i64) {
    let ok = con(|e| e.clanes.iter_mut().find(|x| x.id == id).map(|x| x.banco = x.banco.saturating_add(c)).is_some());
    if ok {
        guardar(host);
    }
}

/// La etiqueta y su color, para el chat y el scoreboard.
pub fn etiqueta(uuid: u128) -> Option<(String, String)> {
    probar(|e| e.clanes.iter().find(|c| c.miembros.contains_key(&uuid)).map(|c| (c.tag.clone(), c.color.clone()))).flatten()
}

/// Si la etiqueta sale en el chat.
pub fn en_chat(host: &dyn ServerHost) -> bool {
    ajustes(host).en_chat
}

// ---------------------------------------------------------------- texto

fn t(s: &str, c: &str) -> Text {
    let mut x = Text::literal(s);
    x.style.color = Some(c.into());
    x
}

fn decir(host: &mut dyn ServerHost, uuid: u128, linea: Text) {
    if let Some(p) = host.player(uuid) {
        let mut pre = t("Clan » ", "dark_green");
        pre.style.bold = Some(true);
        let _ = p.tell(host, Text::literal("").append(pre).append(linea));
    }
}

fn a_todo_el_clan(host: &mut dyn ServerHost, miembros: &[u128], linea: Text) {
    for u in miembros {
        decir(host, *u, linea.clone());
    }
}

/// La etiqueta del clan, "[TAG] " con su color, para el chat.
pub fn prefijo(uuid: u128) -> Option<Text> {
    let (tag, color) = etiqueta(uuid)?;
    Some(Text::literal("").append(t("[", "dark_gray")).append(t(&tag, &color)).append(t("] ", "dark_gray")))
}

const COLORES: [&str; 8] = ["aqua", "green", "yellow", "light_purple", "gold", "blue", "red", "white"];

// ---------------------------------------------------------------- tiempo

pub fn segundo(host: &dyn ServerHost) {
    cargar(host);
    let _ = probar(|e| {
        e.segundos += 1;
        let ahora = e.segundos;
        e.invitaciones.retain(|_, (_, vence)| *vence > ahora);
    });
}

/// Mantiene el nombre de cada miembro al día (si se lo cambió en su cuenta).
pub fn al_entrar(uuid: u128, nombre: &str) {
    let _ = probar(|e| {
        for c in &mut e.clanes {
            if let Some(n) = c.miembros.get_mut(&uuid) {
                if n != nombre && !nombre.is_empty() {
                    *n = nombre.to_string();
                    e.sucio = true;
                }
            }
        }
    });
}

// ---------------------------------------------------------------- comandos

pub fn comandos(lista: &mut Vec<Command>) {
    for u in [
        "clan",
        "clan crear <nombre:word> <etiqueta:word>",
        "clan invitar <jugador:player_name>",
        "clan aceptar",
        "clan rechazar",
        "clan salir",
        "clan expulsar <jugador:player_name>",
        "clan lider <jugador:player_name>",
        "clan disolver",
        "clan info",
        "clan info <nombre:word>",
        "clan lista",
        "clan depositar <cantidad:number>",
        "clan retirar <cantidad:number>",
        "clan fuegoamigo <valor:word>",
        "clan color <color:word>",
        "clan chat <mensaje:text>",
    ] {
        lista.push(Command::new(u).alias("clanes").alias("f"));
    }
    // 1.8.0 (Factions): terreno, DTR y casa del clan.
    for u in ["clan claim", "clan claim confirmar", "clan unclaim", "clan map", "clan dtr", "clan sethome", "clan home", "clan who", "clan who <nombre:word>"] {
        lista.push(Command::new(u).alias("clanes").alias("f"));
    }
    lista.push(Command::new("c <mensaje:text>"));
}

fn arg(cmd: &CommandInvocation, n: &str) -> Option<String> {
    match cmd.argument(n)? {
        CommandArgumentValue::String(s) => Some(s.clone()),
        _ => None,
    }
}

fn arg_dinero(cmd: &CommandInvocation, n: &str) -> Option<i64> {
    match cmd.argument(n)? {
        CommandArgumentValue::Number(v) if v.is_finite() && *v > 0.0 && *v < 1e12 => Some((v * 100.0).round() as i64),
        CommandArgumentValue::Integer(v) if *v > 0 => Some(*v as i64 * 100),
        _ => None,
    }
}

fn de(e: &Estado, uuid: u128) -> Option<Clan> {
    e.clanes.iter().find(|c| c.miembros.contains_key(&uuid)).cloned()
}

fn uuid_conectado(host: &dyn ServerHost, nombre: &str) -> Option<(u128, String)> {
    host.players().server_players().into_iter().find_map(|p| {
        let n = p.name(host).unwrap_or_default();
        n.eq_ignore_ascii_case(nombre).then(|| (p.uuid(), n))
    })
}

fn chat_clan(host: &mut dyn ServerHost, uuid: u128, nombre: &str, mensaje: &str) {
    let Some(c) = con(|e| de(e, uuid)) else {
        decir(host, uuid, t("No estás en ningún clan.", "red"));
        return;
    };
    let linea = Text::literal("")
        .append(t(&format!("[{}] ", c.tag), &c.color))
        .append(t(nombre, "white"))
        .append(t(" » ", "dark_gray"))
        .append(t(mensaje, "green"));
    for u in c.miembros.keys() {
        if let Some(p) = host.player(*u) {
            let _ = p.tell(host, linea.clone());
        }
    }
}

pub fn comando(host: &mut dyn ServerHost, src: &CommandSource, cmd: &CommandInvocation, es_admin: bool) -> bool {
    let raiz = cmd.literals.first().map(|s| s.trim_start_matches('/').to_lowercase()).unwrap_or_default();
    if raiz != "clan" && raiz != "clanes" && raiz != "c" && raiz != "f" {
        return false;
    }
    cargar(&*host);
    // 1.8.0 (Factions): /f claim, unclaim, map y dtr van a las zonas; sethome y home a tp.
    match cmd.literals.get(1).map(String::as_str) {
        Some("claim" | "unclaim" | "map" | "dtr") => {
            crate::zonas::comando_f(host, src, cmd, es_admin);
            return true;
        }
        Some("sethome" | "home") => {
            crate::tp::comando_f(host, src, cmd, es_admin);
            return true;
        }
        _ => {}
    }
    let CommandSource::Player { player: p, .. } = src else { return true };
    let p = *p;
    let uuid = p.uuid();
    let nombre = p.name(&*host).unwrap_or_default();
    if raiz == "c" {
        let m = arg(cmd, "mensaje").unwrap_or_default();
        chat_clan(host, uuid, &nombre, &m);
        return true;
    }
    if !con(|e| e.cargado) {
        decir(host, uuid, t("Los clanes aún no se han podido cargar; prueba en unos segundos.", "red"));
        return true;
    }
    let aj = ajustes(&*host);
    let mio = con(|e| de(e, uuid));
    match cmd.literals.get(1).map(String::as_str) {
        None => {
            decir(
                host,
                uuid,
                t("/f crear <nombre> <etiqueta> · invitar · aceptar · salir · who · lista · depositar · retirar · claim · unclaim · map · dtr · sethome · home · /c <mensaje>", "gray"),
            );
        }
        Some("crear") => {
            if mio.is_some() {
                decir(host, uuid, t("Ya estás en un clan. Sal primero con /clan salir.", "red"));
                return true;
            }
            let n = arg(cmd, "nombre").unwrap_or_default().chars().take(20).collect::<String>();
            let tag = arg(cmd, "etiqueta").unwrap_or_default().to_uppercase();
            let largo = tag.chars().count();
            if n.is_empty() || largo < aj.tag_min || largo > aj.tag_max || !tag.chars().all(|c| c.is_alphanumeric()) {
                decir(host, uuid, t(&format!("La etiqueta debe tener de {} a {} letras o números.", aj.tag_min, aj.tag_max), "red"));
                return true;
            }
            let usado = con(|e| e.clanes.iter().any(|c| c.nombre.eq_ignore_ascii_case(&n) || c.tag.eq_ignore_ascii_case(&tag)));
            if usado {
                decir(host, uuid, t("Ya hay un clan con ese nombre o esa etiqueta.", "red"));
                return true;
            }
            if aj.precio > 0 && !economia::cobrar_publico(&*host, uuid, &nombre, aj.precio) {
                decir(host, uuid, t(&format!("No te alcanza: crear un clan cuesta {}.", economia::fmt(aj.precio)), "red"));
                return true;
            }
            con(|e| {
                let id = e.siguiente;
                e.siguiente += 1;
                let mut miembros = BTreeMap::new();
                miembros.insert(uuid, nombre.clone());
                let color = COLORES[(id as usize) % COLORES.len()].to_string();
                e.clanes.push(Clan { id, nombre: n.clone(), tag: tag.clone(), lider: uuid, miembros, banco: 0, fuego_amigo: false, color });
            });
            guardar(&*host);
            decir(host, uuid, t(&format!("Clan «{n}» [{tag}] creado. Invita con /clan invitar <jugador>."), "green"));
        }
        Some("invitar") => {
            let Some(c) = mio else {
                decir(host, uuid, t("No estás en ningún clan.", "red"));
                return true;
            };
            if c.lider != uuid {
                decir(host, uuid, t("Solo el líder puede invitar.", "red"));
                return true;
            }
            if c.miembros.len() >= aj.max_miembros {
                decir(host, uuid, t(&format!("El clan está lleno ({} miembros).", aj.max_miembros), "red"));
                return true;
            }
            let Some((otro, otro_n)) = arg(cmd, "jugador").and_then(|j| uuid_conectado(&*host, &j)) else {
                decir(host, uuid, t("Ese jugador no está conectado.", "red"));
                return true;
            };
            if con(|e| de(e, otro).is_some()) {
                decir(host, uuid, t(&format!("{otro_n} ya está en un clan."), "red"));
                return true;
            }
            con(|e| {
                let vence = e.segundos + 300;
                e.invitaciones.insert(otro, (c.id, vence));
            });
            decir(host, uuid, t(&format!("Invitaste a {otro_n}. Tiene 5 minutos para aceptar."), "green"));
            decir(host, otro, t(&format!("{nombre} te invitó al clan «{}» [{}]. ", c.nombre, c.tag), "aqua").append(t("/clan aceptar · /clan rechazar", "yellow")));
        }
        Some("aceptar") => {
            if mio.is_some() {
                decir(host, uuid, t("Ya estás en un clan.", "red"));
                return true;
            }
            let max = aj.max_miembros;
            let res = con(|e| {
                let (id, _) = e.invitaciones.remove(&uuid)?;
                let c = e.clanes.iter_mut().find(|c| c.id == id)?;
                if c.miembros.len() >= max {
                    return Some(Err(()));
                }
                c.miembros.insert(uuid, nombre.clone());
                Some(Ok((c.nombre.clone(), c.miembros.keys().copied().collect::<Vec<_>>())))
            });
            match res {
                Some(Ok((n, miembros))) => {
                    guardar(&*host);
                    a_todo_el_clan(host, &miembros, t(&format!("{nombre} se unió a «{n}»."), "green"));
                }
                Some(Err(())) => decir(host, uuid, t("Ese clan ya está lleno.", "red")),
                None => decir(host, uuid, t("No tienes invitaciones (vencen a los 5 minutos).", "red")),
            }
        }
        Some("rechazar") => {
            con(|e| e.invitaciones.remove(&uuid));
            decir(host, uuid, t("Invitación rechazada.", "gray"));
        }
        Some("salir") => {
            let Some(c) = mio else {
                decir(host, uuid, t("No estás en ningún clan.", "red"));
                return true;
            };
            if c.lider == uuid && c.miembros.len() > 1 {
                decir(host, uuid, t("Eres el líder: pasa el mando con /clan lider <jugador> o usa /clan disolver.", "red"));
                return true;
            }
            if c.lider == uuid {
                // Último miembro: el clan se disuelve y el banco vuelve a él.
                con(|e| e.clanes.retain(|x| x.id != c.id));
                if c.banco > 0 {
                    economia::dar_publico(&*host, uuid, c.banco);
                }
                guardar(&*host);
                decir(host, uuid, t(&format!("Saliste y «{}» se disolvió.", c.nombre), "yellow"));
                return true;
            }
            con(|e| {
                if let Some(x) = e.clanes.iter_mut().find(|x| x.id == c.id) {
                    x.miembros.remove(&uuid);
                }
            });
            guardar(&*host);
            let miembros: Vec<u128> = c.miembros.keys().copied().filter(|u| *u != uuid).collect();
            a_todo_el_clan(host, &miembros, t(&format!("{nombre} salió del clan."), "yellow"));
            decir(host, uuid, t(&format!("Saliste de «{}».", c.nombre), "yellow"));
        }
        Some("expulsar") => {
            let Some(c) = mio else {
                decir(host, uuid, t("No estás en ningún clan.", "red"));
                return true;
            };
            if c.lider != uuid && !es_admin {
                decir(host, uuid, t("Solo el líder puede expulsar.", "red"));
                return true;
            }
            let j = arg(cmd, "jugador").unwrap_or_default();
            let Some((otro, otro_n)) = c.miembros.iter().find(|(_, n)| n.eq_ignore_ascii_case(&j)).map(|(u, n)| (*u, n.clone())) else {
                decir(host, uuid, t("Ese jugador no es de tu clan.", "red"));
                return true;
            };
            if otro == c.lider {
                decir(host, uuid, t("No puedes expulsar al líder.", "red"));
                return true;
            }
            con(|e| {
                if let Some(x) = e.clanes.iter_mut().find(|x| x.id == c.id) {
                    x.miembros.remove(&otro);
                }
            });
            guardar(&*host);
            let miembros: Vec<u128> = c.miembros.keys().copied().collect();
            a_todo_el_clan(host, &miembros, t(&format!("{otro_n} fue expulsado del clan."), "red"));
        }
        Some("lider") => {
            let Some(c) = mio else {
                decir(host, uuid, t("No estás en ningún clan.", "red"));
                return true;
            };
            if c.lider != uuid {
                decir(host, uuid, t("Solo el líder puede pasar el mando.", "red"));
                return true;
            }
            let j = arg(cmd, "jugador").unwrap_or_default();
            let Some((otro, otro_n)) = c.miembros.iter().find(|(_, n)| n.eq_ignore_ascii_case(&j)).map(|(u, n)| (*u, n.clone())) else {
                decir(host, uuid, t("Ese jugador no es de tu clan.", "red"));
                return true;
            };
            con(|e| {
                if let Some(x) = e.clanes.iter_mut().find(|x| x.id == c.id) {
                    x.lider = otro;
                }
            });
            guardar(&*host);
            let miembros: Vec<u128> = c.miembros.keys().copied().collect();
            a_todo_el_clan(host, &miembros, t(&format!("{otro_n} es el nuevo líder del clan."), "gold"));
        }
        Some("disolver") => {
            let Some(c) = mio else {
                decir(host, uuid, t("No estás en ningún clan.", "red"));
                return true;
            };
            if c.lider != uuid && !es_admin {
                decir(host, uuid, t("Solo el líder puede disolver el clan.", "red"));
                return true;
            }
            con(|e| e.clanes.retain(|x| x.id != c.id));
            if c.banco > 0 {
                economia::dar_publico(&*host, c.lider, c.banco);
            }
            guardar(&*host);
            let miembros: Vec<u128> = c.miembros.keys().copied().collect();
            a_todo_el_clan(host, &miembros, t(&format!("El clan «{}» se disolvió. El banco ({}) fue al líder.", c.nombre, economia::fmt(c.banco)), "yellow"));
        }
        Some("info" | "who") => {
            let buscado = arg(cmd, "nombre");
            let c = match &buscado {
                Some(n) => con(|e| e.clanes.iter().find(|c| c.nombre.eq_ignore_ascii_case(n) || c.tag.eq_ignore_ascii_case(n)).cloned()),
                None => mio,
            };
            let Some(c) = c else {
                decir(host, uuid, t(if buscado.is_some() { "No existe ese clan." } else { "No estás en ningún clan." }, "red"));
                return true;
            };
            let lider = c.miembros.get(&c.lider).cloned().unwrap_or_default();
            let otros: Vec<&str> = c.miembros.iter().filter(|(u, _)| **u != c.lider).map(|(_, n)| n.as_str()).collect();
            let l = t(&format!("«{}» ", c.nombre), "white")
                .append(t(&format!("[{}]", c.tag), &c.color))
                .append(t(&format!("\nLíder: {lider}\nMiembros ({}): {}", c.miembros.len(), if otros.is_empty() { "—".into() } else { otros.join(", ") }), "gray"))
                .append(t(&format!("\nBanco: {}  ·  Fuego amigo: {}", economia::fmt(c.banco), if c.fuego_amigo { "sí" } else { "no" }), "gray"))
                .append(crate::zonas::resumen_clan(c.id, c.miembros.len()));
            decir(host, uuid, l);
        }
        Some("lista") => {
            let mut v: Vec<Clan> = con(|e| e.clanes.clone());
            v.sort_by(|a, b| b.miembros.len().cmp(&a.miembros.len()).then(b.banco.cmp(&a.banco)));
            if v.is_empty() {
                decir(host, uuid, t("Aún no hay clanes. Crea uno con /clan crear <nombre> <etiqueta>.", "gray"));
            }
            for (i, c) in v.iter().take(10).enumerate() {
                decir(
                    host,
                    uuid,
                    t(&format!("{}. ", i + 1), "yellow")
                        .append(t(&format!("[{}] ", c.tag), &c.color))
                        .append(t(&format!("{} · {} miembros · {}", c.nombre, c.miembros.len(), economia::fmt(c.banco)), "white")),
                );
            }
        }
        Some(accion @ ("depositar" | "retirar")) => {
            let Some(c) = mio else {
                decir(host, uuid, t("No estás en ningún clan.", "red"));
                return true;
            };
            let Some(cant) = arg_dinero(cmd, "cantidad") else {
                decir(host, uuid, t("Escribe una cantidad mayor que 0.", "red"));
                return true;
            };
            if accion == "depositar" {
                if !economia::cobrar_publico(&*host, uuid, &nombre, cant) {
                    decir(host, uuid, t("No te alcanza.", "red"));
                    return true;
                }
                con(|e| {
                    if let Some(x) = e.clanes.iter_mut().find(|x| x.id == c.id) {
                        x.banco = x.banco.saturating_add(cant);
                    }
                });
                guardar(&*host);
                let miembros: Vec<u128> = c.miembros.keys().copied().collect();
                a_todo_el_clan(host, &miembros, t(&format!("{nombre} depositó {} en el banco del clan.", economia::fmt(cant)), "green"));
            } else {
                if c.lider != uuid {
                    decir(host, uuid, t("Solo el líder puede retirar del banco.", "red"));
                    return true;
                }
                let ok = con(|e| {
                    let x = e.clanes.iter_mut().find(|x| x.id == c.id)?;
                    if x.banco < cant {
                        return None;
                    }
                    x.banco -= cant;
                    Some(())
                });
                if ok.is_none() {
                    decir(host, uuid, t("El banco no tiene tanto.", "red"));
                    return true;
                }
                // Primero se guarda el clan sin el dinero y luego se da: nunca se duplica.
                guardar(&*host);
                economia::dar_publico(&*host, uuid, cant);
                let miembros: Vec<u128> = c.miembros.keys().copied().collect();
                a_todo_el_clan(host, &miembros, t(&format!("{nombre} retiró {} del banco del clan.", economia::fmt(cant)), "yellow"));
            }
        }
        Some("fuegoamigo") => {
            let Some(c) = mio else {
                decir(host, uuid, t("No estás en ningún clan.", "red"));
                return true;
            };
            if c.lider != uuid {
                decir(host, uuid, t("Solo el líder puede cambiarlo.", "red"));
                return true;
            }
            let v = matches!(arg(cmd, "valor").unwrap_or_default().to_lowercase().as_str(), "si" | "sí" | "true" | "on" | "1");
            con(|e| {
                if let Some(x) = e.clanes.iter_mut().find(|x| x.id == c.id) {
                    x.fuego_amigo = v;
                }
            });
            guardar(&*host);
            let miembros: Vec<u128> = c.miembros.keys().copied().collect();
            a_todo_el_clan(host, &miembros, t(if v { "Fuego amigo activado: ahora os podéis pegar." } else { "Fuego amigo desactivado: ya no os hacéis daño." }, "yellow"));
        }
        Some("color") => {
            let Some(c) = mio else {
                decir(host, uuid, t("No estás en ningún clan.", "red"));
                return true;
            };
            if c.lider != uuid {
                decir(host, uuid, t("Solo el líder puede cambiarlo.", "red"));
                return true;
            }
            let col = match arg(cmd, "color").unwrap_or_default().to_lowercase().as_str() {
                "celeste" | "aqua" => "aqua",
                "verde" | "green" => "green",
                "amarillo" | "yellow" => "yellow",
                "rosa" | "morado" | "light_purple" => "light_purple",
                "dorado" | "naranja" | "gold" => "gold",
                "azul" | "blue" => "blue",
                "rojo" | "red" => "red",
                "blanco" | "white" => "white",
                _ => {
                    decir(host, uuid, t("Colores: celeste, verde, amarillo, rosa, dorado, azul, rojo, blanco.", "red"));
                    return true;
                }
            };
            con(|e| {
                if let Some(x) = e.clanes.iter_mut().find(|x| x.id == c.id) {
                    x.color = col.to_string();
                }
            });
            guardar(&*host);
            decir(host, uuid, t("Color del clan cambiado: ", "green").append(t(&format!("[{}]", c.tag), col)));
        }
        Some("chat") => {
            let m = arg(cmd, "mensaje").unwrap_or_default();
            chat_clan(host, uuid, &nombre, &m);
        }
        _ => {}
    }
    true
}
