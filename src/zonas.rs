//! 1.5.0: zonas protegidas.
//!
//! Con la azada de oro: clic izquierdo marca la esquina 1 y clic derecho la esquina 2.
//! Luego `/zona crear <nombre>` cobra según el tamaño (bloques de área). La zona cubre
//! todo el alto del mundo. Dentro, solo el dueño y sus confiados pueden romper, poner,
//! abrir cofres o puertas, usar cubos; las explosiones no rompen nada.
//!
//! 1.6.0: cada zona tiene opciones (/zona opcion): daño, pvp, monstruos, explosiones,
//! animales y clan. Por defecto, dentro de una zona nadie recibe daño, no nacen monstruos
//! y las explosiones no rompen nada. Zonas del servidor (/zona servidor) para el spawn.
//!
//! 1.7.0: DTR (puntos de protección). Cada zona de jugador tiene puntos de DTR. Mientras
//! tenga al menos 1, nadie de fuera puede romper, poner, abrir ni vaciar cubos. Cada vez
//! que muere el dueño, un confiado o (si la zona lo permite) alguien de su clan, la zona
//! pierde puntos. Con 0 o menos queda RAIDEABLE: cualquiera puede romper y abrir, las
//! explosiones rompen y se puede pelear dentro. Tras la última muerte el DTR se queda
//! congelado (por defecto 60 min) y luego recupera 1 punto cada 30 min hasta su máximo.
//! Las zonas del servidor no tienen DTR. Todo se ajusta en zonas/ajustes.txt.
//!
//! Rendimiento: las zonas viven en memoria; los hooks de bloques solo recorren esa lista
//! (sin leer archivos) y nunca esperan al candado.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use mod_api::*;

use crate::economia;

const ZONAS: &str = "zonas/zonas.txt";
const AJUSTES: &str = "zonas/ajustes.txt";

const AJUSTES_INICIAL: &str = "\
# Zonas protegidas
# Objeto para marcar las esquinas (clic izq = esquina 1, clic der = esquina 2):
herramienta=minecraft:golden_hoe
# Precio por bloque de área (ancho × largo). 20×20 = 400 bloques = $200 con 0.5:
precio_bloque=0.5
# Tamaño mínimo y máximo de cada lado:
lado_minimo=5
lado_maximo=150
# Zonas por jugador:
max_zonas=3
# Al borrar una zona se devuelve este % de lo que costó:
devolucion=50

# 1.6.0: opciones con las que nace cada zona (el dueño las cambia con /zona opcion):
# dano: true = dentro se puede recibir daño (caídas, mobs, fuego…); false = nadie recibe daño
defecto_dano=false
# pvp: true = los jugadores pueden pegarse dentro
defecto_pvp=false
# monstruos: true = pueden nacer monstruos dentro
defecto_monstruos=false
# explosiones: true = las explosiones rompen bloques dentro
defecto_explosiones=false
# animales: true = cualquiera puede lastimar animales y aldeanos dentro
defecto_animales=false
# clan: true = los de tu clan pueden construir en tu zona sin /zona confiar
defecto_clan=true

# 1.7.0: DTR (puntos de protección de cada zona). Con 0 o menos la zona queda raideable.
# false = sin DTR (las zonas nunca se pueden raidear).
dtr_activo=true
# DTR máximo de una zona: base + puntos por cada confiado, sin pasar del máximo.
dtr_base=2
dtr_por_confiado=1
dtr_maximo=6
# Cuántos puntos se pierden por cada muerte del dueño, un confiado o alguien del clan.
dtr_por_muerte=1
# Hasta dónde puede bajar (negativo = tarda más en volver a estar protegida).
dtr_minimo=-3
# true = solo cuentan las muertes a manos de otro jugador.
dtr_solo_pvp=false
# Minutos congelado tras la última muerte (no recupera nada mientras tanto):
dtr_congelado_minutos=60
# Luego recupera 1 punto cada tantos minutos:
dtr_recuperar_minutos=30
# Anunciar a todo el servidor cuando una zona queda raideable:
dtr_anunciar=true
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
    /// 1.6.0
    pub opciones: Opciones,
    /// 1.7.0: puntos de DTR actuales.
    pub dtr: i32,
    /// 1.7.0: segundo del reloj en que acaba el congelado (empieza a recuperar).
    pub congelado: u64,
    /// 1.7.0: segundo del reloj del último punto recuperado.
    pub ultimo_regen: u64,
}

impl Zona {
    fn dentro(&self, dim: &str, x: i32, z: i32) -> bool {
        self.dim == dim && x >= self.x1 && x <= self.x2 && z >= self.z1 && z <= self.z2
    }
    fn choca(&self, o: &Zona) -> bool {
        self.dim == o.dim && self.x1 <= o.x2 && self.x2 >= o.x1 && self.z1 <= o.z2 && self.z2 >= o.z1
    }
    fn dentro_xz(&self, x: i32, z: i32) -> bool {
        x >= self.x1 && x <= self.x2 && z >= self.z1 && z <= self.z2
    }
    fn area(&self) -> i64 {
        (self.x2 - self.x1 + 1) as i64 * (self.z2 - self.z1 + 1) as i64
    }
    /// 1.7.0: DTR máximo de la zona.
    fn dtr_max(&self, d: &Dtr) -> i32 {
        (d.base + d.por_confiado * self.confiados.len() as i32).min(d.maximo).max(1)
    }
    /// 1.7.0: sin DTR, cualquiera puede entrar a romper.
    fn raideable(&self, d: &Dtr) -> bool {
        d.activo && self.dueno != SERVIDOR && self.dtr <= 0
    }
    /// 1.7.0: ¿cuenta la muerte de este jugador para la zona?
    fn es_miembro(&self, uuid: u128, nombre: &str) -> bool {
        self.dueno != SERVIDOR
            && (self.dueno == uuid
                || self.confiados.contains(&nombre.to_lowercase())
                || (self.opciones.clan && crate::clanes::mismo_clan(self.dueno, uuid)))
    }
}

/// 1.7.0: ajustes del DTR.
#[derive(Clone, Copy)]
pub struct Dtr {
    pub activo: bool,
    pub base: i32,
    pub por_confiado: i32,
    pub maximo: i32,
    pub por_muerte: i32,
    pub minimo: i32,
    pub solo_pvp: bool,
    pub congelado: u64,
    pub recuperar: u64,
    pub anunciar: bool,
}

impl Default for Dtr {
    fn default() -> Self {
        Dtr { activo: true, base: 2, por_confiado: 1, maximo: 6, por_muerte: 1, minimo: -3, solo_pvp: false, congelado: 3600, recuperar: 1800, anunciar: true }
    }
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
    /// Esquinas elegidas: (dimensión, [x, z]) 1 y 2.
    seleccion: BTreeMap<u128, (Option<(String, [i32; 2])>, Option<(String, [i32; 2])>)>,
    /// En qué zona estaba cada jugador (para avisar al entrar o salir).
    donde: BTreeMap<u128, Option<u64>>,
    /// Último aviso de "no puedes" por jugador (en segundos del reloj), para no llenar la pantalla.
    ultimo_aviso: BTreeMap<u128, u64>,
    /// Los Owner y Admin (en minúsculas) pueden construir en cualquier zona.
    admins: BTreeSet<String>,
    ajustes: Option<Ajustes>,
    segundos: u64,
    /// 1.6.0: hay cambios sin guardar (si una escritura falló, se reintenta).
    sucio: bool,
    /// 1.6.0: jugadores conectados por id de entidad: (uuid, nombre en minúsculas, dimensión).
    /// Los ganchos de daño no tienen host: leen esto.
    jugadores: BTreeMap<i32, (u128, String, String)>,
    /// 1.7.0: último golpe de otro jugador que recibió cada jugador (tick), para dtr_solo_pvp.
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

fn centavos(s: &str) -> Option<i64> {
    let v: f64 = s.trim().replace(',', ".").parse().ok()?;
    (v.is_finite() && v >= 0.0).then(|| (v * 100.0).round() as i64)
}

fn si(v: &str) -> bool {
    matches!(v, "true" | "1" | "si" | "sí" | "yes")
}

/// 1.7.0: las zonas que ya existían sin el archivo de ajustes nuevo también reciben las
/// líneas del DTR (se añaden al final, sin tocar lo que el dueño cambió).
fn completar_ajustes(host: &dyn ServerHost, texto: &str) {
    if texto.is_empty() || texto.contains("dtr_activo") {
        return;
    }
    if let Some(i) = AJUSTES_INICIAL.find("# 1.7.0: DTR") {
        let nuevo = format!("{}\n{}", texto.trim_end(), &AJUSTES_INICIAL[i..]);
        crate::escribir_archivo(host, AJUSTES, &nuevo);
    }
}

fn leer_ajustes(host: &dyn ServerHost) -> Ajustes {
    let texto = crate::leer_archivo(host, AJUSTES, AJUSTES_INICIAL);
    completar_ajustes(host, &texto);
    let mut a = Ajustes { herramienta: "minecraft:golden_hoe".into(), precio: 50, min: 5, max: 150, max_zonas: 3, devolucion: 50, defecto: Opciones::default(), dtr: Dtr::default() };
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
            "dtr_base" => a.dtr.base = v.parse().unwrap_or(2),
            "dtr_por_confiado" => a.dtr.por_confiado = v.parse().unwrap_or(1),
            "dtr_maximo" => a.dtr.maximo = v.parse().unwrap_or(6).max(1),
            "dtr_por_muerte" => a.dtr.por_muerte = v.parse().unwrap_or(1).max(0),
            "dtr_minimo" => a.dtr.minimo = v.parse::<i32>().unwrap_or(-3).min(0),
            "dtr_solo_pvp" => a.dtr.solo_pvp = si(v),
            "dtr_congelado_minutos" => a.dtr.congelado = v.parse::<u64>().unwrap_or(60) * 60,
            "dtr_recuperar_minutos" => a.dtr.recuperar = v.parse::<u64>().unwrap_or(30).max(1) * 60,
            "dtr_anunciar" => a.dtr.anunciar = si(v),
            k if k.starts_with("defecto_") => {
                a.defecto.set(&k["defecto_".len()..], v == "true" || v == "1" || v == "si" || v == "sí");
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
    // 1.6.0: si no se pudo leer, se reintenta luego y nunca se guarda encima.
    let Some(texto) = crate::leer_datos(host, ZONAS) else { return };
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
            // 1.6.0: las zonas de antes no tenían opciones: toman las de por defecto.
            let opciones = Opciones::leer(p.get(11).copied().unwrap_or(""), aj.defecto);
            // 1.7.0: dtr=3;cong=…;reg=… (las zonas de antes empiezan con el DTR lleno).
            let (mut dtr, mut congelado, mut ultimo_regen) = (None, 0u64, 0u64);
            for par in p.get(12).copied().unwrap_or("").split(';') {
                match par.split_once('=') {
                    Some(("dtr", v)) => dtr = v.parse::<i32>().ok(),
                    Some(("cong", v)) => congelado = v.parse().unwrap_or(0),
                    Some(("reg", v)) => ultimo_regen = v.parse().unwrap_or(0),
                    _ => {}
                }
            }
            e.siguiente = e.siguiente.max(id + 1);
            e.zonas.push(Zona {
                id,
                dueno: d,
                nombre_dueno: p[2].into(),
                dim: p[3].into(),
                x1,
                z1,
                x2,
                z2,
                nombre: p[8].into(),
                costo,
                confiados,
                opciones,
                dtr: 0,
                congelado,
                ultimo_regen,
            });
            let z = e.zonas.last_mut().unwrap();
            z.dtr = dtr.unwrap_or_else(|| z.dtr_max(&aj.dtr));
        }
        e.ajustes = Some(aj);
    });
}

fn guardar(host: &dyn ServerHost) {
    let Some(texto) = con(|e| {
        if !e.cargado {
            return None;
        }
        e.sucio = false;
        let mut t = String::from("# id\tdueño\tnombre\tdimensión\tx1\tz1\tx2\tz2\tzona\tcosto\tconfiados\topciones\tdtr (no editar con el servidor encendido)\n");
        for z in &e.zonas {
            let conf: Vec<&str> = z.confiados.iter().map(String::as_str).collect();
            t.push_str(&format!(
                "{}\t{:032x}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\tdtr={};cong={};reg={}\n",
                z.id,
                z.dueno,
                z.nombre_dueno,
                z.dim,
                z.x1,
                z.z1,
                z.x2,
                z.z2,
                z.nombre,
                z.costo,
                conf.join(","),
                z.opciones.texto(),
                z.dtr,
                z.congelado,
                z.ultimo_regen
            ));
        }
        Some(t)
    }) else {
        return;
    };
    if !crate::escribir_datos(host, ZONAS, &texto) {
        con(|e| e.sucio = true);
    }
}

/// 1.6.0: reintenta lo que no se pudo guardar.
pub fn guardar_si_hace_falta(host: &dyn ServerHost) {
    if Z.try_lock().ok().and_then(|g| g.as_ref().map(|e| e.sucio)).unwrap_or(false) {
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

/// ¿Puede este jugador tocar el bloque? Devuelve el dueño de la zona si no puede.
fn prohibido(uuid: u128, nombre: &str, dim: &str, x: i32, z: i32) -> Option<String> {
    probar(|e| {
        let n = nombre.to_lowercase();
        if e.admins.contains(&n) {
            return None;
        }
        let zona = e.zonas.iter().find(|zn| zn.dentro(dim, x, z))?;
        if zona.dueno == uuid || zona.confiados.contains(&n) {
            return None;
        }
        // 1.7.0: sin DTR la zona está abierta a todos (raid).
        if e.ajustes.as_ref().is_some_and(|a| zona.raideable(&a.dtr)) {
            return None;
        }
        // 1.6.0: los del clan del dueño, si la zona lo permite.
        if zona.dueno != SERVIDOR && zona.opciones.clan && crate::clanes::mismo_clan(zona.dueno, uuid) {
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
        barra(host, uuid, t(&format!("Esta zona es de {dueno}: no puedes tocar nada aquí."), "red"));
    }
}

/// 1.5.1: la herramienta es una que da el plugin, con este nombre (una azada normal sigue arando).
const NOMBRE_HERRAMIENTA: &str = "Marcador de zona";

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
    let _ = it.set_display(&*host, Some(&nombre), &[t("Clic izq: esquina 1 · Clic der: esquina 2", "gray"), t("Se quita al crear la zona", "dark_gray")]);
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

/// Clic izquierdo: con la herramienta marca la esquina 1 (y no rompe nada).
pub fn clic_izquierdo(host: &mut dyn ServerHost, pos: [i32; 3]) -> bool {
    let Some(p) = host.acting_player() else { return false };
    let en_mano = mano(&*host, p);
    if !es_herramienta(&*host, en_mano.as_ref()) {
        return false;
    }
    let dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
    marcar(host, p.uuid(), 1, dim, [pos[0], pos[2]]);
    true
}

/// Clic derecho en un bloque: con la herramienta marca la esquina 2; si no, protege.
pub fn clic_derecho(host: &mut dyn ServerHost, uuid: u128, pos: [i32; 3], stack: Option<&ItemStack>) -> bool {
    let Some(p) = host.player(uuid) else { return false };
    let dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
    if es_herramienta(&*host, stack) {
        marcar(host, uuid, 2, dim, [pos[0], pos[2]]);
        return true;
    }
    let nombre = p.name(&*host).unwrap_or_default();
    if let Some(d) = prohibido(uuid, &nombre, &dim, pos[0], pos[2]) {
        avisar_prohibido(host, uuid, &d);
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

/// Las explosiones no rompen bloques dentro de las zonas que no lo permiten.
pub fn explosion(bloques: &mut Vec<[i32; 3]>) {
    let _ = probar(|e| {
        if e.zonas.is_empty() {
            return;
        }
        // Sin dimensión en la explosión: se protege cualquier zona con esas x/z.
        let dtr = e.ajustes.as_ref().map(|a| a.dtr).unwrap_or_default();
        bloques.retain(|b| !e.zonas.iter().any(|z| !z.opciones.explosiones && !z.raideable(&dtr) && z.dentro_xz(b[0], b[2])));
    });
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

/// 1.6.0: ¿se cancela este golpe? Sin host: solo lee la memoria (nunca espera al candado).
/// `entity` es quien recibe, `causa` quien pega (0 si nadie: caída, fuego, lava…).
pub fn cancelar_dano(entity: i32, kind: &str, causa: i32, pos: [f64; 3]) -> bool {
    probar(|e| {
        let victima = e.jugadores.get(&entity).cloned();
        let atacante = if causa != 0 { e.jugadores.get(&causa).cloned() } else { None };
        // En cualquier sitio: sin fuego amigo entre los del mismo clan (si el clan lo quiere).
        if let (Some(v), Some(a)) = (&victima, &atacante) {
            if v.0 != a.0 && crate::clanes::sin_fuego_amigo(v.0, a.0) {
                return true;
            }
            // 1.7.0: para dtr_solo_pvp y el bloqueo de /home en combate.
            if v.0 != a.0 {
                e.golpe_jugador.insert(v.0, crate::TICK.load(std::sync::atomic::Ordering::Relaxed));
            }
        }
        if e.zonas.is_empty() {
            return false;
        }
        let (x, z) = (pos[0].floor() as i32, pos[2].floor() as i32);
        let zona = match &victima {
            Some((_, _, dim)) => e.zonas.iter().find(|zn| zn.dentro(dim, x, z)),
            None => e.zonas.iter().find(|zn| zn.dentro_xz(x, z)),
        };
        let Some(zona) = zona else { return false };
        // 1.7.0: en una zona raideable no hay protección: se pelea como afuera.
        if e.ajustes.as_ref().is_some_and(|a| zona.raideable(&a.dtr)) {
            return false;
        }
        if kind == "minecraft:player" {
            if !zona.opciones.dano {
                return true;
            }
            return atacante.is_some() && !zona.opciones.pvp;
        }
        // Animales, aldeanos y mascotas: solo los de la zona pueden lastimarlos.
        if let Some((u, n, _)) = &atacante {
            if !zona.opciones.animales && !es_monstruo(kind) && zona.dueno != *u && !zona.confiados.contains(n) && !e.admins.contains(n) {
                return !(zona.dueno != SERVIDOR && zona.opciones.clan && crate::clanes::mismo_clan(zona.dueno, *u));
            }
        }
        false
    })
    .unwrap_or(false)
}

/// 1.6.0: ¿se impide que nazca este monstruo aquí?
pub fn bloquear_monstruo(dim: &str, kind: &str, x: i32, z: i32) -> bool {
    if !es_monstruo(kind) {
        return false;
    }
    probar(|e| e.zonas.iter().any(|zn| !zn.opciones.monstruos && zn.dentro(dim, x, z))).unwrap_or(false)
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
                    .append(t("  ·  /zona crear <nombre>", "yellow"));
            }
            decir(host, uuid, l);
        }
        _ => {
            let otra = if cual == 1 { "clic derecho" } else { "clic izquierdo" };
            decir(host, uuid, msg.append(t(&format!("  ·  ahora marca la otra con {otra}"), "gray")));
        }
    }
}

/// Cada segundo: avisa al entrar o salir de una zona.
pub fn segundo(host: &mut dyn ServerHost, admins: BTreeSet<String>) {
    cargar(&*host);
    // 1.6.0: quién es quién, para los ganchos de daño (que no tienen host).
    let mut mapa = BTreeMap::new();
    for p in host.players().server_players() {
        let dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
        let n = p.name(&*host).unwrap_or_default().to_lowercase();
        mapa.insert(p.entity().id() as i32, (p.uuid(), n, dim));
    }
    let _ = probar(|e| e.jugadores = mapa);
    // Relee los ajustes cada 5 segundos (por si se editó el archivo).
    let releer = probar(|e| e.segundos % 5 == 0).unwrap_or(false);
    if releer {
        let a = leer_ajustes(&*host);
        let _ = probar(|e| e.ajustes = Some(a));
    }
    let hay = probar(|e| {
        e.segundos += 1;
        e.admins = admins;
        !e.zonas.is_empty()
    })
    .unwrap_or(false);
    if !hay {
        return;
    }
    recuperar_dtr(host);
    for p in host.players().server_players() {
        let Some(pos) = p.entity().position(&*host) else { continue };
        let dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
        let (x, z) = (pos[0].floor() as i32, pos[2].floor() as i32);
        let cambio = probar(|e| {
            let dtr = e.ajustes.as_ref().map(|a| a.dtr).unwrap_or_default();
            let ahora = e.zonas.iter().find(|zn| zn.dentro(&dim, x, z)).map(|zn| {
                let extra = if zn.raideable(&dtr) {
                    format!("  ·  ¡RAIDEABLE! (DTR {})", zn.dtr)
                } else {
                    let seg = if !zn.opciones.dano { "  ·  zona segura" } else if !zn.opciones.pvp { "  ·  sin PvP" } else { "" };
                    if dtr.activo && zn.dueno != SERVIDOR { format!("{seg}  ·  DTR {}/{}", zn.dtr, zn.dtr_max(&dtr)) } else { seg.to_string() }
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
                let c = if extra.contains("RAIDEABLE") { "red" } else { "green" };
                barra(host, p.uuid(), t(&format!("Entraste a «{nombre}» de {dueno}"), "aqua").append(t(&extra, c)));
            }
            Some(None) => barra(host, p.uuid(), t("Saliste de la zona protegida", "gray")),
            None => {}
        }
    }
}

/// 1.7.0: cada segundo, las zonas que ya pasaron el congelado recuperan DTR.
fn recuperar_dtr(host: &mut dyn ServerHost) {
    let Some(reloj) = economia::reloj() else { return };
    let avisos = probar(|e| {
        let Some(d) = e.ajustes.as_ref().map(|a| a.dtr) else { return Vec::new() };
        let mut avisos = Vec::new();
        let mut cambio = false;
        for z in e.zonas.iter_mut().filter(|z| z.dueno != SERVIDOR) {
            let max = z.dtr_max(&d);
            if z.dtr > max {
                z.dtr = max;
                cambio = true;
            }
            if !d.activo || z.dtr >= max || reloj < z.congelado || reloj < z.ultimo_regen + d.recuperar {
                continue;
            }
            z.dtr += 1;
            z.ultimo_regen = reloj;
            cambio = true;
            if z.dtr == 1 {
                avisos.push((z.dueno, format!("Tu zona «{}» vuelve a estar protegida (DTR 1/{max}).", z.nombre)));
            } else if z.dtr == max {
                avisos.push((z.dueno, format!("Tu zona «{}» recuperó todo su DTR ({max}/{max}).", z.nombre)));
            }
        }
        if cambio {
            e.sucio = true;
        }
        avisos
    })
    .unwrap_or_default();
    for (u, m) in avisos {
        decir(host, u, t(&m, "green"));
    }
}

/// 1.7.0: murió un jugador: sus zonas (como dueño, confiado o del clan) pierden DTR.
pub fn muerte(host: &mut dyn ServerHost, uuid: u128) {
    cargar(&*host);
    let Some(reloj) = economia::reloj() else { return };
    let nombre = host.player(uuid).and_then(|p| p.name(&*host)).unwrap_or_default();
    let ahora = crate::TICK.load(std::sync::atomic::Ordering::Relaxed);
    let cambios = con(|e| {
        let Some(d) = e.ajustes.as_ref().map(|a| a.dtr) else { return Vec::new() };
        if !d.activo || d.por_muerte == 0 {
            return Vec::new();
        }
        // 15 segundos (300 ticks) desde el último golpe de otro jugador = muerte por PvP.
        let pvp = e.golpe_jugador.remove(&uuid).is_some_and(|t| ahora.saturating_sub(t) <= 300);
        if d.solo_pvp && !pvp {
            return Vec::new();
        }
        let mut out = Vec::new();
        for z in e.zonas.iter_mut().filter(|z| z.es_miembro(uuid, &nombre)) {
            let antes = z.dtr;
            z.dtr = (z.dtr - d.por_muerte).max(d.minimo);
            z.congelado = reloj + d.congelado;
            // El primer punto vuelve justo al acabar el congelado.
            z.ultimo_regen = z.congelado.saturating_sub(d.recuperar);
            let max = z.dtr_max(&d);
            let miembros: Vec<String> = z.confiados.iter().cloned().collect();
            out.push((z.dueno, z.nombre.clone(), z.nombre_dueno.clone(), antes, z.dtr, max, miembros, d));
        }
        if !out.is_empty() {
            e.sucio = true;
        }
        out
    });
    for (dueno, zona, nombre_dueno, antes, ahora_dtr, max, miembros, d) in cambios {
        let msg = format!(
            "«{zona}» perdió DTR por la muerte de {nombre}: {ahora_dtr}/{max}. Empieza a recuperarse en {}.",
            duracion(d.congelado)
        );
        let color = if ahora_dtr <= 0 { "red" } else { "yellow" };
        let mut avisar = vec![dueno];
        for p in host.players().server_players() {
            let n = p.name(&*host).unwrap_or_default().to_lowercase();
            if miembros.contains(&n) || (crate::clanes::mismo_clan(dueno, p.uuid()) && p.uuid() != dueno) {
                avisar.push(p.uuid());
            }
        }
        avisar.dedup();
        for u in avisar {
            decir(host, u, t(&msg, color));
        }
        if antes > 0 && ahora_dtr <= 0 && d.anunciar {
            let mut pre = t("Zonas » ", "dark_red");
            pre.style.bold = Some(true);
            let linea = Text::literal("").append(pre).append(t(&format!("¡La zona «{zona}» de {nombre_dueno} está RAIDEABLE!"), "red"));
            for p in host.players().server_players() {
                let _ = p.tell(host, linea.clone());
            }
        }
    }
}

/// 1.7.0: ¿recibió este jugador un golpe de otro jugador hace menos de `ticks`?
pub fn en_combate(uuid: u128, ticks: u64) -> bool {
    let ahora = crate::TICK.load(std::sync::atomic::Ordering::Relaxed);
    probar(|e| e.golpe_jugador.get(&uuid).is_some_and(|t| ahora.saturating_sub(*t) <= ticks)).unwrap_or(false)
}

/// 1.7.0: para /sethome: ¿puede este jugador construir aquí? (no se ponen homes en zonas ajenas).
pub fn puede_construir(uuid: u128, nombre: &str, dim: &str, x: i32, z: i32) -> Result<(), String> {
    match prohibido(uuid, nombre, dim, x, z) {
        Some(d) => Err(d),
        None => Ok(()),
    }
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
        "zona marcar",
        "zona crear <nombre:word>",
        "zona borrar",
        "zona info",
        "zona lista",
        "zona confiar <jugador:player_name>",
        "zona quitar <jugador:player_name>",
        "zona cancelar",
        "zona opciones",
        "zona opcion <opcion:word> <valor:word>",
        "zona renombrar <nombre:word>",
        "zona servidor <nombre:word>",
        "zona todas",
        "zona dtr",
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

pub fn comando(host: &mut dyn ServerHost, src: &CommandSource, cmd: &CommandInvocation, es_admin: bool) -> bool {
    let raiz = cmd.literals.first().map(|s| s.trim_start_matches('/').to_lowercase()).unwrap_or_default();
    if raiz != "zona" && raiz != "claim" {
        return false;
    }
    cargar(&*host);
    let CommandSource::Player { player: p, .. } = src else { return true };
    let p = *p;
    let uuid = p.uuid();
    let nombre = p.name(&*host).unwrap_or_default();
    let dim = p.dimension(&*host).map(|d| d.to_string()).unwrap_or_default();
    let pos = p.entity().position(&*host).unwrap_or([0.0; 3]);
    let (x, z) = (pos[0].floor() as i32, pos[2].floor() as i32);
    let aqui = con(|e| e.zonas.iter().find(|zn| zn.dentro(&dim, x, z)).cloned());
    match cmd.literals.get(1).map(String::as_str) {
        None | Some("marcar") => {
            dar_herramienta(host, p);
            decir(
                host,
                uuid,
                t("Te di el Marcador de zona: clic izq = esquina 1, clic der = esquina 2. ", "gray")
                    .append(t("Luego /zona crear <nombre> (o /zona cancelar).", "yellow")),
            );
        }
        Some(accion @ ("crear" | "servidor")) => {
            // 1.6.0: /zona servidor <nombre>: zona del servidor (spawn…), gratis, solo admins.
            let del_servidor = accion == "servidor";
            if del_servidor && !es_admin {
                decir(host, uuid, t("Solo un Owner o Admin puede crear zonas del servidor.", "red"));
                return true;
            }
            if !con(|e| e.cargado) {
                decir(host, uuid, t("Las zonas aún no se han podido cargar; prueba en unos segundos.", "red"));
                return true;
            }
            let nombre_zona = arg(cmd, "nombre").unwrap_or_else(|| "Casa".into()).chars().take(24).collect::<String>();
            let (sel, aj) = con(|e| (e.seleccion.get(&uuid).cloned(), e.ajustes.as_ref().map(|a| (a.precio, a.min, a.max, a.max_zonas, a.defecto))));
            let Some((precio, min, max, max_zonas, defecto)) = aj else { return true };
            let (Some((d1, a)), Some((d2, b))) = sel.unwrap_or((None, None)) else {
                decir(host, uuid, t("Primero marca las dos esquinas con la herramienta.", "red"));
                return true;
            };
            if d1 != d2 || d1 != dim {
                decir(host, uuid, t("Las dos esquinas tienen que estar en tu dimensión actual.", "red"));
                return true;
            }
            let zona = Zona {
                id: 0,
                dueno: if del_servidor { SERVIDOR } else { uuid },
                nombre_dueno: if del_servidor { "Servidor".into() } else { nombre.clone() },
                dim: d1,
                x1: a[0].min(b[0]),
                z1: a[1].min(b[1]),
                x2: a[0].max(b[0]),
                z2: a[1].max(b[1]),
                nombre: nombre_zona.clone(),
                costo: 0,
                confiados: BTreeSet::new(),
                opciones: defecto,
                dtr: 0,
                congelado: 0,
                ultimo_regen: 0,
            };
            let (ancho, largo) = (zona.x2 - zona.x1 + 1, zona.z2 - zona.z1 + 1);
            if !del_servidor && (ancho < min || largo < min || ancho > max || largo > max) {
                decir(host, uuid, t(&format!("Cada lado debe medir de {min} a {max} bloques (es {ancho}×{largo})."), "red"));
                return true;
            }
            let (suyas, choca) = con(|e| (e.zonas.iter().filter(|z| z.dueno == uuid).count(), e.zonas.iter().find(|o| o.choca(&zona)).map(|o| o.nombre_dueno.clone())));
            if suyas >= max_zonas && !es_admin {
                decir(host, uuid, t(&format!("Ya tienes {suyas} zonas (máximo {max_zonas})."), "red"));
                return true;
            }
            if let Some(d) = choca {
                decir(host, uuid, t(&format!("Esa área se cruza con una zona de {d}."), "red"));
                return true;
            }
            let costo = if del_servidor { 0 } else { zona.area() * precio };
            if costo > 0 && !economia::cobrar_publico(&*host, uuid, &nombre, costo) {
                decir(host, uuid, t(&format!("No te alcanza: la zona cuesta {}.", economia::fmt(costo)), "red"));
                return true;
            }
            con(|e| {
                let mut zona = zona;
                zona.dtr = zona.dtr_max(&e.ajustes.as_ref().map(|a| a.dtr).unwrap_or_default());
                zona.id = e.siguiente;
                zona.costo = costo;
                e.siguiente += 1;
                e.zonas.push(zona);
                e.seleccion.remove(&uuid);
            });
            guardar(&*host);
            quitar_herramienta(host, p);
            decir(
                host,
                uuid,
                t(&format!("Zona «{nombre_zona}» creada ({ancho}×{largo}) por "), "green").append(t(&economia::fmt(costo), "gold")),
            );
        }
        Some("borrar") => {
            let Some(zn) = aqui else {
                decir(host, uuid, t("No estás dentro de ninguna zona.", "red"));
                return true;
            };
            if zn.dueno != uuid && !es_admin {
                decir(host, uuid, t("Esa zona no es tuya.", "red"));
                return true;
            }
            let dev = con(|e| e.ajustes.as_ref().map(|a| a.devolucion).unwrap_or(50));
            let vuelve = zn.costo * dev / 100;
            con(|e| e.zonas.retain(|z| z.id != zn.id));
            guardar(&*host);
            if zn.dueno != SERVIDOR && vuelve > 0 {
                economia::dar_publico(&*host, zn.dueno, vuelve);
            }
            decir(
                host,
                uuid,
                t(&format!("Zona «{}» borrada. Se devolvieron ", zn.nombre), "yellow").append(t(&economia::fmt(vuelve), "gold")),
            );
        }
        Some("info") => match aqui {
            Some(zn) => {
                let conf: Vec<&str> = zn.confiados.iter().map(String::as_str).collect();
                decir(
                    host,
                    uuid,
                    t(
                        &format!(
                            "«{}» de {} · ({}, {}) a ({}, {}) · {}×{} · confiados: {} · /zona opciones · /zona dtr",
                            zn.nombre,
                            zn.nombre_dueno,
                            zn.x1,
                            zn.z1,
                            zn.x2,
                            zn.z2,
                            zn.x2 - zn.x1 + 1,
                            zn.z2 - zn.z1 + 1,
                            if conf.is_empty() { "nadie".to_string() } else { conf.join(", ") }
                        ),
                        "aqua",
                    ),
                );
            }
            None => decir(host, uuid, t("Aquí no hay zona: es terreno libre.", "gray")),
        },
        Some("lista") => {
            let mias: Vec<Zona> = con(|e| e.zonas.iter().filter(|z| z.dueno == uuid).cloned().collect());
            if mias.is_empty() {
                decir(host, uuid, t("No tienes zonas.", "gray"));
            }
            for zn in mias {
                decir(
                    host,
                    uuid,
                    t(&format!("«{}» · {} · centro ({}, {}) · {}×{}", zn.nombre, zn.dim.trim_start_matches("minecraft:"), (zn.x1 + zn.x2) / 2, (zn.z1 + zn.z2) / 2, zn.x2 - zn.x1 + 1, zn.z2 - zn.z1 + 1), "aqua"),
                );
            }
        }
        Some(accion @ ("confiar" | "quitar")) => {
            let Some(zn) = aqui else {
                decir(host, uuid, t("Párate dentro de tu zona para hacerlo.", "red"));
                return true;
            };
            if zn.dueno != uuid && !es_admin {
                decir(host, uuid, t("Esa zona no es tuya.", "red"));
                return true;
            }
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
            });
            guardar(&*host);
            let txt = if confiar { format!("{j} ya puede construir en «{}».", zn.nombre) } else { format!("{j} ya no puede construir en «{}».", zn.nombre) };
            decir(host, uuid, t(&txt, "green"));
        }
        Some("opciones") => {
            let Some(zn) = aqui else {
                decir(host, uuid, t("Párate dentro de una zona para ver sus opciones.", "red"));
                return true;
            };
            let mut l = t(&format!("Opciones de «{}»:", zn.nombre), "aqua");
            for (k, desc) in NOMBRES_OPCIONES {
                let v = zn.opciones.get(k).unwrap_or(false);
                l = l
                    .append(Text::literal("\n"))
                    .append(t(if v { " ✔ " } else { " ✘ " }, if v { "green" } else { "red" }))
                    .append(t(&format!("{desc} "), "white"))
                    .append(t(&format!("({k})"), "dark_gray"));
            }
            l = l.append(Text::literal("\n")).append(t("Cambia con /zona opcion <nombre> <si|no>", "yellow"));
            decir(host, uuid, l);
        }
        Some("opcion") => {
            let Some(zn) = aqui else {
                decir(host, uuid, t("Párate dentro de tu zona para cambiarla.", "red"));
                return true;
            };
            if (zn.dueno != uuid || zn.dueno == SERVIDOR) && !es_admin {
                decir(host, uuid, t("Esa zona no es tuya.", "red"));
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
                e.zonas.iter_mut().find(|z| z.id == zn.id).map(|z| z.opciones.set(&k, v)).unwrap_or(false)
            });
            if !ok {
                let lista: Vec<&str> = NOMBRES_OPCIONES.iter().map(|(k, _)| *k).collect();
                decir(host, uuid, t(&format!("Opción desconocida. Usa: {}", lista.join(", ")), "red"));
                return true;
            }
            guardar(&*host);
            let desc = NOMBRES_OPCIONES.iter().find(|(x, _)| *x == k || (k == "daño" && *x == "dano") || (k == "mobs" && *x == "monstruos")).map(|x| x.1).unwrap_or("");
            decir(host, uuid, t(&format!("«{}»: {desc} → {}", zn.nombre, if v { "sí" } else { "no" }), "green"));
        }
        Some("renombrar") => {
            let Some(zn) = aqui else {
                decir(host, uuid, t("Párate dentro de tu zona para renombrarla.", "red"));
                return true;
            };
            if (zn.dueno != uuid || zn.dueno == SERVIDOR) && !es_admin {
                decir(host, uuid, t("Esa zona no es tuya.", "red"));
                return true;
            }
            let nuevo = arg(cmd, "nombre").unwrap_or_default().chars().take(24).collect::<String>();
            if nuevo.is_empty() {
                return true;
            }
            con(|e| {
                if let Some(z) = e.zonas.iter_mut().find(|z| z.id == zn.id) {
                    z.nombre = nuevo.clone();
                }
            });
            guardar(&*host);
            decir(host, uuid, t(&format!("La zona ahora se llama «{nuevo}»."), "green"));
        }
        Some("todas") => {
            if !es_admin {
                decir(host, uuid, t("Solo Owner y Admin.", "red"));
                return true;
            }
            let todas: Vec<Zona> = con(|e| e.zonas.clone());
            decir(host, uuid, t(&format!("{} zonas en el servidor:", todas.len()), "aqua"));
            for zn in todas.iter().take(30) {
                decir(
                    host,
                    uuid,
                    t(&format!("#{} «{}» de {} · {} · centro ({}, {})", zn.id, zn.nombre, zn.nombre_dueno, zn.dim.trim_start_matches("minecraft:"), (zn.x1 + zn.x2) / 2, (zn.z1 + zn.z2) / 2), "gray"),
                );
            }
        }
        Some("dtr") => {
            let (d, reloj) = (con(|e| e.ajustes.as_ref().map(|a| a.dtr).unwrap_or_default()), economia::reloj().unwrap_or(0));
            if !d.activo {
                decir(host, uuid, t("El DTR está desactivado en este servidor: las zonas nunca se pueden raidear.", "gray"));
                return true;
            }
            if let Some(v) = arg(cmd, "valor") {
                if !es_admin {
                    decir(host, uuid, t("Solo Owner y Admin pueden cambiar el DTR.", "red"));
                    return true;
                }
                let Some(zn) = aqui.as_ref().filter(|z| z.dueno != SERVIDOR) else {
                    decir(host, uuid, t("Párate dentro de una zona de jugador.", "red"));
                    return true;
                };
                let max = zn.dtr_max(&d);
                let nuevo = if v == "max" { max } else { v.parse::<i32>().unwrap_or(max) }.clamp(d.minimo, max);
                con(|e| {
                    if let Some(z) = e.zonas.iter_mut().find(|z| z.id == zn.id) {
                        z.dtr = nuevo;
                        z.congelado = 0;
                    }
                });
                guardar(&*host);
                decir(host, uuid, t(&format!("DTR de «{}»: {nuevo}/{max}.", zn.nombre), "green"));
                return true;
            }
            let lista: Vec<Zona> = match &aqui {
                Some(z) if z.dueno != SERVIDOR => vec![z.clone()],
                _ => con(|e| e.zonas.iter().filter(|z| z.es_miembro(uuid, &nombre)).cloned().collect()),
            };
            if lista.is_empty() {
                decir(host, uuid, t("No estás en una zona de jugador ni tienes zonas.", "gray"));
            }
            for zn in lista {
                let max = zn.dtr_max(&d);
                let estado = if zn.raideable(&d) { "RAIDEABLE" } else if zn.dtr >= max { "lleno" } else { "recuperando" };
                let mut l = t(&format!("«{}» de {} · DTR {}/{} · {estado}", zn.nombre, zn.nombre_dueno, zn.dtr, max), if zn.raideable(&d) { "red" } else { "aqua" });
                if zn.dtr < max {
                    let falta = if reloj < zn.congelado { zn.congelado - reloj } else { (zn.ultimo_regen + d.recuperar).saturating_sub(reloj) };
                    let txt = if reloj < zn.congelado { format!(" · congelado {}", duracion(falta)) } else { format!(" · +1 en {}", duracion(falta)) };
                    l = l.append(t(&txt, "gray"));
                }
                decir(host, uuid, l);
            }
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
