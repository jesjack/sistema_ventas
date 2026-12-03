//! HTTP con autenticación digest (MD5, `qop=auth`), la del DVR Dahua. Solo GET. Lo usa el
//! transporte real, siempre dentro de un turno del embudo.

use std::io::Read;
use std::time::Duration;

use md5::{Digest, Md5};

use crate::credenciales::Credenciales;

/// Tiempos límite de las consultas (`LIGHT_TIMEOUT` de la v2): conectar 5 s, leer hasta 35 s
/// (con descargas en curso, el DVR atasca las consultas hasta ~30 s).
pub const CONECTAR: Duration = Duration::from_secs(5);
pub const LEER: Duration = Duration::from_secs(35);

fn md5_hex(texto: &str) -> String {
    Md5::digest(texto.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Los parámetros de `WWW-Authenticate: Digest realm="…", nonce="…", …`.
fn parametro(cabecera: &str, nombre: &str) -> Option<String> {
    let resto = cabecera.trim().strip_prefix("Digest").unwrap_or(cabecera);
    resto.split(',').map(str::trim).find_map(|par| {
        let (k, v) = par.split_once('=')?;
        (k.trim().eq_ignore_ascii_case(nombre)).then(|| v.trim().trim_matches('"').to_string())
    })
}

/// La cabecera `Authorization` para un reto digest.
fn autorizacion(reto: &str, credenciales: &Credenciales, ruta: &str, cnonce: &str) -> Result<String, String> {
    let realm = parametro(reto, "realm").ok_or("El DVR pidió digest sin realm.")?;
    let nonce = parametro(reto, "nonce").ok_or("El DVR pidió digest sin nonce.")?;
    let qop = parametro(reto, "qop");
    let opaque = parametro(reto, "opaque");
    let ha1 = md5_hex(&format!("{}:{realm}:{}", credenciales.usuario, credenciales.contrasena));
    let ha2 = md5_hex(&format!("GET:{ruta}"));
    let nc = "00000001";
    let (respuesta, extra) = match qop.as_deref() {
        Some(q) if q.split(',').any(|x| x.trim() == "auth") => {
            (md5_hex(&format!("{ha1}:{nonce}:{nc}:{cnonce}:auth:{ha2}")), format!(", qop=auth, nc={nc}, cnonce=\"{cnonce}\""))
        }
        _ => (md5_hex(&format!("{ha1}:{nonce}:{ha2}")), String::new()),
    };
    let mut cabecera = format!(
        "Digest username=\"{}\", realm=\"{realm}\", nonce=\"{nonce}\", uri=\"{ruta}\", response=\"{respuesta}\", algorithm=MD5{extra}",
        credenciales.usuario
    );
    if let Some(o) = opaque {
        cabecera.push_str(&format!(", opaque=\"{o}\""));
    }
    Ok(cabecera)
}

fn cnonce() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    md5_hex(&format!("{}:{}", t.as_nanos(), std::process::id()))[..16].to_string()
}

/// GET con digest. `ruta` va con su consulta (`/cgi-bin/magicBox.cgi?action=…`). Devuelve el
/// cuerpo; `leer` decide qué hacer con él (texto o un archivo grande, por partes).
pub fn get<R>(credenciales: &Credenciales, ruta: &str, leer: Duration, cuerpo: impl FnOnce(&mut dyn Read) -> Result<R, String>) -> Result<R, String> {
    let agente = ureq::AgentBuilder::new().timeout_connect(CONECTAR).timeout_read(leer).build();
    let url = format!("http://{}{ruta}", credenciales.host);
    let respuesta = match agente.get(&url).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(401, r)) => {
            let reto = r.header("WWW-Authenticate").ok_or("El DVR respondió 401 sin reto.")?.to_string();
            // Leer el cuerpo del 401 antes de reintentar deja libre la conexión.
            let _ = r.into_string();
            match agente.get(&url).set("Authorization", &autorizacion(&reto, credenciales, ruta, &cnonce())?).call() {
                Ok(r) => r,
                Err(ureq::Error::Status(401, _)) => return Err("El DVR rechazó el usuario o la contraseña.".into()),
                Err(ureq::Error::Status(c, _)) => return Err(format!("El DVR respondió {c}.")),
                Err(e) => return Err(sin_url(e)),
            }
        }
        Err(ureq::Error::Status(c, _)) => return Err(format!("El DVR respondió {c}.")),
        Err(e) => return Err(sin_url(e)),
    };
    cuerpo(&mut respuesta.into_reader())
}

/// El error de ureq trae la URL; se deja solo el motivo (por costumbre: la URL no lleva la
/// contraseña, pero sí el host).
fn sin_url(e: ureq::Error) -> String {
    match e {
        ureq::Error::Transport(t) => format!("Sin conexión con el DVR ({}).", t.kind()),
        ureq::Error::Status(c, _) => format!("El DVR respondió {c}."),
    }
}

/// GET de una consulta de texto (las respuestas `clave=valor` de los CGI).
pub fn get_texto(credenciales: &Credenciales, ruta: &str) -> Result<String, String> {
    get(credenciales, ruta, LEER, |r| {
        let mut bytes = Vec::new();
        r.take(4 * 1024 * 1024).read_to_end(&mut bytes).map_err(|e| format!("Respuesta cortada: {e}"))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })
}

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// Un servidor HTTP con digest que responde `cuerpo` a quien se autentica bien. Devuelve el
    /// host y las rutas pedidas.
    pub(crate) fn servidor_digest(usuario: &'static str, contrasena: &'static str, cuerpo: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
        let escucha = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = escucha.local_addr().unwrap().to_string();
        let pedidas = Arc::new(Mutex::new(Vec::new()));
        let registro = Arc::clone(&pedidas);
        std::thread::spawn(move || {
            for conexion in escucha.incoming().flatten() {
                let mut lector = BufReader::new(conexion.try_clone().unwrap());
                let mut primera = String::new();
                if lector.read_line(&mut primera).unwrap_or(0) == 0 {
                    continue;
                }
                let ruta = primera.split_whitespace().nth(1).unwrap_or("").to_string();
                let mut auth = None;
                loop {
                    let mut l = String::new();
                    if lector.read_line(&mut l).unwrap_or(0) == 0 || l == "\r\n" {
                        break;
                    }
                    if let Some(v) = l.strip_prefix("Authorization: ").or_else(|| l.strip_prefix("authorization: ")) {
                        auth = Some(v.trim().to_string());
                    }
                }
                registro.lock().unwrap().push(ruta.clone());
                let (realm, nonce) = ("Login to DVR", "abc123");
                let bien = auth.as_deref().is_some_and(|a| {
                    let p = |n| parametro(a, n).unwrap_or_default();
                    let ha1 = md5_hex(&format!("{usuario}:{realm}:{contrasena}"));
                    let ha2 = md5_hex(&format!("GET:{}", p("uri")));
                    let esperada = md5_hex(&format!("{ha1}:{nonce}:{}:{}:auth:{ha2}", p("nc"), p("cnonce")));
                    p("response") == esperada && p("uri") == ruta && p("opaque") == "op"
                });
                let mut salida = conexion;
                let respuesta = if bien {
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}", cuerpo.len())
                } else {
                    format!("HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Digest realm=\"{realm}\", qop=\"auth\", nonce=\"{nonce}\", opaque=\"op\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                };
                let _ = salida.write_all(respuesta.as_bytes());
            }
        });
        (host, pedidas)
    }

    #[test]
    fn digest_contra_un_servidor_falso() {
        let (host, pedidas) = servidor_digest("visor", "secreta", "deviceType=XVR\r\n");
        let bien = Credenciales { host: host.clone(), usuario: "visor".into(), contrasena: "secreta".into() };
        assert_eq!(get_texto(&bien, "/cgi-bin/magicBox.cgi?action=getDeviceType").unwrap(), "deviceType=XVR\r\n");
        let mal = Credenciales { contrasena: "otra".into(), ..bien };
        assert_eq!(get_texto(&mal, "/cgi-bin/magicBox.cgi?action=getDeviceType").unwrap_err(), "El DVR rechazó el usuario o la contraseña.");
        assert_eq!(pedidas.lock().unwrap().len(), 4, "un reto y un intento por consulta");
    }

    #[test]
    fn sin_dvr_el_error_no_trae_la_url() {
        let c = Credenciales { host: "127.0.0.1:9".into(), usuario: "u".into(), contrasena: "p".into() };
        let e = get_texto(&c, "/cgi-bin/x.cgi").unwrap_err();
        assert!(e.starts_with("Sin conexión con el DVR"), "{e}");
        assert!(!e.contains("127.0.0.1"));
    }
}
