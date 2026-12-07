//! Las cámaras dentro de la caja: un solo embudo al DVR mientras la vista "Cámaras" está abierta
//! (al salir de ella se suelta, y con él el candado de la carpeta compartida), los bloques de
//! grabación en la caché del usuario y el servidor local que se los entrega al `<video>`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use camaras::dvr::Dvr;
use camaras::embudo::{Concesion, Embudo, EmbudoDebil, Prioridad};
use camaras::grabaciones::{self, Bloque, Bloques};
use camaras::servidor::Servidor;
use serde::Serialize;

/// Bloques MP4 que se conservan: 4 canales × (el actual, el anterior y ~3 pedidos por adelantado), con holgura.
const CONSERVAR: usize = 32;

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
    /// Las sesiones en vivo abiertas, por canal, con el nombre con que las sirve el servidor.
    vivos: Mutex<HashMap<u8, (Concesion<Dvr>, String)>>,
    /// Cancela las aperturas de vivo que aún esperan turno (al salir del vivo). Se cambia por una
    /// nueva en cada cierre: lo pedido antes queda cancelado aunque se vuelva a entrar enseguida.
    cancelar_vivo: Mutex<Arc<AtomicBool>>,
    /// Un canal se abre de uno en uno: dos pedidos seguidos no abren dos sesiones.
    abriendo: [Mutex<()>; 5],
    numero_vivo: std::sync::atomic::AtomicU64,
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
        self.cerrar_vivos();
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

    /// Abre (o reutiliza) el vivo de un canal y devuelve su URL local. Espera su turno en el
    /// embudo: de una en una, 1.5 s entre conexiones y sin descargas en curso.
    pub fn abrir_vivo(&self, compartida: &Path, canal: u8) -> Result<String, String> {
        if !camaras::informe::CANALES.contains(&canal) {
            return Err("Canal no válido.".into());
        }
        let servidor = servidor()?;
        let cancelar = self.cancelar_vivo.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let _turno = self.abriendo[canal as usize].lock().unwrap_or_else(|p| p.into_inner());
        if cancelar.load(Ordering::SeqCst) {
            return Err("Cancelado.".into());
        }
        {
            let mut v = self.vivos.lock().unwrap_or_else(|p| p.into_inner());
            if let Some((c, nombre)) = v.get_mut(&canal) {
                if c.sesion().viva() {
                    return Ok(servidor.url(nombre));
                }
                let (c, nombre) = v.remove(&canal).unwrap();
                camaras::servidor::retirar(&nombre);
                drop(v);
                drop(c);
            }
        }
        let embudo = self.embudo(compartida)?;
        let mut concesion = embudo.vivo(canal, &cancelar).map_err(|e| e.to_string())?;
        if cancelar.load(Ordering::SeqCst) {
            // Se salió del vivo mientras se abría: se cierra sin publicarla.
            return Err("Cancelado.".into());
        }
        let n = self.numero_vivo.fetch_add(1, Ordering::SeqCst);
        let nombre = format!("vivo-{canal}-{n}.mp4");
        camaras::servidor::publicar(&nombre, concesion.sesion().emisora());
        let url = servidor.url(&nombre);
        let anterior = self.vivos.lock().unwrap_or_else(|p| p.into_inner()).insert(canal, (concesion, nombre));
        if let Some((c, nombre)) = anterior {
            camaras::servidor::retirar(&nombre);
            drop(c);
        }
        Ok(url)
    }

    /// Cierra todo el vivo (al salir de esa vista): las descargas pueden seguir.
    pub fn cerrar_vivos(&self) {
        {
            let mut c = self.cancelar_vivo.lock().unwrap_or_else(|p| p.into_inner());
            c.store(true, Ordering::SeqCst);
            *c = Arc::new(AtomicBool::new(false));
        }
        let todos: Vec<_> = self.vivos.lock().unwrap_or_else(|p| p.into_inner()).drain().collect();
        // Fuera del candado: cerrar una sesión espera a que su hilo termine.
        for (_, (c, nombre)) in todos {
            camaras::servidor::retirar(&nombre);
            drop(c);
        }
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

// ---- Exportar ----------------------------------------------------------------------------------

/// El estado de la exportación en curso (o la última): la interfaz lo pide al volver a la vista.
#[derive(Debug, Clone, Serialize)]
pub struct Exportacion {
    pub inicio: String,
    pub fin: String,
    pub carpeta: String,
    pub canales: Vec<camaras::exportar::Canal>,
    pub terminada: bool,
}

#[derive(Default)]
pub struct Exportador {
    estado: Mutex<Option<Exportacion>>,
    cancelar: Arc<AtomicBool>,
}

impl Exportador {
    pub fn estado(&self) -> Option<Exportacion> {
        self.estado.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn cancelar(&self) {
        self.cancelar.store(true, Ordering::SeqCst);
    }
}

/// `~/Vídeos/Cámaras` (la carpeta de videos del usuario, como la v2).
pub fn carpeta_videos() -> PathBuf {
    let videos = std::process::Command::new("xdg-user-dir")
        .arg("VIDEOS")
        .output()
        .ok()
        .map(|s| String::from_utf8_lossy(&s.stdout).trim().to_string())
        .filter(|s| !s.is_empty() && Path::new(s).is_dir())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Vídeos")))
        .unwrap_or_else(std::env::temp_dir);
    videos.join("Cámaras")
}

#[derive(Serialize)]
pub struct Previa {
    pub carpeta: String,
    /// Bytes libres en el disco de esa carpeta.
    pub libre: Option<u64>,
    pub mbps_por_canal: f64,
}

pub fn previa(carpeta: Option<String>) -> Previa {
    let carpeta = carpeta.filter(|c| !c.trim().is_empty()).map(PathBuf::from).unwrap_or_else(carpeta_videos);
    Previa { libre: camaras::exportar::espacio_libre(&carpeta), carpeta: carpeta.display().to_string(), mbps_por_canal: camaras::exportar::MBPS_POR_CANAL }
}

/// Arranca la exportación en un hilo; el avance va por `aviso` (cada cambio, con el estado entero).
pub fn exportar(
    c: &Camaras,
    ex: Arc<Exportador>,
    compartida: &Path,
    canales: Vec<u8>,
    inicio: &str,
    fin: &str,
    carpeta: &str,
    aviso: impl Fn(&Exportacion) + Send + 'static,
) -> Result<(), String> {
    let (desde, hasta) = (grabaciones::fecha_hora(inicio)?, grabaciones::fecha_hora(fin)?);
    camaras::exportar::validar(&canales, desde, hasta)?;
    let carpeta = PathBuf::from(carpeta.trim());
    if !carpeta.is_absolute() {
        return Err("La carpeta debe ser una ruta completa (que empiece con /).".into());
    }
    let embudo = c.embudo(compartida)?;
    {
        let mut e = ex.estado.lock().unwrap_or_else(|p| p.into_inner());
        if e.as_ref().is_some_and(|e| !e.terminada) {
            return Err("Ya hay una exportación en curso.".into());
        }
        *e = Some(Exportacion {
            inicio: inicio.to_string(),
            fin: fin.to_string(),
            carpeta: carpeta.display().to_string(),
            canales: canales
                .iter()
                .map(|&canal| camaras::exportar::Canal {
                    canal,
                    fase: camaras::exportar::Fase::EnCola,
                    hechos: 0,
                    trozos: 0,
                    bytes: 0,
                    segundos: 0,
                    archivo: None,
                    aviso: None,
                    error: None,
                })
                .collect(),
            terminada: false,
        });
    }
    ex.cancelar.store(false, Ordering::SeqCst);
    std::thread::Builder::new()
        .name("exportar".into())
        .spawn(move || {
            let publicar = |cambio: &dyn Fn(&mut Exportacion)| {
                let copia = {
                    let mut e = ex.estado.lock().unwrap_or_else(|p| p.into_inner());
                    let Some(e) = e.as_mut() else { return };
                    cambio(e);
                    e.clone()
                };
                aviso(&copia);
            };
            camaras::exportar::exportar(&embudo, &canales, desde, hasta, &carpeta, &ex.cancelar, |i, canal| {
                publicar(&|e| e.canales[i] = canal.clone());
            });
            publicar(&|e| e.terminada = true);
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}
