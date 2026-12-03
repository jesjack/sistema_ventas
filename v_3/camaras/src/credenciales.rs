//! Usuario y contraseña del DVR. Viven en `dvr.env`, junto a la base, en la carpeta compartida
//! (`/var/lib/sistema-ventas/dvr.env`; decidido 2026-12-03), con el formato del `.env` de la v2:
//! `DVR_HOST`, `DVR_USER`, `DVR_PASSWORD`. **Nunca** se escriben en el repositorio, en el registro
//! ni en la línea de comandos de otro proceso: `Debug` las oculta.

use std::fmt;
use std::path::Path;

pub const ARCHIVO: &str = "dvr.env";

#[derive(Clone, PartialEq, Eq)]
pub struct Credenciales {
    pub host: String,
    pub usuario: String,
    pub contrasena: String,
}

impl fmt::Debug for Credenciales {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Credenciales { … }")
    }
}

/// Lee `KEY=VALOR` por línea (con `#` de comentario y comillas opcionales), como la v2.
pub fn de_texto(texto: &str) -> Result<Credenciales, String> {
    let valor = |clave: &str| {
        texto
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| k.trim() == clave)
            .map(|(_, v)| v.trim().trim_matches('"').trim_matches('\'').to_string())
            .filter(|v| !v.is_empty())
    };
    let (host, usuario, contrasena) = (valor("DVR_HOST"), valor("DVR_USER"), valor("DVR_PASSWORD"));
    let faltan: Vec<&str> = [("DVR_HOST", &host), ("DVR_USER", &usuario), ("DVR_PASSWORD", &contrasena)]
        .into_iter()
        .filter(|(_, v)| v.is_none())
        .map(|(k, _)| k)
        .collect();
    if !faltan.is_empty() {
        return Err(format!("Faltan {} en {ARCHIVO}.", faltan.join(", ")));
    }
    Ok(Credenciales { host: host.unwrap(), usuario: usuario.unwrap(), contrasena: contrasena.unwrap() })
}

pub fn leer(ruta: &Path) -> Result<Credenciales, String> {
    let texto = std::fs::read_to_string(ruta).map_err(|e| format!("No se pudo leer {}: {e}", ruta.display()))?;
    de_texto(&texto)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_como_la_v2_y_no_se_deja_ver() {
        let c = de_texto("# comentario\nDVR_HOST=10.0.0.9\nDVR_USER = 'visor'\nDVR_PASSWORD=\"x=y\"\n").unwrap();
        assert_eq!(c, Credenciales { host: "10.0.0.9".into(), usuario: "visor".into(), contrasena: "x=y".into() });
        assert!(!format!("{c:?}").contains("x=y"));
        assert_eq!(de_texto("DVR_HOST=a\n").unwrap_err(), "Faltan DVR_USER, DVR_PASSWORD en dvr.env.");
    }
}
