//! Exportar: guardar un tramo de uno o varios canales como MP4 (un archivo por canal), fuera del
//! DVR, que sobrescribe lo antiguo. Sirve igual para un clip de segundos que para horas: como
//! `export_hours.py` de la v2, cada canal se pide en trozos de 2 min, **uno a la vez** y con la
//! prioridad de exportar (la reproducción siempre pasa antes), cada trozo se reempaqueta sin
//! recodificar y al final se unen con `concat` de FFmpeg. Lo que no tiene grabación se omite (el
//! video lleva la hora del DVR impresa) y se avisa cuánto faltó.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::NaiveDateTime;
use serde::Serialize;

use crate::dvr::Dvr;
use crate::embudo::{Embudo, ErrorEmbudo, Prioridad, PrioridadConsulta};
use crate::grabaciones::juntar;

/// Largo de cada trozo (`CHUNK_SECONDS` de la v2).
pub const TROZO_S: i64 = 120;
/// Un pedazo de grabación más corto que esto no se pide.
const MINIMO_S: i64 = 1;
/// Diferencia aceptada entre la duración del archivo y lo pedido (`DURATION_TOLERANCE_SECONDS`).
const TOLERANCIA_S: f64 = 1.5;
/// Para estimar el tamaño: medido en el DVR real (CBR 2048 kbps + sobrecarga).
pub const MBPS_POR_CANAL: f64 = 2.1;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Fase {
    EnCola,
    Buscando,
    Bajando,
    Uniendo,
    Listo,
    SinGrabacion,
    Error,
    Cancelado,
}

#[derive(Debug, Clone, Serialize)]
pub struct Canal {
    pub canal: u8,
    pub fase: Fase,
    pub hechos: usize,
    pub trozos: usize,
    pub bytes: u64,
    /// Segundos con grabación dentro del tramo pedido.
    pub segundos: i64,
    pub archivo: Option<String>,
    pub aviso: Option<String>,
    pub error: Option<String>,
}

/// Los trozos de un canal: lo grabado dentro de `[desde, hasta)`, partido en pedazos de `trozo_s`.
pub fn trozos(grabado: &[(NaiveDateTime, NaiveDateTime)], desde: NaiveDateTime, hasta: NaiveDateTime, trozo_s: i64) -> Vec<(NaiveDateTime, NaiveDateTime)> {
    let mut lista = Vec::new();
    for &(i, f) in grabado {
        let (mut i, f) = (i.max(desde), f.min(hasta));
        while (f - i).num_seconds() >= MINIMO_S {
            let fin = (i + chrono::Duration::seconds(trozo_s)).min(f);
            lista.push((i, fin));
            i = fin;
        }
    }
    lista
}

pub fn nombre(canal: u8, desde: NaiveDateTime, hasta: NaiveDateTime) -> String {
    format!("CAM{canal}_{}_a_{}.mp4", desde.format("%Y-%m-%d_%H-%M-%S"), hasta.format("%H-%M-%S"))
}

/// `carpeta/nombre`, o con " (2)", " (3)"… si ya existe: nunca se pisa un archivo.
pub fn ruta_libre(carpeta: &Path, nombre: &str) -> PathBuf {
    let ruta = carpeta.join(nombre);
    if !ruta.exists() {
        return ruta;
    }
    let (base, ext) = nombre.rsplit_once('.').unwrap_or((nombre, ""));
    (2..).map(|n| carpeta.join(format!("{base} ({n}).{ext}"))).find(|r| !r.exists()).unwrap()
}

/// Espacio libre donde quedaría `carpeta` (aunque aún no exista).
pub fn espacio_libre(carpeta: &Path) -> Option<u64> {
    let mut p = carpeta;
    while !p.exists() {
        p = p.parent()?;
    }
    let c = std::ffi::CString::new(p.as_os_str().as_encoded_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0).then(|| s.f_bavail as u64 * s.f_frsize as u64)
}

fn ffmpeg(args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let salida = Command::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-y"])
        .args(args)
        .output()
        .map_err(|e| format!("No se pudo ejecutar FFmpeg ({e})."))?;
    if salida.status.success() {
        Ok(())
    } else {
        Err(format!("FFmpeg: {}", String::from_utf8_lossy(&salida.stderr).lines().last().unwrap_or("falló")))
    }
}

pub fn duracion(archivo: &Path) -> Option<f64> {
    let s = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1"])
        .arg(archivo)
        .output()
        .ok()?;
    String::from_utf8_lossy(&s.stdout).trim().parse().ok()
}

/// Une los `.ts` en un MP4, en orden. `concat` recalcula los tiempos: los huecos no quedan en negro.
pub fn unir(partes: &[PathBuf], lista: &Path, salida: &Path) -> Result<(), String> {
    let texto: String = partes.iter().map(|p| format!("file '{}'\n", p.display().to_string().replace('\'', "'\\''"))).collect();
    std::fs::write(lista, texto).map_err(|e| e.to_string())?;
    let os = |s: &str| std::ffi::OsString::from(s);
    ffmpeg(&[
        &os("-f"),
        &os("concat"),
        &os("-safe"),
        &os("0"),
        &os("-i"),
        lista.as_os_str(),
        &os("-map"),
        &os("0:v:0"),
        &os("-c"),
        &os("copy"),
        &os("-movflags"),
        &os("+faststart"),
        &os("-f"),
        &os("mp4"),
        salida.as_os_str(),
    ])
}

fn a_ts(dav: &Path, ts: &Path) -> Result<(), String> {
    let os = |s: &str| std::ffi::OsString::from(s);
    ffmpeg(&[&os("-fflags"), &os("+genpts"), &os("-i"), dav.as_os_str(), &os("-map"), &os("0:v:0"), &os("-c"), &os("copy"), &os("-f"), &os("mpegts"), ts.as_os_str()])
}

/// Exporta un canal. `avance` recibe el estado cada vez que cambia.
pub fn exportar_canal(
    embudo: &Embudo<Dvr>,
    canal: u8,
    desde: NaiveDateTime,
    hasta: NaiveDateTime,
    carpeta: &Path,
    cancelar: &AtomicBool,
    avance: &mut dyn FnMut(&Canal),
) -> Canal {
    let mut c = Canal { canal, fase: Fase::Buscando, hechos: 0, trozos: 0, bytes: 0, segundos: 0, archivo: None, aviso: None, error: None };
    avance(&c);
    let falla = |mut c: Canal, e: ErrorEmbudo, avance: &mut dyn FnMut(&Canal)| {
        if e == ErrorEmbudo::Cancelada {
            c.fase = Fase::Cancelado;
        } else {
            c.fase = Fase::Error;
            c.error = Some(e.to_string());
        }
        avance(&c);
        c
    };
    let clips = match embudo.consultar(PrioridadConsulta::Usuario, cancelar, |d| d.buscar(canal, desde, hasta, 50)) {
        Ok(clips) => clips,
        Err(e) => return falla(c, e, avance),
    };
    let lista = trozos(&juntar(&clips), desde, hasta, TROZO_S);
    c.segundos = lista.iter().map(|(i, f)| (*f - *i).num_seconds()).sum();
    c.trozos = lista.len();
    if lista.is_empty() {
        c.fase = Fase::SinGrabacion;
        avance(&c);
        return c;
    }
    if let Err(e) = std::fs::create_dir_all(carpeta) {
        return falla(c, ErrorEmbudo::Dvr(format!("No se pudo crear la carpeta: {e}")), avance);
    }
    let destino = ruta_libre(carpeta, &nombre(canal, desde, hasta));
    let temporal = carpeta.join(format!(".{}.partes", destino.file_name().unwrap().to_string_lossy()));
    let _ = std::fs::remove_dir_all(&temporal);
    if let Err(e) = std::fs::create_dir_all(&temporal) {
        return falla(c, ErrorEmbudo::Dvr(format!("No se pudo crear la carpeta temporal: {e}")), avance);
    }
    let resultado = (|| {
        let mut partes = Vec::new();
        c.fase = Fase::EnCola;
        avance(&c);
        for (n, (i, f)) in lista.iter().enumerate() {
            let dav = temporal.join(format!("{n:05}.dav"));
            let bytes = embudo.descargar(Prioridad::Exportar, cancelar, |d| {
                if c.fase != Fase::Bajando {
                    c.fase = Fase::Bajando;
                    avance(&c);
                }
                d.descargar_dav(canal, *i, *f, &dav, cancelar)
            })?;
            if bytes > 0 {
                let ts = temporal.join(format!("{n:05}.ts"));
                a_ts(&dav, &ts).map_err(ErrorEmbudo::Dvr)?;
                partes.push(ts);
            }
            let _ = std::fs::remove_file(&dav);
            c.hechos = n + 1;
            c.bytes += bytes;
            avance(&c);
        }
        if partes.is_empty() {
            return Err(ErrorEmbudo::Dvr("El DVR no entregó video de ese tramo.".into()));
        }
        if cancelar.load(Ordering::Relaxed) {
            return Err(ErrorEmbudo::Cancelada);
        }
        c.fase = Fase::Uniendo;
        avance(&c);
        let parcial = temporal.join("salida.mp4");
        unir(&partes, &temporal.join("lista.txt"), &parcial).map_err(ErrorEmbudo::Dvr)?;
        std::fs::rename(&parcial, &destino).map_err(|e| ErrorEmbudo::Dvr(format!("No se pudo guardar el archivo: {e}")))?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&temporal);
    if let Err(e) = resultado {
        return falla(c, e, avance);
    }
    c.archivo = Some(destino.display().to_string());
    let pedido = (hasta - desde).num_seconds();
    let mut avisos = Vec::new();
    if c.segundos + 2 < pedido {
        avisos.push(format!("sin grabación {} del tramo (se omitió)", texto_duracion(pedido - c.segundos)));
    }
    match duracion(&destino) {
        Some(d) if (d - c.segundos as f64).abs() > TOLERANCIA_S.max(c.segundos as f64 * 0.02) => {
            avisos.push(format!("el archivo dura {} y se esperaban {}", texto_duracion(d.round() as i64), texto_duracion(c.segundos)))
        }
        None => avisos.push("no se pudo comprobar su duración".into()),
        _ => {}
    }
    c.aviso = (!avisos.is_empty()).then(|| avisos.join("; "));
    c.fase = Fase::Listo;
    avance(&c);
    c
}

pub fn texto_duracion(s: i64) -> String {
    match s {
        s if s < 60 => format!("{s} s"),
        s if s < 3600 => format!("{} min {} s", s / 60, s % 60),
        s => format!("{} h {} min", s / 3600, (s % 3600) / 60),
    }
}

/// Los canales, uno tras otro. `avance(i, canal)`: el estado del canal en la posición `i`.
pub fn exportar(
    embudo: &Embudo<Dvr>,
    canales: &[u8],
    desde: NaiveDateTime,
    hasta: NaiveDateTime,
    carpeta: &Path,
    cancelar: &AtomicBool,
    mut avance: impl FnMut(usize, &Canal),
) -> Vec<Canal> {
    let mut hechos = Vec::new();
    for (i, &canal) in canales.iter().enumerate() {
        if cancelar.load(Ordering::Relaxed) {
            let c = Canal { canal, fase: Fase::Cancelado, hechos: 0, trozos: 0, bytes: 0, segundos: 0, archivo: None, aviso: None, error: None };
            avance(i, &c);
            hechos.push(c);
            continue;
        }
        hechos.push(exportar_canal(embudo, canal, desde, hasta, carpeta, cancelar, &mut |c| avance(i, c)));
    }
    hechos
}

/// Validar lo que pide la interfaz.
pub fn validar(canales: &[u8], desde: NaiveDateTime, hasta: NaiveDateTime) -> Result<(), String> {
    if canales.is_empty() {
        return Err("Elige al menos un canal.".into());
    }
    if canales.iter().any(|c| !crate::informe::CANALES.contains(c)) {
        return Err("Canal no válido.".into());
    }
    if hasta <= desde {
        return Err("El fin debe ser después del inicio.".into());
    }
    if (hasta - desde).num_hours() > 24 {
        return Err("Como máximo 24 horas por exportación.".into());
    }
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn t(s: &str) -> NaiveDateTime {
        crate::grabaciones::fecha_hora(s).unwrap()
    }

    #[test]
    fn parte_lo_grabado_en_trozos_dentro_del_tramo() {
        let grabado = [(t("2026-12-03 10:00:00"), t("2026-12-03 10:05:00")), (t("2026-12-03 10:10:00"), t("2026-12-03 10:11:00"))];
        let l = trozos(&grabado, t("2026-12-03 10:01:00"), t("2026-12-03 10:10:30"), 120);
        let texto: Vec<String> = l.iter().map(|(i, f)| format!("{}-{}", i.format("%M:%S"), f.format("%M:%S"))).collect();
        assert_eq!(texto, ["01:00-03:00", "03:00-05:00", "10:00-10:30"]);
        assert!(trozos(&grabado, t("2026-12-03 10:06:00"), t("2026-12-03 10:09:00"), 120).is_empty());
    }

    #[test]
    fn nunca_pisa_un_archivo() {
        let carpeta = std::env::temp_dir().join(format!("camaras-exportar-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).unwrap();
        let n = nombre(2, t("2026-12-03 10:00:00"), t("2026-12-03 10:00:30"));
        assert_eq!(n, "CAM2_2026-12-03_10-00-00_a_10-00-30.mp4");
        std::fs::write(carpeta.join(&n), b"x").unwrap();
        assert!(ruta_libre(&carpeta, &n).ends_with("CAM2_2026-12-03_10-00-00_a_10-00-30 (2).mp4"));
        assert!(espacio_libre(&carpeta.join("no/existe")).is_some_and(|b| b > 0));
        std::fs::remove_dir_all(&carpeta).unwrap();
    }

    #[test]
    fn une_partes_sin_recodificar() {
        let carpeta = std::env::temp_dir().join(format!("camaras-unir-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).unwrap();
        let mut partes = Vec::new();
        for (n, offset) in [(0, "36000"), (1, "36500")] {
            let ts = carpeta.join(format!("{n}.ts"));
            let ok = Command::new("ffmpeg")
                .args(["-nostdin", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=160x120:rate=15:duration=2", "-c:v", "libx264", "-g", "15", "-output_ts_offset", offset, "-f", "mpegts"])
                .arg(&ts)
                .status()
                .is_ok_and(|s| s.success());
            if !ok {
                std::fs::remove_dir_all(&carpeta).unwrap();
                return; // sin FFmpeg con libx264 en esta máquina
            }
            partes.push(ts);
        }
        let salida = carpeta.join("x.mp4");
        unir(&partes, &carpeta.join("lista.txt"), &salida).unwrap();
        // El hueco de 498 s entre las dos partes no queda en el archivo.
        let d = duracion(&salida).unwrap();
        assert!((d - 4.0).abs() < 0.5, "duración {d}");
        std::fs::remove_dir_all(&carpeta).unwrap();
    }
}
