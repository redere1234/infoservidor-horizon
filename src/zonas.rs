//! Zonas: claims estilo HCF (Hardcore Factions).
//!
//! 1.5.0 zonas protegidas · 1.6.0 opciones y zonas del servidor · 1.7.0 DTR.
//!
//! 1.8.0 (Factions/HCF):
//! - El terreno es del CLAN. `/f claim` da el Marcador de claim (una azada): clic izquierdo
//!   = esquina 1, clic derecho = esquina 2, agachado + clic izquierdo = comprar, agachado +
//!   clic derecho = borrar la selección (o `/f claim confirmar`). Lo paga el banco del clan.
//! - Solo en el Overworld, fuera de la Warzone (un radio alrededor de 0,0) y a unos bloques
//!   de los claims de otros clanes. Solo el líder reclama y quita claims.
//! - DTR del clan (Deaths Till Raidable): 1.1 por miembro, máximo 5.5. Cada muerte de un
//!   miembro resta 1.0 y congela la recuperación (45 min); luego sube 0.1 cada 3 min.
//!   Con 0 o menos el clan está RAIDEABLE: cualquiera rompe, abre y las explosiones rompen.
//! - Dentro de un claim de jugador hay daño, PvP, monstruos y animales como afuera: lo único
//!   que protege es que nadie de fuera construye ni abre.
//! - Zonas del servidor: Safezone (`/zona servidor`, nadie recibe daño) y Warzone
//!   (`/zona warzone`, PvP pero nadie construye). Sus opciones se cambian con /zona opcion.
//! - Las zonas de antes pasan al clan de su dueño en cuanto el dueño tiene clan.
//!
//! Rendimiento: las zonas viven en memoria; los hooks de bloques solo recorren esa lista
//! (sin leer archivos) y nunca esperan al candado.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use mod_api::*;

use crate::economia;

const ZONAS: &str = "zonas/zonas.txt";
const DTR: &str = "zonas/dtr.txt";
const AJUSTES: &str = "zonas/ajustes.txt";

const AJUSTES_INICIAL: &str = "\
# Zonas y claims (modo Factions / HCF)
# Objeto del Marcador de claim:
herramienta=minecraft:golden_hoe
# Precio por bloque de área (ancho × largo), pagado del banco del clan:
precio_bloque=0.5
# Tamaño mínimo y máximo de cada lado:
lado_minimo=5
lado_maximo=150
# Claims por clan:
max_zonas=3
# Al quitar un claim se devuelve este % al banco del clan:
devolucion=50

# Opciones con las que nacen las zonas del SERVIDOR (/zona servidor = Safezone):
defecto_dano=false
defecto_pvp=false
defecto_monstruos=false
defecto_explosiones=false
defecto_animales=false
defecto_clan=true
";

/// 1.8.0: las líneas del modo Factions (se añaden solas a un archivo de ajustes viejo).
const AJUSTES_FACTIONS: &str = "\
# 1.8.0 Factions: DTR del clan (con 0 o menos el clan queda raideable). Admite decimales.
dtr_activo=true
dtr_por_miembro=1.1
dtr_maximo=5.5
dtr_por_muerte=1.0
dtr_minimo=-3
# true = solo cuentan las muertes a manos de otro jugador
dtr_solo_pvp=false
# Minutos sin recuperar nada tras la última muerte:
dtr_congelado_minutos=45
# Luego recupera dtr_regen_cantidad cada dtr_regen_minutos:
dtr_regen_cantidad=0.1
dtr_regen_minutos=3
dtr_anunciar=true
# Warzone: radio alrededor de 0,0 del Overworld donde no se puede reclamar.
warzone_radio=300
# true = en la Warzone se puede construir; false = solo el staff
warzone_construir=false
# Bloques mínimos entre claims de clanes distintos:
separacion=5
# true = solo se reclama en el Overworld
solo_overworld=true
";

/// 1.6.0: las opciones de una zona.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Opciones {
    pub dano: bool,
    pub pvp: bool,
    pub monstruos: bool,
    pub explosiones: bool,
    pub animales: bool,
    pub clan: bool,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones { dano: false, pvp: false, monstruos: false, explosiones: false, animales: false, clan: true }
    }
}

pub const NOMBRES_OPCIONES: [(&str, &str); 6] = [
    ("dano", "Recibir daño dentro"),
    ("pvp", "Pelear entre jugadores"),
    ("monstruos", "Que nazcan monstruos"),
    ("explosiones", "Que las explosiones rompan"),
    ("animales", "Que otros lastimen animales"),
    ("clan", "Tu clan puede construir"),
];

impl Opciones {
    pub fn get(&self, k: &str) -> Option<bool> {
        Some(match k {
            "dano" | "daño" => self.dano,
            "pvp" => self.pvp,
            "monstruos" | "mobs" => self.monstruos,
            "explosiones" => self.explosiones,
            "animales" => self.animales,
            "clan" => self.clan,
            _ => return None,
        })
    }
    pub fn set(&mut self, k: &str, v: bool) -> bool {
        match k {
            "dano" | "daño" => self.dano = v,
            "pvp" => self.pvp = v,
            "monstruos" | "mobs" => self.monstruos = v,
            "explosiones" => self.explosiones = v,
            "animales" => self.animales = v,
            "clan" => self.clan = v,
            _ => return false,
        }
        true
    }
    fn texto(&self) -> String {
        NOMBRES_OPCIONES.iter().map(|(k, _)| format!("{k}={}", u8::from(self.get(k).unwrap_or(false)))).collect::<Vec<_>>().join(",")
    }
    fn leer(t: &str, base: Opciones) -> Opciones {
        let mut o = base;
        for par in t.split(',') {
            if let Some((k, v)) = par.split_once('=') {
                o.set(k.trim(), v.trim() == "1" || v.trim() == "true");
            }
        }
        o
    }
}

/// Dueño de las zonas del servidor (spawn, tiendas…): nadie las compra ni paga.
pub const SERVIDOR: u128 = 0;


#[derive(Clone)]
pub struct Zona {
    pub id: u64,
    pub dueno: u128,
    pub nombre_dueno: String,
    pub dim: String,
    pub x1: i32,
    pub z1: i32,
    pub x2: i32,
    pub z2: i32,
    pub nombre: String,
    pub costo: i64,
    /// Nombres en minúsculas.
    pub confiados: BTreeSet<String>,
    /// 1.6.0 (solo cuentan en las zonas del servidor desde la 1.8.0)
    pub opciones: Opciones,
    /// 1.8.0: clan dueño del claim (0 = sin clan: zona vieja o del servidor).
    pub clan: u64,
}

impl Zona {
    fn dentro(&self, dim: &str, x: i32, z: i32) -> bool {
        self.dim == dim && x >= self.x1 && x <= self.x2 && z >= self.z1 && z <= self.z2
    }
    /// ¿Se cruza con `o` dejando menos de `sep` bloques entre ambas?
    fn cerca(&self, o: &Zona, sep: i32) -> bool {
        self.dim == o.dim && self.x1 - sep <= o.x2 && self.x2 + sep >= o.x1 && self.z1 - sep <= o.z2 && self.z2 + sep >= o.z1
    }
    fn dentro_xz(&self, x: i32, z: i32) -> bool {
        x >= self.x1 && x <= self.x2 && z >= self.z1 && z <= self.z2
    }
    fn area(&self) -> i64 {
        (self.x2 - self.x1 + 1) as i64 * (self.z2 - self.z1 + 1) as i64
    }
    fn del_servidor(&self) -> bool {
        self.dueno == SERVIDOR
    }
    /// 1.8.0: a quién pertenece el DTR de este claim: el clan, o el jugador si no tiene.
    fn equipo(&self) -> Option<Equipo> {
        if self.del_servidor() {
            None
        } else if self.clan != 0 {
            Some(Equipo::Clan(self.clan))
        } else {
            Some(Equipo::Solo(self.dueno))
        }
    }
}

/// 1.8.0: dueño de un DTR.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Equipo {
    Clan(u64),
    Solo(u128),
}

impl Equipo {
    fn de_jugador(uuid: u128) -> Equipo {
        match crate::clanes::clan_de(uuid) {
            Some((id, ..)) => Equipo::Clan(id),
            None => Equipo::Solo(uuid),
        }
    }
    fn clave(self) -> String {
        match self {
            Equipo::Clan(id) => format!("c{id}"),
            Equipo::Solo(u) => format!("p{u:032x}"),
        }
    }
    fn leer(s: &str) -> Option<Equipo> {
        if let Some(r) = s.strip_prefix('c') {
            return r.parse().ok().map(Equipo::Clan);
        }
        s.strip_prefix('p').and_then(|r| u128::from_str_radix(r, 16).ok()).map(Equipo::Solo)
    }
    fn miembros(self) -> usize {
        match self {
            Equipo::Clan(id) => crate::clanes::por_id(id).map(|c| c.2.len()).unwrap_or(1).max(1),
            Equipo::Solo(_) => 1,
        }
    }
}

/// DTR de un equipo, en décimas (11 = 1.1).
#[derive(Clone, Copy, Default)]
struct EstadoDtr {
    dtr: i32,
    /// Segundo del reloj en que acaba el congelado.
    congelado: u64,
    /// Segundo del reloj de la última recuperación.
    ultimo_regen: u64,
    /// El máximo con el que se calculó (cambia con los miembros).
    max: i32,
}

/// 1.8.0: ajustes del DTR y del terreno. Las cantidades de DTR van en décimas.
#[derive(Clone, Copy)]
pub struct Dtr {
    pub activo: bool,
    pub por_miembro: i32,
    pub maximo: i32,
    pub por_muerte: i32,
    pub minimo: i32,
    pub solo_pvp: bool,
    pub congelado: u64,
    pub regen_cantidad: i32,
    pub regen_cada: u64,
    pub anunciar: bool,
    pub warzone: i32,
    pub warzone_construir: bool,
    pub separacion: i32,
    pub solo_overworld: bool,
}

impl Default for Dtr {
    fn default() -> Self {
        Dtr {
            activo: true,
            por_miembro: 11,
            maximo: 55,
            por_muerte: 10,
            minimo: -30,
            solo_pvp: false,
            congelado: 45 * 60,
            regen_cantidad: 1,
            regen_cada: 180,
            anunciar: true,
            warzone: 300,
            warzone_construir: false,
            separacion: 5,
            solo_overworld: true,
        }
    }
}

impl Dtr {
    fn max_de(&self, miembros: usize) -> i32 {
        (self.por_miembro * miembros as i32).clamp(1, self.maximo.max(1))
    }
    fn en_warzone(&self, dim: &str, x: i32, z: i32) -> bool {
        self.warzone > 0 && dim == "minecraft:overworld" && x.abs() < self.warzone && z.abs() < self.warzone
    }
}

/// Décimas a texto: 11 → "1.1", -5 → "-0.5".
fn dec(v: i32) -> String {
    format!("{}{}.{}", if v < 0 { "-" } else { "" }, v.abs() / 10, v.abs() % 10)
}

fn decimas(s: &str) -> Option<i32> {
    let v: f64 = s.trim().replace(',', ".").parse().ok()?;
    v.is_finite().then(|| (v * 10.0).round() as i32)
}

/// Muestra segundos como "1 h 05 min" o "12 min".
fn duracion(seg: u64) -> String {
    let m = seg.div_ceil(60);
    if m >= 60 { format!("{} h {:02} min", m / 60, m % 60) } else { format!("{m} min") }
}

struct Ajustes {
    herramienta: String,
    precio: i64,
    min: i32,
    max: i32,
    max_zonas: usize,
    devolucion: i64,
    defecto: Opciones,
    dtr: Dtr,
}

#[derive(Default)]
struct Estado {
    cargado: bool,
    zonas: Vec<Zona>,
    siguiente: u64,
    /// 1.8.0: DTR por equipo.
    dtr: BTreeMap<Equipo, EstadoDtr>,
    /// Esquinas elegidas: (dimensión, [x, z]) 1 y 2.
    seleccion: BTreeMap<u128, (Option<(String, [i32; 2])>, Option<(String, [i32; 2])>)>,
    /// En qué zona estaba cada jugador (para avisar al entrar o salir).
    donde: BTreeMap<u128, Option<u64>>,
    /// Último aviso de "no puedes" por jugador (en segundos del reloj), para no llenar la pantalla.
    ultimo_aviso: BTreeMap<u128, u64>,
    /// El staff (en minúsculas) puede construir en cualquier zona.
    admins: BTreeSet<String>,
    ajustes: Option<Ajustes>,
    segundos: u64,
    sucio: bool,
    /// Jugadores conectados por id de entidad: (uuid, nombre en minúsculas, dimensión).
    jugadores: BTreeMap<i32, (u128, String, String)>,
    /// Último golpe de otro jugador que recibió cada jugador (tick).
    golpe_jugador: BTreeMap<u128, u64>,
}

static Z: Mutex<Option<Estado>> = Mutex::new(None);

fn con<R>(f: impl FnOnce(&mut Estado) -> R) -> R {
    let mut g = Z.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Estado::default))
}

/// Para los hooks de bloques: si el estado está ocupado no se espera.
fn probar<R>(f: impl FnOnce(&mut Estado) -> R) -> Option<R> {
    let mut g = Z.try_lock().ok()?;
    Some(f(g.get_or_insert_with(Estado::default)))
}

impl Estado {
    fn d(&self) -> Dtr {
        self.ajustes.as_ref().map(|a| a.dtr).unwrap_or_default()
    }
    /// DTR actual del equipo (lleno si nunca murió nadie).
    fn dtr_de(&self, eq: Equipo) -> (i32, i32) {
        let d = self.d();
        match self.dtr.get(&eq) {
            Some(s) => (s.dtr, if s.max > 0 { s.max } else { d.max_de(1) }),
            None => {
                let m = d.max_de(eq.miembros());
                (m, m)
            }
        }
    }
    fn raideable(&self, z: &Zona) -> bool {
        let d = self.d();
        d.activo && z.equipo().is_some_and(|eq| self.dtr_de(eq).0 <= 0)
    }
    /// ¿Es este jugador de los que mandan en el claim? (dueño, clan, confiado)
    fn tiene_acceso(&self, z: &Zona, uuid: u128, nombre_min: &str) -> bool {
        z.dueno == uuid || z.confiados.contains(nombre_min) || (z.clan != 0 && crate::clanes::es_de(z.clan, uuid))
    }
}

fn centavos(s: &str) -> Option<i64> {
    let v: f64 = s.trim().replace(',', ".").parse().ok()?;
    (v.is_finite() && v >= 0.0).then(|| (v * 100.0).round() as i64)
}

fn si(v: &str) -> bool {
    matches!(v, "true" | "1" | "si" | "sí" | "yes")
}

/// 1.8.0: un archivo de ajustes de antes recibe las líneas nuevas al final.
fn completar_ajustes(host: &dyn ServerHost, texto: &str) {
    if texto.is_empty() || texto.contains("dtr_por_miembro") {
        return;
    }
    let nuevo = format!("{}\n\n{}", texto.trim_end(), AJUSTES_FACTIONS);
    crate::escribir_archivo(host, AJUSTES, &nuevo);
}

fn leer_ajustes(host: &dyn ServerHost) -> Ajustes {
    let inicial = format!("{AJUSTES_INICIAL}\n{AJUSTES_FACTIONS}");
    let texto = crate::leer_archivo(host, AJUSTES, &inicial);
    completar_ajustes(host, &texto);
    let mut a = Ajustes { herramienta: "minecraft:golden_hoe".into(), precio: 50, min: 5, max: 150, max_zonas: 3, devolucion: 50, defecto: Opciones::default(), dtr: Dtr::default() };
    let d = &mut a.dtr;
    let _ = d;
    for l in texto.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        let Some((k, v)) = l.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "herramienta" => a.herramienta = v.to_string(),
            "precio_bloque" => a.precio = centavos(v).unwrap_or(a.precio),
            "lado_minimo" => a.min = v.parse().unwrap_or(5).max(1),
            "lado_maximo" => a.max = v.parse().unwrap_or(150).max(1),
            "max_zonas" => a.max_zonas = v.parse().unwrap_or(3),
            "devolucion" => a.devolucion = v.parse::<i64>().unwrap_or(50).clamp(0, 100),
            "dtr_activo" => a.dtr.activo = si(v),
            "dtr_por_miembro" => a.dtr.por_miembro = decimas(v).unwrap_or(11).max(1),
            "dtr_maximo" => a.dtr.maximo = decimas(v).unwrap_or(55).max(1),
            "dtr_por_muerte" => a.dtr.por_muerte = decimas(v).unwrap_or(10).max(0),
            "dtr_minimo" => a.dtr.minimo = decimas(v).unwrap_or(-30).min(0),
            "dtr_solo_pvp" => a.dtr.solo_pvp = si(v),
            "dtr_congelado_minutos" => a.dtr.congelado = v.parse::<u64>().unwrap_or(45) * 60,
            "dtr_regen_cantidad" => a.dtr.regen_cantidad = decimas(v).unwrap_or(1).max(1),
            "dtr_regen_minutos" => a.dtr.regen_cada = (v.replace(',', ".").parse::<f64>().unwrap_or(3.0).max(0.1) * 60.0) as u64,
            "dtr_anunciar" => a.dtr.anunciar = si(v),
            "warzone_radio" => a.dtr.warzone = v.parse().unwrap_or(300).max(0),
            "warzone_construir" => a.dtr.warzone_construir = si(v),
            "separacion" => a.dtr.separacion = v.parse().unwrap_or(5).max(0),
            "solo_overworld" => a.dtr.solo_overworld = si(v),
            k if k.starts_with("defecto_") => {
                a.defecto.set(&k["defecto_".len()..], si(v));
            }
            _ => {}
        }
    }
    a
}

fn cargar(host: &dyn ServerHost) {
    if con(|e| e.cargado) {
        return;
    }
    let (Some(texto), Some(dtr)) = (crate::leer_datos(host, ZONAS), crate::leer_datos(host, DTR)) else { return };
    let aj = leer_ajustes(host);
    con(|e| {
        if e.cargado {
            return;
        }
        e.cargado = true;
        for l in texto.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let p: Vec<&str> = l.split('\t').collect();
            if p.len() < 11 {
                continue;
            }
            let num = |i: usize| p[i].parse::<i32>().ok();
            let (Ok(id), Ok(d), Some(x1), Some(z1), Some(x2), Some(z2), Ok(costo)) = (
                p[0].parse::<u64>(),
                u128::from_str_radix(p[1], 16),
                num(4),
                num(5),
                num(6),
                num(7),
                p[9].parse::<i64>(),
            ) else {
                continue;
            };
            let confiados = p[10].split(',').filter(|s| !s.is_empty()).map(|s| s.to_lowercase()).collect();
            let opciones = Opciones::leer(p.get(11).copied().unwrap_or(""), aj.defecto);
            // 1.8.0: clan=N en la columna 13 (la 1.7.0 guardaba ahí el DTR de la zona: se ignora).
            let mut clan = 0u64;
            for par in p.get(12).copied().unwrap_or("").split(';') {
                if let Some(("clan", v)) = par.split_once('=') {
                    clan = v.parse().unwrap_or(0);
                }
            }
            e.siguiente = e.siguiente.max(id + 1);
            e.zonas.push(Zona { id, dueno: d, nombre_dueno: p[2].into(), dim: p[3].into(), x1, z1, x2, z2, nombre: p[8].into(), costo, confiados, opciones, clan });
        }
        for l in dtr.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let p: Vec<&str> = l.split('\t').collect();
            let Some(eq) = p.first().and_then(|s| Equipo::leer(s)) else { continue };
            let n = |i: usize| p.get(i).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
            e.dtr.insert(eq, EstadoDtr { dtr: n(1) as i32, congelado: n(2) as u64, ultimo_regen: n(3) as u64, max: n(4) as i32 });
        }
        e.ajustes = Some(aj);
    });
}

fn guardar(host: &dyn ServerHost) {
    let Some((texto, dtr)) = con(|e| {
        if !e.cargado {
            return None;
        }
        e.sucio = false;
        let mut t = String::from("# id\tdueño\tnombre\tdimensión\tx1\tz1\tx2\tz2\tzona\tcosto\tconfiados\topciones\tclan (no editar con el servidor encendido)\n");
        for z in &e.zonas {
            let conf: Vec<&str> = z.confiados.iter().map(String::as_str).collect();
            t.push_str(&format!(
                "{}\t{:032x}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\tclan={}\n",
                z.id, z.dueno, z.nombre_dueno, z.dim, z.x1, z.z1, z.x2, z.z2, z.nombre, z.costo, conf.join(","), z.opciones.texto(), z.clan
            ));
        }
        let mut d = String::from("# equipo\tdtr (décimas)\tcongelado hasta\túltima recuperación\tmáximo\n");
        for (eq, s) in &e.dtr {
            d.push_str(&format!("{}\t{}\t{}\t{}\t{}\n", eq.clave(), s.dtr, s.congelado, s.ultimo_regen, s.max));
        }
        Some((t, d))
    }) else {
        return;
    };
    if !(crate::escribir_datos(host, ZONAS, &texto) && crate::escribir_datos(host, DTR, &dtr)) {
        con(|e| e.sucio = true);
    }
}

/// Reintenta lo que no se pudo guardar.
pub fn guardar_si_hace_falta(host: &dyn ServerHost) {
    if Z.try_lock().ok().and_then(|g| g.as_ref().map(|e| e.sucio)).unwrap_or(false) {
        guardar(host);
    }
}

// ---------------------------------------------------------------- texto

// ---------------------------------------------------------------- texto

fn t(s: &str, c: &str) -> Text {
    let mut x = Text::literal(s);
    x.style.color = Some(c.into());
    x
}

fn decir(host: &mut dyn ServerHost, uuid: u128, linea: Text) {
    if let Some(p) = host.player(uuid) {
        let mut pre = t("Zonas » ", "dark_aqua");
        pre.style.bold = Some(true);
        let _ = p.tell(host, Text::literal("").append(pre).append(linea));
    }
}

fn barra(host: &mut dyn ServerHost, uuid: u128, linea: Text) {
    if let Some(p) = host.player(uuid) {
        let _ = p.action_bar(host, linea);
    }
}

// ---------------------------------------------------------------- permisos

/// ¿Puede este jugador tocar el bloque? Devuelve de quién es si no puede.
fn prohibido(uuid: u128, nombre: &str, dim: &str, x: i32, z: i32) -> Option<String> {
    probar(|e| {
        let n = nombre.to_lowercase();
        if e.admins.contains(&n) {
            return None;
        }
        let Some(zona) = e.zonas.iter().find(|zn| zn.dentro(dim, x, z)) else {
            // 1.8.0: la Warzone (fuera de las zonas del servidor) no se toca.
            let d = e.d();
            return (d.en_warzone(dim, x, z) && !d.warzone_construir).then(|| "la Warzone".to_string());
        };
        if e.tiene_acceso(zona, uuid, &n) || e.raideable(zona) {
            return None;
        }
        Some(zona.nombre_dueno.clone())
    })
    .flatten()
}

fn avisar_prohibido(host: &mut dyn ServerHost, uuid: u128, dueno: &str) {
    let toca = probar(|e| {
        let ultimo = e.ultimo_aviso.get(&uuid).copied().unwrap_or(0);
        if e.segundos >= ultimo + 2 || ultimo == 0 {
            e.ultimo_aviso.insert(uuid, e.segundos.max(1));
            true
        } else {
            false
        }
    })
    .unwrap_or(false);
    if toca {
        barra(host, uuid, t(&format!("Esto es de {dueno}: no puedes tocar nada aquí."), "red"));
    }
}

/// 1.5.1: la herramienta es una que da el plugin, con este nombre (una azada normal sigue arando).
const NOMBRE_HERRAMIENTA: &str = "Marcador de claim";

fn es_herramienta(host: &dyn ServerHost, stack: Option<&ItemStack>) -> bool {
    let Some(s) = stack else { return false };
    let id = s.item().id(host);
    let tipo = probar(|e| e.ajustes.as_ref().map(|a| a.herramienta == id)).flatten().unwrap_or(false);
    tipo && s.display_name_plain(host).as_deref() == Some(NOMBRE_HERRAMIENTA)
}

/// Pone el marcador en la mano (si la mano está ocupada, en el inventario).
fn dar_herramienta(host: &mut dyn ServerHost, p: PlayerRef) {
    let ya = p.inventory_slots(&*host).unwrap_or_default().iter().any(|(_, s)| es_herramienta(&*host, Some(s)));
    if ya {
        return;
    }
    let id = con(|e| e.ajustes.as_ref().map(|a| a.herramienta.clone())).unwrap_or_else(|| "minecraft:golden_hoe".into());
    let Some(k) = Identifier::parse(&id).ok().and_then(|i| host.item_key(&i)) else { return };
    let Some(mut it) = ItemStack::new(k, 1) else { return };
    let mut nombre = t(NOMBRE_HERRAMIENTA, "gold");
    nombre.style.italic = Some(false);
    let _ = it.set_display(&*host, Some(&nombre), &[t("Clic izq: esquina 1 · Clic der: esquina 2", "gray"), t("Agachado: clic izq compra · clic der borra", "dark_gray")]);
    let mano_libre = p.selected_slot(&*host).filter(|s| !p.inventory_slots(&*host).unwrap_or_default().iter().any(|(x, _)| *x as usize == *s));
    match mano_libre {
        Some(s) if p.set_inventory_slot(host, s as u32, Some(it.clone())).is_ok() => {}
        _ => {
            let _ = p.give_stack(host, it);
        }
    }
}

/// Quita todos los marcadores del inventario.
fn quitar_herramienta(host: &mut dyn ServerHost, p: PlayerRef) {
    for (slot, s) in p.inventory_slots(&*host).unwrap_or_default() {
        if es_herramienta(&*host, Some(&s)) {
            let _ = p.set_inventory_slot(host, slot, None);
        }
    }
}

fn mano(host: &dyn ServerHost, p: PlayerRef) -> Option<ItemStack> {
    let slot = p.selected_slot(host)? as u32;
    p.inventory_slots(host)?.into_iter().find(|(s, _)| *s == slot).map(|(_, it)| it)
}


// ---------------------------------------------------------------- hooks

/// Romper un bloque.
pub fn romper(host: &mut dyn ServerHost, pos: [i32; 3]) -> bool {
    let Some(p) = host.acting_player() else { return false };
    let dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
    let nombre = p.name(&*host).unwrap_or_default();
    if let Some(d) = prohibido(p.uuid(), &nombre, &dim, pos[0], pos[2]) {
        avisar_prohibido(host, p.uuid(), &d);
        return true;
    }
    false
}

/// Vaciar un cubo (agua, lava) dentro de una zona ajena.
pub fn cubo(host: &mut dyn ServerHost, uuid: u128, nombre: &str, pos: [i32; 3]) -> bool {
    let Some(p) = host.player(uuid) else { return false };
    let dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
    if let Some(d) = prohibido(uuid, nombre, &dim, pos[0], pos[2]) {
        avisar_prohibido(host, uuid, &d);
        return true;
    }
    false
}

/// Los mobs hostiles (se pueden matar en cualquier zona; los demás se protegen con "animales").
pub fn es_monstruo(kind: &str) -> bool {
    const M: [&str; 40] = [
        "zombie", "zombie_villager", "husk", "drowned", "skeleton", "stray", "bogged", "wither_skeleton",
        "creeper", "spider", "cave_spider", "enderman", "endermite", "silverfish", "witch", "slime",
        "magma_cube", "blaze", "ghast", "phantom", "pillager", "vindicator", "evoker", "illusioner",
        "ravager", "vex", "guardian", "elder_guardian", "shulker", "piglin_brute", "hoglin", "zoglin",
        "zombified_piglin", "warden", "breeze", "creaking", "wither", "ender_dragon", "piglin", "giant",
    ];
    let k = kind.strip_prefix("minecraft:").unwrap_or(kind);
    M.contains(&k)
}


/// Las explosiones no rompen claims protegidos (sí los raideables) ni la Warzone.
pub fn explosion(bloques: &mut Vec<[i32; 3]>) {
    let _ = probar(|e| {
        let d = e.d();
        // Sin dimensión en la explosión: se protege cualquier zona con esas x/z.
        bloques.retain(|b| {
            match e.zonas.iter().find(|z| z.dentro_xz(b[0], b[2])) {
                Some(z) if z.del_servidor() => z.opciones.explosiones,
                Some(z) => e.raideable(z),
                None => !(d.en_warzone("minecraft:overworld", b[0], b[2]) && !d.warzone_construir),
            }
        });
    });
}

/// ¿Se cancela este golpe? Sin host: solo lee la memoria (nunca espera al candado).
/// En los claims de jugador no se protege nada (modo Factions); solo en las del servidor.
pub fn cancelar_dano(entity: i32, kind: &str, causa: i32, pos: [f64; 3]) -> bool {
    probar(|e| {
        let victima = e.jugadores.get(&entity).cloned();
        let atacante = if causa != 0 { e.jugadores.get(&causa).cloned() } else { None };
        if let (Some(v), Some(a)) = (&victima, &atacante) {
            if v.0 != a.0 && crate::clanes::sin_fuego_amigo(v.0, a.0) {
                return true;
            }
            if v.0 != a.0 {
                e.golpe_jugador.insert(v.0, crate::TICK.load(std::sync::atomic::Ordering::Relaxed));
            }
        }
        let (x, z) = (pos[0].floor() as i32, pos[2].floor() as i32);
        let zona = match &victima {
            Some((_, _, dim)) => e.zonas.iter().find(|zn| zn.dentro(dim, x, z)),
            None => e.zonas.iter().find(|zn| zn.dentro_xz(x, z)),
        };
        let Some(zona) = zona.filter(|z| z.del_servidor()) else { return false };
        if kind == "minecraft:player" {
            if !zona.opciones.dano {
                return true;
            }
            return atacante.is_some() && !zona.opciones.pvp;
        }
        if let Some((_, n, _)) = &atacante {
            if !zona.opciones.animales && !es_monstruo(kind) && !e.admins.contains(n) {
                return true;
            }
        }
        false
    })
    .unwrap_or(false)
}

/// ¿Se impide que nazca este monstruo aquí? (solo en zonas del servidor sin "monstruos")
pub fn bloquear_monstruo(dim: &str, kind: &str, x: i32, z: i32) -> bool {
    if !es_monstruo(kind) {
        return false;
    }
    probar(|e| e.zonas.iter().any(|zn| zn.del_servidor() && !zn.opciones.monstruos && zn.dentro(dim, x, z))).unwrap_or(false)
}

/// Clic izquierdo: con el marcador, esquina 1; agachado, compra el claim.
pub fn clic_izquierdo(host: &mut dyn ServerHost, pos: [i32; 3]) -> bool {
    let Some(p) = host.acting_player() else { return false };
    let en_mano = mano(&*host, p);
    if !es_herramienta(&*host, en_mano.as_ref()) {
        return false;
    }
    if p.entity().is_shift_key_down(&*host).unwrap_or(false) {
        let admin = probar(|e| e.admins.contains(&p.name(&*host).unwrap_or_default().to_lowercase())).unwrap_or(false);
        crear(host, p, None, false, false, admin);
        return true;
    }
    let dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
    marcar(host, p.uuid(), 1, dim, [pos[0], pos[2]]);
    true
}

/// Clic derecho: con el marcador, esquina 2 (agachado, borra la selección); si no, protege.
pub fn clic_derecho(host: &mut dyn ServerHost, uuid: u128, pos: [i32; 3], stack: Option<&ItemStack>) -> bool {
    let Some(p) = host.player(uuid) else { return false };
    let dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
    if es_herramienta(&*host, stack) {
        if p.entity().is_shift_key_down(&*host).unwrap_or(false) {
            con(|e| e.seleccion.remove(&uuid));
            decir(host, uuid, t("Selección borrada.", "gray"));
        } else {
            marcar(host, uuid, 2, dim, [pos[0], pos[2]]);
        }
        return true;
    }
    let nombre = p.name(&*host).unwrap_or_default();
    if let Some(d) = prohibido(uuid, &nombre, &dim, pos[0], pos[2]) {
        avisar_prohibido(host, uuid, &d);
        return true;
    }
    false
}

fn marcar(host: &mut dyn ServerHost, uuid: u128, cual: u8, dim: String, xz: [i32; 2]) {
    cargar(&*host);
    let sel = con(|e| {
        let s = e.seleccion.entry(uuid).or_insert((None, None));
        if cual == 1 {
            s.0 = Some((dim, xz));
        } else {
            s.1 = Some((dim, xz));
        }
        s.clone()
    });
    let msg = t(&format!("Esquina {cual}: ({}, {})", xz[0], xz[1]), "aqua");
    match sel {
        (Some((d1, a)), Some((d2, b))) if d1 == d2 => {
            let (ancho, largo) = ((a[0] - b[0]).abs() + 1, (a[1] - b[1]).abs() + 1);
            let aj = con(|e| e.ajustes.as_ref().map(|a| (a.precio, a.min, a.max)).unwrap_or((50, 5, 150)));
            let costo = (ancho as i64 * largo as i64) * aj.0;
            let mut l = msg.append(t(&format!("  ·  {ancho}×{largo} = {} bloques", ancho * largo), "gray"));
            if ancho < aj.1 || largo < aj.1 || ancho > aj.2 || largo > aj.2 {
                l = l.append(t(&format!("  ·  cada lado debe medir de {} a {}", aj.1, aj.2), "red"));
            } else {
                l = l
                    .append(t("  ·  cuesta ", "gray"))
                    .append(t(&economia::fmt(costo), "gold"))
                    .append(t(" del banco del clan  ·  agáchate y haz clic izquierdo para comprar", "yellow"));
            }
            decir(host, uuid, l);
        }
        _ => {
            let otra = if cual == 1 { "clic derecho" } else { "clic izquierdo" };
            decir(host, uuid, msg.append(t(&format!("  ·  ahora marca la otra con {otra}"), "gray")));
        }
    }
}

/// Cada segundo: migra las zonas viejas, recupera DTR y avisa al entrar o salir.
pub fn segundo(host: &mut dyn ServerHost, admins: BTreeSet<String>) {
    cargar(&*host);
    let mut mapa = BTreeMap::new();
    for p in host.players().server_players() {
        let dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
        let n = p.name(&*host).unwrap_or_default().to_lowercase();
        mapa.insert(p.entity().id() as i32, (p.uuid(), n, dim));
    }
    let _ = probar(|e| e.jugadores = mapa);
    let releer = probar(|e| e.segundos % 5 == 0).unwrap_or(false);
    if releer {
        let a = leer_ajustes(&*host);
        let _ = probar(|e| e.ajustes = Some(a));
        migrar(host);
    }
    let hay = probar(|e| {
        e.segundos += 1;
        e.admins = admins;
        !e.zonas.is_empty()
    })
    .unwrap_or(false);
    recuperar_dtr(host);
    if !hay {
        return;
    }
    for p in host.players().server_players() {
        let Some(pos) = p.entity().position(&*host) else { continue };
        let dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
        let (x, z) = (pos[0].floor() as i32, pos[2].floor() as i32);
        let cambio = probar(|e| {
            let ahora = e.zonas.iter().find(|zn| zn.dentro(&dim, x, z)).map(|zn| {
                let extra = if zn.del_servidor() {
                    if !zn.opciones.dano { "  ·  Safezone".to_string() } else if zn.opciones.pvp { "  ·  Warzone".to_string() } else { String::new() }
                } else {
                    let (v, m) = zn.equipo().map(|eq| e.dtr_de(eq)).unwrap_or((0, 0));
                    if e.raideable(zn) { format!("  ·  ¡RAIDEABLE! (DTR {})", dec(v)) } else { format!("  ·  DTR {}/{}", dec(v), dec(m)) }
                };
                (zn.id, zn.nombre.clone(), zn.nombre_dueno.clone(), extra)
            });
            let antes = e.donde.insert(p.uuid(), ahora.as_ref().map(|a| a.0)).flatten();
            if antes == ahora.as_ref().map(|a| a.0) {
                return None;
            }
            Some(ahora)
        })
        .flatten();
        match cambio {
            Some(Some((_, nombre, dueno, extra))) => {
                let c = if extra.contains("RAIDEABLE") || extra.contains("Warzone") { "red" } else { "green" };
                barra(host, p.uuid(), t(&format!("Entraste a «{nombre}» de {dueno}"), "aqua").append(t(&extra, c)));
            }
            Some(None) => barra(host, p.uuid(), t("Saliste: terreno libre", "gray")),
            None => {}
        }
    }
}

/// 1.8.0: las zonas viejas pasan al clan de su dueño; los claims de clanes disueltos se borran.
fn migrar(_host: &mut dyn ServerHost) {
    let zonas: Vec<(u64, u128, u64)> = con(|e| e.zonas.iter().filter(|z| !z.del_servidor()).map(|z| (z.id, z.dueno, z.clan)).collect());
    let mut cambios = Vec::new();
    for (id, dueno, clan) in zonas {
        if clan == 0 {
            if let Some((cid, cnombre, ..)) = crate::clanes::clan_de(dueno) {
                cambios.push((id, Some((cid, cnombre))));
            }
        } else if crate::clanes::existe(clan) == Some(false) {
            cambios.push((id, None));
        }
    }
    if cambios.is_empty() {
        return;
    }
    con(|e| {
        for (id, c) in cambios {
            match c {
                Some((cid, cnombre)) => {
                    if let Some(z) = e.zonas.iter_mut().find(|z| z.id == id) {
                        z.clan = cid;
                        z.nombre_dueno = cnombre;
                    }
                }
                None => {
                    if let Some(z) = e.zonas.iter().find(|z| z.id == id) {
                        let eq = z.equipo();
                        e.zonas.retain(|z| z.id != id);
                        if let Some(eq) = eq {
                            if !e.zonas.iter().any(|z| z.equipo() == Some(eq)) {
                                e.dtr.remove(&eq);
                            }
                        }
                    }
                }
            }
        }
        e.sucio = true;
    });
}

/// Cada segundo, los equipos que ya pasaron el congelado recuperan DTR.
fn recuperar_dtr(host: &mut dyn ServerHost) {
    let Some(reloj) = economia::reloj() else { return };
    let avisos = probar(|e| {
        let d = e.d();
        if !d.activo {
            return Vec::new();
        }
        let mut avisos = Vec::new();
        let eqs: Vec<Equipo> = e.dtr.keys().copied().collect();
        for eq in eqs {
            let max = d.max_de(eq.miembros());
            let Some(s) = e.dtr.get_mut(&eq) else { continue };
            s.max = max;
            if s.dtr > max {
                s.dtr = max;
            }
            if s.dtr >= max || reloj < s.congelado || reloj < s.ultimo_regen + d.regen_cada {
                continue;
            }
            let antes = s.dtr;
            s.dtr = (s.dtr + d.regen_cantidad).min(max);
            s.ultimo_regen = reloj;
            e.sucio = true;
            if antes <= 0 && s.dtr > 0 {
                avisos.push((eq, format!("Tu clan vuelve a estar protegido (DTR {}/{}).", dec(s.dtr), dec(max))));
            } else if s.dtr == max {
                avisos.push((eq, format!("Tu clan recuperó todo su DTR ({}).", dec(max))));
            }
        }
        // Lleno y sin congelar: ya no hace falta guardarlo.
        e.dtr.retain(|_, s| s.dtr < s.max || reloj < s.congelado);
        avisos
    })
    .unwrap_or_default();
    for (eq, m) in avisos {
        for u in miembros_de(eq) {
            decir(host, u, t(&m, "green"));
        }
    }
}

fn miembros_de(eq: Equipo) -> Vec<u128> {
    match eq {
        Equipo::Clan(id) => crate::clanes::por_id(id).map(|c| c.2).unwrap_or_default(),
        Equipo::Solo(u) => vec![u],
    }
}

/// Murió un jugador: su clan (o él, si no tiene) pierde DTR.
pub fn muerte(host: &mut dyn ServerHost, uuid: u128) {
    cargar(&*host);
    let Some(reloj) = economia::reloj() else { return };
    let nombre = host.player(uuid).and_then(|p| p.name(&*host)).unwrap_or_default();
    let ahora = crate::TICK.load(std::sync::atomic::Ordering::Relaxed);
    let eq = Equipo::de_jugador(uuid);
    let miembros = eq.miembros();
    let r = con(|e| {
        let d = e.d();
        if !d.activo || d.por_muerte == 0 {
            return None;
        }
        let pvp = e.golpe_jugador.remove(&uuid).is_some_and(|t| ahora.saturating_sub(t) <= 300);
        if d.solo_pvp && !pvp {
            return None;
        }
        let max = d.max_de(miembros);
        let s = e.dtr.entry(eq).or_insert(EstadoDtr { dtr: max, congelado: 0, ultimo_regen: 0, max });
        let antes = s.dtr;
        s.dtr = (s.dtr - d.por_muerte).max(d.minimo);
        s.max = max;
        s.congelado = reloj + d.congelado;
        s.ultimo_regen = s.congelado.saturating_sub(d.regen_cada);
        let ahora_dtr = s.dtr;
        e.sucio = true;
        let tiene_claims = e.zonas.iter().any(|z| z.equipo() == Some(eq));
        Some((antes, ahora_dtr, max, d, tiene_claims))
    });
    let Some((antes, ahora_dtr, max, d, tiene_claims)) = r else { return };
    let msg = format!("{nombre} murió: DTR del clan {}/{}. Congelado {}.", dec(ahora_dtr), dec(max), duracion(d.congelado));
    let color = if ahora_dtr <= 0 { "red" } else { "yellow" };
    for u in miembros_de(eq) {
        decir(host, u, t(&msg, color));
    }
    if tiene_claims && antes > 0 && ahora_dtr <= 0 && d.anunciar {
        let quien = match eq {
            Equipo::Clan(id) => crate::clanes::por_id(id).map(|c| c.0).unwrap_or_default(),
            Equipo::Solo(_) => nombre.clone(),
        };
        let mut pre = t("Factions » ", "dark_red");
        pre.style.bold = Some(true);
        let linea = Text::literal("").append(pre).append(t(&format!("¡{quien} está RAIDEABLE!"), "red"));
        for p in host.players().server_players() {
            let _ = p.tell(host, linea.clone());
        }
    }
}

/// ¿Recibió este jugador un golpe de otro jugador hace menos de `ticks`?
pub fn en_combate(uuid: u128, ticks: u64) -> bool {
    let ahora = crate::TICK.load(std::sync::atomic::Ordering::Relaxed);
    probar(|e| e.golpe_jugador.get(&uuid).is_some_and(|t| ahora.saturating_sub(*t) <= ticks)).unwrap_or(false)
}

/// Para /sethome: ¿puede este jugador construir aquí?
pub fn puede_construir(uuid: u128, nombre: &str, dim: &str, x: i32, z: i32) -> Result<(), String> {
    match prohibido(uuid, nombre, dim, x, z) {
        Some(d) => Err(d),
        None => Ok(()),
    }
}

/// 1.8.0: ¿qué hay aquí? Para /f sethome, /f home y /rtp.
pub enum Lugar {
    Libre,
    Warzone,
    Servidor,
    /// Claim de jugador: (clan, ¿tengo acceso?)
    Claim(u64, bool),
}

pub fn lugar(uuid: u128, nombre: &str, dim: &str, x: i32, z: i32) -> Lugar {
    probar(|e| match e.zonas.iter().find(|zn| zn.dentro(dim, x, z)) {
        Some(z) if z.del_servidor() => Lugar::Servidor,
        Some(z) => Lugar::Claim(z.clan, e.tiene_acceso(z, uuid, &nombre.to_lowercase())),
        None if e.d().en_warzone(dim, x, z) => Lugar::Warzone,
        None => Lugar::Libre,
    })
    .unwrap_or(Lugar::Libre)
}

/// 1.8.0: DTR y claims de un clan, para /f who.
pub fn resumen_clan(id: u64, miembros: usize) -> Text {
    let r = probar(|e| {
        let d = e.d();
        let eq = Equipo::Clan(id);
        let (v, _) = e.dtr_de(eq);
        let max = d.max_de(miembros);
        let claims: Vec<String> = e.zonas.iter().filter(|z| z.clan == id).map(|z| format!("({}, {})", (z.x1 + z.x2) / 2, (z.z1 + z.z2) / 2)).collect();
        (v, max, d.activo, claims, e.dtr.get(&eq).map(|s| s.congelado).unwrap_or(0))
    });
    let Some((v, max, activo, claims, cong)) = r else { return Text::literal("") };
    let reloj = economia::reloj().unwrap_or(0);
    let mut l = Text::literal("");
    if activo {
        let estado = if v <= 0 { "RAIDEABLE" } else if reloj < cong { "congelado" } else if v < max { "recuperando" } else { "lleno" };
        l = l.append(t(&format!("\nDTR: {}/{} · {estado}", dec(v), dec(max)), if v <= 0 { "red" } else { "aqua" }));
        if reloj < cong {
            l = l.append(t(&format!(" ({})", duracion(cong - reloj)), "gray"));
        }
    }
    l.append(t(&format!("\nClaims: {}", if claims.is_empty() { "ninguno".into() } else { claims.join(", ") }), "gray"))
}

pub fn al_salir(uuid: u128) {
    let _ = probar(|e| {
        e.seleccion.remove(&uuid);
        e.donde.remove(&uuid);
        e.ultimo_aviso.remove(&uuid);
        e.golpe_jugador.remove(&uuid);
    });
}

// ---------------------------------------------------------------- comandos

pub fn comandos(lista: &mut Vec<Command>) {
    for u in [
        "zona",
        "zona info",
        "zona lista",
        "zona confiar <jugador:player_name>",
        "zona quitar <jugador:player_name>",
        "zona cancelar",
        "zona opciones",
        "zona opcion <opcion:word> <valor:word>",
        "zona renombrar <nombre:word>",
        "zona servidor <nombre:word>",
        "zona warzone <nombre:word>",
        "zona borrar",
        "zona todas",
        "zona dtr <valor:word>",
    ] {
        lista.push(Command::new(u).alias("claim"));
    }
}

fn arg(cmd: &CommandInvocation, n: &str) -> Option<String> {
    match cmd.argument(n)? {
        CommandArgumentValue::String(s) => Some(s.clone()),
        _ => None,
    }
}

/// Compra el claim marcado. `servidor`: Safezone o Warzone (`warzone`), solo staff.
fn crear(host: &mut dyn ServerHost, p: PlayerRef, nombre_zona: Option<String>, servidor: bool, warzone: bool, es_admin: bool) {
    let uuid = p.uuid();
    let nombre = p.name(&*host).unwrap_or_default();
    let dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
    if !con(|e| e.cargado) {
        decir(host, uuid, t("Las zonas aún no se han podido cargar; prueba en unos segundos.", "red"));
        return;
    }
    if servidor && !es_admin {
        decir(host, uuid, t("Solo el staff crea zonas del servidor.", "red"));
        return;
    }
    let clan = crate::clanes::clan_de(uuid);
    if !servidor {
        match &clan {
            None => {
                decir(host, uuid, t("Necesitas un clan para reclamar: /f crear <nombre> <etiqueta>.", "red"));
                return;
            }
            Some((_, _, lider, _)) if *lider != uuid && !es_admin => {
                decir(host, uuid, t("Solo el líder del clan puede reclamar terreno.", "red"));
                return;
            }
            _ => {}
        }
    }
    let (sel, aj) = con(|e| (e.seleccion.get(&uuid).cloned(), e.ajustes.as_ref().map(|a| (a.precio, a.min, a.max, a.max_zonas, a.defecto, a.dtr))));
    let Some((precio, min, max, max_zonas, defecto, d)) = aj else { return };
    let (Some((d1, a)), Some((d2, b))) = sel.unwrap_or((None, None)) else {
        decir(host, uuid, t("Primero marca las dos esquinas con el Marcador (/f claim).", "red"));
        return;
    };
    if d1 != d2 || d1 != dim {
        decir(host, uuid, t("Las dos esquinas tienen que estar en tu dimensión actual.", "red"));
        return;
    }
    if !servidor && d.solo_overworld && dim != "minecraft:overworld" {
        decir(host, uuid, t("Solo se puede reclamar en el Overworld.", "red"));
        return;
    }
    let mut opciones = defecto;
    if warzone {
        opciones = Opciones { dano: true, pvp: true, monstruos: true, explosiones: false, animales: true, clan: false };
    }
    let (cid, cnombre) = clan.as_ref().map(|c| (c.0, c.1.clone())).unwrap_or((0, String::new()));
    let zona = Zona {
        id: 0,
        dueno: if servidor { SERVIDOR } else { uuid },
        nombre_dueno: if servidor { if warzone { "Warzone".into() } else { "Safezone".into() } } else { cnombre.clone() },
        dim: d1,
        x1: a[0].min(b[0]),
        z1: a[1].min(b[1]),
        x2: a[0].max(b[0]),
        z2: a[1].max(b[1]),
        nombre: nombre_zona.unwrap_or_else(|| if servidor { "Spawn".into() } else { cnombre.clone() }).chars().take(24).collect(),
        costo: 0,
        confiados: BTreeSet::new(),
        opciones,
        clan: if servidor { 0 } else { cid },
    };
    let (ancho, largo) = (zona.x2 - zona.x1 + 1, zona.z2 - zona.z1 + 1);
    if !servidor {
        if ancho < min || largo < min || ancho > max || largo > max {
            decir(host, uuid, t(&format!("Cada lado debe medir de {min} a {max} bloques (es {ancho}×{largo})."), "red"));
            return;
        }
        let esquinas = [(zona.x1, zona.z1), (zona.x1, zona.z2), (zona.x2, zona.z1), (zona.x2, zona.z2)];
        if esquinas.iter().any(|(x, z)| d.en_warzone(&zona.dim, *x, *z)) || (zona.x1 < d.warzone && zona.x2 > -d.warzone && zona.z1 < d.warzone && zona.z2 > -d.warzone && zona.dim == "minecraft:overworld" && d.warzone > 0) {
            decir(host, uuid, t(&format!("Eso está en la Warzone: reclama a más de {} bloques del centro.", d.warzone), "red"));
            return;
        }
    }
    let (suyas, choca) = con(|e| {
        let suyas = e.zonas.iter().filter(|z| z.clan == cid && cid != 0).count();
        let choca = e.zonas.iter().find(|o| {
            let sep = if servidor || o.del_servidor() || (o.clan == cid && cid != 0) { 0 } else { d.separacion };
            zona.cerca(o, sep)
        });
        (suyas, choca.map(|o| o.nombre_dueno.clone()))
    });
    if !servidor && suyas >= max_zonas && !es_admin {
        decir(host, uuid, t(&format!("Tu clan ya tiene {suyas} claims (máximo {max_zonas})."), "red"));
        return;
    }
    if let Some(o) = choca {
        decir(host, uuid, t(&format!("Esa área se cruza o queda a menos de {} bloques del terreno de {o}.", d.separacion), "red"));
        return;
    }
    let costo = if servidor { 0 } else { zona.area() * precio };
    if costo > 0 && !crate::clanes::cobrar_banco(&*host, cid, costo) {
        decir(host, uuid, t(&format!("El banco del clan no alcanza: el claim cuesta {}. Depositad con /f depositar.", economia::fmt(costo)), "red"));
        return;
    }
    let nombre_zona = zona.nombre.clone();
    con(|e| {
        let mut zona = zona;
        zona.id = e.siguiente;
        zona.costo = costo;
        e.siguiente += 1;
        e.zonas.push(zona);
        e.seleccion.remove(&uuid);
        e.sucio = true;
    });
    guardar(&*host);
    quitar_herramienta(host, p);
    let _ = nombre;
    decir(host, uuid, t(&format!("Claim «{nombre_zona}» creado ({ancho}×{largo}) por "), "green").append(t(&economia::fmt(costo), "gold")));
}

/// /f claim, /f claim confirmar, /f unclaim, /f map, /f dtr.
pub fn comando_f(host: &mut dyn ServerHost, src: &CommandSource, cmd: &CommandInvocation, es_admin: bool) {
    cargar(&*host);
    let CommandSource::Player { player: p, .. } = src else { return };
    let p = *p;
    let uuid = p.uuid();
    let nombre = p.name(&*host).unwrap_or_default();
    let dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
    let pos = p.entity().position(&*host).unwrap_or([0.0; 3]);
    let (x, z) = (pos[0].floor() as i32, pos[2].floor() as i32);
    match (cmd.literals.get(1).map(String::as_str), cmd.literals.get(2).map(String::as_str)) {
        (Some("claim"), Some("confirmar")) => crear(host, p, None, false, false, es_admin),
        (Some("claim"), _) => {
            dar_herramienta(host, p);
            decir(
                host,
                uuid,
                t("Marcador de claim: clic izq = esquina 1, clic der = esquina 2. ", "gray")
                    .append(t("Agachado + clic izq = comprar · agachado + clic der = borrar.", "yellow")),
            );
        }
        (Some("unclaim"), _) => {
            let aqui = con(|e| e.zonas.iter().find(|zn| zn.dentro(&dim, x, z)).cloned());
            let Some(zn) = aqui.filter(|z| !z.del_servidor()) else {
                decir(host, uuid, t("Párate dentro del claim de tu clan.", "red"));
                return;
            };
            let lider = crate::clanes::clan_de(uuid).filter(|c| c.0 == zn.clan && c.2 == uuid).is_some() || (zn.clan == 0 && zn.dueno == uuid);
            if !lider && !es_admin {
                decir(host, uuid, t("Solo el líder del clan dueño puede quitar este claim.", "red"));
                return;
            }
            let dev = con(|e| e.ajustes.as_ref().map(|a| a.devolucion).unwrap_or(50));
            let vuelve = zn.costo * dev / 100;
            con(|e| {
                e.zonas.retain(|z| z.id != zn.id);
                e.sucio = true;
            });
            guardar(&*host);
            if vuelve > 0 {
                if zn.clan != 0 {
                    crate::clanes::dar_banco(&*host, zn.clan, vuelve);
                } else {
                    economia::dar_publico(&*host, zn.dueno, vuelve);
                }
            }
            decir(host, uuid, t(&format!("Claim «{}» quitado. Volvieron ", zn.nombre), "yellow").append(t(&economia::fmt(vuelve), "gold")));
        }
        (Some("map"), _) => {
            let cerca: Vec<Zona> = con(|e| {
                let mut v: Vec<Zona> = e.zonas.iter().filter(|zn| zn.dim == dim && (zn.x1 - x).abs().min((zn.x2 - x).abs()) < 200 && (zn.z1 - z).abs().min((zn.z2 - z).abs()) < 200).cloned().collect();
                v.sort_by_key(|zn| ((zn.x1 + zn.x2) / 2 - x).abs() + ((zn.z1 + zn.z2) / 2 - z).abs());
                v
            });
            let d = con(|e| e.d());
            let mut l = t(&format!("Terreno a menos de 200 bloques de ({x}, {z}):"), "aqua");
            if d.en_warzone(&dim, x, z) {
                l = l.append(t("\n Estás en la Warzone.", "red"));
            }
            if cerca.is_empty() {
                l = l.append(t("\n Nada: terreno libre.", "gray"));
            }
            for zn in cerca.iter().take(10) {
                let estado = con(|e| if zn.del_servidor() { String::new() } else if e.raideable(zn) { " · RAIDEABLE".into() } else { String::new() });
                l = l.append(t(&format!("\n • {} ", zn.nombre_dueno), if zn.del_servidor() { "gold" } else { "white" })).append(t(
                    &format!("({}, {}) a ({}, {}){estado}", zn.x1, zn.z1, zn.x2, zn.z2),
                    "gray",
                ));
            }
            decir(host, uuid, l);
        }
        (Some("dtr"), _) => {
            let eq = Equipo::de_jugador(uuid);
            let (v, max, cong, ult, d) = con(|e| {
                let (v, _) = e.dtr_de(eq);
                let s = e.dtr.get(&eq).copied().unwrap_or_default();
                let d = e.d();
                (v, d.max_de(eq.miembros()), s.congelado, s.ultimo_regen, d)
            });
            if !d.activo {
                decir(host, uuid, t("El DTR está desactivado en este servidor.", "gray"));
                return;
            }
            let reloj = economia::reloj().unwrap_or(0);
            let mut l = t(&format!("DTR de tu {}: {}/{}", if matches!(eq, Equipo::Clan(_)) { "clan" } else { "terreno" }, dec(v), dec(max)), if v <= 0 { "red" } else { "aqua" });
            if v < max {
                if reloj < cong {
                    l = l.append(t(&format!(" · congelado {}", duracion(cong - reloj)), "gray"));
                } else {
                    l = l.append(t(&format!(" · +{} en {}", dec(d.regen_cantidad), duracion((ult + d.regen_cada).saturating_sub(reloj))), "gray"));
                }
            }
            if v <= 0 {
                l = l.append(t(" · ¡RAIDEABLE!", "red"));
            }
            let _ = nombre;
            decir(host, uuid, l);
        }
        _ => {}
    }
}

/// /zona: herramientas del staff (Safezone, Warzone, opciones, DTR) y lo de siempre.
pub fn comando(host: &mut dyn ServerHost, src: &CommandSource, cmd: &CommandInvocation, es_admin: bool) -> bool {
    let raiz = cmd.literals.first().map(|s| s.trim_start_matches('/').to_lowercase()).unwrap_or_default();
    if raiz != "zona" && raiz != "claim" {
        return false;
    }
    cargar(&*host);
    let CommandSource::Player { player: p, .. } = src else { return true };
    let p = *p;
    let uuid = p.uuid();
    let dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
    let pos = p.entity().position(&*host).unwrap_or([0.0; 3]);
    let (x, z) = (pos[0].floor() as i32, pos[2].floor() as i32);
    let aqui = con(|e| e.zonas.iter().find(|zn| zn.dentro(&dim, x, z)).cloned());
    let mio = |zn: &Zona| -> bool {
        es_admin || (!zn.del_servidor() && (zn.dueno == uuid || crate::clanes::clan_de(uuid).is_some_and(|c| c.0 == zn.clan && c.2 == uuid)))
    };
    match cmd.literals.get(1).map(String::as_str) {
        None => {
            dar_herramienta(host, p);
            decir(host, uuid, t("Modo Factions: los claims son del clan. Usa /f claim (te di el Marcador), /f unclaim, /f map, /f dtr.", "gray"));
        }
        Some(accion @ ("servidor" | "warzone")) => {
            let n = arg(cmd, "nombre");
            crear(host, p, n, true, accion == "warzone", es_admin);
        }
        Some("borrar") => {
            let Some(zn) = aqui else {
                decir(host, uuid, t("No estás dentro de ninguna zona.", "red"));
                return true;
            };
            if !es_admin {
                decir(host, uuid, t("Para quitar un claim usa /f unclaim (líder del clan).", "red"));
                return true;
            }
            con(|e| {
                e.zonas.retain(|z| z.id != zn.id);
                e.sucio = true;
            });
            guardar(&*host);
            decir(host, uuid, t(&format!("Zona «{}» borrada (sin devolución).", zn.nombre), "yellow"));
        }
        Some("info") => match aqui {
            Some(zn) => {
                let conf: Vec<&str> = zn.confiados.iter().map(String::as_str).collect();
                let tipo = if zn.del_servidor() { if zn.opciones.dano { "Warzone" } else { "Safezone" } } else { "claim" };
                decir(
                    host,
                    uuid,
                    t(
                        &format!(
                            "{tipo} «{}» de {} · ({}, {}) a ({}, {}) · {}×{} · confiados: {}",
                            zn.nombre, zn.nombre_dueno, zn.x1, zn.z1, zn.x2, zn.z2, zn.x2 - zn.x1 + 1, zn.z2 - zn.z1 + 1,
                            if conf.is_empty() { "nadie".to_string() } else { conf.join(", ") }
                        ),
                        "aqua",
                    ),
                );
            }
            None => {
                let w = con(|e| e.d().en_warzone(&dim, x, z));
                decir(host, uuid, t(if w { "Aquí es la Warzone: no se reclama ni se construye." } else { "Aquí no hay claim: terreno libre." }, "gray"));
            }
        },
        Some("lista") => {
            let clan = crate::clanes::clan_de(uuid).map(|c| c.0).unwrap_or(u64::MAX);
            let mias: Vec<Zona> = con(|e| e.zonas.iter().filter(|z| z.clan == clan || (z.clan == 0 && z.dueno == uuid)).cloned().collect());
            if mias.is_empty() {
                decir(host, uuid, t("Tu clan no tiene claims.", "gray"));
            }
            for zn in mias {
                decir(host, uuid, t(&format!("«{}» · centro ({}, {}) · {}×{}", zn.nombre, (zn.x1 + zn.x2) / 2, (zn.z1 + zn.z2) / 2, zn.x2 - zn.x1 + 1, zn.z2 - zn.z1 + 1), "aqua"));
            }
        }
        Some(accion @ ("confiar" | "quitar")) => {
            let Some(zn) = aqui.filter(|zn| mio(zn)) else {
                decir(host, uuid, t("Párate dentro del claim de tu clan (solo el líder).", "red"));
                return true;
            };
            let Some(j) = arg(cmd, "jugador") else { return true };
            let confiar = accion == "confiar";
            con(|e| {
                if let Some(z) = e.zonas.iter_mut().find(|z| z.id == zn.id) {
                    if confiar {
                        z.confiados.insert(j.to_lowercase());
                    } else {
                        z.confiados.remove(&j.to_lowercase());
                    }
                }
                e.sucio = true;
            });
            guardar(&*host);
            let txt = if confiar { format!("{j} ya puede construir en «{}».", zn.nombre) } else { format!("{j} ya no puede construir en «{}».", zn.nombre) };
            decir(host, uuid, t(&txt, "green"));
        }
        Some("opciones") => {
            let Some(zn) = aqui else {
                decir(host, uuid, t("Párate dentro de una zona.", "red"));
                return true;
            };
            if !zn.del_servidor() {
                decir(host, uuid, t("Modo Factions: en los claims de clan hay daño, PvP, monstruos y animales como afuera. Lo que protege es el DTR.", "gray"));
                return true;
            }
            let mut l = t(&format!("Opciones de «{}»:", zn.nombre), "aqua");
            for (k, desc) in NOMBRES_OPCIONES.iter().filter(|(k, _)| *k != "clan") {
                let v = zn.opciones.get(k).unwrap_or(false);
                l = l
                    .append(Text::literal("\n"))
                    .append(t(if v { " ✔ " } else { " ✘ " }, if v { "green" } else { "red" }))
                    .append(t(&format!("{desc} "), "white"))
                    .append(t(&format!("({k})"), "dark_gray"));
            }
            l = l.append(Text::literal("\n")).append(t("Cambia con /zona opcion <nombre> <si|no> (staff)", "yellow"));
            decir(host, uuid, l);
        }
        Some("opcion") => {
            let Some(zn) = aqui.filter(|z| z.del_servidor()) else {
                decir(host, uuid, t("Las opciones solo existen en las zonas del servidor (Safezone y Warzone).", "red"));
                return true;
            };
            if !es_admin {
                decir(host, uuid, t("Solo el staff.", "red"));
                return true;
            }
            let k = arg(cmd, "opcion").unwrap_or_default().to_lowercase();
            let v = match arg(cmd, "valor").unwrap_or_default().to_lowercase().as_str() {
                "si" | "sí" | "true" | "on" | "1" | "yes" => true,
                "no" | "false" | "off" | "0" => false,
                _ => {
                    decir(host, uuid, t("El valor es si o no.", "red"));
                    return true;
                }
            };
            let ok = con(|e| {
                let ok = e.zonas.iter_mut().find(|z| z.id == zn.id).map(|z| z.opciones.set(&k, v)).unwrap_or(false);
                e.sucio |= ok;
                ok
            });
            if !ok {
                decir(host, uuid, t("Opción desconocida. Usa: dano, pvp, monstruos, explosiones, animales.", "red"));
                return true;
            }
            guardar(&*host);
            decir(host, uuid, t(&format!("«{}»: {k} → {}", zn.nombre, if v { "sí" } else { "no" }), "green"));
        }
        Some("renombrar") => {
            let Some(zn) = aqui.filter(|zn| mio(zn)) else {
                decir(host, uuid, t("Párate dentro del claim de tu clan (solo el líder).", "red"));
                return true;
            };
            let nuevo = arg(cmd, "nombre").unwrap_or_default().chars().take(24).collect::<String>();
            if nuevo.is_empty() {
                return true;
            }
            con(|e| {
                if let Some(z) = e.zonas.iter_mut().find(|z| z.id == zn.id) {
                    z.nombre = nuevo.clone();
                }
                e.sucio = true;
            });
            guardar(&*host);
            decir(host, uuid, t(&format!("El claim ahora se llama «{nuevo}»."), "green"));
        }
        Some("todas") => {
            if !es_admin {
                decir(host, uuid, t("Solo el staff.", "red"));
                return true;
            }
            let todas: Vec<Zona> = con(|e| e.zonas.clone());
            decir(host, uuid, t(&format!("{} zonas en el servidor:", todas.len()), "aqua"));
            for zn in todas.iter().take(30) {
                decir(host, uuid, t(&format!("#{} «{}» de {} · {} · centro ({}, {})", zn.id, zn.nombre, zn.nombre_dueno, zn.dim.trim_start_matches("minecraft:"), (zn.x1 + zn.x2) / 2, (zn.z1 + zn.z2) / 2), "gray"));
            }
        }
        Some("dtr") => {
            if !es_admin {
                decir(host, uuid, t("Solo el staff cambia el DTR. Mira el tuyo con /f dtr.", "red"));
                return true;
            }
            let Some(eq) = aqui.as_ref().and_then(|z| z.equipo()) else {
                decir(host, uuid, t("Párate dentro de un claim de clan.", "red"));
                return true;
            };
            let v = arg(cmd, "valor").unwrap_or_default();
            let (nuevo, max) = con(|e| {
                let d = e.d();
                let max = d.max_de(eq.miembros());
                let nuevo = if v == "max" { max } else { decimas(&v).unwrap_or(max) }.clamp(d.minimo, max);
                e.dtr.insert(eq, EstadoDtr { dtr: nuevo, congelado: 0, ultimo_regen: 0, max });
                e.sucio = true;
                (nuevo, max)
            });
            guardar(&*host);
            decir(host, uuid, t(&format!("DTR puesto en {}/{}.", dec(nuevo), dec(max)), "green"));
        }
        Some("cancelar") => {
            con(|e| e.seleccion.remove(&uuid));
            quitar_herramienta(host, p);
            decir(host, uuid, t("Selección borrada y marcador quitado.", "gray"));
        }
        _ => {}
    }
    true
}
