//! 1.4.0: economía, tienda (/tienda) y subasta (/ah).
//!
//! - Dinero en centavos (i64), se muestra como $1,234.50.
//! - Se gana vendiendo a la tienda, matando mobs hostiles y vendiendo en la subasta.
//! - Se gasta comprando en la tienda y en la subasta (la subasta cobra un impuesto).
//! - Todo se guarda en horizon-mod-data/infoservidor/economia/.
//!
//! Regla de bloqueo: nunca se llama al juego con el estado bloqueado (abrir un menú
//! puede disparar `menu_closed` en el mismo instante).

use std::collections::BTreeMap;
use std::sync::Mutex;

use mod_api::*;

const SALDOS: &str = "economia/saldos.txt";
const SUBASTA: &str = "economia/subasta.txt";
const TIENDA: &str = "economia/tienda.txt";
const AJUSTES: &str = "economia/ajustes.txt";
const BUZON: &str = "economia/buzon.txt";
const RELOJ: &str = "economia/reloj.txt";
/// 1.6.0: avisos para jugadores desconectados (ventas, vencimientos): ya no se pierden al reiniciar.
const AVISOS: &str = "economia/avisos.txt";

const AJUSTES_INICIAL: &str = "\
# Economía de Info del Servidor
# Dinero con el que empieza cada jugador nuevo:
dinero_inicial=100
# Impuesto de la subasta en % (se descuenta al vendedor; saca dinero de la economía):
impuesto_subasta=5
# Máximo de objetos que cada jugador puede tener a la venta en /ah:
max_subastas=8
# Precio mínimo y máximo de una subasta:
subasta_min=1
subasta_max=1000000
# Horas (con el servidor encendido) que dura una subasta antes de volver al buzón:
subasta_horas=48
# Pagar por matar mobs hostiles (precios en tienda.txt, sección [Recompensas]):
recompensas_mobs=true
# 1.6.0: avisar en el chat a todos cuando alguien pone algo en /ah (false = solo al vendedor):
anunciar_subastas=false
";

/// Precios por unidad: compra,venta (0 = no se compra o no se vende).
/// Vender da ~25% de lo que cuesta comprar, así nadie gana dinero comprando y vendiendo.
const TIENDA_INICIAL: &str = "\
# Tienda del servidor (1.5.0). Precios por UNIDAD:  item=compra,venta   (0 = no disponible)
# Una categoría:  [Nombre|item_del_icono]   (máximo 45 artículos por categoría)
# Regla de equilibrio: vender paga ~20-30% de la compra, así la tienda no sirve para
# hacer dinero infinito; lo raro (diamante, netherite) paga un poco más (~30%).

[Bloques|minecraft:grass_block]
minecraft:cobblestone=0.5,0.1
minecraft:stone=1,0.2
minecraft:deepslate=1,0.2
minecraft:cobbled_deepslate=0.5,0.1
minecraft:andesite=1,0.2
minecraft:diorite=1,0.2
minecraft:granite=1,0.2
minecraft:dirt=0.5,0.05
minecraft:grass_block=3,0
minecraft:sand=1,0.2
minecraft:red_sand=1.5,0.3
minecraft:gravel=1,0.2
minecraft:clay_ball=2,0.4
minecraft:glass=2,0.4
minecraft:stone_bricks=2,0.4
minecraft:bricks=3,0.6
minecraft:smooth_stone=2,0.4
minecraft:sandstone=2,0.4
minecraft:terracotta=3,0.6
minecraft:white_concrete=3,0
minecraft:white_wool=4,1
minecraft:quartz_block=12,3
minecraft:ice=4,1
minecraft:packed_ice=12,3
minecraft:snow_block=2,0.4
minecraft:mud=1,0.2
minecraft:moss_block=4,1
minecraft:obsidian=40,10

[Madera|minecraft:oak_log]
minecraft:oak_log=4,1
minecraft:spruce_log=4,1
minecraft:birch_log=4,1
minecraft:jungle_log=4,1
minecraft:acacia_log=4,1
minecraft:dark_oak_log=4,1
minecraft:mangrove_log=4,1
minecraft:cherry_log=5,1.2
minecraft:bamboo_block=4,1
minecraft:oak_planks=1,0.25
minecraft:spruce_planks=1,0.25
minecraft:stick=0.5,0.1

[Minerales|minecraft:diamond]
minecraft:coal=5,1.5
minecraft:charcoal=4,1
minecraft:copper_ingot=6,1.5
minecraft:raw_copper=4,1
minecraft:iron_ingot=20,6
minecraft:raw_iron=15,4
minecraft:gold_ingot=40,12
minecraft:raw_gold=30,8
minecraft:redstone=4,1
minecraft:lapis_lazuli=6,1.5
minecraft:quartz=8,2
minecraft:amethyst_shard=10,2.5
minecraft:emerald=100,30
minecraft:diamond=250,75
minecraft:ancient_debris=1000,300
minecraft:netherite_scrap=1000,300
minecraft:netherite_ingot=4500,1350

[Granja|minecraft:wheat]
minecraft:wheat_seeds=1,0.1
minecraft:wheat=2,0.5
minecraft:carrot=2,0.5
minecraft:potato=2,0.5
minecraft:beetroot=2,0.5
minecraft:beetroot_seeds=1,0.1
minecraft:sugar_cane=2,0.5
minecraft:pumpkin=4,1
minecraft:melon_slice=1,0.2
minecraft:melon_seeds=2,0.2
minecraft:pumpkin_seeds=2,0.2
minecraft:cactus=2,0.4
minecraft:bamboo=1,0.2
minecraft:cocoa_beans=3,0.6
minecraft:sweet_berries=2,0.4
minecraft:kelp=1,0.2
minecraft:egg=2,0.4
minecraft:milk_bucket=40,0
minecraft:oak_sapling=5,1
minecraft:spruce_sapling=5,1
minecraft:birch_sapling=5,1
minecraft:jungle_sapling=6,1.2
minecraft:cherry_sapling=8,1.5
minecraft:bone_meal=2,0.3
minecraft:hay_block=18,4.5

[Comida|minecraft:cooked_beef]
minecraft:apple=4,1
minecraft:bread=5,1
minecraft:cookie=2,0.4
minecraft:pumpkin_pie=10,2.5
minecraft:cake=40,8
minecraft:cooked_beef=8,2
minecraft:cooked_porkchop=8,2
minecraft:cooked_chicken=6,1.5
minecraft:cooked_mutton=6,1.5
minecraft:cooked_cod=5,1.2
minecraft:cooked_salmon=6,1.5
minecraft:baked_potato=4,1
minecraft:mushroom_stew=8,1.5
minecraft:honey_bottle=12,3
minecraft:golden_carrot=25,6
minecraft:golden_apple=300,60
minecraft:enchanted_golden_apple=0,500

[Mobs|minecraft:bone]
minecraft:rotten_flesh=2,0.2
minecraft:bone=3,0.6
minecraft:string=4,1
minecraft:gunpowder=8,2
minecraft:spider_eye=4,0.8
minecraft:slime_ball=15,4
minecraft:ender_pearl=50,12
minecraft:blaze_rod=60,15
minecraft:ghast_tear=120,30
minecraft:magma_cream=30,7
minecraft:phantom_membrane=40,10
minecraft:leather=6,1.5
minecraft:feather=2,0.4
minecraft:ink_sac=4,1
minecraft:glow_ink_sac=10,2.5
minecraft:rabbit_hide=4,1
minecraft:prismarine_shard=8,2
minecraft:prismarine_crystals=10,2.5
minecraft:nautilus_shell=150,35
minecraft:shulker_shell=500,120
minecraft:wither_skeleton_skull=0,400

[Nether|minecraft:netherrack]
minecraft:netherrack=0.5,0.05
minecraft:soul_sand=2,0.4
minecraft:soul_soil=2,0.4
minecraft:basalt=1,0.2
minecraft:blackstone=1,0.2
minecraft:nether_bricks=3,0.6
minecraft:glowstone_dust=6,1.5
minecraft:glowstone=24,5
minecraft:magma_block=8,2
minecraft:nether_wart=6,1.5
minecraft:crimson_stem=5,1
minecraft:warped_stem=5,1
minecraft:shroomlight=15,3.5
minecraft:crying_obsidian=60,15

[End|minecraft:end_stone]
minecraft:end_stone=3,0.6
minecraft:end_stone_bricks=4,0.8
minecraft:purpur_block=6,1.5
minecraft:chorus_fruit=6,1.5
minecraft:popped_chorus_fruit=8,2
minecraft:end_rod=20,4
minecraft:dragon_breath=200,50
minecraft:elytra=0,2500

[Redstone|minecraft:redstone]
minecraft:redstone=4,1
minecraft:redstone_torch=5,1
minecraft:repeater=15,3
minecraft:comparator=40,8
minecraft:piston=30,6
minecraft:sticky_piston=50,10
minecraft:observer=30,6
minecraft:hopper=120,25
minecraft:dropper=20,4
minecraft:dispenser=25,5
minecraft:lever=2,0.4
minecraft:stone_button=1,0.2
minecraft:tripwire_hook=10,2
minecraft:daylight_detector=40,8
minecraft:rail=6,1.2
minecraft:powered_rail=50,10
minecraft:minecart=100,20
minecraft:slime_block=140,30
minecraft:tnt=50,10

[Decoración|minecraft:lantern]
minecraft:torch=1,0.1
minecraft:lantern=20,4
minecraft:soul_lantern=20,4
minecraft:sea_lantern=40,8
minecraft:bookshelf=30,6
minecraft:flower_pot=4,0.8
minecraft:painting=8,1.5
minecraft:item_frame=10,2
minecraft:glow_item_frame=20,4
minecraft:white_bed=20,4
minecraft:white_carpet=3,0.6
minecraft:chest=8,1.5
minecraft:barrel=8,1.5
minecraft:crafting_table=4,0.8
minecraft:furnace=8,1.5
minecraft:white_dye=2,0.4
minecraft:red_dye=2,0.4
minecraft:blue_dye=3,0.6
minecraft:candle=6,1.2
minecraft:poppy=2,0.4
minecraft:dandelion=2,0.4

[Útiles|minecraft:torch]
minecraft:bucket=30,0
minecraft:water_bucket=35,0
minecraft:lava_bucket=60,0
minecraft:arrow=1,0.2
minecraft:spectral_arrow=4,0.8
minecraft:firework_rocket=8,1.5
minecraft:experience_bottle=30,0
minecraft:book=12,2.5
minecraft:paper=1,0.2
minecraft:name_tag=150,0
minecraft:saddle=200,0
minecraft:lead=40,8
minecraft:shears=30,0
minecraft:flint_and_steel=25,0
minecraft:compass=80,0
minecraft:clock=160,0
minecraft:map=30,0
minecraft:totem_of_undying=0,500

# Dinero por matar un mob con tu golpe (no se compran; solo cuentan aquí):
[Recompensas|minecraft:zombie_head]
minecraft:zombie=2
minecraft:husk=2
minecraft:drowned=2
minecraft:skeleton=2
minecraft:stray=2
minecraft:spider=2
minecraft:cave_spider=2
minecraft:creeper=3
minecraft:slime=1
minecraft:enderman=5
minecraft:witch=5
minecraft:pillager=4
minecraft:vindicator=6
minecraft:blaze=6
minecraft:ghast=8
minecraft:wither_skeleton=8
minecraft:guardian=6
minecraft:phantom=3
minecraft:evoker=25
minecraft:ravager=30
minecraft:elder_guardian=150
minecraft:wither=1500
minecraft:ender_dragon=3000
";

// ---------------------------------------------------------------- dinero

/// "$1,234.50" (o "$1,234" si no tiene centavos).
pub fn fmt(c: i64) -> String {
    let neg = c < 0;
    let c = c.abs();
    let (e, d) = (c / 100, c % 100);
    let s = e.to_string();
    let mut con = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            con.push(',');
        }
        con.push(ch);
    }
    let signo = if neg { "-" } else { "" };
    if d == 0 { format!("{signo}${con}") } else { format!("{signo}${con}.{d:02}") }
}

/// "12.5" → 1250 centavos.
fn centavos(s: &str) -> Option<i64> {
    let v: f64 = s.trim().replace(',', ".").parse().ok()?;
    if !v.is_finite() || v < 0.0 || v > 1e12 {
        return None;
    }
    Some((v * 100.0).round() as i64)
}

/// "$1.2k" corto para el scoreboard.
pub fn corto(c: i64) -> String {
    let e = c as f64 / 100.0;
    if e >= 1_000_000.0 {
        format!("${:.1}M", e / 1_000_000.0)
    } else if e >= 10_000.0 {
        format!("${:.1}k", e / 1000.0)
    } else if c % 100 == 0 {
        format!("${}", c / 100)
    } else {
        format!("${e:.2}")
    }
}

// ---------------------------------------------------------------- datos

struct Ajustes {
    inicial: i64,
    impuesto: i64,
    max_subastas: usize,
    sub_min: i64,
    sub_max: i64,
    horas: u64,
    recompensas: bool,
}

#[derive(Clone)]
struct Articulo {
    id: String,
    compra: i64,
    venta: i64,
}

#[derive(Clone)]
struct Categoria {
    nombre: String,
    icono: String,
    articulos: Vec<Articulo>,
}

#[derive(Clone)]
struct Subasta {
    id: u64,
    vendedor: u128,
    nombre: String,
    precio: i64,
    /// Segundos del reloj del servidor cuando se puso.
    creado: u64,
    snbt: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Vista {
    Inicio,
    Categoria(usize),
    Subasta(usize),
    Confirmar(u64),
}

#[derive(Default)]
struct Eco {
    cargado: bool,
    saldos: BTreeMap<u128, (String, i64)>,
    subastas: Vec<Subasta>,
    siguiente: u64,
    saldos_sucios: bool,
    /// 1.6.0: subastas, buzones o avisos por guardar (si una escritura falló, se reintenta).
    subastas_sucias: bool,
    /// Lo que cada jugador tiene abierto: (ventana, vista).
    menus: BTreeMap<u128, (i32, Vista)>,
    /// Ventas en la subasta de jugadores que no estaban conectados: se avisan al entrar.
    avisos: BTreeMap<u128, Vec<String>>,
    /// Segundos con el servidor encendido (para que las subastas venzan).
    reloj: u64,
    /// Objetos vencidos o devueltos, por jugador (SNBT).
    buzones: BTreeMap<u128, Vec<String>>,
    /// Opciones de la subasta de cada jugador: orden (0 nuevo, 1 barato, 2 caro), solo las mías, búsqueda.
    opciones: BTreeMap<u128, (u8, bool, String)>,
}

static ECO: Mutex<Option<Eco>> = Mutex::new(None);

fn con<R>(f: impl FnOnce(&mut Eco) -> R) -> R {
    let mut g = ECO.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Eco::default))
}

fn leer(host: &dyn ServerHost, p: &str, inicial: &str) -> String {
    crate::leer_archivo(host, p, inicial)
}

fn escribir(host: &dyn ServerHost, p: &str, texto: &str) -> bool {
    crate::escribir_datos(host, p, texto)
}

fn lineas(t: &str) -> impl Iterator<Item = &str> {
    t.lines().map(|l| l.trim_start_matches('\u{feff}').trim()).filter(|l| !l.is_empty() && !l.starts_with('#'))
}

fn ajustes(host: &dyn ServerHost) -> Ajustes {
    let mut a = Ajustes { inicial: 10000, impuesto: 5, max_subastas: 8, sub_min: 100, sub_max: 100_000_000, horas: 48, recompensas: true };
    for l in lineas(&leer(host, AJUSTES, AJUSTES_INICIAL)) {
        let Some((k, v)) = l.split_once('=') else { continue };
        match k.trim() {
            "dinero_inicial" => a.inicial = centavos(v).unwrap_or(a.inicial),
            "impuesto_subasta" => a.impuesto = v.trim().parse::<i64>().unwrap_or(5).clamp(0, 90),
            "max_subastas" => a.max_subastas = v.trim().parse().unwrap_or(8),
            "subasta_min" => a.sub_min = centavos(v).unwrap_or(a.sub_min).max(1),
            "subasta_max" => a.sub_max = centavos(v).unwrap_or(a.sub_max),
            "subasta_horas" => a.horas = v.trim().parse::<u64>().unwrap_or(48).max(1),
            "recompensas_mobs" => a.recompensas = v.trim() != "false",
            _ => {}
        }
    }
    a
}

fn anunciar(host: &dyn ServerHost) -> bool {
    lineas(&leer(host, AJUSTES, AJUSTES_INICIAL)).any(|l| l.replace(' ', "") == "anunciar_subastas=true")
}

/// Las categorías de la tienda y, aparte, las recompensas por mob.
fn tienda(host: &dyn ServerHost) -> (Vec<Categoria>, BTreeMap<String, i64>) {
    let mut cats: Vec<Categoria> = Vec::new();
    let mut premios = BTreeMap::new();
    let mut en_premios = false;
    for l in lineas(&leer(host, TIENDA, TIENDA_INICIAL)) {
        if let Some(c) = l.strip_prefix('[').and_then(|c| c.strip_suffix(']')) {
            let (n, i) = c.split_once('|').unwrap_or((c, "minecraft:chest"));
            en_premios = n.trim().eq_ignore_ascii_case("recompensas");
            if !en_premios {
                cats.push(Categoria { nombre: n.trim().into(), icono: i.trim().into(), articulos: Vec::new() });
            }
            continue;
        }
        let Some((id, p)) = l.split_once('=') else { continue };
        let id = id.trim().to_string();
        if en_premios {
            if let Some(c) = centavos(p) {
                premios.insert(id, c);
            }
            continue;
        }
        let (c, v) = p.split_once(',').unwrap_or((p, "0"));
        if let (Some(c), Some(v), Some(cat)) = (centavos(c), centavos(v), cats.last_mut()) {
            if cat.articulos.len() < 45 {
                // Nunca se vende más caro de lo que se compra (si no, dinero infinito).
                let v = if c > 0 { v.min(c) } else { v };
                cat.articulos.push(Articulo { id, compra: c, venta: v });
            }
        }
    }
    cats.retain(|c| !c.articulos.is_empty());
    (cats, premios)
}

fn cargar(host: &dyn ServerHost) {
    if con(|e| e.cargado) {
        return;
    }
    // 1.6.0: si algún archivo no se pudo leer, no se carga nada (se reintenta luego) y
    // nunca se guarda encima.
    let (Some(s), Some(a), Some(bz), Some(rl), Some(av)) = (
        crate::leer_datos(host, SALDOS),
        crate::leer_datos(host, SUBASTA),
        crate::leer_datos(host, BUZON),
        crate::leer_datos(host, RELOJ),
        crate::leer_datos(host, AVISOS),
    ) else {
        return;
    };
    con(|e| {
        if e.cargado {
            return;
        }
        e.cargado = true;
        e.reloj = rl.trim().parse().unwrap_or(0);
        for l in lineas(&av) {
            if let Some((u, msg)) = l.split_once('\t') {
                if let Ok(u) = u128::from_str_radix(u, 16) {
                    e.avisos.entry(u).or_default().push(msg.to_string());
                }
            }
        }
        for l in lineas(&bz) {
            if let Some((u, snbt)) = l.split_once('\t') {
                if let Ok(u) = u128::from_str_radix(u, 16) {
                    e.buzones.entry(u).or_default().push(snbt.to_string());
                }
            }
        }
        for l in lineas(&s) {
            let p: Vec<&str> = l.split('\t').collect();
            if p.len() == 3 {
                if let (Ok(u), Ok(c)) = (u128::from_str_radix(p[0], 16), p[2].parse::<i64>()) {
                    // Lo que se ganó antes de cargar (no debería pasar) se suma, no se pierde.
                    let antes = e.saldos.get(&u).map(|x| x.1).unwrap_or(0);
                    e.saldos.insert(u, (p[1].to_string(), c.saturating_add(antes)));
                }
            }
        }
        for l in lineas(&a) {
            // 1.5.0: id, vendedor, nombre, precio, creado, item (la 1.4.0 no tenía "creado").
            let p: Vec<&str> = l.splitn(6, '\t').collect();
            let (creado, snbt) = match p.len() {
                6 => (p[4].parse::<u64>().unwrap_or(e.reloj), p[5]),
                5 => (e.reloj, p[4]),
                _ => continue,
            };
            if let (Ok(id), Ok(v), Ok(pr)) = (p[0].parse::<u64>(), u128::from_str_radix(p[1], 16), p[3].parse::<i64>()) {
                e.siguiente = e.siguiente.max(id + 1);
                e.subastas.push(Subasta { id, vendedor: v, nombre: p[2].into(), precio: pr, creado, snbt: snbt.into() });
            }
        }
    });
}

fn guardar_saldos(host: &dyn ServerHost) {
    let Some(texto) = con(|e| {
        // 1.6.0: sin cargar, guardar borraría los saldos del archivo.
        if !e.cargado {
            return None;
        }
        e.saldos_sucios = false;
        let mut t = String::from("# uuid\tnombre\tcentavos (no editar con el servidor encendido)\n");
        for (u, (n, c)) in &e.saldos {
            t.push_str(&format!("{u:032x}\t{}\t{c}\n", n.replace(['\t', '\n'], " ")));
        }
        Some(t)
    }) else {
        return;
    };
    if !escribir(host, SALDOS, &texto) {
        con(|e| e.saldos_sucios = true);
    }
}

fn guardar_subastas(host: &dyn ServerHost) {
    let Some(texto) = con(|e| {
        if !e.cargado {
            return None;
        }
        e.subastas_sucias = false;
        let mut t = String::from("# id\tvendedor\tnombre\tcentavos\tcreado\titem (no editar con el servidor encendido)\n");
        for s in &e.subastas {
            t.push_str(&format!(
                "{}\t{:032x}\t{}\t{}\t{}\t{}\n",
                s.id,
                s.vendedor,
                s.nombre,
                s.precio,
                s.creado,
                s.snbt.replace('\n', " ")
            ));
        }
        let mut b = String::from("# uuid\titem: objetos para recoger con /ah reclamar\n");
        for (u, v) in &e.buzones {
            for snbt in v {
                b.push_str(&format!("{u:032x}\t{}\n", snbt.replace('\n', " ")));
            }
        }
        let mut av = String::from("# uuid\taviso para cuando vuelva a entrar\n");
        for (u, v) in &e.avisos {
            for m in v {
                av.push_str(&format!("{u:032x}\t{}\n", m.replace(['\t', '\n'], " ")));
            }
        }
        Some((t, b, e.reloj.to_string(), av))
    }) else {
        return;
    };
    let ok = escribir(host, SUBASTA, &texto.0) & escribir(host, BUZON, &texto.1) & escribir(host, RELOJ, &texto.2) & escribir(host, AVISOS, &texto.3);
    if !ok {
        con(|e| e.subastas_sucias = true);
    }
}

/// 1.6.0: guarda todo lo de la economía (al apagar el servidor o guardar el mundo).
pub fn guardar_todo(host: &dyn ServerHost) {
    if !con(|e| e.cargado) {
        return;
    }
    guardar_saldos(host);
    guardar_subastas(host);
}

/// El saldo de un jugador (lo crea con el dinero inicial si es nuevo).
fn asegurar(host: &dyn ServerHost, uuid: u128, nombre: &str) -> i64 {
    cargar(host);
    let inicial = ajustes(host).inicial;
    con(|e| {
        // 1.6.0: sin los saldos cargados no se crea nada (si no, al cargar se sumaría el
        // dinero inicial a quien ya tenía cuenta).
        if !e.cargado {
            return e.saldos.get(&uuid).map(|x| x.1).unwrap_or(0);
        }
        let nuevo = !e.saldos.contains_key(&uuid);
        let ent = e.saldos.entry(uuid).or_insert_with(|| (nombre.to_string(), inicial));
        if !nombre.is_empty() && ent.0 != nombre {
            ent.0 = nombre.to_string();
            e.saldos_sucios = true;
        }
        if nuevo {
            e.saldos_sucios = true;
        }
        ent.1
    })
}

/// Crea la cuenta de quien no la tenga (por si el plugin se cargó con gente dentro).
pub fn cuenta(host: &dyn ServerHost, uuid: u128, nombre: &str) {
    if saldo_rapido(uuid).is_none() {
        asegurar(host, uuid, nombre);
    }
}

/// Para las zonas: cobra si alcanza.
pub fn cobrar_publico(host: &dyn ServerHost, uuid: u128, nombre: &str, c: i64) -> bool {
    asegurar(host, uuid, nombre);
    if !con(|e| e.cargado) {
        return false;
    }
    let ok = cobrar(uuid, c).is_some();
    if ok {
        guardar_saldos(host);
    }
    ok
}

/// Para las zonas: devuelve dinero.
pub fn dar_publico(host: &dyn ServerHost, uuid: u128, c: i64) {
    cargar(host);
    sumar(uuid, c);
    guardar_saldos(host);
}

/// Saldo para el scoreboard (sin tocar archivos si el estado está ocupado).
pub fn saldo_rapido(uuid: u128) -> Option<i64> {
    let g = ECO.try_lock().ok()?;
    g.as_ref()?.saldos.get(&uuid).map(|x| x.1)
}

fn sumar(uuid: u128, c: i64) -> i64 {
    con(|e| {
        let ent = e.saldos.entry(uuid).or_insert_with(|| (String::new(), 0));
        ent.1 = ent.1.saturating_add(c);
        e.saldos_sucios = true;
        ent.1
    })
}

/// Quita `c` si alcanza; devuelve el saldo nuevo o None.
fn cobrar(uuid: u128, c: i64) -> Option<i64> {
    con(|e| {
        let ent = e.saldos.get_mut(&uuid)?;
        if ent.1 < c {
            return None;
        }
        ent.1 -= c;
        e.saldos_sucios = true;
        Some(ent.1)
    })
}

fn por_nombre(host: &dyn ServerHost, nombre: &str) -> Option<(u128, String)> {
    for p in host.players().server_players() {
        let n = p.name(host).unwrap_or_default();
        if n.eq_ignore_ascii_case(nombre) {
            return Some((p.uuid(), n));
        }
    }
    con(|e| e.saldos.iter().find(|(_, (n, _))| n.eq_ignore_ascii_case(nombre)).map(|(u, (n, _))| (*u, n.clone())))
}

// ---------------------------------------------------------------- texto

fn t(s: &str, c: &str) -> Text {
    let mut x = Text::literal(s);
    x.style.color = Some(c.into());
    x.style.italic = Some(false);
    x
}

fn b(mut x: Text) -> Text {
    x.style.bold = Some(true);
    x
}

fn decir(host: &mut dyn ServerHost, uuid: u128, linea: Text) {
    if let Some(p) = host.player(uuid) {
        let _ = p.tell(host, Text::literal("").append(b(t("$ ", "gold"))).append(linea));
    }
}

fn responder(host: &mut dyn ServerHost, linea: Text) {
    let _ = host.commands().feedback(Text::literal("").append(b(t("$ ", "gold"))).append(linea));
}

fn nombre_item(id: &str) -> String {
    let base = id.rsplit(':').next().unwrap_or(id).replace('_', " ");
    let mut c = base.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => base,
    }
}

// ---------------------------------------------------------------- items

fn clave(host: &dyn ServerHost, id: &str) -> Option<ItemKey> {
    host.item_key(&Identifier::parse(id).ok()?)
}

fn icono(host: &dyn ServerHost, id: &str, cant: u32, nombre: Option<Text>, lore: &[Text]) -> Option<ItemStack> {
    let mut s = ItemStack::new(clave(host, id)?, cant.max(1))?;
    let _ = s.set_display(host, nombre.as_ref(), lore);
    Some(s)
}

fn relleno(host: &dyn ServerHost) -> Option<ItemStack> {
    icono(host, "minecraft:gray_stained_glass_pane", 1, Some(t(" ", "gray")), &[])
}

fn barra_inferior(host: &dyn ServerHost, items: &mut [Option<ItemStack>], saldo: i64, volver: bool) {
    for i in 45..54 {
        items[i] = relleno(host);
    }
    if volver {
        items[45] = icono(host, "minecraft:arrow", 1, Some(t("« Volver", "yellow")), &[]);
    }
    items[49] = icono(host, "minecraft:gold_ingot", 1, Some(b(t("Tu dinero", "gold"))), &[t(&fmt(saldo), "yellow")]);
    items[53] = icono(host, "minecraft:barrier", 1, Some(t("Cerrar", "red")), &[]);
}

// ---------------------------------------------------------------- menús

fn contenido(host: &dyn ServerHost, uuid: u128, vista: Vista) -> (u8, Text, Vec<Option<ItemStack>>) {
    let saldo = con(|e| e.saldos.get(&uuid).map(|x| x.1).unwrap_or(0));
    match vista {
        Vista::Inicio => {
            let (cats, _) = tienda(host);
            let mut items: Vec<Option<ItemStack>> = vec![None; 54];
            for i in 0..54 {
                items[i] = relleno(host);
            }
            let huecos = [20, 21, 22, 23, 24, 29, 30, 31, 32, 33, 11, 12, 13, 14, 15];
            for (i, c) in cats.iter().enumerate().take(huecos.len()) {
                let lore = [t(&format!("{} artículos", c.articulos.len()), "gray"), t("Clic para abrir", "yellow")];
                items[huecos[i]] = icono(host, &c.icono, 1, Some(b(t(&c.nombre, "aqua"))), &lore);
            }
            barra_inferior(host, &mut items, saldo, false);
            items[47] = icono(
                host,
                "minecraft:chest",
                1,
                Some(b(t("Subasta (/ah)", "light_purple"))),
                &[t("Compra lo que venden los jugadores", "gray")],
            );
            (6, b(t("Tienda", "dark_green")), items)
        }
        Vista::Categoria(i) => {
            let (cats, _) = tienda(host);
            let mut items: Vec<Option<ItemStack>> = vec![None; 54];
            let nombre = cats.get(i).map(|c| c.nombre.clone()).unwrap_or_default();
            if let Some(c) = cats.get(i) {
                for (j, a) in c.articulos.iter().enumerate() {
                    let mut lore = Vec::new();
                    if a.compra > 0 {
                        lore.push(t("Compra: ", "gray").append(t(&format!("{} c/u", fmt(a.compra)), "green")));
                    } else {
                        lore.push(t("No se vende en la tienda", "dark_gray"));
                    }
                    if a.venta > 0 {
                        lore.push(t("Venta: ", "gray").append(t(&format!("{} c/u", fmt(a.venta)), "gold")));
                    } else {
                        lore.push(t("La tienda no lo compra", "dark_gray"));
                    }
                    lore.push(t(" ", "gray"));
                    if a.compra > 0 {
                        lore.push(t("Clic izq: comprar 1 · Shift: 64", "yellow"));
                    }
                    if a.venta > 0 {
                        lore.push(t("Clic der: vender 1 · Shift: todo", "yellow"));
                    }
                    items[j] = icono(host, &a.id, 1, None, &lore);
                }
            }
            barra_inferior(host, &mut items, saldo, true);
            (6, b(t(&format!("Tienda » {nombre}"), "dark_green")), items)
        }
        Vista::Subasta(pag) => {
            let lista = lista_subasta(uuid);
            let (orden, mias, filtro) = opciones(uuid);
            let paginas = lista.len().div_ceil(45).max(1);
            let pag = pag.min(paginas - 1);
            let a = ajustes(host);
            let reloj = con(|e| e.reloj);
            let mut items: Vec<Option<ItemStack>> = vec![None; 54];
            for (j, s) in lista.iter().skip(pag * 45).take(45).enumerate() {
                if let Some(mut it) = host.item_from_snbt(&s.snbt) {
                    let mut lore = it.lore(host);
                    lore.push(t(" ", "gray"));
                    lore.push(t("Precio: ", "gray").append(b(t(&fmt(s.precio), "gold"))));
                    if it.count() > 1 {
                        lore.push(t(&format!("({} c/u)", fmt(s.precio / it.count() as i64)), "dark_gray"));
                    }
                    lore.push(t("Vendedor: ", "gray").append(t(&s.nombre, "white")));
                    let quedan = (s.creado + a.horas * 3600).saturating_sub(reloj);
                    lore.push(t(&format!("Vence en {}", duracion(quedan)), "dark_gray"));
                    if s.vendedor == uuid {
                        lore.push(t("Es tuyo: clic para retirarlo", "red"));
                    } else {
                        lore.push(t("Clic para comprar", "yellow"));
                    }
                    let nombre = it.display_name(host);
                    let _ = it.set_display(host, nombre.as_ref(), &lore);
                    items[j] = Some(it);
                }
            }
            barra_inferior(host, &mut items, saldo, false);
            if pag > 0 {
                items[45] = icono(host, "minecraft:arrow", 1, Some(t("« Página anterior", "yellow")), &[]);
            }
            if pag + 1 < paginas {
                items[52] = icono(host, "minecraft:arrow", 1, Some(t("Página siguiente »", "yellow")), &[]);
            }
            let ordenes = ["Más nuevos", "Más baratos", "Más caros"];
            let mut lore_orden: Vec<Text> = ordenes
                .iter()
                .enumerate()
                .map(|(i, o)| if i as u8 == orden { t(&format!("» {o}"), "green") } else { t(&format!("  {o}"), "gray") })
                .collect();
            lore_orden.push(t("Clic para cambiar", "yellow"));
            items[46] = icono(host, "minecraft:hopper", 1, Some(b(t("Ordenar", "aqua"))), &lore_orden);
            items[47] = icono(host, "minecraft:emerald", 1, Some(b(t("Tienda (/tienda)", "green"))), &[]);
            items[48] = icono(
                host,
                "minecraft:book",
                1,
                Some(b(t("¿Cómo vender?", "aqua"))),
                &[
                    t("Ten el objeto en la mano y escribe:", "gray"),
                    t("/ah vender <precio>", "yellow"),
                    t("Buscar: /ah buscar <texto>", "gray"),
                    t(&format!("Impuesto al vender: {}%", a.impuesto), "gray"),
                    t(&format!("Máximo {} a la vez · duran {}h", a.max_subastas, a.horas), "gray"),
                ],
            );
            items[50] = icono(
                host,
                if mias { "minecraft:player_head" } else { "minecraft:name_tag" },
                1,
                Some(b(t(if mias { "Viendo: mis ventas" } else { "Ver mis ventas" }, "light_purple"))),
                &[t("Clic para cambiar", "yellow")],
            );
            let en_buzon = con(|e| e.buzones.get(&uuid).map(|v| v.len()).unwrap_or(0));
            items[51] = icono(
                host,
                "minecraft:chest",
                en_buzon.clamp(1, 64) as u32,
                Some(b(t(&format!("Buzón ({en_buzon})"), "gold"))),
                &[t("Lo que venció o te devolvieron", "gray"), t("Clic para recogerlo todo", "yellow")],
            );
            let titulo = if !filtro.is_empty() {
                format!("Subasta » \"{filtro}\"  {}/{}", pag + 1, paginas)
            } else {
                format!("Subasta  {}/{}", pag + 1, paginas)
            };
            (6, b(t(&titulo, "dark_purple")), items)
        }
        Vista::Confirmar(id) => {
            let s = con(|e| e.subastas.iter().find(|s| s.id == id).cloned());
            let mut items: Vec<Option<ItemStack>> = vec![None; 5];
            if let Some(s) = s {
                items[0] = icono(host, "minecraft:lime_concrete", 1, Some(b(t(&format!("Comprar por {}", fmt(s.precio)), "green"))), &[]);
                items[2] = host.item_from_snbt(&s.snbt);
                items[4] = icono(host, "minecraft:red_concrete", 1, Some(b(t("Cancelar", "red"))), &[]);
            }
            (0, b(t("¿Comprar?", "dark_green")), items)
        }
    }
}

fn abrir(host: &mut dyn ServerHost, uuid: u128, vista: Vista, en_su_lugar: bool) {
    let (filas, titulo, items) = contenido(&*host, uuid, vista);
    let reemplazo = if en_su_lugar { MenuReplace::InPlace } else { MenuReplace::CloseFirst };
    let r = if filas == 0 {
        host.open_hopper_menu(uuid, titulo, items, reemplazo)
    } else {
        host.open_menu(uuid, filas, titulo, items, reemplazo)
    };
    if let Ok(Some(w)) = r {
        con(|e| e.menus.insert(uuid, (w, vista)));
    }
}

/// Vuelve a pintar el menú abierto sin cerrarlo (después de comprar o vender).
fn repintar(host: &mut dyn ServerHost, uuid: u128) {
    let Some((w, v)) = con(|e| e.menus.get(&uuid).copied()) else { return };
    let (_, _, items) = contenido(&*host, uuid, v);
    let _ = host.menu_set_items(uuid, w, items);
}

pub fn menu_clicked(host: &mut dyn ServerHost, ev: &MenuClickedEvent) {
    let Some((w, vista)) = con(|e| e.menus.get(&ev.uuid).copied()) else { return };
    if w != ev.window || ev.slot < 0 {
        return;
    }
    let slot = ev.slot as usize;
    let uuid = ev.uuid;
    let shift = ev.mode == 1;
    let derecho = ev.button == 1;
    match vista {
        Vista::Inicio => {
            if slot < 54 && slot >= 45 {
                match slot {
                    47 => abrir(host, uuid, Vista::Subasta(0), true),
                    53 => host.close_menu(uuid),
                    _ => {}
                }
                return;
            }
            let huecos = [20, 21, 22, 23, 24, 29, 30, 31, 32, 33, 11, 12, 13, 14, 15];
            if let Some(i) = huecos.iter().position(|h| *h == slot) {
                if i < tienda(&*host).0.len() {
                    abrir(host, uuid, Vista::Categoria(i), true);
                }
            }
        }
        Vista::Categoria(c) => match slot {
            45 => abrir(host, uuid, Vista::Inicio, true),
            53 => host.close_menu(uuid),
            0..=44 => {
                let a = tienda(&*host).0.get(c).and_then(|cat| cat.articulos.get(slot).cloned());
                if let Some(a) = a {
                    if derecho {
                        vender(host, uuid, &a, shift);
                    } else {
                        comprar(host, uuid, &a, shift);
                    }
                    repintar(host, uuid);
                }
            }
            _ => {}
        },
        Vista::Subasta(pag) => match slot {
            45 if pag > 0 => abrir(host, uuid, Vista::Subasta(pag - 1), true),
            52 => abrir(host, uuid, Vista::Subasta(pag + 1), true),
            46 => {
                con(|e| {
                    let o = e.opciones.entry(uuid).or_insert((0, false, String::new()));
                    o.0 = (o.0 + 1) % 3;
                });
                abrir(host, uuid, Vista::Subasta(0), true);
            }
            47 => abrir(host, uuid, Vista::Inicio, true),
            50 => {
                con(|e| {
                    let o = e.opciones.entry(uuid).or_insert((0, false, String::new()));
                    o.1 = !o.1;
                });
                abrir(host, uuid, Vista::Subasta(0), true);
            }
            51 => {
                recoger_buzon(host, uuid);
                repintar(host, uuid);
            }
            53 => host.close_menu(uuid),
            0..=44 => {
                let s = lista_subasta(uuid).into_iter().nth(pag * 45 + slot);
                let Some(s) = s else { return };
                if s.vendedor == uuid {
                    retirar(host, uuid, s.id);
                    repintar(host, uuid);
                } else {
                    abrir(host, uuid, Vista::Confirmar(s.id), false);
                }
            }
            _ => {}
        },
        Vista::Confirmar(id) => match slot {
            0 => {
                comprar_subasta(host, uuid, id);
                abrir(host, uuid, Vista::Subasta(0), false);
            }
            4 => abrir(host, uuid, Vista::Subasta(0), false),
            _ => {}
        },
    }
}

/// La lista que ve un jugador en /ah, con su orden, filtro y "solo las mías".
fn lista_subasta(uuid: u128) -> Vec<Subasta> {
    let (orden, mias, filtro) = opciones(uuid);
    let filtro = filtro.to_lowercase();
    let mut l: Vec<Subasta> = con(|e| {
        e.subastas
            .iter()
            .filter(|s| !mias || s.vendedor == uuid)
            .filter(|s| filtro.is_empty() || s.snbt.to_lowercase().contains(&filtro) || s.nombre.to_lowercase().contains(&filtro))
            .cloned()
            .collect()
    });
    match orden {
        1 => l.sort_by_key(|s| (s.precio, std::cmp::Reverse(s.id))),
        2 => l.sort_by_key(|s| (std::cmp::Reverse(s.precio), std::cmp::Reverse(s.id))),
        _ => l.sort_by_key(|s| std::cmp::Reverse(s.id)),
    }
    l
}

fn opciones(uuid: u128) -> (u8, bool, String) {
    con(|e| e.opciones.get(&uuid).cloned().unwrap_or((0, false, String::new())))
}

fn duracion(seg: u64) -> String {
    let h = seg / 3600;
    if h >= 1 { format!("{h}h {}m", seg % 3600 / 60) } else { format!("{}m", (seg / 60).max(1)) }
}

/// Da al jugador todo lo de su buzón (lo que no quepa cae al suelo, solo él lo recoge).
fn recoger_buzon(host: &mut dyn ServerHost, uuid: u128) {
    let cosas = con(|e| e.buzones.remove(&uuid).unwrap_or_default());
    if cosas.is_empty() {
        decir(host, uuid, t("Tu buzón está vacío.", "gray"));
        return;
    }
    let Some(p) = host.player(uuid) else {
        con(|e| e.buzones.insert(uuid, cosas));
        return;
    };
    let mut quedan = Vec::new();
    let mut dados = 0;
    for snbt in cosas {
        let ok = match host.item_from_snbt(&snbt) {
            Some(it) => p.give_stack(host, it).is_ok(),
            None => false,
        };
        if ok {
            dados += 1;
        } else {
            quedan.push(snbt);
        }
    }
    if !quedan.is_empty() {
        con(|e| e.buzones.entry(uuid).or_default().extend(quedan));
    }
    guardar_subastas(&*host);
    decir(host, uuid, t(&format!("Recogiste {dados} objeto(s) de tu buzón."), "green"));
}

/// 1.7.0: segundos con el servidor encendido (se guarda): lo usan el DTR de las zonas y /home.
/// None si la economía aún no cargó o está ocupada.
pub fn reloj() -> Option<u64> {
    let g = ECO.try_lock().ok()?;
    let e = g.as_ref()?;
    e.cargado.then_some(e.reloj)
}

/// Cada segundo: avanza el reloj; cada minuto manda al buzón lo que venció.
pub fn segundo(host: &mut dyn ServerHost) {
    let Ok(mut g) = ECO.try_lock() else { return };
    let Some(e) = g.as_mut() else { return };
    if !e.cargado {
        return;
    }
    e.reloj += 1;
    if e.reloj % 60 != 0 {
        return;
    }
    drop(g);
    let horas = ajustes(&*host).horas;
    let vencidas = con(|e| {
        let limite = e.reloj.saturating_sub(horas * 3600);
        let (v, q): (Vec<Subasta>, Vec<Subasta>) = e.subastas.drain(..).partition(|s| s.creado <= limite);
        e.subastas = q;
        for s in &v {
            e.buzones.entry(s.vendedor).or_default().push(s.snbt.clone());
        }
        v
    });
    // El reloj se guarda aunque no venza nada (cada 5 minutos).
    if !vencidas.is_empty() || con(|e| e.reloj % 300 == 0) {
        guardar_subastas(&*host);
    }
    for s in vencidas {
        if host.player(s.vendedor).is_some() {
            decir(host, s.vendedor, t("Una de tus subastas venció: recógela en el buzón de /ah.", "yellow"));
        } else {
            con(|e| {
                e.avisos.entry(s.vendedor).or_default().push("Una de tus subastas venció: recógela en el buzón de /ah.".into());
                e.subastas_sucias = true;
            });
        }
    }
}

pub fn menu_closed(uuid: u128, window: i32) {
    if let Ok(mut g) = ECO.try_lock() {
        if let Some(e) = g.as_mut() {
            if e.menus.get(&uuid).map(|x| x.0) == Some(window) {
                e.menus.remove(&uuid);
            }
        }
    }
}

// ---------------------------------------------------------------- tienda

fn comprar(host: &mut dyn ServerHost, uuid: u128, a: &Articulo, muchos: bool) {
    if a.compra <= 0 {
        decir(host, uuid, t("La tienda no vende eso.", "red"));
        return;
    }
    let Some(k) = clave(&*host, &a.id) else { return };
    let max = host.max_stack_size(k).unwrap_or(64).max(1);
    let cant = if muchos { max.min(64) } else { 1 };
    let total = a.compra * cant as i64;
    let Some(p) = host.player(uuid) else { return };
    let Some(stack) = ItemStack::new(k, cant) else { return };
    let Some(nuevo) = cobrar(uuid, total) else {
        decir(host, uuid, t(&format!("No te alcanza: cuesta {}.", fmt(total)), "red"));
        return;
    };
    if p.give_stack(host, stack).is_err() {
        sumar(uuid, total);
        decir(host, uuid, t("No se pudo dar el objeto; no se cobró nada.", "red"));
        return;
    }
    decir(
        host,
        uuid,
        t(&format!("Compraste {cant}× {} por ", nombre_item(&a.id)), "gray")
            .append(t(&fmt(total), "red"))
            .append(t(&format!(" · Te quedan {}", fmt(nuevo)), "gray")),
    );
}

fn vender(host: &mut dyn ServerHost, uuid: u128, a: &Articulo, todo: bool) {
    if a.venta <= 0 {
        decir(host, uuid, t("La tienda no compra eso.", "red"));
        return;
    }
    let Some(k) = clave(&*host, &a.id) else { return };
    let Some(p) = host.player(uuid) else { return };
    let mut falta: u32 = if todo { u32::MAX } else { 1 };
    let mut vendidos: u32 = 0;
    for (slot, s) in p.inventory_slots(&*host).unwrap_or_default() {
        if falta == 0 {
            break;
        }
        // Solo objetos normales: nada con nombre, encantamientos ni daño.
        if s.item() != k || s.components().is_some() || s.is_damaged() {
            continue;
        }
        let n = s.count().min(falta);
        let resto = s.count() - n;
        let nuevo = if resto == 0 {
            None
        } else {
            let mut x = s.clone();
            if x.set_count(resto).is_err() {
                continue;
            }
            Some(x)
        };
        if p.set_inventory_slot(host, slot, nuevo).is_ok() {
            vendidos += n;
            falta = falta.saturating_sub(n);
        }
    }
    if vendidos == 0 {
        decir(host, uuid, t(&format!("No tienes {} para vender.", nombre_item(&a.id)), "red"));
        return;
    }
    let total = a.venta * vendidos as i64;
    let nuevo = sumar(uuid, total);
    decir(
        host,
        uuid,
        t(&format!("Vendiste {vendidos}× {} por ", nombre_item(&a.id)), "gray")
            .append(t(&fmt(total), "green"))
            .append(t(&format!(" · Tienes {}", fmt(nuevo)), "gray")),
    );
}

// ---------------------------------------------------------------- subasta

fn retirar(host: &mut dyn ServerHost, uuid: u128, id: u64) {
    let s = con(|e| {
        let i = e.subastas.iter().position(|s| s.id == id && s.vendedor == uuid)?;
        Some(e.subastas.remove(i))
    });
    let Some(s) = s else { return };
    let ok = match (host.player(uuid), host.item_from_snbt(&s.snbt)) {
        (Some(p), Some(it)) => p.give_stack(host, it).is_ok(),
        _ => false,
    };
    if !ok {
        con(|e| e.subastas.push(s));
        decir(host, uuid, t("No se pudo devolver el objeto; sigue en la subasta.", "red"));
        return;
    }
    guardar_subastas(&*host);
    decir(host, uuid, t("Retiraste tu objeto de la subasta.", "yellow"));
}

fn comprar_subasta(host: &mut dyn ServerHost, uuid: u128, id: u64) {
    let Some(s) = con(|e| e.subastas.iter().find(|s| s.id == id).cloned()) else {
        decir(host, uuid, t("Ese objeto ya no está en la subasta.", "red"));
        return;
    };
    let Some(p) = host.player(uuid) else { return };
    let Some(it) = host.item_from_snbt(&s.snbt) else { return };
    if cobrar(uuid, s.precio).is_none() {
        decir(host, uuid, t(&format!("No te alcanza: cuesta {}.", fmt(s.precio)), "red"));
        return;
    }
    // Se quita de la lista antes de dar el objeto, para que nadie más lo compre.
    let quitado = con(|e| {
        let i = e.subastas.iter().position(|x| x.id == id)?;
        Some(e.subastas.remove(i))
    });
    if quitado.is_none() {
        sumar(uuid, s.precio);
        decir(host, uuid, t("Alguien lo compró antes que tú.", "red"));
        return;
    }
    if p.give_stack(host, it).is_err() {
        sumar(uuid, s.precio);
        con(|e| e.subastas.push(s));
        decir(host, uuid, t("No se pudo darte el objeto; no se cobró nada.", "red"));
        return;
    }
    let imp = ajustes(&*host).impuesto;
    let neto = s.precio - s.precio * imp / 100;
    sumar(s.vendedor, neto);
    guardar_subastas(&*host);
    guardar_saldos(&*host);
    let comprador = p.name(&*host).unwrap_or_default();
    decir(host, uuid, t("Compraste en la subasta por ", "gray").append(t(&fmt(s.precio), "red")).append(t(&format!(" a {}.", s.nombre), "gray")));
    let msg = format!("{comprador} compró tu objeto de la subasta: +{} (impuesto {imp}%)", fmt(neto));
    if host.player(s.vendedor).is_some() {
        decir(host, s.vendedor, t(&msg, "green"));
    } else {
        con(|e| {
            e.avisos.entry(s.vendedor).or_default().push(msg);
            e.subastas_sucias = true;
        });
    }
}

fn poner_en_subasta(host: &mut dyn ServerHost, p: PlayerRef, precio: i64) {
    let uuid = p.uuid();
    let a = ajustes(&*host);
    if precio < a.sub_min || precio > a.sub_max {
        decir(host, uuid, t(&format!("El precio va de {} a {}.", fmt(a.sub_min), fmt(a.sub_max)), "red"));
        return;
    }
    let ya = con(|e| e.subastas.iter().filter(|s| s.vendedor == uuid).count());
    if ya >= a.max_subastas {
        decir(host, uuid, t(&format!("Ya tienes {ya} objetos en venta (máximo {}).", a.max_subastas), "red"));
        return;
    }
    let Some(slot) = p.selected_slot(&*host) else { return };
    let en_mano = p.inventory_slots(&*host).unwrap_or_default().into_iter().find(|(s, _)| *s as usize == slot);
    let Some((_, it)) = en_mano else {
        decir(host, uuid, t("Ten en la mano lo que quieres vender.", "red"));
        return;
    };
    let Some(snbt) = host.item_to_snbt(&it) else {
        decir(host, uuid, t("Ese objeto no se puede subastar.", "red"));
        return;
    };
    if p.set_inventory_slot(host, slot as u32, None).is_err() {
        return;
    }
    let nombre = p.name(&*host).unwrap_or_default();
    con(|e| {
        let id = e.siguiente;
        e.siguiente += 1;
        let creado = e.reloj;
        e.subastas.push(Subasta { id, vendedor: uuid, nombre: nombre.clone(), precio, creado, snbt });
    });
    guardar_subastas(&*host);
    let item = it.display_name_plain(&*host).unwrap_or_else(|| nombre_item(&it.item().id(&*host)));
    let linea = Text::literal("")
        .append(b(t("Subasta » ", "light_purple")))
        .append(t(&nombre, "white"))
        .append(t(&format!(" vende {}× {item} por ", it.count()), "gray"))
        .append(b(t(&fmt(precio), "gold")))
        .append(t("  /ah", "yellow"));
    // 1.6.0: por defecto ya no se anuncia en el chat de todos; solo lo ve quien vende.
    if anunciar(&*host) {
        for q in host.players().server_players() {
            let _ = q.tell(host, linea.clone());
        }
    } else {
        decir(host, uuid, t("Pusiste a la venta ", "green").append(t(&format!("{}× {item}", it.count()), "white")).append(t(" por ", "green")).append(b(t(&fmt(precio), "gold"))));
    }
}

// ---------------------------------------------------------------- hooks

pub fn al_entrar(host: &mut dyn ServerHost, uuid: u128, nombre: &str) {
    let saldo = asegurar(&*host, uuid, nombre);
    let avisos = con(|e| {
        let v = e.avisos.remove(&uuid).unwrap_or_default();
        if !v.is_empty() {
            e.subastas_sucias = true;
        }
        v
    });
    for a in avisos {
        decir(host, uuid, t(&a, "green"));
    }
    let _ = saldo;
}

pub fn al_salir(uuid: u128) {
    if let Ok(mut g) = ECO.try_lock() {
        if let Some(e) = g.as_mut() {
            e.menus.remove(&uuid);
        }
    }
}

pub fn mob_muerto(host: &mut dyn ServerHost, uuid: u128, tipo: &str) {
    let a = ajustes(&*host);
    if !a.recompensas {
        return;
    }
    let tipo = tipo.strip_prefix("entity.").unwrap_or(tipo);
    let id = match tipo.split_once('.') {
        Some((ns, p)) if !tipo.contains(':') => format!("{ns}:{p}"),
        _ if tipo.contains(':') => tipo.to_string(),
        _ => format!("minecraft:{tipo}"),
    };
    let Some(&premio) = tienda(&*host).1.get(&id) else { return };
    if premio <= 0 {
        return;
    }
    asegurar(&*host, uuid, "");
    sumar(uuid, premio);
    if let Some(p) = host.player(uuid) {
        let _ = p.action_bar(host, t(&format!("+{} por {}", fmt(premio), nombre_item(&id)), "gold"));
    }
}

/// Cada pocos segundos: guarda los saldos si cambiaron.
pub fn guardar_si_hace_falta(host: &dyn ServerHost) {
    let (sucio, subastas) = ECO.try_lock().ok().and_then(|g| g.as_ref().map(|e| (e.saldos_sucios, e.subastas_sucias))).unwrap_or((false, false));
    if sucio {
        guardar_saldos(host);
    }
    if subastas {
        guardar_subastas(host);
    }
}

// ---------------------------------------------------------------- comandos

pub fn comandos(lista: &mut Vec<Command>) {
    lista.push(Command::new("dinero").alias("bal").alias("money"));
    lista.push(Command::new("dinero <jugador:player_name>").alias("bal").alias("money"));
    lista.push(Command::new("pagar <jugador:player_name> <cantidad:number>").alias("pay"));
    lista.push(Command::new("baltop").alias("topdinero"));
    lista.push(Command::new("tienda").alias("shop"));
    lista.push(Command::new("ah").alias("subasta"));
    lista.push(Command::new("ah vender <precio:number>").alias("subasta"));
    lista.push(Command::new("ah buscar <texto:text>").alias("subasta"));
    lista.push(Command::new("ah limpiar").alias("subasta"));
    lista.push(Command::new("ah reclamar").alias("subasta"));
    lista.push(Command::new("eco dar <jugador:player_name> <cantidad:number>"));
    lista.push(Command::new("eco quitar <jugador:player_name> <cantidad:number>"));
    lista.push(Command::new("eco poner <jugador:player_name> <cantidad:number>"));
}

fn arg_texto(cmd: &CommandInvocation, n: &str) -> Option<String> {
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

/// true si el comando era de la economía.
pub fn comando(host: &mut dyn ServerHost, src: &CommandSource, cmd: &CommandInvocation, es_owner: bool) -> bool {
    let raiz = cmd.literals.first().map(|s| s.trim_start_matches('/').to_lowercase()).unwrap_or_default();
    let raiz = match raiz.as_str() {
        "bal" | "money" => "dinero",
        "pay" => "pagar",
        "topdinero" => "baltop",
        "shop" => "tienda",
        "subasta" => "ah",
        r => r,
    }
    .to_string();
    if !["dinero", "pagar", "baltop", "tienda", "ah", "eco"].contains(&raiz.as_str()) {
        return false;
    }
    cargar(&*host);
    let jugador = match src {
        CommandSource::Player { player, .. } => Some(*player),
        _ => None,
    };
    if let Some(p) = jugador {
        let n = p.name(&*host).unwrap_or_default();
        asegurar(&*host, p.uuid(), &n);
    }
    match raiz.as_str() {
        "dinero" => {
            if let Some(n) = arg_texto(cmd, "jugador") {
                match por_nombre(&*host, &n) {
                    Some((u, n)) => {
                        let s = con(|e| e.saldos.get(&u).map(|x| x.1).unwrap_or(0));
                        responder(host, t(&format!("{n} tiene "), "gray").append(b(t(&fmt(s), "gold"))));
                    }
                    None => responder(host, t("Ese jugador no tiene cuenta.", "red")),
                }
            } else if let Some(p) = jugador {
                let s = con(|e| e.saldos.get(&p.uuid()).map(|x| x.1).unwrap_or(0));
                responder(host, t("Tienes ", "gray").append(b(t(&fmt(s), "gold"))));
            }
        }
        "pagar" => {
            let Some(p) = jugador else { return true };
            let (Some(n), Some(c)) = (arg_texto(cmd, "jugador"), arg_dinero(cmd, "cantidad")) else {
                responder(host, t("Uso: /pagar <jugador> <cantidad>", "red"));
                return true;
            };
            let Some((u, n)) = por_nombre(&*host, &n) else {
                responder(host, t("Ese jugador no tiene cuenta.", "red"));
                return true;
            };
            if u == p.uuid() {
                responder(host, t("No puedes pagarte a ti mismo.", "red"));
                return true;
            }
            if cobrar(p.uuid(), c).is_none() {
                responder(host, t("No te alcanza.", "red"));
                return true;
            }
            sumar(u, c);
            guardar_saldos(&*host);
            responder(host, t(&format!("Le pagaste {} a {n}.", fmt(c)), "green"));
            let de = p.name(&*host).unwrap_or_default();
            decir(host, u, t(&format!("{de} te pagó {}.", fmt(c)), "green"));
        }
        "baltop" => {
            let mut v: Vec<(String, i64)> = con(|e| e.saldos.values().cloned().collect());
            v.sort_by(|a, b| b.1.cmp(&a.1));
            let mut linea = b(t("Los más ricos", "gold"));
            for (i, (n, s)) in v.iter().take(10).enumerate() {
                linea = linea
                    .append(Text::literal("\n"))
                    .append(t(&format!("{}. ", i + 1), "yellow"))
                    .append(t(&format!("{n}  "), "white"))
                    .append(t(&fmt(*s), "gold"));
            }
            responder(host, linea);
        }
        "tienda" => {
            if let Some(p) = jugador {
                abrir(host, p.uuid(), Vista::Inicio, false);
            }
        }
        "ah" => {
            let Some(p) = jugador else { return true };
            let u = p.uuid();
            match cmd.literals.get(1).map(String::as_str) {
                Some("vender") => match arg_dinero(cmd, "precio") {
                    Some(c) => poner_en_subasta(host, p, c),
                    None => responder(host, t("Uso: /ah vender <precio>", "red")),
                },
                Some("buscar") => {
                    let texto = arg_texto(cmd, "texto").unwrap_or_default().trim().chars().take(32).collect::<String>();
                    con(|e| e.opciones.entry(u).or_insert((0, false, String::new())).2 = texto);
                    abrir(host, u, Vista::Subasta(0), false);
                }
                Some("limpiar") => {
                    con(|e| e.opciones.remove(&u));
                    abrir(host, u, Vista::Subasta(0), false);
                }
                Some("reclamar") => recoger_buzon(host, u),
                _ => abrir(host, u, Vista::Subasta(0), false),
            }
        }
        "eco" => {
            let admin = matches!(src, CommandSource::Console { .. })
                || es_owner
                || matches!(src.permission(), PermissionLevel::Admins | PermissionLevel::Owners);
            if !admin {
                responder(host, t("Solo un Owner (o un operador) puede usar /eco.", "red"));
                return true;
            }
            let (Some(n), Some(c)) = (arg_texto(cmd, "jugador"), arg_dinero(cmd, "cantidad")) else { return true };
            let Some((u, n)) = por_nombre(&*host, &n) else {
                responder(host, t("Ese jugador no tiene cuenta (tiene que haber entrado una vez).", "red"));
                return true;
            };
            let accion = cmd.literals.get(1).cloned().unwrap_or_default();
            let nuevo = con(|e| {
                let ent = e.saldos.entry(u).or_insert_with(|| (n.clone(), 0));
                match accion.as_str() {
                    "dar" => ent.1 = ent.1.saturating_add(c),
                    "quitar" => ent.1 = (ent.1 - c).max(0),
                    _ => ent.1 = c,
                }
                e.saldos_sucios = true;
                ent.1
            });
            guardar_saldos(&*host);
            responder(host, t(&format!("{n} ahora tiene {}.", fmt(nuevo)), "green"));
        }
        _ => {}
    }
    true
}
