//! El vivo: una sesión RTSP por canal (substream), con `retina` dentro de este proceso. La
//! contraseña va en sus credenciales, nunca en una URL ni en la línea de comandos de otro
//! programa. Cada cuadro H.264 se empaqueta aquí mismo como MP4 fragmentado (un fragmento por
//! cuadro, sin recodificar) y la [`Emisora`] lo reparte al `<video>` por el servidor local.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use futures_util::StreamExt;

use crate::credenciales::Credenciales;

/// `subtype=1`: el substream (352×240 a 15 cps), el que usaba la v2 para el vivo.
pub const SUBSTREAM: u8 = 1;
/// Fragmentos que se guardan para quien llega tarde (unos segundos a 15 cps).
const GUARDAR: usize = 120;
/// Sin cuadros en este tiempo, la sesión se da por caída.
const SIN_CUADROS: Duration = Duration::from_secs(10);
const ABRIR: Duration = Duration::from_secs(15);

// ---- MP4 fragmentado ---------------------------------------------------------------------------

fn caja(tipo: &[u8; 4], partes: &[&[u8]]) -> Vec<u8> {
    let largo = 8 + partes.iter().map(|p| p.len()).sum::<usize>();
    let mut v = Vec::with_capacity(largo);
    v.extend_from_slice(&(largo as u32).to_be_bytes());
    v.extend_from_slice(tipo);
    for p in partes {
        v.extend_from_slice(p);
    }
    v
}

/// Caja "completa": versión y banderas antes del contenido.
fn caja_c(tipo: &[u8; 4], version: u8, banderas: u32, partes: &[&[u8]]) -> Vec<u8> {
    let mut vb = banderas.to_be_bytes();
    vb[0] = version;
    let mut todo: Vec<&[u8]> = vec![&vb];
    todo.extend_from_slice(partes);
    caja(tipo, &todo)
}

const MATRIZ: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

fn matriz() -> Vec<u8> {
    MATRIZ.iter().flat_map(|m| m.to_be_bytes()).collect()
}

/// `ftyp` + `moov` de una pista de video H.264. `avcc`: el AVCDecoderConfigurationRecord.
pub fn inicio(ancho: u32, alto: u32, escala: u32, avcc: &[u8]) -> Vec<u8> {
    let ftyp = caja(b"ftyp", &[b"iso5", &0u32.to_be_bytes(), b"iso5iso6mp41"]);
    let mut mvhd = Vec::new();
    mvhd.extend_from_slice(&[0u8; 8]); // creación, modificación
    mvhd.extend_from_slice(&1000u32.to_be_bytes());
    mvhd.extend_from_slice(&0u32.to_be_bytes()); // duración
    mvhd.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // velocidad 1.0
    mvhd.extend_from_slice(&0x0100u16.to_be_bytes()); // volumen
    mvhd.extend_from_slice(&[0u8; 10]);
    mvhd.extend_from_slice(&matriz());
    mvhd.extend_from_slice(&[0u8; 24]);
    mvhd.extend_from_slice(&2u32.to_be_bytes()); // siguiente pista
    let mvhd = caja_c(b"mvhd", 0, 0, &[&mvhd]);

    let mut tkhd = Vec::new();
    tkhd.extend_from_slice(&[0u8; 8]);
    tkhd.extend_from_slice(&1u32.to_be_bytes()); // pista 1
    tkhd.extend_from_slice(&[0u8; 4]);
    tkhd.extend_from_slice(&0u32.to_be_bytes()); // duración
    tkhd.extend_from_slice(&[0u8; 8]);
    tkhd.extend_from_slice(&[0u8; 4]); // capa, grupo alterno
    tkhd.extend_from_slice(&[0u8; 4]); // volumen, reservado
    tkhd.extend_from_slice(&matriz());
    tkhd.extend_from_slice(&(ancho << 16).to_be_bytes());
    tkhd.extend_from_slice(&(alto << 16).to_be_bytes());
    let tkhd = caja_c(b"tkhd", 0, 3, &[&tkhd]);

    let mut mdhd = Vec::new();
    mdhd.extend_from_slice(&[0u8; 8]);
    mdhd.extend_from_slice(&escala.to_be_bytes());
    mdhd.extend_from_slice(&0u32.to_be_bytes());
    mdhd.extend_from_slice(&0x55c4u16.to_be_bytes()); // idioma "und"
    mdhd.extend_from_slice(&[0u8; 2]);
    let mdhd = caja_c(b"mdhd", 0, 0, &[&mdhd]);
    let hdlr = caja_c(b"hdlr", 0, 0, &[&[0u8; 4], b"vide", &[0u8; 12], b"Video\0"]);

    let mut avc1 = Vec::new();
    avc1.extend_from_slice(&[0u8; 6]);
    avc1.extend_from_slice(&1u16.to_be_bytes()); // índice de referencia de datos
    avc1.extend_from_slice(&[0u8; 16]);
    avc1.extend_from_slice(&(ancho as u16).to_be_bytes());
    avc1.extend_from_slice(&(alto as u16).to_be_bytes());
    avc1.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // 72 ppp
    avc1.extend_from_slice(&0x0048_0000u32.to_be_bytes());
    avc1.extend_from_slice(&0u32.to_be_bytes());
    avc1.extend_from_slice(&1u16.to_be_bytes()); // cuadros por muestra
    avc1.extend_from_slice(&[0u8; 32]); // nombre del compresor
    avc1.extend_from_slice(&0x0018u16.to_be_bytes()); // profundidad
    avc1.extend_from_slice(&(-1i16).to_be_bytes());
    let avcc = caja(b"avcC", &[avcc]);
    let avc1 = caja(b"avc1", &[&avc1, &avcc]);
    let stsd = caja_c(b"stsd", 0, 0, &[&1u32.to_be_bytes(), &avc1]);
    let vacia = |t: &[u8; 4]| caja_c(t, 0, 0, &[&0u32.to_be_bytes()]);
    let stsz = caja_c(b"stsz", 0, 0, &[&0u32.to_be_bytes(), &0u32.to_be_bytes()]);
    let stbl = caja(b"stbl", &[&stsd, &vacia(b"stts"), &vacia(b"stsc"), &stsz, &vacia(b"stco")]);
    let dref = caja_c(b"dref", 0, 0, &[&1u32.to_be_bytes(), &caja_c(b"url ", 0, 1, &[])]);
    let dinf = caja(b"dinf", &[&dref]);
    let vmhd = caja_c(b"vmhd", 0, 1, &[&[0u8; 8]]);
    let minf = caja(b"minf", &[&vmhd, &dinf, &stbl]);
    let mdia = caja(b"mdia", &[&mdhd, &hdlr, &minf]);
    let trak = caja(b"trak", &[&tkhd, &mdia]);
    let trex = caja_c(b"trex", 0, 0, &[&1u32.to_be_bytes(), &1u32.to_be_bytes(), &[0u8; 12]]);
    let mvex = caja(b"mvex", &[&trex]);
    let moov = caja(b"moov", &[&mvhd, &trak, &mvex]);
    [ftyp, moov].concat()
}

/// `moof` + `mdat` de un cuadro. `tiempo` y `duracion` en la escala de la pista.
pub fn fragmento(secuencia: u32, tiempo: u64, duracion: u32, clave: bool, datos: &[u8]) -> Vec<u8> {
    let mfhd = caja_c(b"mfhd", 0, 0, &[&secuencia.to_be_bytes()]);
    let tfhd = caja_c(b"tfhd", 0, 0x02_0000, &[&1u32.to_be_bytes()]); // default-base-is-moof
    let tfdt = caja_c(b"tfdt", 1, 0, &[&tiempo.to_be_bytes()]);
    let banderas_muestra: u32 = if clave { 0x0200_0000 } else { 0x0101_0000 };
    // data-offset, duración, tamaño y banderas de cada muestra.
    // encabezado (8) + versión y banderas (4) + cuántas (4) + data-offset (4) + una muestra (12).
    let trun_largo = 8 + 4 + 4 + 4 + 12;
    let moof_largo = 8 + mfhd.len() + 8 + tfhd.len() + tfdt.len() + trun_largo;
    let desplazamiento = (moof_largo + 8) as u32;
    let trun = caja_c(
        b"trun",
        0,
        0x0701,
        &[&1u32.to_be_bytes(), &desplazamiento.to_be_bytes(), &duracion.to_be_bytes(), &(datos.len() as u32).to_be_bytes(), &banderas_muestra.to_be_bytes()],
    );
    let traf = caja(b"traf", &[&tfhd, &tfdt, &trun]);
    let moof = caja(b"moof", &[&mfhd, &traf]);
    debug_assert_eq!(moof.len(), moof_largo);
    let mut v = moof;
    v.extend_from_slice(&caja(b"mdat", &[datos]));
    v
}

// ---- Emisora: lo que reparte el servidor ------------------------------------------------------

#[derive(Default)]
struct Cola {
    inicio: Option<Arc<Vec<u8>>>,
    /// (número, es clave, bytes).
    fragmentos: VecDeque<(u64, bool, Arc<Vec<u8>>)>,
    siguiente: u64,
    cerrada: bool,
}

/// El flujo de un canal en vivo: el segmento de inicio y los últimos fragmentos.
#[derive(Default)]
pub struct Emisora {
    cola: Mutex<Cola>,
    cambio: Condvar,
}

impl Emisora {
    fn poner_inicio(&self, bytes: Vec<u8>) {
        self.cola.lock().unwrap_or_else(|p| p.into_inner()).inicio = Some(Arc::new(bytes));
        self.cambio.notify_all();
    }

    fn poner(&self, clave: bool, bytes: Vec<u8>) {
        let mut c = self.cola.lock().unwrap_or_else(|p| p.into_inner());
        let n = c.siguiente;
        c.siguiente += 1;
        c.fragmentos.push_back((n, clave, Arc::new(bytes)));
        while c.fragmentos.len() > GUARDAR {
            c.fragmentos.pop_front();
        }
        drop(c);
        self.cambio.notify_all();
    }

    pub fn cerrar(&self) {
        self.cola.lock().unwrap_or_else(|p| p.into_inner()).cerrada = true;
        self.cambio.notify_all();
    }

    /// Para un espectador nuevo: el inicio y el número del último fragmento clave.
    pub fn suscribir(&self, espera: Duration) -> Option<(Arc<Vec<u8>>, u64)> {
        let c = self.cola.lock().unwrap_or_else(|p| p.into_inner());
        let (c, _) = self
            .cambio
            .wait_timeout_while(c, espera, |c| !c.cerrada && (c.inicio.is_none() || !c.fragmentos.iter().any(|f| f.1)))
            .unwrap_or_else(|p| p.into_inner());
        let inicio = c.inicio.clone()?;
        let desde = c.fragmentos.iter().rev().find(|f| f.1)?.0;
        Some((inicio, desde))
    }

    /// Los fragmentos desde `desde` (espera hasta `espera` si aún no hay). `None`: se cerró. Si el
    /// espectador se quedó atrás de lo guardado, salta al último fragmento clave.
    pub fn desde(&self, desde: u64, espera: Duration) -> Option<(Vec<Arc<Vec<u8>>>, u64)> {
        let c = self.cola.lock().unwrap_or_else(|p| p.into_inner());
        let (c, _) = self.cambio.wait_timeout_while(c, espera, |c| !c.cerrada && c.siguiente <= desde).unwrap_or_else(|p| p.into_inner());
        if c.cerrada {
            return None;
        }
        let primero = c.fragmentos.front().map_or(c.siguiente, |f| f.0);
        let desde = if desde < primero { c.fragmentos.iter().rev().find(|f| f.1).map_or(c.siguiente, |f| f.0) } else { desde };
        let lista: Vec<Arc<Vec<u8>>> = c.fragmentos.iter().filter(|f| f.0 >= desde).map(|f| f.2.clone()).collect();
        Some((lista, c.siguiente))
    }
}

// ---- La sesión RTSP ------------------------------------------------------------------------------

/// Una sesión en vivo abierta. Al soltarla se cierra la conexión con el DVR (TEARDOWN).
pub struct SesionVivo {
    emisora: Arc<Emisora>,
    parar: Arc<AtomicBool>,
    hilo: Option<std::thread::JoinHandle<()>>,
}

impl SesionVivo {
    pub fn emisora(&self) -> Arc<Emisora> {
        self.emisora.clone()
    }

    /// ¿Sigue llegando video?
    pub fn viva(&self) -> bool {
        self.hilo.as_ref().is_some_and(|h| !h.is_finished())
    }
}

impl Drop for SesionVivo {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::SeqCst);
        self.emisora.cerrar();
        if let Some(h) = self.hilo.take() {
            let _ = h.join();
        }
    }
}

/// Abre la sesión (DESCRIBE, SETUP, PLAY) y vuelve cuando ya está reproduciendo; los cuadros
/// siguen en un hilo propio.
pub fn abrir(credenciales: &Credenciales, canal: u8) -> Result<SesionVivo, String> {
    let url = url::Url::parse(&format!("rtsp://{}:554/cam/realmonitor?channel={canal}&subtype={SUBSTREAM}", credenciales.host))
        .map_err(|_| "Dirección del DVR no válida.".to_string())?;
    let creds = retina::client::Credentials { username: credenciales.usuario.clone(), password: credenciales.contrasena.clone() };
    let emisora = Arc::new(Emisora::default());
    let parar = Arc::new(AtomicBool::new(false));
    let (listo_tx, listo_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    let (e, p) = (emisora.clone(), parar.clone());
    let hilo = std::thread::Builder::new()
        .name(format!("vivo-{canal}"))
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(error) => {
                    let _ = listo_tx.send(Err(error.to_string()));
                    return;
                }
            };
            rt.block_on(sesion(url, creds, canal, e.clone(), p, listo_tx));
            e.cerrar();
        })
        .map_err(|e| e.to_string())?;
    let s = SesionVivo { emisora, parar, hilo: Some(hilo) };
    match listo_rx.recv_timeout(ABRIR) {
        Ok(Ok(())) => Ok(s),
        Ok(Err(e)) => Err(e),
        Err(_) => {
            // Se deja que `Drop` pare el hilo (y cierre lo que haya alcanzado a abrir).
            s.parar.store(true, Ordering::SeqCst);
            Err(format!("El canal {canal} no respondió a tiempo."))
        }
    }
}

/// El texto de un error de retina sin la URL (lleva el host).
fn sin_url(e: impl std::fmt::Display) -> String {
    let t = e.to_string();
    let t = t.split(" rtsp://").next().unwrap_or(&t).to_string();
    if t.contains("401") || t.to_lowercase().contains("unauthorized") { "El DVR rechazó el usuario o la contraseña.".into() } else { format!("Vivo: {}", t.chars().take(160).collect::<String>()) }
}

async fn sesion(url: url::Url, creds: retina::client::Credentials, canal: u8, emisora: Arc<Emisora>, parar: Arc<AtomicBool>, listo: std::sync::mpsc::Sender<Result<(), String>>) {
    use retina::client::{PlayOptions, Session, SessionOptions, SetupOptions};
    let abrir = async {
        let opciones = SessionOptions::default()
            .creds(Some(creds))
            .user_agent("sistema-de-ventas".into());
        let mut s = Session::describe(url, opciones).await.map_err(sin_url)?;
        let i = s.streams().iter().position(|s| s.media() == "video" && s.encoding_name() == "h264").ok_or("El canal no ofrece video H.264.")?;
        s.setup(i, SetupOptions::default().frame_format(retina::codec::FrameFormat::MP4)).await.map_err(sin_url)?;
        let s = s.play(PlayOptions::default()).await.map_err(sin_url)?.demuxed().map_err(sin_url)?;
        Ok::<_, String>((s, i))
    };
    let (mut s, i) = match tokio::time::timeout(ABRIR, abrir).await {
        Ok(Ok(x)) => x,
        Ok(Err(e)) => {
            let _ = listo.send(Err(e));
            return;
        }
        Err(_) => {
            let _ = listo.send(Err(format!("El canal {canal} no respondió a tiempo.")));
            return;
        }
    };
    let _ = listo.send(Ok(()));
    let mut secuencia = 1u32;
    let mut inicio_puesto = false;
    // Se guarda un cuadro para saber su duración al llegar el siguiente.
    let mut pendiente: Option<(i64, bool, Vec<u8>)> = None;
    let mut primero: Option<i64> = None;
    let mut ultimo = std::time::Instant::now();
    while !parar.load(Ordering::Relaxed) {
        let item = match tokio::time::timeout(Duration::from_millis(500), s.next()).await {
            // Cada medio segundo se revisa `parar`; sin cuadros por mucho rato, la sesión se cierra.
            Err(_) if ultimo.elapsed() > SIN_CUADROS => {
                log::warn!("vivo canal {canal}: sin video por {} s", SIN_CUADROS.as_secs());
                break;
            }
            Err(_) => continue,
            Ok(None) => break,
            Ok(Some(Err(e))) => {
                log::warn!("vivo canal {canal}: {}", sin_url(e));
                break;
            }
            Ok(Some(Ok(item))) => item,
        };
        let retina::codec::CodecItem::VideoFrame(cuadro) = item else { continue };
        ultimo = std::time::Instant::now();
        if !inicio_puesto || cuadro.has_new_parameters() {
            let Some(retina::codec::ParametersRef::Video(v)) = s.streams()[i].parameters() else { continue };
            if inicio_puesto {
                // Otra resolución a media sesión: se termina y el espectador vuelve a abrir.
                log::warn!("vivo canal {canal}: cambiaron los parámetros del video");
                break;
            }
            if !cuadro.is_random_access_point() {
                continue;
            }
            let (ancho, alto) = v.pixel_dimensions();
            emisora.poner_inicio(inicio(ancho, alto, 90_000, v.extra_data()));
            inicio_puesto = true;
        }
        let t = cuadro.timestamp().elapsed();
        let base = *primero.get_or_insert(t);
        let t = t - base;
        if let Some((tp, clave, datos)) = pendiente.take() {
            let d = (t - tp).clamp(1, 90_000) as u32;
            emisora.poner(clave, fragmento(secuencia, tp.max(0) as u64, d, clave, &datos));
            secuencia = secuencia.wrapping_add(1);
        }
        pendiente = Some((t, cuadro.is_random_access_point(), cuadro.into_data()));
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Recorre las cajas de primer nivel: (tipo, largo).
    fn cajas(b: &[u8]) -> Vec<(String, usize)> {
        let mut v = Vec::new();
        let mut i = 0;
        while i + 8 <= b.len() {
            let n = u32::from_be_bytes(b[i..i + 4].try_into().unwrap()) as usize;
            v.push((String::from_utf8_lossy(&b[i + 4..i + 8]).into_owned(), n));
            assert!(n >= 8 && i + n <= b.len(), "caja rota en {i}");
            i += n;
        }
        assert_eq!(i, b.len());
        v
    }

    #[test]
    fn el_mp4_fragmentado_esta_bien_formado() {
        let avcc = [1u8, 0x64, 0, 0x1e, 0xff, 0xe1, 0, 4, 0x67, 0x64, 0, 0x1e, 1, 0, 4, 0x68, 0xee, 0x3c, 0x80];
        let i = inicio(352, 240, 90_000, &avcc);
        assert_eq!(cajas(&i).iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["ftyp", "moov"]);
        let f = fragmento(1, 0, 6000, true, &[0, 0, 0, 2, 0x65, 0x88]);
        let c = cajas(&f);
        assert_eq!(c.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["moof", "mdat"]);
        // data_offset del trun apunta justo a los datos del mdat.
        let pos = f.windows(4).position(|w| w == b"trun").unwrap();
        let off = u32::from_be_bytes(f[pos + 12..pos + 16].try_into().unwrap()) as usize;
        assert_eq!(&f[off..], &[0, 0, 0, 2, 0x65, 0x88]);
    }

    #[test]
    fn ffprobe_lee_el_flujo() {
        // Un H.264 real (de FFmpeg) re-empaquetado con nuestras cajas: ffprobe debe ver 15 cuadros.
        let carpeta = std::env::temp_dir().join(format!("camaras-fmp4-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).unwrap();
        let mp4 = carpeta.join("ref.mp4");
        let ok = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=352x240:rate=15:duration=1", "-c:v", "libx264", "-bf", "0", "-g", "15", "-movflags", "+faststart"])
            .arg(&mp4)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            std::fs::remove_dir_all(&carpeta).unwrap();
            return;
        }
        // Sacar avcC y las muestras con ffmpeg sería mucho; basta con el avcC del archivo y sus
        // muestras en orden (sin B-frames, mdat contiguo).
        let b = std::fs::read(&mp4).unwrap();
        let p = b.windows(4).position(|w| w == b"avcC").unwrap();
        let n = u32::from_be_bytes(b[p - 4..p].try_into().unwrap()) as usize;
        let avcc = &b[p + 4..p - 4 + n];
        let ps = b.windows(4).position(|w| w == b"stsz").unwrap();
        let cuenta = u32::from_be_bytes(b[ps + 12..ps + 16].try_into().unwrap()) as usize;
        let tamanos: Vec<usize> = (0..cuenta).map(|k| u32::from_be_bytes(b[ps + 16 + 4 * k..ps + 20 + 4 * k].try_into().unwrap()) as usize).collect();
        let pm = b.windows(4).position(|w| w == b"mdat").unwrap() + 4;
        let mut salida = inicio(352, 240, 90_000, avcc);
        let mut pos = pm;
        for (k, t) in tamanos.iter().enumerate() {
            salida.extend(fragmento(k as u32 + 1, k as u64 * 6000, 6000, k == 0, &b[pos..pos + t]));
            pos += t;
        }
        let nuestro = carpeta.join("nuestro.mp4");
        std::fs::write(&nuestro, &salida).unwrap();
        let s = std::process::Command::new("ffprobe")
            .args(["-v", "error", "-count_frames", "-select_streams", "v:0", "-show_entries", "stream=nb_read_frames,width,height", "-of", "default=nw=1"])
            .arg(&nuestro)
            .output()
            .unwrap();
        let texto = String::from_utf8_lossy(&s.stdout);
        assert!(texto.contains("width=352") && texto.contains("nb_read_frames=15"), "{texto} {}", String::from_utf8_lossy(&s.stderr));
        std::fs::remove_dir_all(&carpeta).unwrap();
    }

    #[test]
    fn la_emisora_entrega_desde_el_ultimo_cuadro_clave() {
        let e = Emisora::default();
        e.poner_inicio(vec![1]);
        for k in 0..10 {
            e.poner(k % 4 == 0, vec![k as u8]);
        }
        let (ini, desde) = e.suscribir(Duration::from_millis(10)).unwrap();
        assert_eq!((ini.as_slice(), desde), (&[1u8][..], 8));
        let (lista, sig) = e.desde(desde, Duration::from_millis(10)).unwrap();
        assert_eq!(lista.iter().map(|f| f[0]).collect::<Vec<_>>(), [8, 9]);
        assert_eq!(sig, 10);
        e.cerrar();
        assert!(e.desde(sig, Duration::from_millis(10)).is_none());
    }
}
