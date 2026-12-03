//! El DVR real: el transporte que solo el embudo usa. No se puede construir fuera de este módulo:
//! [`abrir`] lo entrega ya dentro de su [`Embudo`].

use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::credenciales::{self, Credenciales};
use crate::embudo::{Embudo, ErrorEmbudo, PrioridadConsulta, Transporte};
use crate::http;
use crate::limites::Limites;

pub struct Dvr {
    credenciales: Credenciales,
}

/// La sesión en vivo (RTSP): llega en el paso 3 de la fase 5.
pub struct SesionVivo;

impl Transporte for Dvr {
    type Vivo = SesionVivo;
    fn abrir_vivo(&self, _canal: u8) -> Result<SesionVivo, String> {
        Err("El vivo todavía no está hecho en la v3.".into())
    }
}

impl Dvr {
    /// Una consulta de texto (`/cgi-bin/…`). Solo dentro de un turno del embudo.
    pub fn consulta(&self, ruta: &str) -> Result<String, String> {
        http::get_texto(&self.credenciales, ruta)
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
    Ok(Embudo::nuevo(Dvr { credenciales }, Limites::DVR))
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
        let embudo = Embudo::nuevo(Dvr { credenciales: Credenciales { host, usuario: "visor".into(), contrasena: "secreta".into() } }, Limites::DVR);
        let datos = datos_basicos(&embudo, &AtomicBool::new(false)).unwrap();
        assert_eq!(datos[0], ("type".to_string(), "XVR5104HS".to_string()));
        assert_eq!(pedidas.lock().unwrap().len(), 6);
    }

    #[test]
    fn lee_pares_de_dahua() {
        assert_eq!(pares("a=1\r\nb = dos\r\n\r\nbasura\r\n"), vec![("a".into(), "1".into()), ("b".into(), "dos".into())]);
    }
}
