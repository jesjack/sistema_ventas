//! La etiquetadora NIIMBOT B1 (códigos de barras), como la v2. Las imágenes y el protocolo los arma
//! `nucleo::etiqueta`; aquí va el puerto serie (`/dev/ttyACM*` de la NIIMBOT, 115200, crudo, como
//! `niimprint`) y una impresión a la vez.
//!
//! REAL en la versión instalada; SIMULADA en desarrollo (mismo motivo que la impresora de tickets):
//! las etiquetas se guardan como imagen (`ultima_etiqueta_N.pbm`, junto a la base). Se cambia desde
//! Desarrollador o con `CAJA_ETIQUETADORA=1`/`0` (ver `hardware_real`).

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use nucleo::etiqueta::{Mapa, Niimbot, Transporte};
use serde::Serialize;

#[derive(Default)]
pub struct Etiquetadora {
    real: AtomicBool,
    estado: Mutex<String>,
    /// Una impresión a la vez (dos a la vez mezclarían los paquetes).
    ocupada: Mutex<()>,
}

#[derive(Serialize)]
pub struct EstadoEtiquetadora {
    real: bool,
    estado: String,
    /// La NIIMBOT está encendida y conectada (su /dev/ttyACM* existe). Casi siempre está apagada.
    conectada: bool,
}

/// Cuánto calor (1 a 5). La v2 usaba 1 y dejaba manchas blancas; elegida con muestras impresas
/// de 1 a 5, con el firmware 5.22 parchado (2026-12-11, `nucleo/examples/etiqueta_prueba.rs`).
const DENSIDAD: u8 = 5;

const SIMULADA: &str = "simulada: las etiquetas se guardan como ultima_etiqueta_N.pbm junto a la base";

impl Etiquetadora {
    pub fn nueva() -> Self {
        let e = Self::default();
        e.real.store(crate::hardware_real("CAJA_ETIQUETADORA"), Ordering::Relaxed);
        e.poner_estado(if e.es_real() { "real (aún sin imprimir)" } else { SIMULADA });
        e
    }
    pub fn es_real(&self) -> bool {
        self.real.load(Ordering::Relaxed)
    }
    pub fn activar(&self, real: bool) {
        self.real.store(real, Ordering::Relaxed);
        self.poner_estado(if real { "real" } else { SIMULADA });
    }
    pub fn estado(&self) -> EstadoEtiquetadora {
        EstadoEtiquetadora { real: self.es_real(), estado: self.estado.lock().map(|e| e.clone()).unwrap_or_default(), conectada: buscar_puerto().is_some() }
    }

    /// Lista para imprimir: simulada siempre; real, solo si la NIIMBOT está encendida (apagada, su
    /// puerto no existe). Se revisa ANTES de registrar códigos nuevos.
    pub fn lista(&self) -> Result<(), String> {
        if self.es_real() && buscar_puerto().is_none() {
            return Err("La etiquetadora está apagada o desconectada: enciéndela y vuelve a intentar (la lista se conserva).".into());
        }
        Ok(())
    }
    fn poner_estado(&self, texto: impl Into<String>) {
        if let Ok(mut e) = self.estado.lock() {
            *e = texto.into();
        }
    }

    /// Imprime las etiquetas en orden, con una sola conexión (como la v2). Bloquea: llamarla fuera
    /// del hilo de la vista.
    pub fn imprimir(&self, etiquetas: &[Mapa], carpeta: &Path) -> Result<(), String> {
        let _turno = self.ocupada.lock().map_err(|e| e.to_string())?;
        if !self.es_real() {
            for (i, m) in etiquetas.iter().enumerate() {
                std::fs::write(carpeta.join(format!("ultima_etiqueta_{}.pbm", i + 1)), pbm(m)).map_err(|e| format!("No se pudo guardar la etiqueta simulada: {e}"))?;
            }
            return Ok(());
        }
        let resultado = conectar(&carpeta.join("niimbot.log")).and_then(|mut cliente| {
            for (i, m) in etiquetas.iter().enumerate() {
                cliente.imprimir(m, DENSIDAD, i + 1 == etiquetas.len())?;
            }
            Ok(())
        });
        match &resultado {
            Ok(()) => self.poner_estado(format!("real: {} etiqueta(s) impresa(s)", etiquetas.len())),
            Err(e) => {
                self.poner_estado(format!("real: falló la última impresión ({e})"));
                // niimbot.log se reescribe en cada impresión: la de una falla se guarda aparte
                // (fallas raras que piden desconectar la etiquetadora, 2026-12-10).
                let copia = carpeta.join(format!("niimbot_fallo_{}.log", chrono::Local::now().format("%Y-%m-%d_%H%M%S")));
                let _ = std::fs::copy(carpeta.join("niimbot.log"), &copia);
                log::warn!("etiquetadora: falló la impresión: {e} (registro en {})", copia.display());
            }
        }
        resultado
    }
}

/// Abre la etiquetadora y comprueba que contesta ANTES de mandarle nada que imprima (así, reintentar
/// nunca repite etiquetas). Tras un rato sin usarse, la B1 a veces sigue conectada pero no contesta
/// ni un byte: hasta 2026-12-11 había que desconectarla (una vez bastó con volver a intentar).
/// Tres saludos, abriendo el puerto cada vez; si sigue muda, se reinicia su conexión USB y tres más.
fn conectar(registro: &Path) -> Result<Niimbot<Serie>, String> {
    let _ = std::fs::remove_file(registro);
    if let Some(cliente) = saludar(registro)? {
        return Ok(cliente);
    }
    let puerto = buscar_puerto().ok_or("No se encontró la etiquetadora NIIMBOT.")?;
    let reinicio = reiniciar_usb(&puerto);
    apuntar(registro, &format!("--- no contesta: reinicio USB: {reinicio:?}"));
    log::warn!("etiquetadora: no contesta; reinicio USB: {reinicio:?}");
    if reinicio.is_ok() {
        // El puerto desaparece y vuelve a salir (con sus permisos) en un momento.
        std::thread::sleep(std::time::Duration::from_secs(2));
        if let Some(cliente) = saludar(registro)? {
            log::info!("etiquetadora: contestó tras el reinicio USB");
            return Ok(cliente);
        }
    }
    Err("La etiquetadora está conectada pero no responde: desconéctala, vuelve a conectarla e intenta de nuevo.".into())
}

/// Tres intentos de que conteste. `None`: ninguno. Un error solo si al final no se pudo ni abrir.
fn saludar(registro: &Path) -> Result<Option<Niimbot<Serie>>, String> {
    let mut error = None;
    for intento in 0..3 {
        if intento > 0 {
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        let r = buscar_puerto().ok_or_else(|| "No se encontró la etiquetadora NIIMBOT.".to_string()).and_then(|p| Serie::abrir(&p, Some(registro.to_path_buf()))).and_then(|serie| {
            let mut cliente = Niimbot::nueva(serie);
            Ok(cliente.responde()?.then_some(cliente))
        });
        match r {
            Ok(Some(cliente)) => return Ok(Some(cliente)),
            Ok(None) => error = None,
            Err(e) => {
                apuntar(registro, &format!("--- {e}"));
                error = Some(e);
            }
        }
    }
    error.map_or(Ok(None), Err)
}

fn apuntar(registro: &Path, texto: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(registro) {
        let _ = writeln!(f, "{texto}");
    }
}

/// Reinicia la conexión USB de la NIIMBOT (como desconectarla y conectarla, sin tocar el cable).
/// Solo si el puerto es de veras de ella: nunca otro aparato. El permiso lo da `70-caja-v3.rules`.
fn reiniciar_usb(puerto: &Path) -> Result<(), String> {
    const USBDEVFS_RESET: libc::c_ulong = 0x5514; // _IO('U', 20)
    let nombre = puerto.file_name().ok_or("puerto raro")?;
    let mut nodo = std::fs::canonicalize(Path::new("/sys/class/tty").join(nombre).join("device")).map_err(|e| e.to_string())?;
    while !nodo.join("idVendor").is_file() {
        nodo = nodo.parent().ok_or("no es un aparato USB")?.to_path_buf();
    }
    let leer = |a: &str| std::fs::read_to_string(nodo.join(a)).map(|s| s.trim().to_string()).map_err(|e| e.to_string());
    if leer("idVendor")? != "3513" {
        return Err("el puerto no es de la NIIMBOT".into());
    }
    let numero = |a: &str| leer(a).and_then(|s| s.parse::<u32>().map_err(|e| e.to_string()));
    let ruta = format!("/dev/bus/usb/{:03}/{:03}", numero("busnum")?, numero("devnum")?);
    let f = std::fs::OpenOptions::new().write(true).open(&ruta).map_err(|e| format!("{ruta}: {e}"))?;
    // SAFETY: descriptor abierto que vive en `f`; esta orden no lleva argumento.
    if unsafe { libc::ioctl(f.as_raw_fd(), USBDEVFS_RESET, 0) } < 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(())
}

/// La imagen como PBM binario (P4), para ver la etiqueta simulada.
fn pbm(m: &Mapa) -> Vec<u8> {
    let mut datos = format!("P4\n{} {}\n", m.ancho, m.alto).into_bytes();
    for y in 0..m.alto {
        let mut fila = vec![0u8; m.ancho.div_ceil(8)];
        for x in 0..m.ancho {
            if m.en(x, y) {
                fila[x / 8] |= 0x80 >> (x % 8);
            }
        }
        datos.extend(fila);
    }
    datos
}

/// ¿Está encendida y conectada la NIIMBOT? (Solo mira /dev.)
pub fn conectada() -> bool {
    buscar_puerto().is_some()
}

/// El `/dev/ttyACM*` de la NIIMBOT (fabricante 3513); si no se reconoce ninguno, el primero.
fn buscar_puerto() -> Option<PathBuf> {
    let mut puertos: Vec<PathBuf> = std::fs::read_dir("/dev")
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("ttyACM")))
        .collect();
    puertos.sort();
    let niimbot = puertos.iter().find(|p| crate::impresora::fabricante(p).is_some_and(|(v, n)| v == "3513" || n.contains("niimbot"))).cloned();
    niimbot.or_else(|| puertos.into_iter().next())
}

/// El puerto serie en modo crudo a 115200 (la B1 es CDC-ACM: la velocidad no importa, pero así
/// lo abre niimprint).
/// `registro`: cada paquete enviado y lo recibido, con su tiempo (para diagnosticar con la B1 real).
struct Serie(File, Option<(File, std::time::Instant)>);

impl Serie {
    fn anotar(&mut self, texto: String) {
        if let Some((f, inicio)) = &mut self.1 {
            let _ = writeln!(f, "{:>8.3} {texto}", inicio.elapsed().as_secs_f64());
        }
    }
    fn abrir(ruta: &Path, registro: Option<PathBuf>) -> Result<Self, String> {
        let f = std::fs::OpenOptions::new().read(true).write(true).open(ruta).map_err(|e| format!("No se pudo abrir {}: {e}", ruta.display()))?;
        let fd = f.as_raw_fd();
        // SAFETY: termios sobre un descriptor abierto que vive en `f`.
        unsafe {
            let mut t: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(fd, &mut t) == 0 {
                libc::cfmakeraw(&mut t);
                libc::cfsetspeed(&mut t, libc::B115200);
                t.c_cflag |= libc::CLOCAL | libc::CREAD;
                libc::tcsetattr(fd, libc::TCSANOW, &t);
            }
        }
        let registro = registro.and_then(|r| std::fs::OpenOptions::new().create(true).append(true).open(r).ok()).map(|f| (f, std::time::Instant::now()));
        Ok(Self(f, registro))
    }
}

impl Transporte for Serie {
    /// Cada paquete sale SOLO: se espera a que termine de transmitirse (tcdrain) antes del
    /// siguiente. Escritos de golpe, Linux juntaba varios renglones en una transferencia USB, los
    /// paquetes quedaban partidos entre paquetes USB de 64 bytes y la B1 solo imprimía el primer
    /// tercio de la etiqueta (2026-11-28). La v2, más lenta, los mandaba uno por uno sin querer.
    fn escribir(&mut self, datos: &[u8]) -> Result<(), String> {
        if datos.get(2) != Some(&0x85) || datos.get(5) == Some(&0) && datos.get(4) == Some(&0) {
            // Los renglones (0x85) son muchos: solo se anota el primero.
            let hex: String = datos.iter().take(24).map(|b| format!("{b:02x}")).collect();
            self.anotar(format!("ENVÍA tipo {:#04x} ({} bytes) {hex}", datos.get(2).copied().unwrap_or(0), datos.len()));
        }
        self.0.write_all(datos).map_err(|e| format!("No se pudo escribir a la etiquetadora: {e}"))?;
        // SAFETY: descriptor abierto que vive en `self.0`.
        unsafe { libc::tcdrain(self.0.as_raw_fd()) };
        Ok(())
    }
    /// EXACTAMENTE como `serial.Serial(timeout=0.5).read(1024)` de la v2: junta lo que llegue
    /// durante el medio segundo COMPLETO (o hasta 1024 bytes). No regresa en cuanto llega algo: esa
    /// pausa de ~0.5 s tras cada orden es la que le da tiempo a la NIIMBOT de preparar la página y de
    /// terminar antes del cierre. Sin ella (2026-11-28) la impresora arrancaba y se detenía.
    fn leer(&mut self) -> Result<Vec<u8>, String> {
        let limite = std::time::Instant::now() + std::time::Duration::from_millis(500);
        let mut datos = Vec::new();
        while datos.len() < 1024 {
            let falta = limite.saturating_duration_since(std::time::Instant::now());
            if falta.is_zero() {
                break;
            }
            let mut pfd = libc::pollfd { fd: self.0.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: un solo pollfd válido mientras vive el archivo.
            let listo = unsafe { libc::poll(&mut pfd, 1, falta.as_millis().max(1) as i32) };
            if listo <= 0 {
                break;
            }
            let mut buf = vec![0u8; 1024 - datos.len()];
            let n = self.0.read(&mut buf).map_err(|e| format!("No se pudo leer de la etiquetadora: {e}"))?;
            if n == 0 {
                break;
            }
            datos.extend_from_slice(&buf[..n]);
        }
        if !datos.is_empty() {
            let hex: String = datos.iter().map(|b| format!("{b:02x}")).collect();
            self.anotar(format!("RECIBE ({} bytes) {hex}", datos.len()));
        }
        Ok(datos)
    }
}
