//! La etiquetadora NIIMBOT B1 (códigos de barras), como la v2. Las imágenes y el protocolo los arma
//! `nucleo::etiqueta`; aquí va el puerto serie (`/dev/ttyACM*` de la NIIMBOT, 115200, crudo, como
//! `niimprint`) y una impresión a la vez.
//!
//! SIMULADA POR DEFECTO mientras la v2 sea la oficial (mismo motivo que la impresora de tickets):
//! las etiquetas se guardan como imagen (`ultima_etiqueta_N.pbm`, junto a la base). Se enciende
//! desde Desarrollador o con `CAJA_ETIQUETADORA=1`.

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

const SIMULADA: &str = "simulada: las etiquetas se guardan como ultima_etiqueta_N.pbm junto a la base";

impl Etiquetadora {
    pub fn nueva() -> Self {
        let e = Self::default();
        if std::env::var("CAJA_ETIQUETADORA").is_ok_and(|v| v == "1") {
            e.real.store(true, Ordering::Relaxed);
        }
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
        let puerto = buscar_puerto().ok_or("No se encontró la etiquetadora NIIMBOT.")?;
        let resultado = Serie::abrir(&puerto).and_then(|serie| {
            let mut cliente = Niimbot::nueva(serie);
            for (i, m) in etiquetas.iter().enumerate() {
                cliente.imprimir(m, 1, i + 1 == etiquetas.len())?;
            }
            Ok(())
        });
        match &resultado {
            Ok(()) => self.poner_estado(format!("real: {} etiqueta(s) impresa(s) en {}", etiquetas.len(), puerto.display())),
            Err(e) => self.poner_estado(format!("real: falló la última impresión ({e})")),
        }
        resultado
    }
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
struct Serie(File);

impl Serie {
    fn abrir(ruta: &Path) -> Result<Self, String> {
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
        Ok(Self(f))
    }
}

impl Transporte for Serie {
    fn escribir(&mut self, datos: &[u8]) -> Result<(), String> {
        self.0.write_all(datos).map_err(|e| format!("No se pudo escribir a la etiquetadora: {e}"))
    }
    /// Lo que llegue en medio segundo (como `serial.Serial(timeout=0.5).read(1024)`).
    fn leer(&mut self) -> Result<Vec<u8>, String> {
        let mut pfd = libc::pollfd { fd: self.0.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: un solo pollfd válido mientras vive el archivo.
        let listo = unsafe { libc::poll(&mut pfd, 1, 500) };
        if listo <= 0 {
            return Ok(Vec::new());
        }
        let mut buf = [0u8; 1024];
        let n = self.0.read(&mut buf).map_err(|e| format!("No se pudo leer de la etiquetadora: {e}"))?;
        Ok(buf[..n].to_vec())
    }
}
