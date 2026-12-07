//! El DVR real: el transporte que solo el embudo usa. No se puede construir fuera de este módulo:
//! [`abrir`] lo entrega ya dentro de su [`Embudo`].

use std::fs::File;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use chrono::NaiveDateTime;

use crate::credenciales;
use crate::embudo::{Embudo, ErrorEmbudo, PrioridadConsulta, Transporte};
use crate::http;
use crate::limites::Limites;

pub struct Dvr {
    /// Credenciales, conexiones reusables y el último reto digest (ver [`http::Sesion`]).
    http: http::Sesion,
    /// El candado entre procesos (ver [`abrir`]); se suelta al soltar el embudo.
    _candado: Option<File>,
}

/// Candado en la carpeta compartida: un solo proceso de la v3 habla con el DVR a la vez (la caja
/// instalada de cualquier usuario o la de desarrollo). Si no, cada uno tendría su embudo y sus
/// límites se sumarían, como pasaba entre procesos de la v2 antes de su servicio aparte.
pub const CANDADO: &str = "dvr.lock";

fn tomar_candado(carpeta: &Path) -> Result<File, String> {
    let ruta = carpeta.join(CANDADO);
    let archivo = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&ruta)
        .or_else(|_| File::open(&ruta))
        .map_err(|e| format!("No se pudo abrir {}: {e}", ruta.display()))?;
    // Lo crea quien llega primero; que los demás usuarios también puedan abrirlo.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::io::AsRawFd;
        let _ = std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o666));
        if unsafe { libc::flock(archivo.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err("Otra ventana de la caja está usando las cámaras: ciérrala primero.".into());
        }
    }
    Ok(archivo)
}

impl Transporte for Dvr {
    type Vivo = crate::vivo::SesionVivo;
    /// RTSP del substream (ver [`crate::vivo`]); el embudo lo llama de uno en uno.
    fn abrir_vivo(&self, canal: u8) -> Result<crate::vivo::SesionVivo, String> {
        crate::vivo::abrir(self.http.credenciales(), canal)
    }
}

impl Dvr {
    /// Una consulta de texto (`/cgi-bin/…`). Solo dentro de un turno del embudo.
    pub fn consulta(&self, ruta: &str) -> Result<String, String> {
        self.http.get_texto(ruta)
    }

    pub(crate) fn http(&self) -> &http::Sesion {
        &self.http
    }
}

/// ¿Está abierto algo de la v2 que habla con el DVR (el visor, su servicio de descargas o el
/// archivador)? Entonces hay DOS embudos y sus límites se sumarían: la v3 no se conecta.
pub fn v2_usando_el_dvr() -> bool {
    let Ok(procesos) = std::fs::read_dir("/proc") else { return false };
    procesos.flatten().any(|p| {
        std::fs::read(p.path().join("cmdline")).is_ok_and(|c| {
            let c = String::from_utf8_lossy(&c);
            c.contains("camera_viewer") && !c.contains("grep")
        })
    })
}

/// El embudo del DVR de la tienda, con las credenciales de `<carpeta>/dvr.env`.
pub fn abrir(carpeta: &Path) -> Result<Embudo<Dvr>, String> {
    if v2_usando_el_dvr() {
        return Err("El visor de cámaras de la v2 está abierto: ciérralo antes (no deben hablar los dos con el DVR).".into());
    }
    let credenciales = credenciales::leer(&carpeta.join(credenciales::ARCHIVO))?;
    let candado = tomar_candado(carpeta)?;
    Ok(Embudo::nuevo(Dvr { http: http::Sesion::nueva(credenciales), _candado: Some(candado) }, Limites::DVR))
}

/// `clave=valor` por línea, como responden los CGI de Dahua.
pub fn pares(texto: &str) -> Vec<(String, String)> {
    texto
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .filter(|(k, _)| !k.is_empty())
        .collect()
}

/// Un archivo de grabación del DVR (de `mediaFileFind`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip {
    pub canal: u8,
    pub inicio: NaiveDateTime,
    pub fin: NaiveDateTime,
    pub bytes: u64,
}

/// Las líneas `items[N].Campo=valor` de `findNextFile`, en el orden de N.
pub fn clips_de(canal: u8, texto: &str) -> Vec<Clip> {
    let mut campos: std::collections::BTreeMap<usize, std::collections::HashMap<String, String>> = Default::default();
    for (k, v) in pares(texto) {
        let Some(resto) = k.strip_prefix("items[") else { continue };
        let Some((n, campo)) = resto.split_once("].") else { continue };
        if let Ok(n) = n.parse() {
            campos.entry(n).or_default().insert(campo.to_string(), v);
        }
    }
    let fecha = |t: Option<&String>| t.and_then(|t| NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S").ok());
    let mut clips: Vec<Clip> = campos
        .values()
        .filter_map(|c| {
            Some(Clip { canal, inicio: fecha(c.get("StartTime"))?, fin: fecha(c.get("EndTime"))?, bytes: c.get("Length").and_then(|l| l.parse().ok()).unwrap_or(0) })
        })
        .collect();
    clips.sort_by_key(|c| c.inicio);
    clips
}

/// El DVR devuelve como máximo 100 por llamada (`FIND_PAGE_SIZE` de la v2 pide 200).
const POR_PAGINA: u32 = 200;

impl Dvr {
    /// La búsqueda completa de `mediaFileFind` (crear, buscar, páginas, destruir) en UN trabajo del
    /// embudo. Para en la primera página vacía o al llegar a `max_paginas`.
    pub fn buscar(&self, canal: u8, desde: NaiveDateTime, hasta: NaiveDateTime, max_paginas: u32) -> Result<Vec<Clip>, String> {
        const BASE: &str = "/cgi-bin/mediaFileFind.cgi";
        let creada = self.consulta(&format!("{BASE}?action=factory.create"))?;
        let objeto = pares(&creada).into_iter().find(|(k, _)| k == "result").map(|(_, v)| v).filter(|v| v.chars().all(|c| c.is_ascii_digit()) && !v.is_empty());
        let Some(objeto) = objeto else { return Err("El DVR no abrió la búsqueda.".into()) };
        let fecha = |t: NaiveDateTime| t.format("%Y-%m-%d%%20%H:%M:%S").to_string();
        let resultado = (|| {
            self.consulta(&format!(
                "{BASE}?action=findFile&object={objeto}&condition.Channel={canal}&condition.StartTime={}&condition.EndTime={}",
                fecha(desde),
                fecha(hasta)
            ))?;
            let mut todos = Vec::new();
            for _ in 0..max_paginas.max(1) {
                let pagina = clips_de(canal, &self.consulta(&format!("{BASE}?action=findNextFile&object={objeto}&count={POR_PAGINA}"))?);
                if pagina.is_empty() {
                    break;
                }
                todos.extend(pagina);
            }
            Ok(todos)
        })();
        // Siempre se cierra la búsqueda en el DVR, aunque algo haya fallado.
        let _ = self.consulta(&format!("{BASE}?action=destroy&object={objeto}"));
        resultado
    }
}

/// Lo básico del equipo: tipo, versión de software y hora. Cada una es su propia consulta.
pub fn datos_basicos(embudo: &Embudo<Dvr>, cancelar: &AtomicBool) -> Result<Vec<(String, String)>, ErrorEmbudo> {
    let mut todo = Vec::new();
    for ruta in [
        "/cgi-bin/magicBox.cgi?action=getDeviceType",
        "/cgi-bin/magicBox.cgi?action=getSoftwareVersion",
        "/cgi-bin/global.cgi?action=getCurrentTime",
    ] {
        let texto = embudo.consultar(PrioridadConsulta::Usuario, cancelar, |d| d.consulta(ruta))?;
        todo.extend(pares(&texto));
    }
    Ok(todo)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn consulta_por_el_embudo_contra_un_dvr_falso() {
        let (host, pedidas) = http::pruebas::servidor_digest("visor", "secreta", "type=XVR5104HS\r\nversion=4.0\r\n");
        let credenciales = credenciales::Credenciales { host, usuario: "visor".into(), contrasena: "secreta".into() };
        let embudo = Embudo::nuevo(Dvr { http: http::Sesion::nueva(credenciales), _candado: None }, Limites::DVR);
        let datos = datos_basicos(&embudo, &AtomicBool::new(false)).unwrap();
        assert_eq!(datos[0], ("type".to_string(), "XVR5104HS".to_string()));
        assert_eq!(pedidas.lock().unwrap().len(), 4, "un solo 401: las demás ya van autenticadas");
    }

    #[test]
    fn un_solo_proceso_tiene_el_dvr() {
        let carpeta = std::env::temp_dir().join(format!("camaras-candado-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).unwrap();
        let primero = tomar_candado(&carpeta).unwrap();
        // flock es por descripción de archivo abierta: otra apertura choca igual que otro proceso.
        assert!(tomar_candado(&carpeta).unwrap_err().starts_with("Otra ventana"));
        drop(primero);
        assert!(tomar_candado(&carpeta).is_ok());
        std::fs::remove_dir_all(&carpeta).unwrap();
    }

    #[test]
    fn lee_los_clips_de_find_next_file() {
        let texto = "found=2\r\nitems[1].StartTime=2026-12-03 10:00:00\r\nitems[1].EndTime=2026-12-03 11:00:00\r\nitems[1].Length=900\r\n\
                     items[0].StartTime=2026-12-03 09:00:00\r\nitems[0].EndTime=2026-12-03 10:00:00\r\nitems[0].Length=1000\r\nitems[2].StartTime=rota\r\n";
        let clips = clips_de(3, texto);
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].bytes, 1000);
        assert_eq!(clips[1].inicio.to_string(), "2026-12-03 10:00:00");
    }

    #[test]
    fn lee_pares_de_dahua() {
        assert_eq!(pares("a=1\r\nb = dos\r\n\r\nbasura\r\n"), vec![("a".into(), "1".into()), ("b".into(), "dos".into())]);
    }
}
