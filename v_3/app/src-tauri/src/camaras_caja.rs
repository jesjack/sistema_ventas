//! Las cámaras dentro de la caja: un solo embudo al DVR mientras la vista "Cámaras" está abierta
//! (al salir de ella se suelta, y con él el candado de la carpeta compartida), los bloques de
//! grabación en la caché del usuario y el servidor local que se los entrega al `<video>`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use camaras::dvr::Dvr;
use camaras::embudo::{Embudo, EmbudoDebil, Prioridad};
use camaras::grabaciones::{self, Bloque, Bloques};
use camaras::servidor::Servidor;
use serde::Serialize;

/// Bloques MP4 que se conservan (4 canales × anterior, actual, siguiente y uno de sobra).
const CONSERVAR: usize = 16;

struct Abierto {
    embudo: Embudo<Dvr>,
    bloques: Arc<Bloques>,
}

#[derive(Default)]
pub struct Camaras {
    abierto: Mutex<Option<Abierto>>,
    /// Lo soltado: si alguna operación aún lo usa al volver a la vista, se reutiliza. Abrir otro
    /// chocaría con su candado ("otra ventana…") y, en el mismo proceso, sumaría sus límites.
    soltado: Mutex<Option<(EmbudoDebil<Dvr>, Weak<Bloques>)>>,
    cancelaciones: Mutex<HashMap<u64, Arc<AtomicBool>>>,
}

fn carpeta_bloques() -> PathBuf {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    cache.join("sistema-de-ventas").join("grabaciones")
}

fn servidor() -> Result<&'static Servidor, String> {
    static S: OnceLock<Result<Servidor, String>> = OnceLock::new();
    S.get_or_init(|| Servidor::iniciar(carpeta_bloques())).as_ref().map_err(Clone::clone)
}

impl Camaras {
    /// El embudo (y la carpeta de bloques), abriéndolo si hace falta.
    fn tomar(&self, compartida: &Path) -> Result<(Embudo<Dvr>, Arc<Bloques>), String> {
        let mut a = self.abierto.lock().unwrap_or_else(|p| p.into_inner());
        if a.is_none() {
            let soltado = self.soltado.lock().unwrap_or_else(|p| p.into_inner()).take();
            let (embudo, bloques) = match soltado {
                Some((e, b)) => (e.recuperar(), b.upgrade()),
                None => (None, None),
            };
            let embudo = match embudo {
                Some(e) => e,
                None => camaras::dvr::abrir(compartida)?,
            };
            let bloques = match bloques {
                Some(b) => b,
                None => Arc::new(Bloques::nueva(carpeta_bloques(), CONSERVAR)?),
            };
            *a = Some(Abierto { embudo, bloques });
        }
        let a = a.as_ref().unwrap();
        Ok((a.embudo.clone(), a.bloques.clone()))
    }

    pub fn embudo(&self, compartida: &Path) -> Result<Embudo<Dvr>, String> {
        self.tomar(compartida).map(|(e, _)| e)
    }

    /// Suelta el DVR. Lo que esté en curso termina con su copia del embudo.
    pub fn soltar(&self) {
        for c in self.cancelaciones.lock().unwrap_or_else(|p| p.into_inner()).drain() {
            c.1.store(true, Ordering::SeqCst);
        }
        if let Some(a) = self.abierto.lock().unwrap_or_else(|p| p.into_inner()).take() {
            *self.soltado.lock().unwrap_or_else(|p| p.into_inner()) = Some((a.embudo.debil(), Arc::downgrade(&a.bloques)));
        }
    }

    /// La bandera de cancelación de una sesión de reproducción (cada salto de la interfaz es otra).
    fn bandera(&self, sesion: u64) -> Arc<AtomicBool> {
        let mut m = self.cancelaciones.lock().unwrap_or_else(|p| p.into_inner());
        m.retain(|s, _| *s + 8 > sesion);
        m.entry(sesion).or_default().clone()
    }

    pub fn cancelar(&self, sesion: u64) {
        self.bandera(sesion).store(true, Ordering::SeqCst);
    }
}

#[derive(Serialize)]
pub struct BloqueListo {
    #[serde(flatten)]
    pub bloque: Bloque,
    /// La URL para el `<video>`; vacía si no hay video.
    pub url: String,
}

pub fn dias(c: &Camaras, compartida: &Path, anio: i32, mes: u32) -> Result<grabaciones::Mes, String> {
    let embudo = c.embudo(compartida)?;
    grabaciones::dias_del_mes(&embudo, anio, mes, &AtomicBool::new(false)).map_err(|e| e.to_string())
}

pub fn dia(c: &Camaras, compartida: &Path, fecha: &str) -> Result<Vec<grabaciones::Canal>, String> {
    let dia = chrono::NaiveDate::parse_from_str(fecha, "%Y-%m-%d").map_err(|_| format!("Fecha no válida: {fecha}"))?;
    let embudo = c.embudo(compartida)?;
    grabaciones::del_dia(&embudo, dia, &AtomicBool::new(false)).map_err(|e| e.to_string())
}

pub fn bloque(c: &Camaras, compartida: &Path, sesion: u64, canal: u8, inicio: &str, fin: &str, urgente: bool) -> Result<BloqueListo, String> {
    let (desde, hasta) = (grabaciones::fecha_hora(inicio)?, grabaciones::fecha_hora(fin)?);
    let servidor = servidor()?;
    let (embudo, bloques) = c.tomar(compartida)?;
    let cancelar = c.bandera(sesion);
    let prioridad = if urgente { Prioridad::Interactiva } else { Prioridad::Adelanto };
    let bloque = bloques.obtener(&embudo, canal, desde, hasta, prioridad, &cancelar).map_err(|e| e.to_string())?;
    let url = if bloque.hay_video { servidor.url(&bloque.archivo) } else { String::new() };
    Ok(BloqueListo { bloque, url })
}
