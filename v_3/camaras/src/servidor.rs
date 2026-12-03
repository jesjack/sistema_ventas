//! Servidor HTTP mínimo, solo en 127.0.0.1, que entrega los bloques MP4 a la vista web (el
//! `<video>` de WebKitGTK necesita una URL con rangos para buscar dentro del archivo).
//!
//! Solo sirve archivos de una carpeta, con nombres simples, bajo una clave al azar en la ruta
//! (`/<clave>/<archivo>`): otro programa de la PC no puede adivinar las URLs.

use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

/// Los flujos en vivo publicados, por nombre (`vivo-<canal>-<n>.mp4`).
static VIVOS: std::sync::Mutex<Option<std::collections::HashMap<String, std::sync::Arc<crate::vivo::Emisora>>>> = std::sync::Mutex::new(None);

pub fn publicar(nombre: &str, emisora: std::sync::Arc<crate::vivo::Emisora>) {
    VIVOS.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(Default::default).insert(nombre.to_string(), emisora);
}

pub fn retirar(nombre: &str) {
    if let Some(m) = VIVOS.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        m.remove(nombre);
    }
}

fn vivo(nombre: &str) -> Option<std::sync::Arc<crate::vivo::Emisora>> {
    VIVOS.lock().unwrap_or_else(|p| p.into_inner()).as_ref()?.get(nombre).cloned()
}

/// Un flujo en vivo: el inicio y los fragmentos según llegan, hasta que se cierre o el
/// espectador se vaya. Sin largo ni rangos (no se puede buscar en el vivo).
fn transmitir(emisora: &crate::vivo::Emisora, salida: &mut TcpStream) -> std::io::Result<()> {
    let Some((inicio, mut desde)) = emisora.suscribir(Duration::from_secs(15)) else {
        return salida.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    };
    salida.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n")?;
    salida.write_all(&inicio)?;
    while let Some((lista, siguiente)) = emisora.desde(desde, Duration::from_secs(2)) {
        for f in lista {
            salida.write_all(&f)?;
        }
        salida.flush()?;
        desde = siguiente;
    }
    Ok(())
}

pub struct Servidor {
    puerto: u16,
    clave: String,
}

fn clave_al_azar() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes)).map_err(|e| format!("Sin números al azar: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

impl Servidor {
    pub fn iniciar(carpeta: PathBuf) -> Result<Self, String> {
        let escucha = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("No se pudo abrir el servidor de video: {e}"))?;
        let puerto = escucha.local_addr().map_err(|e| e.to_string())?.port();
        let clave = clave_al_azar()?;
        let prefijo = format!("/{clave}/");
        std::thread::Builder::new()
            .name("video-local".into())
            .spawn(move || {
                for conexion in escucha.incoming().flatten() {
                    let (carpeta, prefijo) = (carpeta.clone(), prefijo.clone());
                    let _ = std::thread::Builder::new().name("video-local-c".into()).spawn(move || {
                        let _ = atender(conexion, &carpeta, &prefijo);
                    });
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Servidor { puerto, clave })
    }

    pub fn url(&self, archivo: &str) -> String {
        format!("http://127.0.0.1:{}/{}/{archivo}", self.puerto, self.clave)
    }
}

fn nombre_valido(n: &str) -> bool {
    !n.is_empty() && n.len() < 128 && !n.starts_with('.') && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// `bytes=a-b`, `bytes=a-` o `bytes=-n` → (desde, hasta inclusive).
fn rango(valor: &str, largo: u64) -> Option<(u64, u64)> {
    let (a, b) = valor.trim().strip_prefix("bytes=")?.split(',').next()?.split_once('-')?;
    let (a, b) = (a.trim(), b.trim());
    let (desde, hasta) = match (a.is_empty(), b.is_empty()) {
        (true, false) => {
            let n: u64 = b.parse().ok()?;
            (largo.saturating_sub(n), largo.checked_sub(1)?)
        }
        (false, _) => {
            let desde: u64 = a.parse().ok()?;
            let hasta = if b.is_empty() { largo.checked_sub(1)? } else { b.parse::<u64>().ok()?.min(largo.checked_sub(1)?) };
            (desde, hasta)
        }
        _ => return None,
    };
    (desde <= hasta && hasta < largo).then_some((desde, hasta))
}

fn atender(conexion: TcpStream, carpeta: &std::path::Path, prefijo: &str) -> std::io::Result<()> {
    conexion.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut salida = conexion.try_clone()?;
    let mut entrada = BufReader::new(conexion);
    // Conexión persistente: WebKit pide varios rangos por la misma.
    loop {
        let mut linea = String::new();
        if entrada.read_line(&mut linea)? == 0 {
            return Ok(());
        }
        let mut partes = linea.split_whitespace();
        let (metodo, ruta) = (partes.next().unwrap_or(""), partes.next().unwrap_or(""));
        let mut rango_pedido = None;
        loop {
            let mut cabecera = String::new();
            if entrada.read_line(&mut cabecera)? == 0 || cabecera.trim().is_empty() {
                break;
            }
            if let Some((k, v)) = cabecera.split_once(':')
                && k.trim().eq_ignore_ascii_case("range")
            {
                rango_pedido = Some(v.trim().to_string());
            }
        }
        // Lo que va después de `?` no cuenta (la interfaz lo usa para forzar otra conexión).
        let ruta = ruta.split('?').next().unwrap_or(ruta);
        let nombre = ruta.strip_prefix(prefijo).filter(|n| nombre_valido(n));
        if let Some(e) = nombre.filter(|_| metodo == "GET").and_then(vivo) {
            let _ = salida.set_write_timeout(Some(Duration::from_secs(10)));
            return transmitir(&e, &mut salida);
        }
        let archivo = nombre.map(|n| carpeta.join(n));
        let abierto = match (metodo, archivo) {
            ("GET" | "HEAD", Some(a)) => std::fs::File::open(a).ok(),
            _ => None,
        };
        let Some(mut f) = abierto else {
            salida.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")?;
            continue;
        };
        let largo = f.metadata()?.len();
        let comunes = "Content-Type: video/mp4\r\nAccept-Ranges: bytes\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\n";
        let (desde, hasta, encabezado) = match rango_pedido.as_deref().map(|r| rango(r, largo)) {
            Some(Some((d, h))) => (d, h, format!("HTTP/1.1 206 Partial Content\r\n{comunes}Content-Range: bytes {d}-{h}/{largo}\r\nContent-Length: {}\r\n\r\n", h - d + 1)),
            Some(None) => {
                salida.write_all(format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{largo}\r\nContent-Length: 0\r\n\r\n").as_bytes())?;
                continue;
            }
            None => (0, largo.saturating_sub(1), format!("HTTP/1.1 200 OK\r\n{comunes}Content-Length: {largo}\r\n\r\n")),
        };
        salida.write_all(encabezado.as_bytes())?;
        if metodo == "GET" && largo > 0 {
            f.seek(SeekFrom::Start(desde))?;
            std::io::copy(&mut f.take(hasta - desde + 1), &mut salida)?;
        }
        salida.flush()?;
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn pedir(url_ruta: &str, puerto: u16, extra: &str) -> String {
        let mut c = TcpStream::connect(("127.0.0.1", puerto)).unwrap();
        write!(c, "GET {url_ruta} HTTP/1.1\r\nHost: x\r\n{extra}Connection: close\r\n\r\n").unwrap();
        c.shutdown(std::net::Shutdown::Write).unwrap();
        let mut r = String::new();
        let _ = c.read_to_string(&mut r);
        r
    }

    #[test]
    fn entrega_rangos_y_nada_fuera_de_la_carpeta() {
        let carpeta = std::env::temp_dir().join(format!("camaras-servidor-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).unwrap();
        std::fs::write(carpeta.join("a.mp4"), b"0123456789").unwrap();
        let s = Servidor::iniciar(carpeta.clone()).unwrap();
        let ruta = |n: &str| s.url(n).split_once(&format!(":{}", s.puerto)).unwrap().1.to_string();
        let todo = pedir(&ruta("a.mp4"), s.puerto, "");
        assert!(pedir(&format!("{}?3", ruta("a.mp4")), s.puerto, "").ends_with("0123456789"));
        assert!(todo.starts_with("HTTP/1.1 200") && todo.ends_with("0123456789"), "{todo}");
        let parte = pedir(&ruta("a.mp4"), s.puerto, "Range: bytes=2-4\r\n");
        assert!(parte.starts_with("HTTP/1.1 206") && parte.contains("bytes 2-4/10") && parte.ends_with("234"), "{parte}");
        assert!(pedir(&ruta("a.mp4"), s.puerto, "Range: bytes=-3\r\n").ends_with("789"));
        assert!(pedir(&ruta("a.mp4"), s.puerto, "Range: bytes=20-\r\n").starts_with("HTTP/1.1 416"));
        assert!(pedir("/otra-clave/a.mp4", s.puerto, "").starts_with("HTTP/1.1 404"));
        assert!(pedir(&ruta("..%2Fetc"), s.puerto, "").starts_with("HTTP/1.1 404"));
        assert!(pedir(&format!("/{}/../a.mp4", s.clave), s.puerto, "").starts_with("HTTP/1.1 404"));
        std::fs::remove_dir_all(&carpeta).unwrap();
    }
}
