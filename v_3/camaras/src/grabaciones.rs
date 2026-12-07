//! Grabaciones: qué días y horas tiene el DVR, y bloques de video listos para la vista web.
//!
//! Un bloque es un tramo corto de un canal (`loadfile.cgi`, contenedor `.dav` de Dahua) que se
//! reempaqueta a MP4 con FFmpeg sin recodificar (`-c copy`, como exportaba la v2). La línea de
//! comandos de FFmpeg solo lleva rutas locales: la contraseña nunca sale de este proceso.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime};
use serde::Serialize;

use crate::dvr::{Clip, Dvr};
use crate::embudo::{Embudo, ErrorEmbudo, Prioridad, PrioridadConsulta};
use crate::http;
use crate::informe::CANALES;

/// Páginas de búsqueda para un mes o un día (`MAX_RECORDED_DAYS_PAGES` de la v2).
const PAGINAS: u32 = 50;
/// Sin bytes en este tiempo, la descarga se da por atorada (la v2 usaba 30 s).
const LEER_DESCARGA: Duration = Duration::from_secs(30);
/// Un bloque nunca debería pasar de esto (60 s del flujo principal ≈ 16 MB).
const MAXIMO_BLOQUE: u64 = 512 * 1024 * 1024;

pub const FORMATO: &str = "%Y-%m-%d %H:%M:%S";

pub fn fecha_hora(texto: &str) -> Result<NaiveDateTime, String> {
    NaiveDateTime::parse_from_str(texto, FORMATO).map_err(|_| format!("Fecha no válida: {texto}"))
}

/// Un tramo con grabación, como lo manda la interfaz.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Tramo {
    pub inicio: String,
    pub fin: String,
}

/// Une los clips seguidos (o separados por un par de segundos) en intervalos.
pub fn juntar(clips: &[Clip]) -> Vec<(NaiveDateTime, NaiveDateTime)> {
    let mut ordenados: Vec<&Clip> = clips.iter().collect();
    ordenados.sort_by_key(|c| c.inicio);
    let mut juntos: Vec<(NaiveDateTime, NaiveDateTime)> = Vec::new();
    for c in ordenados {
        match juntos.last_mut() {
            Some((_, fin)) if (c.inicio - *fin).num_seconds() <= 2 => *fin = (*fin).max(c.fin),
            _ => juntos.push((c.inicio, c.fin)),
        }
    }
    juntos
}

/// Los mismos intervalos, como texto para la interfaz.
pub fn tramos(clips: &[Clip]) -> Vec<Tramo> {
    juntar(clips).into_iter().map(|(i, f)| Tramo { inicio: i.format(FORMATO).to_string(), fin: f.format(FORMATO).to_string() }).collect()
}

#[derive(Debug, Serialize)]
pub struct Mes {
    /// Días del mes con alguna grabación, en cualquier canal.
    pub dias: Vec<u32>,
    /// Canales que no respondieron (se muestran los demás).
    pub fallaron: Vec<u8>,
}

pub fn dias_del_mes(embudo: &Embudo<Dvr>, anio: i32, mes: u32, cancelar: &AtomicBool) -> Result<Mes, ErrorEmbudo> {
    let primero = NaiveDate::from_ymd_opt(anio, mes, 1).ok_or_else(|| ErrorEmbudo::Dvr("Mes no válido.".into()))?;
    let siguiente = if mes == 12 { NaiveDate::from_ymd_opt(anio + 1, 1, 1) } else { NaiveDate::from_ymd_opt(anio, mes + 1, 1) }.unwrap();
    let (desde, hasta) = (primero.and_time(NaiveTime::MIN), siguiente.and_time(NaiveTime::MIN) - chrono::Duration::seconds(1));
    let mut dias = std::collections::BTreeSet::new();
    let mut fallaron = Vec::new();
    for canal in CANALES {
        match embudo.consultar(PrioridadConsulta::Usuario, cancelar, |d| d.buscar(canal, desde, hasta, PAGINAS)) {
            Ok(clips) => {
                for c in clips {
                    // Un clip que cruza la medianoche marca los dos días.
                    let mut dia = c.inicio.date().max(primero);
                    while dia <= c.fin.date() && dia < siguiente {
                        dias.insert(dia.day());
                        dia = dia.succ_opt().unwrap();
                    }
                }
            }
            Err(ErrorEmbudo::Cancelada) => return Err(ErrorEmbudo::Cancelada),
            Err(_) => fallaron.push(canal),
        }
    }
    Ok(Mes { dias: dias.into_iter().collect(), fallaron })
}

#[derive(Debug, Serialize)]
pub struct Canal {
    pub canal: u8,
    pub tramos: Vec<Tramo>,
    /// Si la búsqueda de este canal falló, por qué.
    pub error: Option<String>,
}

pub fn del_dia(embudo: &Embudo<Dvr>, dia: NaiveDate, cancelar: &AtomicBool) -> Result<Vec<Canal>, ErrorEmbudo> {
    let (desde, hasta) = (dia.and_time(NaiveTime::MIN), dia.and_hms_opt(23, 59, 59).unwrap());
    let mut canales = Vec::new();
    for canal in CANALES {
        let r = embudo.consultar(PrioridadConsulta::Usuario, cancelar, |d| d.buscar(canal, desde, hasta, PAGINAS));
        canales.push(match r {
            Ok(clips) => {
                // Se recortan al día pedido: el primer clip puede venir de la noche anterior.
                let recortados: Vec<Clip> = clips.into_iter().map(|c| Clip { inicio: c.inicio.max(desde), fin: c.fin.min(hasta), ..c }).filter(|c| c.fin > c.inicio).collect();
                Canal { canal, tramos: tramos(&recortados), error: None }
            }
            Err(ErrorEmbudo::Cancelada) => return Err(ErrorEmbudo::Cancelada),
            Err(e) => Canal { canal, tramos: Vec::new(), error: Some(e.to_string()) },
        });
    }
    Ok(canales)
}

impl Dvr {
    /// Baja `[desde, hasta)` de un canal a `destino` (`.dav`). Devuelve los bytes; 0 = no hay video.
    pub fn descargar_dav(&self, canal: u8, desde: NaiveDateTime, hasta: NaiveDateTime, destino: &Path, cancelar: &AtomicBool) -> Result<u64, String> {
        let f = |t: NaiveDateTime| t.format("%Y-%m-%d%%20%H:%M:%S").to_string();
        let ruta = format!("/cgi-bin/loadfile.cgi?action=startLoad&channel={canal}&startTime={}&endTime={}", f(desde), f(hasta));
        let mut archivo = std::fs::File::create(destino).map_err(|e| format!("No se pudo crear el bloque: {e}"))?;
        http::get(self.credenciales(), &ruta, LEER_DESCARGA, |r| {
            let mut total = 0u64;
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                if cancelar.load(Ordering::Relaxed) {
                    return Err("cancelada".into());
                }
                let n = r.read(&mut buf).map_err(|e| format!("Descarga cortada: {e}"))?;
                if n == 0 {
                    return Ok(total);
                }
                total += n as u64;
                if total > MAXIMO_BLOQUE {
                    return Err("El bloque es demasiado grande.".into());
                }
                archivo.write_all(&buf[..n]).map_err(|e| format!("No se pudo guardar el bloque: {e}"))?;
            }
        })
    }
}

/// `.dav` → `.mp4` sin recodificar, solo el video (el audio de Dahua no cabe en MP4), con el
/// índice al principio para que la vista web empiece a reproducir sin bajarlo entero.
pub fn a_mp4(dav: &Path, mp4: &Path) -> Result<(), String> {
    let salida = Command::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-y", "-fflags", "+genpts", "-i"])
        .arg(dav)
        .args(["-map", "0:v:0", "-c", "copy", "-an", "-avoid_negative_ts", "make_zero", "-movflags", "+faststart", "-f", "mp4"])
        .arg(mp4)
        .output()
        .map_err(|e| format!("No se pudo ejecutar FFmpeg ({e}). ¿Está instalado?"))?;
    if !salida.status.success() {
        let error = String::from_utf8_lossy(&salida.stderr);
        return Err(format!("FFmpeg no pudo convertir el bloque: {}", error.lines().last().unwrap_or("sin detalle")));
    }
    Ok(())
}

/// La carpeta donde quedan los bloques de esta sesión de la caja.
pub struct Bloques {
    carpeta: PathBuf,
    /// Cuántos MP4 se conservan; los más viejos se borran.
    conservar: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Bloque {
    /// Nombre del archivo dentro de la carpeta (lo sirve [`crate::servidor`]).
    pub archivo: String,
    pub canal: u8,
    pub inicio: String,
    pub fin: String,
    /// `false`: ese tramo no tiene video en el DVR.
    pub hay_video: bool,
}

impl Bloques {
    /// Empieza vacía: lo de una sesión anterior se borra.
    pub fn nueva(carpeta: PathBuf, conservar: usize) -> Result<Self, String> {
        let _ = std::fs::remove_dir_all(&carpeta);
        std::fs::create_dir_all(&carpeta).map_err(|e| format!("No se pudo crear {}: {e}", carpeta.display()))?;
        Ok(Bloques { carpeta, conservar })
    }

    pub fn carpeta(&self) -> &Path {
        &self.carpeta
    }

    fn nombre(canal: u8, desde: NaiveDateTime, hasta: NaiveDateTime) -> String {
        format!("c{canal}_{}_{}.mp4", desde.format("%Y%m%d%H%M%S"), hasta.format("%Y%m%d%H%M%S"))
    }

    /// El bloque, de la carpeta si ya se bajó o del DVR por el embudo.
    pub fn obtener(&self, embudo: &Embudo<Dvr>, canal: u8, desde: NaiveDateTime, hasta: NaiveDateTime, prioridad: Prioridad, cancelar: &AtomicBool) -> Result<Bloque, ErrorEmbudo> {
        if hasta <= desde || (hasta - desde).num_seconds() > 600 || !CANALES.contains(&canal) {
            return Err(ErrorEmbudo::Dvr("Bloque no válido.".into()));
        }
        let archivo = Self::nombre(canal, desde, hasta);
        let mp4 = self.carpeta.join(&archivo);
        let bloque = |hay_video| Bloque { archivo: archivo.clone(), canal, inicio: desde.format(FORMATO).to_string(), fin: hasta.format(FORMATO).to_string(), hay_video };
        if mp4.exists() {
            return Ok(bloque(true));
        }
        let dav = self.carpeta.join(format!("{archivo}.dav"));
        // Cancelar (un salto, salir de la vista) quita de la cola lo que no ha empezado y evita
        // reintentos, pero NO corta una descarga ya empezada: dura 1.5–2 s y el bloque se aprovecha.
        // Cortarlas a medias puede dejar sesiones de reproducción abiertas en el DVR; el 2026-12-07
        // se trabó tras muchas descargas cortadas (hipótesis, ver CONTEXTO_SESION §12).
        static NUNCA: AtomicBool = AtomicBool::new(false);
        let bytes = embudo.descargar(prioridad, cancelar, |d| d.descargar_dav(canal, desde, hasta, &dav, &NUNCA));
        let resultado = match bytes {
            Ok(0) => Ok(bloque(false)),
            Ok(_) => {
                let parcial = self.carpeta.join(format!("{archivo}.parcial"));
                match a_mp4(&dav, &parcial).and_then(|_| std::fs::rename(&parcial, &mp4).map_err(|e| e.to_string())) {
                    Ok(()) => Ok(bloque(true)),
                    Err(e) => {
                        let _ = std::fs::remove_file(&parcial);
                        Err(ErrorEmbudo::Dvr(e))
                    }
                }
            }
            Err(e) => Err(e),
        };
        let _ = std::fs::remove_file(&dav);
        self.limpiar();
        resultado
    }

    /// Deja solo los `conservar` MP4 más recientes.
    fn limpiar(&self) {
        let Ok(leidos) = std::fs::read_dir(&self.carpeta) else { return };
        let mut mp4: Vec<(std::time::SystemTime, PathBuf)> = leidos
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "mp4"))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        if mp4.len() <= self.conservar {
            return;
        }
        mp4.sort();
        for (_, ruta) in &mp4[..mp4.len() - self.conservar] {
            let _ = std::fs::remove_file(ruta);
        }
    }
}

impl Drop for Bloques {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.carpeta);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn clip(i: &str, f: &str) -> Clip {
        Clip { canal: 1, inicio: fecha_hora(i).unwrap(), fin: fecha_hora(f).unwrap(), bytes: 1 }
    }

    #[test]
    fn junta_clips_seguidos_en_tramos() {
        let t = tramos(&[
            clip("2026-12-03 10:00:00", "2026-12-03 11:00:00"),
            clip("2026-12-03 09:00:00", "2026-12-03 10:00:01"),
            clip("2026-12-03 11:00:02", "2026-12-03 11:30:00"),
            clip("2026-12-03 12:00:00", "2026-12-03 12:10:00"),
        ]);
        assert_eq!(t, [
            Tramo { inicio: "2026-12-03 09:00:00".into(), fin: "2026-12-03 11:30:00".into() },
            Tramo { inicio: "2026-12-03 12:00:00".into(), fin: "2026-12-03 12:10:00".into() },
        ]);
    }

    #[test]
    fn reempaqueta_sin_recodificar() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            return;
        }
        let carpeta = std::env::temp_dir().join(format!("camaras-mp4-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).unwrap();
        // MPEG-TS con H.264 y tiempos grandes, como los absolutos del `.dav`.
        let ts = carpeta.join("x.ts");
        let ok = Command::new("ffmpeg")
            .args(["-nostdin", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=160x120:rate=15:duration=2", "-c:v", "libx264", "-output_ts_offset", "36000", "-f", "mpegts"])
            .arg(&ts)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            std::fs::remove_dir_all(&carpeta).unwrap();
            return; // sin libx264 en esta máquina
        }
        let mp4 = carpeta.join("x.mp4");
        a_mp4(&ts, &mp4).unwrap();
        let sonda = Command::new("ffprobe")
            .args(["-v", "error", "-show_entries", "format=start_time,duration", "-of", "default=nw=1"])
            .arg(&mp4)
            .output()
            .unwrap();
        let texto = String::from_utf8_lossy(&sonda.stdout);
        let valor = |k: &str| texto.lines().find_map(|l| l.strip_prefix(k)).and_then(|v| v.parse::<f64>().ok()).unwrap();
        // Los cuadros B corren el primer tiempo de presentación unas centésimas: no importa.
        assert!(valor("start_time=").abs() < 0.3, "{texto}");
        assert!((valor("duration=") - 2.0).abs() < 0.2, "{texto}");
        std::fs::remove_dir_all(&carpeta).unwrap();
    }

    #[test]
    fn la_carpeta_conserva_los_mas_recientes() {
        let carpeta = std::env::temp_dir().join(format!("camaras-bloques-{}", std::process::id()));
        let b = Bloques::nueva(carpeta.clone(), 2).unwrap();
        for n in 0..4 {
            std::fs::write(carpeta.join(format!("{n}.mp4")), b"x").unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        b.limpiar();
        let mut quedan: Vec<String> = std::fs::read_dir(&carpeta).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        quedan.sort();
        assert_eq!(quedan, ["2.mp4", "3.mp4"]);
        drop(b);
        assert!(!carpeta.exists());
    }
}
