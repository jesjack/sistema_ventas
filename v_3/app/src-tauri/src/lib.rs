//! Caja V3: la capa de Tauri sobre el núcleo (`v_3/nucleo`).
//!
//! Aquí solo hay comandos que traducen entre la vista web y el núcleo; las reglas (carrito,
//! cobro, ventas, catálogo) viven en el núcleo y están probadas contra la v2.
//!
//! **Base de datos:** la v3 tiene su PROPIA base, con su esquema (`nucleo::esquema`); los datos de
//! la v2 se importan con `cargo run --bin importar_v2` (en `v_3/nucleo`). Ruta: ver `ruta_base`
//! (una sola carpeta para todos los usuarios de la PC). **Nunca abre una base de la v2:** ni la ruta real
//! (`v_2/share/ventas.db`) ni ninguna otra con su esquema (el núcleo se niega a migrarla).

mod actualizador;
mod arranque;
mod camaras_caja;
mod escaner;
#[cfg(unix)]
mod escritorio;
mod etiquetadora;
mod impresora;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;

use nucleo::cambios::{PagoCambio, PrendaQueRegresa, TicketVenta};
use nucleo::caja::{Autorizacion, CodigoCaja, EstadoCodigos, POCOS_CODIGOS};
use nucleo::{Base, Carrito, Cobro, DatosUsuario, FilaVentas, Momento, Producto};
use tauri::Emitter;
use serde::{Deserialize, Serialize};
use tauri::Manager;

/// Estado de la base: abierta, o el motivo por el que no se pudo abrir (se muestra en la caja).
struct Estado {
    ruta: PathBuf,
    base: Result<Base, String>,
    /// La sesión de esta ejecución (sesiones_sistema) y su usuario. Lo que se registra la lleva.
    sesion: Option<Sesion>,
}

#[derive(Clone)]
struct Sesion {
    id: i64,
    usuario_id: i64,
    usuario: String,
    /// El turno de caja que tomó esta ejecución (D8). Si deja de ser el vigente, otra caja lo tomó.
    turno: i64,
}

/// Cada cuánto se comprueba que esta caja sigue teniendo el turno (D8, D20).
const VIGILANCIA_TURNO: std::time::Duration = std::time::Duration::from_secs(3);
/// Texto con el que la vista reconoce que falta el código de autorización.
const PIDE_CODIGO: &str = "PIDE_CODIGO";

/// Cada cuánto se registra el latido de la sesión (como la v2).
const LATIDO: std::time::Duration = std::time::Duration::from_secs(60);

type Compartido = Mutex<Estado>;

#[derive(Serialize)]
struct InfoBase {
    ruta: String,
    productos: usize,
    codigos: usize,
    usuario: Option<String>,
    sesion_id: Option<i64>,
}

#[derive(Serialize)]
struct ProductoConPrecio {
    producto: String,
    precio: f64,
}

#[derive(Deserialize)]
struct Entrada {
    producto: String,
    precio: f64,
    cantidad: i64,
}

#[derive(Serialize)]
struct VentaRegistrada {
    venta_id: i64,
    total: f64,
    recibido: f64,
    cambio: f64,
    /// Si el ticket o el cajón fallaron (la venta ya quedó registrada).
    aviso: Option<String>,
}

// ---- Impresora de tickets y cajón (fase 3) -------------------------------------------------------

type Impresora = Arc<impresora::Impresora>;

/// La carpeta de la base: ahí van `tienda.json` y el ticket simulado.
fn carpeta_datos(estado: &tauri::State<'_, Compartido>) -> Result<PathBuf, String> {
    let ruta = estado.lock().map_err(|e| e.to_string())?.ruta.clone();
    Ok(ruta.parent().map(Path::to_path_buf).unwrap_or_default())
}

/// Los datos de la tienda para el ticket; si faltan, un ticket sin encabezado (y se avisa).
fn tienda_o_aviso(carpeta: &Path) -> (nucleo::ticket::Tienda, Option<String>) {
    match impresora::tienda(carpeta) {
        Ok(t) => (t, None),
        Err(e) => (nucleo::ticket::Tienda::default(), Some(e)),
    }
}

/// Manda bytes a la impresora (FUERA del candado de la base: puede tardar hasta 5 s).
fn enviar(impresora: &Impresora, estado: &tauri::State<'_, Compartido>, bytes: &[u8]) -> Result<String, String> {
    impresora.enviar(bytes, &carpeta_datos(estado)?)
}

/// Como la v2: la apertura solo se registra si el cajón de verdad se abrió; si falló, queda el evento.
fn registrar_fallo(estado: &tauri::State<'_, Compartido>, sesion_id: i64, detalle: &str) {
    let _ = con_base(estado, |b| b.registrar_evento("FALLO AL ABRIR CAJA", Some(detalle), &Momento::ahora(), Some(sesion_id)).map_err(|e| e.to_string()));
}

/// La carpeta de datos COMPARTIDA por todos los usuarios de la PC: base, `tienda.json` y lo que
/// escriba la caja. Es la estándar del sistema para datos de varios usuarios (D9): en Linux
/// `/var/lib/sistema-ventas`, abierta a todos los usuarios y SIN GRUPO (decidido 2026-12-03, en
/// lugar del grupo de D19: así funciona en cualquier PC y con cualquier usuario nuevo sin configurar
/// nada). La prepara `scripts/preparar_carpeta_compartida.sh` o el instalador. NO la carpeta
/// personal de cada usuario (`app_data_dir`): ahí cada quien tendría sus propias ventas y turno.
fn carpeta_compartida() -> PathBuf {
    #[cfg(unix)]
    return PathBuf::from("/var/lib/sistema-ventas");
    #[cfg(windows)]
    return PathBuf::from(std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into())).join("SistemaVentas");
}

/// La ruta de la base: `CAJA_DB` si está definida; en desarrollo, la del prototipo (`datos/`, nunca
/// la de producción); instalada, `ventas.db` en la carpeta compartida.
fn ruta_base() -> PathBuf {
    if let Some(ruta) = std::env::var_os("CAJA_DB") {
        return PathBuf::from(ruta);
    }
    if cfg!(debug_assertions) {
        return PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../datos/ventas_v3.db"));
    }
    carpeta_compartida().join("ventas.db")
}

/// ¿Puede este usuario escribir en la base y en su carpeta? Si no, la carpeta perdió sus permisos
/// (p. ej. se copió la base a mano): se dice cómo arreglarlo en vez de un error de SQLite.
#[cfg(unix)]
fn revisar_permisos(ruta: &Path) -> Result<(), String> {
    use std::os::unix::ffi::OsStrExt;
    let puede = |p: &Path| {
        let Ok(c) = std::ffi::CString::new(p.as_os_str().as_bytes()) else { return false };
        // SAFETY: cadena C válida mientras dura la llamada.
        unsafe { libc::access(c.as_ptr(), libc::R_OK | libc::W_OK) == 0 }
    };
    let carpeta = ruta.parent().unwrap_or(Path::new("."));
    if puede(carpeta) && puede(ruta) {
        return Ok(());
    }
    Err(format!(
        "Este usuario no puede escribir en {}. Hay que abrirla a todos los usuarios: \
         `sudo scripts/preparar_carpeta_compartida.sh` (o volver a instalar).",
        carpeta.display()
    ))
}
#[cfg(not(unix))]
fn revisar_permisos(_ruta: &Path) -> Result<(), String> {
    Ok(())
}

/// ¿Arranca el hardware real (impresora y cajón, NIIMBOT, escáner directo)? La variable `var` manda
/// si vale "1" (real) o "0" (simulado); si no: real en la versión INSTALADA y simulado en desarrollo,
/// para no estorbar a la v2 mientras sea la oficial en esta PC. Desarrollador lo cambia en marcha.
/// SIN base no se toca el hardware (salvo que la variable lo pida): si la versión instalada se abre
/// antes de la importación, no le quita el escáner a la v2 ni imprime.
pub(crate) fn hardware_real(var: &str) -> bool {
    match std::env::var(var).as_deref() {
        Ok("1") => true,
        Ok("0") => false,
        _ => !cfg!(debug_assertions) && BASE_LISTA.load(std::sync::atomic::Ordering::Relaxed),
    }
}

/// Se abrió la base al arrancar (lo lee `hardware_real`).
static BASE_LISTA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// ¿Es la base real de la v2? Mientras la v2 esté en producción, la v3 no la toca.
fn es_base_de_la_v2(ruta: &Path) -> bool {
    let ruta = ruta.canonicalize().unwrap_or_else(|_| ruta.to_path_buf());
    ruta.ends_with("v_2/share/ventas.db")
}

fn abrir(ruta: &Path) -> Result<Base, String> {
    if es_base_de_la_v2(ruta) {
        return Err(format!("{} es la base real de la v2: la v3 solo trabaja sobre una copia.", ruta.display()));
    }
    if !ruta.exists() {
        return Err(format!(
            "No hay base de la v3 en {}. Instalada: falta importar la v2 a la carpeta compartida. En desarrollo: créala importando una copia de la v2: \
             scripts/copiar_base_real.py (en la caja) o scripts/crear_base_demo.py (fuera), y luego \
             `cargo run --bin importar_v2 -- datos/ventas_copia.db datos/ventas_v3.db` en v_3/nucleo.",
            ruta.display()
        ));
    }
    revisar_permisos(ruta)?;
    let base = Base::abrir_v3(ruta).map_err(|e| format!("No se pudo abrir {}: {e}", ruta.display()))?;
    base.verificar_esquema().map_err(|e| format!("{}: {e}", ruta.display()))?;
    Ok(base)
}

/// Ejecuta `f` con la base abierta, o devuelve por qué no hay base.
fn con_base<T>(estado: &tauri::State<'_, Compartido>, f: impl FnOnce(&mut Base) -> Result<T, String>) -> Result<T, String> {
    let mut estado = estado.lock().map_err(|e| e.to_string())?;
    match &mut estado.base {
        Ok(base) => f(base),
        Err(motivo) => Err(motivo.clone()),
    }
}

/// La sesión de esta caja, solo si su turno sigue vigente (D8: antes de cada acción con efecto).
fn sesion_con_turno(estado: &tauri::State<'_, Compartido>) -> Result<Sesion, String> {
    let e = estado.lock().map_err(|e| e.to_string())?;
    let sesion = e.sesion.clone().ok_or("No hay sesión abierta; vuelve a abrir la caja.")?;
    match &e.base {
        Ok(b) if b.turno_vigente(sesion.turno).map_err(|e| e.to_string())? => Ok(sesion),
        Ok(_) => Err("Otra caja tomó el turno: esta caja ya no puede registrar nada.".into()),
        Err(motivo) => Err(motivo.clone()),
    }
}

/// Productos que coinciden con lo escrito: contienen el texto o empiezan con esas iniciales.
#[tauri::command]
fn buscar_productos(estado: tauri::State<'_, Compartido>, texto: String) -> Result<Vec<Producto>, String> {
    if texto.trim().is_empty() {
        return Ok(Vec::new());
    }
    con_base(&estado, |b| {
        let mut lista = b.buscar_productos(&texto, 8).map_err(|e| e.to_string())?;
        // Una palabra completa con que empiezan otros ("blusa" de "blusa manga larga"), primero
        // (id -1: no es un producto del catálogo, solo texto para completar).
        let catalogo = b.productos().map_err(|e| e.to_string())?;
        if let Some(palabra) = nucleo::catalogo::palabra_completa(&catalogo, &texto) {
            lista.insert(0, Producto { id: -1, nombre: palabra });
            lista.truncate(8);
        }
        Ok(lista)
    })
}

#[derive(Serialize)]
struct Dispositivo {
    conectado: bool,
    /// Simulado en desarrollo (impresora, etiquetadora) o sin lectura directa (escáner).
    simulado: bool,
}

#[derive(Serialize)]
struct EstadoDispositivos {
    version: String,
    impresora: Dispositivo,
    etiquetadora: Dispositivo,
    escaner: Dispositivo,
}

/// La versión y si cada aparato está conectado (para el pie de la columna de botones). Solo mira
/// el sistema: no le habla a ningún aparato (ni al DVR).
#[tauri::command]
fn dispositivos(app: tauri::AppHandle, impresora: tauri::State<'_, Impresora>, etiquetadora: tauri::State<'_, Etiquetadora>, escaner: tauri::State<'_, Arc<escaner::Escaner>>) -> EstadoDispositivos {
    EstadoDispositivos {
        version: app.package_info().version.to_string(),
        impresora: Dispositivo { conectado: impresora::conectada(), simulado: !impresora.es_real() },
        etiquetadora: Dispositivo { conectado: etiquetadora::conectada(), simulado: !etiquetadora.es_real() },
        escaner: Dispositivo { conectado: escaner::conectado(), simulado: !escaner.esta_activo() },
    }
}

/// Las últimas impresiones de códigos (para volver a llenar la lista y reimprimir).
#[tauri::command]
fn historial_impresiones(estado: tauri::State<'_, Compartido>) -> Result<Vec<nucleo::etiqueta::LoteImpreso>, String> {
    con_base(&estado, |b| b.historial_impresiones(30).map_err(|e| e.to_string()))
}

#[tauri::command]
fn buscar_codigo(estado: tauri::State<'_, Compartido>, codigo: String) -> Result<Option<ProductoConPrecio>, String> {
    con_base(&estado, |b| {
        Ok(b.buscar_codigo(&codigo).map_err(|e| e.to_string())?.map(|c| ProductoConPrecio { producto: c.producto, precio: c.precio }))
    })
}

/// Un código nuevo para el producto (Imprimir códigos lo deja escrito). `ocupados`: los de la lista.
#[tauri::command]
fn sugerir_codigo(estado: tauri::State<'_, Compartido>, producto: String, ocupados: Vec<String>) -> Result<Option<String>, String> {
    con_base(&estado, |b| b.sugerir_codigo(&producto, &ocupados, MAX_LARGO_CODIGO).map_err(|e| e.to_string()))
}

#[tauri::command]
fn info_base(estado: tauri::State<'_, Compartido>) -> Result<InfoBase, String> {
    let (ruta, sesion) = {
        let e = estado.lock().map_err(|e| e.to_string())?;
        (e.ruta.display().to_string(), e.sesion.clone())
    };
    con_base(&estado, |b| {
        Ok(InfoBase {
            usuario: sesion.as_ref().map(|s| s.usuario.clone()),
            sesion_id: sesion.as_ref().map(|s| s.id),
            ruta,
            productos: b.productos().map_err(|e| e.to_string())?.len(),
            codigos: b.codigos("").map_err(|e| e.to_string())?.len(),
        })
    })
}

/// Hoy y los últimos días con ventas (más reciente primero).
#[tauri::command]
fn fechas_con_ventas(estado: tauri::State<'_, Compartido>) -> Result<Vec<String>, String> {
    let hoy = Momento::ahora().fecha;
    let sesion = estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or("No hay sesión abierta.")?;
    con_base(&estado, |b| {
        if !ve_otros_dias(b, sesion.usuario_id)? {
            return Ok(vec![hoy]);
        }
        // Para señalar en el calendario los días con ventas (unos dos años).
        let mut dias = b.dias_con_ventas(800).map_err(|e| e.to_string())?;
        if !dias.contains(&hoy) {
            dias.insert(0, hoy);
        }
        Ok(dias)
    })
}

/// VENTAS REALIZADAS de un día. Hoy, desde el último corte de caja (como la hoja de la v2); otro
/// día, el día completo (como VER VENTAS).
#[tauri::command]
fn ventas_del_dia(estado: tauri::State<'_, Compartido>, fecha: String) -> Result<Vec<FilaVentas>, String> {
    let es_hoy = fecha == Momento::ahora().fecha;
    let sesion = estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or("No hay sesión abierta.")?;
    con_base(&estado, |b| {
        if !es_hoy && !ve_otros_dias(b, sesion.usuario_id)? {
            return Err("Solo puedes ver las ventas de hoy.".into());
        }
        // Hoy: desde el último corte, o con el cambio del corte de un día anterior que siga valiendo.
        let mut filas = if es_hoy { b.ventas_de_hoy(&fecha) } else { b.ventas_del_dia(&fecha, false) }.map_err(|e| e.to_string())?;
        // Las aperturas del cajón van en su propia tabla (`aperturas_del_dia`), no entre las ventas.
        filas.retain(|f| !(f.producto == nucleo::caja::EVENTO_APERTURA && f.precio.is_none()));
        Ok(filas)
    })
}

/// APERTURAS DE CAJA de un día completo: cuándo, por qué y quién. Solo los administradores ("sin
/// límite" o "desarrollador"), como las ventas de otros días: la empleada no las ve.
#[tauri::command]
fn aperturas_del_dia(estado: tauri::State<'_, Compartido>, fecha: String) -> Result<Vec<nucleo::caja::AperturaDelDia>, String> {
    let sesion = estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or("No hay sesión abierta.")?;
    con_base(&estado, |b| {
        if !ve_otros_dias(b, sesion.usuario_id)? {
            return Err("No tienes permiso para ver las aperturas de caja.".into());
        }
        b.aperturas_del_dia(&fecha).map_err(|e| e.to_string())
    })
}

/// Las ventas de otros días solo las ven los administradores: "sin límite" o "desarrollador".
/// La empleada ve las de hoy.
fn ve_otros_dias(b: &Base, usuario_id: i64) -> Result<bool, String> {
    use nucleo::caja::Permiso;
    let permisos = b.permisos(usuario_id).map_err(|e| e.to_string())?;
    Ok(permisos.contains(&Permiso::AbrirCajaSinLimite) || permisos.contains(&Permiso::Desarrollador))
}

/// La configuración de esta cuenta (tema y demás, ver Configuración en la vista): un JSON en la
/// carpeta de configuración de la app de CADA usuario del sistema, no en la compartida. Sin
/// archivo, `{}` (la vista pone lo de siempre).
fn ruta_configuracion(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_config_dir().map_err(|e| e.to_string())?.join("configuracion.json"))
}

#[tauri::command]
fn leer_configuracion(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    match std::fs::read_to_string(ruta_configuracion(&app)?) {
        Ok(t) => Ok(serde_json::from_str(&t).unwrap_or_else(|_| serde_json::json!({}))),
        Err(_) => Ok(serde_json::json!({})),
    }
}

#[tauri::command]
fn guardar_configuracion(app: tauri::AppHandle, valor: serde_json::Value) -> Result<(), String> {
    let ruta = ruta_configuracion(&app)?;
    if let Some(carpeta) = ruta.parent() {
        std::fs::create_dir_all(carpeta).map_err(|e| e.to_string())?;
    }
    // Escritura atómica: primero a un temporal y luego se renombra.
    let temporal = ruta.with_extension("json.tmp");
    std::fs::write(&temporal, serde_json::to_vec_pretty(&valor).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&temporal, &ruta).map_err(|e| e.to_string())
}

/// Cobra el carrito y registra la venta. El carrito se rearma con las reglas del núcleo (las de la
/// v2) y el total se calcula aquí, no en la vista. `recibido` vacío = pago exacto. `sin_ticket`
/// (D15): cobro rápido, recibido = total, cambio 0, no imprime ticket pero el cajón se abre igual.
#[tauri::command]
fn cobrar(
    estado: tauri::State<'_, Compartido>,
    impresora: tauri::State<'_, Impresora>,
    items: Vec<Entrada>,
    recibido: String,
    sin_ticket: bool,
    tarjeta: bool,
    regresan: Vec<PrendaQueRegresa>,
    codigo_caja: Option<String>,
) -> Result<VentaRegistrada, String> {
    let mut carrito = Carrito::nuevo();
    for i in &items {
        if !carrito.agregar(&i.producto, i.precio, i.cantidad) {
            return Err(format!("Un producto del carrito está incompleto: {:?}.", i.producto));
        }
    }
    if carrito.esta_vacio() && regresan.is_empty() {
        return Err("El carrito está vacío.".into());
    }
    // Cambio de prenda (`nucleo::cambios`): lo que regresa resta, con el precio de su venta original.
    let filas_regresan = con_base(&estado, |b| b.filas_que_regresan(&regresan).map_err(|e| e.to_string()))?;
    let total = if regresan.is_empty() { carrito.total() } else { nucleo::cambios::total_con_cambios(&filas_regresan, &carrito.filas).map_err(|e| e.to_string())? };
    // Un cambio parejo no mueve dinero: no se cobra nada ni se abre el cajón.
    let parejo = !regresan.is_empty() && total == 0.0;
    let cobro = if sin_ticket || tarjeta || parejo { Cobro::exacto(total) } else { Cobro::con_texto(total, &recibido).map_err(|e| e.to_string())? };
    let sesion = sesion_con_turno(&estado)?;
    let momento = Momento::ahora();
    let cuando = chrono::Local::now().naive_local();
    // 1. Se registra la venta.
    let venta_id = con_base(&estado, |b| {
        if !regresan.is_empty() {
            let pago = PagoCambio { recibido: cobro.recibido, cambio: cobro.cambio, sin_ticket, tarjeta: tarjeta && !parejo };
            return b
                .registrar_cambio(sesion.usuario_id, &regresan, &carrito.filas, codigo_caja.as_deref(), pago, &momento, Some(sesion.id))
                .map_err(|e| e.to_string());
        }
        b.autorizar_negativos(sesion.usuario_id, &carrito.filas, codigo_caja.as_deref(), &momento, Some(sesion.id)).map_err(|e| e.to_string())?;
        let registrada = if tarjeta {
            // Tarjeta (F6): va a Mercado Pago, no a la caja.
            b.registrar_venta_tarjeta(&carrito.filas, &momento, Some(sesion.id))
        } else if sin_ticket {
            b.registrar_venta_sin_ticket(&carrito.filas, &momento, Some(sesion.id))
        } else {
            b.registrar_venta(&carrito.filas, cobro.recibido, cobro.cambio, &momento, Some(sesion.id))
        };
        registrada.map_err(|e| e.to_string())?.ok_or_else(|| "El carrito está vacío.".to_string())
    })?;
    // 2. El ticket y el cajón (fuera del candado de la base). Como la v2: el ticket de venta abre el
    // cajón; sin ticket (F4) solo se abre el cajón; con tarjeta, ticket sin abrir el cajón.
    let (tienda, falta_tienda) = tienda_o_aviso(&carpeta_datos(&estado)?);
    let abre_cajon = !tarjeta && !parejo;
    let mut aviso = falta_tienda.filter(|_| !sin_ticket);
    let bytes = if sin_ticket {
        nucleo::ticket::abrir_cajon()
    } else {
        // El código de barras del ticket (para los cambios). Si no se pudo, el ticket sale sin él.
        let codigo = match con_base(&estado, |b| b.asignar_codigo_ticket(venta_id).map_err(|e| e.to_string())) {
            Ok(c) => Some(c),
            Err(e) => {
                aviso = Some(format!("El ticket salió sin su código de barras: {e}"));
                None
            }
        };
        let filas: Vec<_> = filas_regresan.iter().chain(&carrito.filas).cloned().collect();
        nucleo::ticket::ticket_venta(&tienda, &filas, cobro.total, cobro.recibido, cobro.cambio, cuando, Some(&nucleo::sesiones::nombre_completo(&sesion.usuario)), abre_cajon, codigo.as_deref())
    };
    if sin_ticket && !abre_cajon {
        // Nada que imprimir ni cajón que abrir.
        return Ok(VentaRegistrada { venta_id, total: cobro.total, recibido: cobro.recibido, cambio: cobro.cambio, aviso });
    }
    match enviar(&impresora, &estado, &bytes) {
        // 3. D23: la apertura entra al registro, solo si de verdad se mandó (con tarjeta no se abre).
        Ok(_) if abre_cajon => {
            con_base(&estado, |b| b.registrar_apertura(Autorizacion::Venta, Some(venta_id), &momento, Some(sesion.id)).map(|_| ()).map_err(|e| e.to_string()))?;
        }
        Ok(_) => {}
        Err(e) => {
            if abre_cajon {
                registrar_fallo(&estado, sesion.id, &format!("Venta #{venta_id}: {e}"));
            }
            aviso = Some(format!("La venta quedó registrada, pero {}: {e}", if sin_ticket { "no se abrió el cajón" } else { "no se imprimió el ticket" }));
        }
    }
    Ok(VentaRegistrada { venta_id, total: cobro.total, recibido: cobro.recibido, cambio: cobro.cambio, aviso })
}

/// Los tickets que se pueden cambiar: por su código de barras o, en los anteriores al código, por la
/// fecha y la hora impresas.
#[tauri::command]
fn buscar_ticket(estado: tauri::State<'_, Compartido>, codigo: Option<String>, fecha: Option<String>, hora: Option<String>) -> Result<Vec<TicketVenta>, String> {
    let sesion = sesion_con_turno(&estado)?;
    con_base(&estado, |b| match (codigo, fecha, hora) {
        (Some(c), _, _) => b.ticket_por_codigo(&c).map(|t| t.into_iter().collect()).map_err(|e| e.to_string()),
        (None, Some(f), Some(h)) => b.tickets_por_hora(sesion.usuario_id, &f, &h).map_err(|e| e.to_string()),
        _ => Err("Falta el código o la fecha y la hora del ticket.".into()),
    })
}

/// ¿Sirve este código de caja? No lo gasta: se gasta al cobrar (un cambio o un precio negativo).
#[tauri::command]
fn comprobar_codigo_caja(estado: tauri::State<'_, Compartido>, codigo: String) -> Result<(), String> {
    sesion_con_turno(&estado)?;
    con_base(&estado, |b| b.codigo_disponible(&codigo).map(|_| ()).map_err(|e| e.to_string()))
}

#[derive(Serialize)]
struct EstadoCaja {
    permisos: Vec<&'static str>,
    /// Cómo se abriría el cajón ahora: permiso, ventana_diaria o codigo.
    como_abrir: &'static str,
    /// La reserva de códigos: cuántos quedan y el último uso.
    codigos: EstadoCodigos,
    /// Con esta cantidad o menos, el botón CÓDIGOS DE CAJA avisa que quedan pocos.
    pocos_codigos: i64,
    /// Tiene "abrir caja sin límite": administra los códigos (botón CÓDIGOS DE CAJA).
    administra_codigos: bool,
    /// Ve las ventas de otros días (administradores); la empleada, solo las de hoy.
    ve_otros_dias: bool,
    /// El último corte, si nadie ha vendido después (badge de CORTE DE CAJA: "Listo $…").
    corte_listo: Option<nucleo::ventas::CorteListo>,
    /// El corte con el que empieza hoy (de hoy o del día anterior) y su verificación.
    corte_de_hoy: Option<nucleo::ventas::CorteDelDia>,
}

/// Lo que la vista necesita para el botón "Abrir caja" y el código (D21, D23).
#[tauri::command]
fn estado_caja(estado: tauri::State<'_, Compartido>) -> Result<EstadoCaja, String> {
    let sesion = estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or("No hay sesión abierta.")?;
    con_base(&estado, |b| {
        let permisos = b.permisos(sesion.usuario_id).map_err(|e| e.to_string())?;
        Ok(EstadoCaja {
            administra_codigos: permisos.contains(&nucleo::caja::Permiso::AbrirCajaSinLimite),
            pocos_codigos: POCOS_CODIGOS,
            ve_otros_dias: ve_otros_dias(b, sesion.usuario_id)?,
            corte_listo: b.corte_listo().map_err(|e| e.to_string())?,
            corte_de_hoy: b.corte_de_hoy(&Momento::ahora().fecha).map_err(|e| e.to_string())?,
            permisos: permisos.iter().map(|p| p.clave()).collect(),
            como_abrir: b.como_abrir(sesion.usuario_id, &Momento::ahora().fecha).map_err(|e| e.to_string())?.clave(),
            codigos: b.estado_codigos().map_err(|e| e.to_string())?,
        })
    })
}

/// "Abrir caja" (y Intro con el carrito vacío, D23). Si hace falta código y no viene, responde
/// `PIDE_CODIGO`. Fase 3: el cajón se abre de verdad antes de registrar; hoy se simula.
#[tauri::command]
fn abrir_caja(estado: tauri::State<'_, Compartido>, impresora: tauri::State<'_, Impresora>, codigo: Option<String>) -> Result<&'static str, String> {
    let sesion = sesion_con_turno(&estado)?;
    let momento = Momento::ahora();
    let autorizacion = con_base(&estado, |b| {
        let autorizacion = b.como_abrir(sesion.usuario_id, &momento.fecha).map_err(|e| e.to_string())?;
        if autorizacion == Autorizacion::Codigo {
            // Si no queda ningún código, ninguno va a servir: se avisa sin pedirlo.
            let codigos = b.estado_codigos().map_err(|e| e.to_string())?;
            if codigos.disponibles == 0 {
                let error = nucleo::caja::ErrorCaja::SinCodigo.to_string();
                return Err(match codigos.ultimo_uso {
                    Some(u) => format!("{error} (El último se usó el {}.)", u.en),
                    None => error,
                });
            }
            let Some(codigo) = codigo.filter(|c| !c.trim().is_empty()) else { return Err(PIDE_CODIGO.into()) };
            b.usar_codigo(&codigo, &momento, Some(sesion.id)).map_err(|e| e.to_string())?;
        }
        Ok(autorizacion)
    })?;
    if let Err(e) = enviar(&impresora, &estado, &nucleo::ticket::abrir_cajon()) {
        registrar_fallo(&estado, sesion.id, &e);
        return Err(format!("No se pudo abrir el cajón: {e}"));
    }
    con_base(&estado, |b| b.registrar_apertura(autorizacion, None, &momento, Some(sesion.id)).map_err(|e| e.to_string()))?;
    Ok(autorizacion.clave())
}

/// Los botones de la columna derecha para el usuario de la sesión (P1: configurables, como la v2).
#[tauri::command]
fn botones(estado: tauri::State<'_, Compartido>) -> Result<Vec<nucleo::botones::Boton>, String> {
    let sesion = estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or("No hay sesión abierta.")?;
    con_base(&estado, |b| b.botones_de(sesion.usuario_id).map_err(|e| e.to_string()))
}

/// La reserva de códigos de caja: los disponibles y los últimos 20 usados o retirados. Solo con
/// "abrir caja sin límite" (lo comprueba el núcleo).
#[tauri::command]
fn codigos_caja(estado: tauri::State<'_, Compartido>) -> Result<Vec<CodigoCaja>, String> {
    let sesion = estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or("No hay sesión abierta.")?;
    con_base(&estado, |b| b.codigos_caja(sesion.usuario_id, 20).map_err(|e| e.to_string()))
}

/// Agrega un código a la reserva (solo con "abrir caja sin límite"; el núcleo lo comprueba).
#[tauri::command]
fn agregar_codigo(estado: tauri::State<'_, Compartido>, codigo: String) -> Result<(), String> {
    let sesion = sesion_con_turno(&estado)?;
    con_base(&estado, |b| b.agregar_codigo(sesion.usuario_id, &codigo, &Momento::ahora(), Some(sesion.id)).map(|_| ()).map_err(|e| e.to_string()))
}

/// Retira un código disponible (p. ej. si se filtró).
#[tauri::command]
fn retirar_codigo(estado: tauri::State<'_, Compartido>, id: i64) -> Result<(), String> {
    let sesion = sesion_con_turno(&estado)?;
    con_base(&estado, |b| b.retirar_codigo(sesion.usuario_id, id, &Momento::ahora(), Some(sesion.id)).map_err(|e| e.to_string()))
}

/// Abre la sesión de esta ejecución con el usuario del sistema (el mismo que reconoce la v2).
fn abrir_sesion(base: &mut Base) -> Result<Sesion, String> {
    let datos = DatosUsuario::del_sistema();
    let (usuario_id, _nuevo) = base.asegurar_usuario(&datos).map_err(|e| e.to_string())?;
    let momento = Momento::ahora();
    let id = base
        .iniciar_sesion(usuario_id, &momento, Some(std::process::id() as i64), Some("caja v3 (prototipo)"))
        .map_err(|e| e.to_string())?;
    // D8: el último que abre se queda con la caja.
    let turno = base.tomar_turno(Some(id), &momento).map_err(|e| e.to_string())?;
    Ok(Sesion { id, usuario_id, usuario: datos.nombre_usuario, turno })
}

/// D8/D20/D23: cada `VIGILANCIA_TURNO` comprueba que esta caja sigue teniendo el turno. Si otra lo
/// tomó, cierra la sesión como "desplazada", avisa a la vista y cierra la app entera.
fn vigilar_turno(app: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(VIGILANCIA_TURNO);
        let estado = app.state::<Compartido>();
        let perdida = {
            let Ok(mut e) = estado.lock() else { return };
            let Some(sesion) = e.sesion.clone() else { return };
            let Ok(base) = &mut e.base else { return };
            match base.turno_vigente(sesion.turno) {
                Ok(true) | Err(_) => None,
                Ok(false) => {
                    let detalle = "desplazada: otra caja tomó el turno";
                    if let Err(error) = base.cerrar_sesion(sesion.id, &Momento::ahora(), Some(detalle), true) {
                        log::warn!("No se pudo cerrar la sesión desplazada {}: {error}", sesion.id);
                    }
                    e.sesion = None;
                    Some(sesion)
                }
            }
        };
        if let Some(sesion) = perdida {
            log::warn!("La sesión {} perdió el turno {}: se cierra la caja.", sesion.id, sesion.turno);
            let _ = app.emit("turno-perdido", ());
            std::thread::sleep(std::time::Duration::from_secs(4));
            app.exit(0);
            return;
        }
    });
}

/// Latido cada `LATIDO` mientras viva la app (hilo de fondo; un fallo solo se anota).
/// El respaldo del día en `respaldos/` junto a la base (`nucleo::respaldo`): al abrir la caja si hoy
/// aún no hay, y forzado tras cada corte (el día queda cerrado). En otro hilo: no detiene la ventana.
/// Un fallo solo se anota: el respaldo nunca impide vender.
fn respaldar(app: &tauri::AppHandle, forzar: bool) {
    let app = app.clone();
    std::thread::spawn(move || {
        let estado = app.state::<Compartido>();
        let Ok(e) = estado.lock() else { return };
        let Ok(base) = &e.base else { return };
        let carpeta = e.ruta.parent().map(Path::to_path_buf).unwrap_or_default().join("respaldos");
        match base.respaldo_del_dia(&carpeta, &Momento::ahora().fecha, forzar, nucleo::respaldo::DIAS_DE_RESPALDO) {
            Ok(Some(ruta)) => log::info!("Respaldo hecho: {}", ruta.display()),
            Ok(None) => {}
            Err(error) => log::error!("No se pudo hacer el respaldo: {error}"),
        }
    });
}

fn iniciar_latido(app: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(LATIDO);
        let estado = app.state::<Compartido>();
        let Ok(mut e) = estado.lock() else { return };
        let Some(sesion) = e.sesion.clone() else { return };
        if let Ok(base) = &mut e.base {
            if let Err(error) = base.latido(sesion.id, &Momento::ahora()) {
                log::warn!("No se pudo registrar el latido de la sesión {}: {error}", sesion.id);
            }
        }
    });
}

#[derive(Serialize)]
struct Denominacion {
    tipo: &'static str,
    valor: f64,
    texto: String,
}

/// Las denominaciones del corte de caja, en orden (billetes y monedas).
#[tauri::command]
fn denominaciones() -> Vec<Denominacion> {
    nucleo::corte::DENOMINACIONES
        .iter()
        .map(|&(tipo, valor)| Denominacion { tipo, valor, texto: nucleo::corte::texto_denominacion(valor) })
        .collect()
}

/// Corte de caja, paso 1 (como la v2): se abre el cajón para contar el cambio. La apertura entra al
/// registro como "corte" aunque luego se cancele. Fase 3: el cajón real; hoy, simulado.
#[tauri::command]
fn abrir_caja_para_corte(estado: tauri::State<'_, Compartido>, impresora: tauri::State<'_, Impresora>) -> Result<Option<String>, String> {
    let sesion = sesion_con_turno(&estado)?;
    // Como la v2: si el cajón no se abre, queda el evento y el corte sigue (se puede contar igual).
    if let Err(e) = enviar(&impresora, &estado, &nucleo::ticket::abrir_cajon()) {
        registrar_fallo(&estado, sesion.id, &format!("Corte de caja: {e}"));
        return Ok(Some(format!("No se pudo abrir el cajón: {e}")));
    }
    con_base(&estado, |b| {
        b.registrar_apertura(Autorizacion::Corte, None, &Momento::ahora(), Some(sesion.id)).map(|_| None).map_err(|e| e.to_string())
    })
}

/// Corte de caja, paso 2: con lo que se deja de cambio (lo escrito para cada denominación, vacío =
/// 0). Desde aquí VENTAS REALIZADAS de hoy empieza con ese cambio. Devuelve el resumen.
#[tauri::command]
fn hacer_corte(app: tauri::AppHandle, estado: tauri::State<'_, Compartido>, impresora: tauri::State<'_, Impresora>, cantidades: Vec<String>) -> Result<String, String> {
    let cambio = nucleo::corte::leer_cambio(&cantidades)?;
    let sesion = sesion_con_turno(&estado)?;
    let cuando = chrono::Local::now().naive_local();
    con_base(&estado, |b| b.registrar_corte(&cambio, &Momento::ahora(), Some(sesion.id)).map(|_| ()).map_err(|e| e.to_string()))?;
    let resumen = nucleo::corte::resumen_del_cambio(&cambio);
    respaldar(&app, true);
    // El ticket del corte (como la v2: si falla, el corte ya quedó hecho; solo se avisa).
    let (tienda, _) = tienda_o_aviso(&carpeta_datos(&estado)?);
    match enviar(&impresora, &estado, &nucleo::ticket::ticket_corte(&tienda, &cambio, Some(&sesion.usuario), cuando)) {
        Ok(_) => Ok(resumen),
        Err(e) => Ok(format!("{resumen}. (No se imprimió el ticket del corte: {e})")),
    }
}

// ---- IMPRIMIR CÓDIGOS: etiquetas en la NIIMBOT (como imprimir_varios_codigos de la v2) ----------

type Etiquetadora = Arc<etiquetadora::Etiquetadora>;

#[derive(serde::Deserialize)]
struct RenglonEtiqueta {
    codigo: String,
    /// Para un código nuevo: el producto (del catálogo o escrito) y su precio.
    producto_id: Option<i64>,
    producto: String,
    precio: String,
    piezas: usize,
}

#[derive(Serialize)]
struct EtiquetasImpresas {
    etiquetas: usize,
    piezas: usize,
    nuevos: usize,
    simulada: bool,
}

/// Registra los códigos nuevos (si falla, no se imprime nada: así no salen etiquetas que el escáner
/// no reconocería), arma las etiquetas de 4 piezas con la leyenda del precio, las imprime (en otro
/// hilo: tarda) y deja constancia de cada código impreso.
#[tauri::command]
async fn imprimir_codigos(
    estado: tauri::State<'_, Compartido>,
    etiquetadora: tauri::State<'_, Etiquetadora>,
    renglones: Vec<RenglonEtiqueta>,
) -> Result<EtiquetasImpresas, String> {
    use nucleo::etiqueta::{leyenda_con_precio, repartir_en_etiquetas};
    let sesion = estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or("No hay sesión abierta.")?;
    if renglones.is_empty() {
        return Err("No hay códigos para imprimir.".into());
    }
    // 1. Validar y averiguar el precio de cada código (registrado: el de la base; nuevo: el escrito).
    let mut lista: Vec<(String, f64, usize)> = Vec::new();
    let mut nuevos: Vec<(&RenglonEtiqueta, f64)> = Vec::new();
    for r in &renglones {
        let codigo = r.codigo.trim().to_string();
        if !(1..=99).contains(&r.piezas) {
            return Err(format!("Las piezas de {codigo} deben estar entre 1 y 99."));
        }
        nucleo::etiqueta::code128(&codigo)?;
        let registrado = con_base(&estado, |b| b.buscar_codigo(&codigo).map_err(|e| e.to_string()))?;
        let precio = match registrado {
            Some(c) => c.precio,
            None => {
                if codigo.chars().count() > MAX_LARGO_CODIGO {
                    return Err(format!("El código {codigo} debe tener como máximo {MAX_LARGO_CODIGO} caracteres."));
                }
                if r.producto_id.is_none() && r.producto.trim().is_empty() {
                    return Err(format!("Falta el producto del código nuevo {codigo}."));
                }
                let p = leer_precio(&r.precio)?;
                nuevos.push((r, p));
                p
            }
        };
        lista.push((codigo, precio, r.piezas));
    }
    // La NIIMBOT casi siempre está apagada: si es la real y no está, se avisa SIN registrar nada.
    etiquetadora.lista()?;
    // 2. Registrar los nuevos.
    con_base(&estado, |b| {
        for (r, precio) in &nuevos {
            let producto_id = producto_para(b, r.producto_id, &r.producto, sesion.id)?;
            b.registrar_codigo(r.codigo.trim(), producto_id, *precio, Some(sesion.id)).map_err(|e| format!("No se pudo registrar {}: {e}. No se imprimió nada.", r.codigo.trim()))?;
        }
        Ok(())
    })?;
    // 3. Las etiquetas.
    let piezas: Vec<(&str, usize)> = lista.iter().map(|(c, _, n)| (c.as_str(), *n)).collect();
    let leyendas: Vec<(String, String)> = lista.iter().map(|(c, p, _)| (c.clone(), leyenda_con_precio(c, *p))).collect();
    let leyendas_ref: Vec<(&str, &str)> = leyendas.iter().map(|(c, l)| (c.as_str(), l.as_str())).collect();
    let repartidas = repartir_en_etiquetas(&piezas);
    // Con los márgenes guardados; la última (la que se corta) con los códigos más arriba.
    let ajuste = ajuste_guardado(&carpeta_datos(&estado)?);
    let mapas = nucleo::etiqueta::etiquetas_de_una_impresion(&repartidas, &leyendas_ref, ajuste.margenes, ajuste.subir_al_corte)?;
    // 4. Imprimir sin bloquear la vista.
    let (e, carpeta) = (etiquetadora.inner().clone(), carpeta_datos(&estado)?);
    let simulada = !e.es_real();
    tauri::async_runtime::spawn_blocking(move || e.imprimir(&mapas, &carpeta))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("Los códigos quedaron registrados, pero no se pudieron imprimir: {e}"))?;
    // 5. Constancia: en cuántas etiquetas salió cada código y cuántas piezas.
    let momento = Momento::ahora();
    con_base(&estado, |b| {
        for (codigo, _, n) in &lista {
            let en = repartidas.iter().filter(|e| e.iter().any(|c| *c == Some(codigo.as_str()))).count();
            b.registrar_impresion(codigo, en, *n, &momento, Some(sesion.id)).map_err(|e| e.to_string())?;
        }
        Ok(())
    })?;
    Ok(EtiquetasImpresas { etiquetas: repartidas.len(), piezas: piezas.iter().map(|(_, n)| n).sum(), nuevos: nuevos.len(), simulada })
}

#[tauri::command]
fn estado_etiquetadora(etiquetadora: tauri::State<'_, Etiquetadora>) -> etiquetadora::EstadoEtiquetadora {
    etiquetadora.estado()
}

#[tauri::command]
fn etiquetadora_real(etiquetadora: tauri::State<'_, Etiquetadora>, activar: bool) -> etiquetadora::EstadoEtiquetadora {
    etiquetadora.activar(activar);
    etiquetadora.estado()
}

// ---- MÁRGENES DE LAS ETIQUETAS -----------------------------------------------------------------
// El rollo no siempre entra derecho y la impresión sale cargada a un lado: se corrige con los
// márgenes de cada lado (Imprimir códigos → Márgenes). Además, la última etiqueta de cada impresión
// (la que se corta del rollo) lleva los códigos un poco más arriba. Son de la etiquetadora, no de
// cada cuenta: se guardan en `etiquetadora.json`, junto a la base.

const MM_POR_PX: f64 = 1.0 / nucleo::etiqueta::PX_POR_MM as f64;

fn mm_a_px(mm: f64) -> Result<usize, String> {
    if !mm.is_finite() || mm < 0.0 {
        return Err("Los márgenes van de 0 en adelante.".into());
    }
    Ok((mm * nucleo::etiqueta::PX_POR_MM as f64).round() as usize)
}

/// Los márgenes en milímetros, de la etiqueta como sale de la impresora (ver `etiqueta::Margenes`).
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
struct MargenesMm {
    arriba: f64,
    derecha: f64,
    abajo: f64,
    izquierda: f64,
}

/// Lo que se guarda (y lo que edita la vista).
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
struct AjusteEtiquetas {
    margenes_mm: MargenesMm,
    /// Cuánto suben los códigos en la última etiqueta (la que se corta).
    subir_al_corte_mm: f64,
}

/// En píxeles y revisado: los márgenes y cuánto subir al corte.
struct AjustePx {
    margenes: nucleo::etiqueta::Margenes,
    subir_al_corte: usize,
}

impl AjusteEtiquetas {
    fn de(a: &AjustePx) -> Self {
        let mm = |px: usize| px as f64 * MM_POR_PX;
        let m = a.margenes;
        Self { margenes_mm: MargenesMm { arriba: mm(m.arriba), derecha: mm(m.derecha), abajo: mm(m.abajo), izquierda: mm(m.izquierda) }, subir_al_corte_mm: mm(a.subir_al_corte) }
    }
    fn en_px(&self) -> Result<AjustePx, String> {
        let m = &self.margenes_mm;
        let margenes = nucleo::etiqueta::Margenes { arriba: mm_a_px(m.arriba)?, derecha: mm_a_px(m.derecha)?, abajo: mm_a_px(m.abajo)?, izquierda: mm_a_px(m.izquierda)? };
        margenes.validar()?;
        let subir_al_corte = mm_a_px(self.subir_al_corte_mm)?;
        if subir_al_corte > nucleo::etiqueta::MARGEN_MAXIMO_PX {
            return Err(format!("La última etiqueta puede subir {} mm como máximo.", nucleo::etiqueta::MARGEN_MAXIMO_PX as f64 * MM_POR_PX));
        }
        margenes.al_corte(subir_al_corte).validar().map_err(|e| format!("En la última etiqueta: {e}"))?;
        Ok(AjustePx { margenes, subir_al_corte })
    }
}

fn ajuste_de_la_tienda() -> AjustePx {
    AjustePx { margenes: nucleo::etiqueta::MARGENES_TIENDA, subir_al_corte: nucleo::etiqueta::SUBIR_AL_CORTE_TIENDA }
}

fn ruta_etiquetadora(carpeta: &Path) -> PathBuf {
    carpeta.join("etiquetadora.json")
}

/// El guardado; sin archivo (o si no sirve), el de la tienda.
fn ajuste_guardado(carpeta: &Path) -> AjustePx {
    std::fs::read_to_string(ruta_etiquetadora(carpeta))
        .ok()
        .and_then(|t| serde_json::from_str::<AjusteEtiquetas>(&t).ok())
        .and_then(|a| a.en_px().ok())
        .unwrap_or_else(ajuste_de_la_tienda)
}

#[derive(Serialize)]
struct EditorMargenes {
    ajuste: AjusteEtiquetas,
    /// El de la tienda (para "Volver a los de siempre").
    inicial: AjusteEtiquetas,
    maximo_mm: f64,
}

#[tauri::command]
fn margenes_etiqueta(estado: tauri::State<'_, Compartido>) -> Result<EditorMargenes, String> {
    Ok(EditorMargenes {
        ajuste: AjusteEtiquetas::de(&ajuste_guardado(&carpeta_datos(&estado)?)),
        inicial: AjusteEtiquetas::de(&ajuste_de_la_tienda()),
        maximo_mm: nucleo::etiqueta::MARGEN_MAXIMO_PX as f64 * MM_POR_PX,
    })
}

#[tauri::command]
fn guardar_margenes_etiqueta(estado: tauri::State<'_, Compartido>, ajuste: AjusteEtiquetas) -> Result<AjusteEtiquetas, String> {
    let guardado = AjusteEtiquetas::de(&ajuste.en_px()?);
    let ruta = ruta_etiquetadora(&carpeta_datos(&estado)?);
    // Escritura atómica: primero a un temporal y luego se renombra.
    let temporal = ruta.with_extension("json.tmp");
    let texto = serde_json::to_vec_pretty(&guardado).map_err(|e| e.to_string())?;
    std::fs::write(&temporal, texto).map_err(|e| format!("No se pudieron guardar los márgenes: {e}"))?;
    std::fs::rename(&temporal, &ruta).map_err(|e| format!("No se pudieron guardar los márgenes: {e}"))?;
    Ok(guardado)
}

/// La etiqueta de muestra (4 piezas de un código de 6, el más largo que se registra); `al_corte`:
/// como la última de una impresión.
fn etiqueta_de_muestra(ajuste: &AjusteEtiquetas, al_corte: bool) -> Result<nucleo::etiqueta::Mapa, String> {
    use nucleo::etiqueta::{ACOMODO, Acomodo, PIEZAS_POR_ETIQUETA, etiqueta_vertical_de, leyenda_con_precio};
    let a = ajuste.en_px()?;
    let margenes = if al_corte { a.margenes.al_corte(a.subir_al_corte) } else { a.margenes };
    let leyenda = leyenda_con_precio("PRUEBA", 200.0);
    etiqueta_vertical_de(&[Some("PRUEBA"); PIEZAS_POR_ETIQUETA], &[("PRUEBA", leyenda.as_str())], Acomodo { margenes, ..ACOMODO })
}

/// La vista previa: los puntos negros de la etiqueta tal como sale, renglón por renglón (8 por byte).
#[derive(Serialize)]
struct MuestraEtiqueta {
    ancho: usize,
    alto: usize,
    puntos: Vec<u8>,
}

#[tauri::command]
fn muestra_etiqueta(ajuste: AjusteEtiquetas, al_corte: bool) -> Result<MuestraEtiqueta, String> {
    let m = etiqueta_de_muestra(&ajuste, al_corte)?;
    let por_renglon = m.ancho.div_ceil(8);
    let mut puntos = vec![0u8; por_renglon * m.alto];
    for y in 0..m.alto {
        for x in 0..m.ancho {
            if m.en(x, y) {
                puntos[y * por_renglon + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    Ok(MuestraEtiqueta { ancho: m.ancho, alto: m.alto, puntos })
}

/// Etiquetas de prueba con este ajuste (aún sin guardar), para ver cómo salen en el rollo: una
/// intermedia y la del corte, o solo la del corte.
#[tauri::command]
async fn imprimir_muestra_etiqueta(estado: tauri::State<'_, Compartido>, etiquetadora: tauri::State<'_, Etiquetadora>, ajuste: AjusteEtiquetas, con_intermedia: bool) -> Result<(), String> {
    let mut mapas = Vec::new();
    if con_intermedia {
        mapas.push(etiqueta_de_muestra(&ajuste, false)?);
    }
    mapas.push(etiqueta_de_muestra(&ajuste, true)?);
    etiquetadora.lista()?;
    let (e, carpeta) = (etiquetadora.inner().clone(), carpeta_datos(&estado)?);
    tauri::async_runtime::spawn_blocking(move || e.imprimir(&mapas, &carpeta)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn estado_impresora(impresora: tauri::State<'_, Impresora>) -> impresora::EstadoImpresora {
    impresora.estado()
}

/// Enciende o apaga la impresora real (mientras la v2 sea la oficial, apagada: simulada).
#[tauri::command]
fn impresora_real(impresora: tauri::State<'_, Impresora>, activar: bool) -> impresora::EstadoImpresora {
    impresora.activar(activar);
    impresora.estado()
}

/// La empleada verifica el corte con el que empieza el día: `contado` vacío = cuadra (contó lo
/// esperado). Devuelve el evento que quedó en VENTAS REALIZADAS.
#[tauri::command]
fn verificar_corte(estado: tauri::State<'_, Compartido>, corte_id: i64, contado: String) -> Result<String, String> {
    let sesion = estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or("No hay sesión abierta.")?;
    con_base(&estado, |b| {
        let hoy = Momento::ahora();
        let corte = b.corte_de_hoy(&hoy.fecha).map_err(|e| e.to_string())?.filter(|c| c.id == corte_id).ok_or("Ese corte ya no es el de hoy.")?;
        let contado = if contado.trim().is_empty() {
            corte.esperado
        } else {
            nucleo::leer_monto(&contado).ok_or("Escribe cuánto dinero hay en la caja, por ejemplo 1030 o 1,030.50.")?
        };
        b.verificar_corte(corte_id, contado, &hoy, Some(sesion.id)).map_err(|e| e.to_string())
    })
}

// ---- Códigos de barras (como la v2: registrar al escanear, ver y editar) -----------------------

/// Largo máximo de un código ESCRITO a mano (lo que cabe en las etiquetas que imprime la caja). Un
/// código escaneado de fábrica (EAN-13…) se registra tal cual; uno viejo más largo se puede dejar.
const MAX_LARGO_CODIGO: usize = 6;

/// Precio de venta como lo pide la v2 (`leer_precio`): número >= 0.
fn leer_precio(texto: &str) -> Result<f64, String> {
    match nucleo::leer_monto(texto) {
        None if texto.trim().is_empty() => Err("Escriba el precio de venta (solo números y, si hace falta, punto decimal).".into()),
        None => Err("Escriba el precio de venta (solo números y, si hace falta, punto decimal).".into()),
        Some(p) if p < 0.0 => Err("El precio de venta debe ser mayor o igual a cero.".into()),
        Some(p) => Ok(p),
    }
}

#[derive(Serialize)]
struct ListaCodigos {
    codigos: Vec<nucleo::CodigoBarras>,
    total: usize,
}

/// VER CÓDIGOS: los registrados, filtrados por código o producto (sin acentos), y cuántos hay.
#[tauri::command]
fn codigos_barras(estado: tauri::State<'_, Compartido>, filtro: String) -> Result<ListaCodigos, String> {
    con_base(&estado, |b| {
        let total = b.codigos("").map_err(|e| e.to_string())?.len();
        let codigos = if filtro.trim().is_empty() { b.codigos("") } else { b.codigos(&filtro) }.map_err(|e| e.to_string())?;
        Ok(ListaCodigos { codigos, total })
    })
}

/// El producto del catálogo para un código: el elegido de la lista o, si se escribió uno que no
/// está, se agrega al catálogo (con el formato de nombre de la v2).
fn producto_para(b: &mut Base, producto_id: Option<i64>, nombre: &str, sesion_id: i64) -> Result<i64, String> {
    if let Some(id) = producto_id {
        return Ok(id);
    }
    // El catálogo guarda los nombres en minúsculas (como la v2); el formato es solo para mostrar.
    let nombre = nombre.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    if let Some(p) = b.productos().map_err(|e| e.to_string())?.into_iter().find(|p| p.nombre.to_lowercase() == nombre) {
        return Ok(p.id);
    }
    b.agregar_producto(&nombre, Some(sesion_id)).map_err(|e| e.to_string())
}

/// Registra un código escaneado que no estaba (como la v2: producto y precio de venta). Devuelve el
/// registro para agregarlo al carrito.
#[tauri::command]
fn registrar_codigo(estado: tauri::State<'_, Compartido>, codigo: String, producto_id: Option<i64>, producto: String, precio: String) -> Result<nucleo::CodigoBarras, String> {
    let sesion = estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or("No hay sesión abierta.")?;
    let precio = leer_precio(&precio)?;
    if producto_id.is_none() && producto.trim().is_empty() {
        return Err("Elija o escriba el producto.".into());
    }
    con_base(&estado, |b| {
        let producto_id = producto_para(b, producto_id, &producto, sesion.id)?;
        b.registrar_codigo(&codigo, producto_id, precio, Some(sesion.id)).map_err(|e| e.to_string())?;
        b.buscar_codigo(&codigo).map_err(|e| e.to_string())?.ok_or_else(|| "No se encontró el código recién registrado.".into())
    })
}

/// Edita un código registrado: su texto, su producto o su precio (como "Editar..." de la v2). Exige
/// el permiso "Editar códigos".
#[tauri::command]
fn actualizar_codigo(
    estado: tauri::State<'_, Compartido>,
    id: i64,
    codigo: String,
    producto_id: Option<i64>,
    producto: String,
    precio: String,
) -> Result<(), String> {
    let sesion = estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or("No hay sesión abierta.")?;
    let precio = leer_precio(&precio)?;
    let codigo = codigo.trim().to_string();
    con_base(&estado, |b| {
        // Solo con el permiso "Editar códigos", que se da a cada persona a mano (ni DEFAULT ni ser
        // desarrollador lo incluyen).
        if !b.tiene_permiso(sesion.usuario_id, nucleo::caja::Permiso::EditarCodigos).map_err(|e| e.to_string())? {
            return Err("Necesitas el permiso «Editar códigos» para cambiar un código de barras. Pídeselo a un desarrollador.".into());
        }
        let anterior = b.codigos("").map_err(|e| e.to_string())?.into_iter().find(|c| c.id == id).ok_or("Ese código ya no existe.")?;
        if codigo.is_empty() {
            return Err("Escriba el código.".into());
        }
        // Un código viejo más largo que lo que se imprime se puede dejar como está; uno nuevo no.
        if codigo != anterior.codigo && codigo.chars().count() > MAX_LARGO_CODIGO {
            return Err(format!("El código debe tener como máximo {MAX_LARGO_CODIGO} caracteres."));
        }
        let producto_id = producto_para(b, producto_id, &producto, sesion.id)?;
        match b.actualizar_codigo(id, &codigo, producto_id, precio, Some(sesion.id)) {
            Ok(true) => Ok(()),
            Ok(false) => Err("Ese código ya no existe.".into()),
            Err(nucleo::ErrorCatalogo::CodigoDuplicado) => Err(format!("Ya hay otro código registrado como «{codigo}».")),
            Err(e) => Err(e.to_string()),
        }
    })
}

// ---- Catálogo (AUTOCOMPLETADO, como la v2) y su corrector ortográfico -------------------------

#[derive(Serialize)]
struct ProductoCatalogo {
    id: i64,
    nombre: String,
    /// Códigos de barras que lo usan (con alguno no se puede eliminar).
    codigos: i64,
}

/// Todo el catálogo, con cuántos códigos usa cada producto.
#[tauri::command]
fn catalogo(estado: tauri::State<'_, Compartido>) -> Result<Vec<ProductoCatalogo>, String> {
    con_base(&estado, |b| {
        let productos = b.productos().map_err(|e| e.to_string())?;
        productos
            .into_iter()
            .map(|p| Ok(ProductoCatalogo { codigos: b.codigos_del_producto(p.id).map_err(|e| e.to_string())?, id: p.id, nombre: p.nombre }))
            .collect()
    })
}

/// La sugerencia del corrector para un nombre (en minúsculas), o nada.
#[tauri::command]
fn sugerir_nombre(estado: tauri::State<'_, Compartido>, nombre: String) -> Result<Option<String>, String> {
    con_base(&estado, |b| Ok(b.corrector().map_err(|e| e.to_string())?.sugerir(&nombre)))
}

/// Nombre limpio como lo guarda el catálogo: minúsculas y un espacio entre palabras.
fn nombre_de_catalogo(nombre: &str) -> String {
    nombre.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

#[derive(Serialize)]
#[serde(tag = "resultado")]
enum CambioCatalogo {
    Hecho { id: i64 },
    /// Ya hay un producto con ese nombre: se puede unir.
    YaExiste { id: i64, nombre: String },
}

fn ya_existe(b: &Base, nombre: &str, salvo: Option<i64>) -> Result<Option<nucleo::Producto>, String> {
    Ok(b.productos().map_err(|e| e.to_string())?.into_iter().find(|p| Some(p.id) != salvo && p.nombre.to_lowercase() == nombre))
}

#[tauri::command]
fn agregar_producto(estado: tauri::State<'_, Compartido>, nombre: String) -> Result<CambioCatalogo, String> {
    let sesion = estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or("No hay sesión abierta.")?;
    let nombre = nombre_de_catalogo(&nombre);
    con_base(&estado, |b| {
        if let Some(p) = ya_existe(b, &nombre, None)? {
            return Ok(CambioCatalogo::YaExiste { id: p.id, nombre: p.nombre });
        }
        Ok(CambioCatalogo::Hecho { id: b.agregar_producto(&nombre, Some(sesion.id)).map_err(|e| e.to_string())? })
    })
}

/// Cambia el nombre de un producto. Con `recordar`, las palabras corregidas a mano se recuerdan
/// para sugerirlas después ("bycker" → "biker").
#[tauri::command]
fn renombrar_producto(estado: tauri::State<'_, Compartido>, id: i64, nombre: String, recordar: bool) -> Result<CambioCatalogo, String> {
    let sesion = estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or("No hay sesión abierta.")?;
    let nombre = nombre_de_catalogo(&nombre);
    con_base(&estado, |b| {
        if let Some(p) = ya_existe(b, &nombre, Some(id))? {
            return Ok(CambioCatalogo::YaExiste { id: p.id, nombre: p.nombre });
        }
        let antes = b.productos().map_err(|e| e.to_string())?.into_iter().find(|p| p.id == id).ok_or("Ese producto ya no existe.")?;
        b.editar_producto(id, &nombre, Some(sesion.id)).map_err(|e| e.to_string())?;
        if recordar {
            let aprendidas = nucleo::corrector::correcciones_de(&antes.nombre, &nombre);
            b.recordar_correcciones(&aprendidas, Some(sesion.id)).map_err(|e| e.to_string())?;
        }
        Ok(CambioCatalogo::Hecho { id })
    })
}

/// Une dos productos (los códigos de `origen` pasan a `destino`).
#[tauri::command]
fn unir_productos(estado: tauri::State<'_, Compartido>, origen: i64, destino: i64) -> Result<(), String> {
    let sesion = estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or("No hay sesión abierta.")?;
    if origen == destino {
        return Err("Es el mismo producto.".into());
    }
    con_base(&estado, |b| b.unir_productos(origen, destino, Some(sesion.id)).map_err(|e| e.to_string()))
}

#[tauri::command]
fn eliminar_producto(estado: tauri::State<'_, Compartido>, id: i64) -> Result<bool, String> {
    con_base(&estado, |b| b.eliminar_producto(id))
}

/// Los productos con una sugerencia del corrector (Revisar ortografía).
#[tauri::command]
fn revisar_catalogo(estado: tauri::State<'_, Compartido>) -> Result<Vec<nucleo::corrector::Sugerencia>, String> {
    con_base(&estado, |b| b.revisar_catalogo().map_err(|e| e.to_string()))
}

#[tauri::command]
fn correcciones(estado: tauri::State<'_, Compartido>) -> Result<Vec<nucleo::corrector::Correccion>, String> {
    con_base(&estado, |b| b.correcciones().map_err(|e| e.to_string()))
}

#[tauri::command]
fn olvidar_correccion(estado: tauri::State<'_, Compartido>, incorrecta: String) -> Result<bool, String> {
    con_base(&estado, |b| b.olvidar_correccion(&incorrecta).map_err(|e| e.to_string()))
}

// ---- Administración de botones (solo desarrollador; como admin_botones de la v2) ---------------

/// La sesión, si su usuario es desarrollador.
fn sesion_desarrollador(estado: &tauri::State<'_, Compartido>) -> Result<Sesion, String> {
    let sesion = estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or("No hay sesión abierta.")?;
    let es = con_base(estado, |b| {
        Ok(b.permisos(sesion.usuario_id).map_err(|e| e.to_string())?.contains(&nucleo::caja::Permiso::Desarrollador))
    })?;
    if es { Ok(sesion) } else { Err("Solo un desarrollador puede usar la administración.".into()) }
}

/// Grabaciones, exportar e información del DVR: solo los dueños ("abrir caja sin límite") y
/// quien desarrolla. El vivo lo puede ver cualquiera con sesión (las empleadas).
fn sesion_grabaciones(estado: &tauri::State<'_, Compartido>) -> Result<Sesion, String> {
    use nucleo::caja::Permiso;
    let sesion = estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or("No hay sesión abierta.")?;
    let permisos = con_base(estado, |b| b.permisos(sesion.usuario_id).map_err(|e| e.to_string()))?;
    if permisos.contains(&Permiso::AbrirCajaSinLimite) || permisos.contains(&Permiso::Desarrollador) {
        Ok(sesion)
    } else {
        Err("Las grabaciones solo las pueden ver los dueños.".into())
    }
}

fn sesion_abierta(estado: &tauri::State<'_, Compartido>) -> Result<Sesion, String> {
    estado.lock().map_err(|e| e.to_string())?.sesion.clone().ok_or_else(|| "No hay sesión abierta.".into())
}

#[derive(Serialize)]
struct MatrizBotones {
    botones: Vec<nucleo::botones::BotonAdmin>,
    usuarios: Vec<nucleo::botones::UsuarioBotones>,
}

#[tauri::command]
fn botones_admin(estado: tauri::State<'_, Compartido>) -> Result<MatrizBotones, String> {
    sesion_desarrollador(&estado)?;
    con_base(&estado, |b| {
        Ok(MatrizBotones {
            botones: b.botones_admin().map_err(|e| e.to_string())?,
            usuarios: b.usuarios_botones(&Base::usuarios_del_equipo()).map_err(|e| e.to_string())?,
        })
    })
}

#[tauri::command]
fn poner_visible(estado: tauri::State<'_, Compartido>, boton: i64, usuario: Option<i64>, nombre: String, visible: bool) -> Result<(), String> {
    sesion_desarrollador(&estado)?;
    con_base(&estado, |b| {
        // Un usuario de esta PC que todavía no abre la caja se registra aquí (y recibe la plantilla,
        // como cualquier usuario nuevo); luego se aplica el cambio.
        let usuario = match usuario {
            Some(id) => id,
            None => b.usuario_de_este_equipo(&nombre).map_err(|e| e.to_string())?.0,
        };
        b.poner_visible(boton, usuario, visible).map_err(|e| e.to_string())
    })
}

#[tauri::command]
fn poner_activo(estado: tauri::State<'_, Compartido>, boton: i64, activo: bool) -> Result<(), String> {
    sesion_desarrollador(&estado)?;
    con_base(&estado, |b| b.poner_activo(boton, activo).map_err(|e| e.to_string()))
}

#[tauri::command]
fn ordenar_botones(estado: tauri::State<'_, Compartido>, ids: Vec<i64>) -> Result<(), String> {
    sesion_desarrollador(&estado)?;
    con_base(&estado, |b| b.ordenar_botones(&ids).map_err(|e| e.to_string()))
}

#[tauri::command]
fn editar_boton(estado: tauri::State<'_, Compartido>, boton: i64, etiqueta: String, accion: String) -> Result<(), String> {
    sesion_desarrollador(&estado)?;
    con_base(&estado, |b| b.editar_boton(boton, &etiqueta, &accion).and_then(|ok| if ok { Ok(()) } else { Err("Ese botón ya no existe.".into()) }))
}

#[tauri::command]
fn crear_boton(estado: tauri::State<'_, Compartido>, etiqueta: String, accion: String) -> Result<i64, String> {
    sesion_desarrollador(&estado)?;
    con_base(&estado, |b| b.crear_boton(&etiqueta, &accion))
}

/// Prueba de pasar al frente sin el escáner: espera 5 s (para cambiar a otra ventana) y lo intenta.
#[tauri::command]
async fn probar_al_frente(app: tauri::AppHandle) -> Result<&'static str, String> {
    tauri::async_runtime::spawn_blocking(move || {
        std::thread::sleep(std::time::Duration::from_secs(5));
        escaner::pasar_al_frente(&app)
    })
    .await
    .map_err(|e| e.to_string())
}

// ---- Actualizar desde las Releases de GitHub (ver `actualizador`) -------------------------------

#[tauri::command]
async fn buscar_actualizacion(app: tauri::AppHandle, estado: tauri::State<'_, Compartido>) -> Result<actualizador::Busqueda, String> {
    sesion_desarrollador(&estado)?;
    let actual = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || actualizador::buscar(&actual)).await.map_err(|e| e.to_string())?
}

/// Vuelve a buscar (no se fía de direcciones que vengan de la interfaz) e instala esa versión.
#[tauri::command]
async fn instalar_actualizacion(app: tauri::AppHandle, estado: tauri::State<'_, Compartido>, version: String) -> Result<String, String> {
    sesion_desarrollador(&estado)?;
    if cfg!(debug_assertions) {
        return Err("Esta es la versión de desarrollo: la actualización sólo se instala desde la caja instalada.".into());
    }
    let actual = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let nueva = actualizador::buscar(&actual)?.nueva.ok_or("Ya no hay una versión más nueva que instalar.")?;
        if nueva.version != version {
            return Err(format!("En GitHub ahora la más nueva es la {}: vuelve a buscar.", nueva.version));
        }
        actualizador::instalar(&nueva)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Cambiar de usuario en TODO el sistema operativo (no toca la sesión de la caja): primero la
/// pantalla de inicio de GDM sin cerrar la sesión actual (`gdmflexiserver`, como "Cambiar de
/// usuario" de GNOME); si no se puede, cierra la sesión del sistema para que el otro entre en la suya.
/// Si el otro usuario abre la caja, toma el turno y esta se cierra sola como "desplazada" (D8).
#[tauri::command]
async fn cambiar_usuario_sistema() -> Result<&'static str, String> {
    tauri::async_runtime::spawn_blocking(|| {
        use std::process::Command;
        let fallo_gdm = match Command::new("gdmflexiserver").status() {
            Ok(s) if s.success() => return Ok("cambio"),
            Ok(s) => format!("gdmflexiserver terminó con {s}"),
            Err(e) => format!("gdmflexiserver: {e}"),
        };
        log::warn!("No se pudo pasar a la pantalla de inicio ({fallo_gdm}); se cierra la sesión del sistema.");
        match Command::new("gnome-session-quit").args(["--logout", "--no-prompt"]).status() {
            Ok(s) if s.success() => Ok("cierre"),
            Ok(s) => Err(format!("No se pudo cambiar de usuario ({fallo_gdm}) ni cerrar la sesión (gnome-session-quit terminó con {s}).")),
            Err(e) => Err(format!("No se pudo cambiar de usuario ({fallo_gdm}) ni cerrar la sesión: {e}")),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Cómo arranca la caja en esta PC (Desarrollador → Arranque).
#[tauri::command]
fn arranque(estado: tauri::State<'_, Compartido>) -> Result<arranque::Arranque, String> {
    Ok(arranque::leer(&carpeta_datos(&estado)?))
}

#[tauri::command]
fn guardar_arranque(estado: tauri::State<'_, Compartido>, ajuste: arranque::Arranque) -> Result<(), String> {
    sesion_desarrollador(&estado)?;
    arranque::guardar(&carpeta_datos(&estado)?, &ajuste)
}

/// Tras instalar: cierra y vuelve a abrir la caja con el programa nuevo.
#[tauri::command]
fn reiniciar_caja(app: tauri::AppHandle) {
    app.restart();
}

// ---- Cámaras (fase 5, crate `camaras`) ---------------------------------------------------------

/// Cancela la "Información del DVR" en curso.
static CANCELAR_INFO_DVR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Serialize, Clone)]
struct AvanceInfoDvr {
    hecho: usize,
    total: usize,
    paso: String,
}

/// "Información del DVR": consultas una por una por el embudo, con avance (`info-dvr-avance`).
/// Toma el DVR solo mientras dura (candado en la carpeta compartida, credenciales en `dvr.env`).
#[tauri::command]
async fn info_dvr(app: tauri::AppHandle, estado: tauri::State<'_, Compartido>) -> Result<Vec<camaras::informe::Seccion>, String> {
    sesion_grabaciones(&estado)?;
    CANCELAR_INFO_DVR.store(false, std::sync::atomic::Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || {
        let embudo = app.state::<camaras_caja::Camaras>().embudo(&carpeta_compartida())?;
        let total = camaras::informe::pasos();
        let crudo = camaras::informe::recolectar(&embudo, &CANCELAR_INFO_DVR, |hecho, paso| {
            let _ = app.emit("info-dvr-avance", AvanceInfoDvr { hecho, total, paso: paso.to_string() });
        })
        .map_err(|e| e.to_string())?;
        Ok(camaras::informe::armar(&crudo, chrono::Local::now().naive_local()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn cancelar_info_dvr() {
    CANCELAR_INFO_DVR.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Días del mes con grabación (para marcar el calendario).
#[tauri::command]
async fn camaras_dias(app: tauri::AppHandle, estado: tauri::State<'_, Compartido>, anio: i32, mes: u32) -> Result<camaras::grabaciones::Mes, String> {
    sesion_grabaciones(&estado)?;
    tauri::async_runtime::spawn_blocking(move || camaras_caja::dias(&app.state::<camaras_caja::Camaras>(), &carpeta_compartida(), anio, mes))
        .await
        .map_err(|e| e.to_string())?
}

/// Los tramos con grabación de cada canal en un día (`AAAA-MM-DD`).
#[tauri::command]
async fn camaras_dia(app: tauri::AppHandle, estado: tauri::State<'_, Compartido>, fecha: String) -> Result<Vec<camaras::grabaciones::Canal>, String> {
    sesion_grabaciones(&estado)?;
    tauri::async_runtime::spawn_blocking(move || camaras_caja::dia(&app.state::<camaras_caja::Camaras>(), &carpeta_compartida(), &fecha))
        .await
        .map_err(|e| e.to_string())?
}

/// Un bloque de grabación listo para el `<video>` (`urgente`: alguien lo espera ya; si no, es
/// el siguiente, por adelantado). `sesion` agrupa lo pedido desde un salto, para cancelarlo junto.
#[tauri::command]
async fn camaras_bloque(
    app: tauri::AppHandle,
    estado: tauri::State<'_, Compartido>,
    sesion: u64,
    canal: u8,
    inicio: String,
    fin: String,
    urgente: bool,
) -> Result<camaras_caja::BloqueListo, String> {
    sesion_grabaciones(&estado)?;
    tauri::async_runtime::spawn_blocking(move || camaras_caja::bloque(&app.state::<camaras_caja::Camaras>(), &carpeta_compartida(), sesion, canal, &inicio, &fin, urgente))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn camaras_cancelar(camaras: tauri::State<'_, camaras_caja::Camaras>, sesion: u64) {
    camaras.cancelar(sesion);
}

/// Carpeta por omisión, espacio libre y lo que ocupa cada minuto (para estimar antes de exportar).
#[tauri::command]
fn exportar_previa(estado: tauri::State<'_, Compartido>, carpeta: Option<String>) -> Result<camaras_caja::Previa, String> {
    sesion_grabaciones(&estado)?;
    Ok(camaras_caja::previa(carpeta))
}

/// Guarda `[inicio, fin)` de los canales como MP4, uno por canal, en `carpeta`. Avance:
/// `exportar-avance`; sigue aunque se deje la vista (el DVR queda tomado hasta que termine).
#[tauri::command]
fn exportar_clip(
    app: tauri::AppHandle,
    estado: tauri::State<'_, Compartido>,
    canales: Vec<u8>,
    inicio: String,
    fin: String,
    carpeta: String,
) -> Result<(), String> {
    sesion_grabaciones(&estado)?;
    let ex = app.state::<Arc<camaras_caja::Exportador>>().inner().clone();
    let avisar = app.clone();
    camaras_caja::exportar(&app.state::<camaras_caja::Camaras>(), ex, &carpeta_compartida(), canales, &inicio, &fin, &carpeta, move |e| {
        let _ = avisar.emit("exportar-avance", e);
    })
}

#[tauri::command]
fn exportar_estado(estado: tauri::State<'_, Compartido>, ex: tauri::State<'_, Arc<camaras_caja::Exportador>>) -> Option<camaras_caja::Exportacion> {
    sesion_grabaciones(&estado).ok()?;
    ex.estado()
}

#[tauri::command]
fn exportar_cancelar(estado: tauri::State<'_, Compartido>, ex: tauri::State<'_, Arc<camaras_caja::Exportador>>) {
    if sesion_grabaciones(&estado).is_ok() {
        ex.cancelar();
    }
}

/// Abre en el gestor de archivos la carpeta de una exportación.
#[tauri::command]
fn abrir_carpeta(estado: tauri::State<'_, Compartido>, ruta: String) -> Result<(), String> {
    sesion_grabaciones(&estado)?;
    let p = PathBuf::from(&ruta);
    if !p.is_absolute() || !p.is_dir() {
        return Err("La carpeta no existe.".into());
    }
    std::process::Command::new("xdg-open").arg(&p).spawn().map(|_| ()).map_err(|e| format!("No se pudo abrir la carpeta: {e}"))
}

/// El vivo de un canal: su URL local (MP4 fragmentado). Espera su turno en el embudo.
#[tauri::command]
async fn vivo_abrir(app: tauri::AppHandle, estado: tauri::State<'_, Compartido>, canal: u8) -> Result<String, String> {
    sesion_abierta(&estado)?;
    tauri::async_runtime::spawn_blocking(move || app.state::<camaras_caja::Camaras>().abrir_vivo(&carpeta_compartida(), canal))
        .await
        .map_err(|e| e.to_string())?
}

/// Cierra todo el vivo (al dejar esa vista); lo que esperaba turno se cancela.
#[tauri::command]
async fn vivo_cerrar(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<camaras_caja::Camaras>().cerrar_vivos()).await.map_err(|e| e.to_string())
}

/// Al salir de la vista de cámaras: suelta el DVR (otra caja ya puede usarlo).
#[tauri::command]
fn camaras_soltar(camaras: tauri::State<'_, camaras_caja::Camaras>) {
    camaras.soltar();
}

// ---- VER CÁMARAS: mientras llega la fase 5, el visor de la v2 ----------------------------------

/// La carpeta `v_2`: `CAJA_V2`, o `carpeta_v2` en `tienda.json`, o `~/sistema_ventas/v_2`.
fn carpeta_v2(datos: &Path) -> Option<PathBuf> {
    if let Some(ruta) = std::env::var_os("CAJA_V2") {
        return Some(ruta.into());
    }
    let en_tienda = std::fs::read_to_string(datos.join("tienda.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("carpeta_v2")?.as_str().map(PathBuf::from));
    en_tienda.or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join("sistema_ventas/v_2")))
}

/// Abre el `camera_viewer` de la v2 con SU lanzador (entorno limpio y log propios). Sigue abierto
/// aunque se cierre la caja. Su candado impide dos visores a la vez: así no se pasa del límite de
/// sesiones del DVR. La v3 no habla con el DVR.
#[tauri::command]
async fn ver_camaras(estado: tauri::State<'_, Compartido>) -> Result<(), String> {
    let v2 = carpeta_v2(&carpeta_datos(&estado)?).ok_or("No se sabe dónde está la v2 (carpeta_v2 en tienda.json).")?;
    let python = v2.join(".venv/bin/python3");
    if !python.exists() {
        return Err(format!("No se encontró el visor de cámaras de la v2 en {}.", v2.display()));
    }
    let salida = tauri::async_runtime::spawn_blocking(move || {
        std::process::Command::new(python)
            .args(["-c", "from pathlib import Path; from camera_viewer.launcher import launch_detached; launch_detached(Path.cwd())"])
            .current_dir(&v2)
            .stdin(std::process::Stdio::null())
            .output()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("No se pudo abrir el visor de cámaras: {e}"))?;
    if salida.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&salida.stderr);
    Err(format!("No se pudo abrir el visor de cámaras: {}", error.lines().last().unwrap_or("sin detalle")))
}

// ---- Permisos por usuario (D21; solo desarrollador) --------------------------------------------

#[tauri::command]
fn permisos_admin(estado: tauri::State<'_, Compartido>) -> Result<Vec<nucleo::caja::UsuarioPermisos>, String> {
    sesion_desarrollador(&estado)?;
    con_base(&estado, |b| b.usuarios_permisos(&Base::usuarios_del_equipo(), &nucleo::sesiones::DatosUsuario::del_sistema()).map_err(|e| e.to_string()))
}

#[tauri::command]
fn poner_permiso(estado: tauri::State<'_, Compartido>, usuario: Option<i64>, nombre: String, permiso: String, dar: bool) -> Result<(), String> {
    let sesion = sesion_desarrollador(&estado)?;
    let permiso = nucleo::caja::Permiso::de_clave(&permiso).ok_or("Ese permiso no existe.")?;
    con_base(&estado, |b| {
        // Un usuario de esta PC que todavía no abre la caja se registra aquí (como con los botones).
        let usuario = match usuario {
            Some(id) => id,
            None if Base::usuarios_del_equipo().contains(&nombre) => b.usuario_de_este_equipo(&nombre).map_err(|e| e.to_string())?.0,
            None => return Err("Ese usuario no existe en esta PC.".into()),
        };
        b.cambiar_permiso(sesion.usuario_id, usuario, permiso, dar).map_err(|e| e.to_string())
    })
}

/// Estado de la lectura directa del escáner (para Desarrollador).
#[tauri::command]
fn estado_escaner(escaner: tauri::State<'_, Arc<escaner::Escaner>>) -> escaner::EstadoEscaner {
    escaner.estado()
}

/// Enciende o apaga la lectura directa del escáner (en exclusiva: la v2 deja de recibirlo).
#[tauri::command]
fn escaner_directo(escaner: tauri::State<'_, Arc<escaner::Escaner>>, activar: bool) -> escaner::EstadoEscaner {
    escaner.activar(activar);
    escaner.estado()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
  // Lo corre el arranque automático al iniciar sesión (ver `escritorio`): no abre la caja.
  #[cfg(unix)]
  if std::env::args().any(|a| a == "--preparar-escritorio") {
    println!("{}", escritorio::preparar());
    return;
  }
  // El arranque automático al iniciar sesión (ver `arranque`): si está apagado en esta PC, no abre.
  let carpeta = ruta_base().parent().map(Path::to_path_buf).unwrap_or_default();
  let ajuste_arranque = arranque::leer(&carpeta);
  if std::env::args().any(|a| a == arranque::AL_INICIAR_SESION) && !ajuste_arranque.abrir_al_iniciar_sesion {
    println!("Abrir al iniciar sesión está apagado en esta PC.");
    return;
  }
  // Todo lo que cree la caja (el diario de SQLite, el ticket simulado, niimbot.log…) queda escribible
  // por todos: en la carpeta compartida lo crea un usuario y lo sobrescribe otro.
  #[cfg(unix)]
  // SAFETY: solo cambia la máscara de permisos del proceso.
  unsafe {
    libc::umask(0o000);
  }
  let app = tauri::Builder::default()
    .setup(move |app| {
      if ajuste_arranque.pantalla_completa {
        if let Some(ventana) = app.get_webview_window("main") {
          if let Err(e) = ventana.set_fullscreen(true) {
            log::warn!("No se pudo poner la pantalla completa: {e}");
          }
        }
      }
      let ruta = ruta_base();
      let mut base = abrir(&ruta);
      if let Err(motivo) = &base {
        log::error!("{motivo}");
      }
      BASE_LISTA.store(base.is_ok(), std::sync::atomic::Ordering::Relaxed);
      let sesion = match &mut base {
        Ok(b) => abrir_sesion(b).map_err(|e| log::error!("No se pudo abrir la sesión: {e}")).ok(),
        Err(_) => None,
      };
      app.manage(Mutex::new(Estado { ruta, base, sesion }));
      iniciar_latido(app.handle().clone());
      respaldar(app.handle(), false);
      vigilar_turno(app.handle().clone());
      app.manage::<Impresora>(Arc::new(impresora::Impresora::nueva()));
      app.manage::<Etiquetadora>(Arc::new(etiquetadora::Etiquetadora::nueva()));
      let lector = Arc::new(escaner::Escaner::default());
      escaner::iniciar(app.handle().clone(), lector.clone());
      app.manage(lector);
      app.manage(camaras_caja::Camaras::default());
      app.manage(Arc::new(camaras_caja::Exportador::default()));
      if cfg!(debug_assertions) {
        app.handle().plugin(
          tauri_plugin_log::Builder::default()
            .level(log::LevelFilter::Info)
            .build(),
        )?;
      }
      Ok(())
    })
    .invoke_handler(tauri::generate_handler![sugerir_codigo, dispositivos, historial_impresiones, leer_configuracion, guardar_configuracion, buscar_productos, buscar_codigo, info_base, fechas_con_ventas, ventas_del_dia, aperturas_del_dia, cobrar, buscar_ticket, comprobar_codigo_caja, estado_caja, abrir_caja, codigos_caja, agregar_codigo, retirar_codigo, botones, estado_escaner, escaner_directo, denominaciones, abrir_caja_para_corte, hacer_corte, verificar_corte, codigos_barras, registrar_codigo, actualizar_codigo, catalogo, sugerir_nombre, agregar_producto, renombrar_producto, unir_productos, eliminar_producto, revisar_catalogo, correcciones, olvidar_correccion, botones_admin, poner_visible, poner_activo, ordenar_botones, editar_boton, crear_boton, permisos_admin, poner_permiso, probar_al_frente, ver_camaras, info_dvr, cancelar_info_dvr, camaras_dias, camaras_dia, camaras_bloque, camaras_cancelar, camaras_soltar, exportar_previa, exportar_clip, exportar_estado, exportar_cancelar, abrir_carpeta, vivo_abrir, vivo_cerrar, buscar_actualizacion, instalar_actualizacion, reiniciar_caja, cambiar_usuario_sistema, arranque, guardar_arranque, estado_impresora, impresora_real, imprimir_codigos, estado_etiquetadora, etiquetadora_real, margenes_etiqueta, guardar_margenes_etiqueta, muestra_etiqueta, imprimir_muestra_etiqueta])
    .build(tauri::generate_context!())
    .expect("error while building tauri application");
  app.run(|app, evento| {
    // Cierre normal: la sesión se cierra como exitosa. Si la app se cae, la sesión queda abierta
    // (sin salida_real ni cerrada_correctamente), y así se distingue una caída de un cierre.
    if let tauri::RunEvent::Exit = evento {
      let estado = app.state::<Compartido>();
      if let Ok(mut e) = estado.lock() {
        if let (Some(sesion), Ok(base)) = (e.sesion.clone(), &mut e.base) {
          if let Err(error) = base.cerrar_sesion(sesion.id, &Momento::ahora(), Some("cierre normal"), true) {
            log::warn!("No se pudo cerrar la sesión {}: {error}", sesion.id);
          }
        }
      }
    }
  });
}

#[cfg(test)]
mod pruebas {
  use super::*;

  #[test]
  fn se_niega_a_abrir_la_base_real_de_la_v2() {
    match abrir(Path::new("/home/alguien/sistema_ventas/v_2/share/ventas.db")) {
      Err(error) => assert!(error.contains("base real de la v2"), "{error}"),
      Ok(_) => panic!("abrió la base real de la v2"),
    }
  }
}
