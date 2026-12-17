//! Cómo arranca la caja: abrirse sola al iniciar sesión y empezar en pantalla completa.
//!
//! El paquete instala `/etc/xdg/autostart/sistema-de-ventas.desktop`, que al iniciar sesión
//! cualquier usuario corre `caja --al-iniciar-sesion`. Si "abrir al iniciar sesión" está apagado,
//! ese arranque termina sin abrir nada. El ajuste es de la PC (no de cada cuenta): vive en
//! `arranque.json`, junto a la base, como el de la etiquetadora. Sin archivo, todo encendido.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Lo que pasa el arranque automático al iniciar sesión.
pub const AL_INICIAR_SESION: &str = "--al-iniciar-sesion";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct Arranque {
    /// Abrirse sola al iniciar sesión cualquier usuario de la PC.
    pub abrir_al_iniciar_sesion: bool,
    /// Empezar en pantalla completa (como F11).
    pub pantalla_completa: bool,
}

impl Default for Arranque {
    fn default() -> Self {
        Arranque { abrir_al_iniciar_sesion: true, pantalla_completa: true }
    }
}

fn ruta(carpeta: &Path) -> PathBuf {
    carpeta.join("arranque.json")
}

/// El guardado; sin archivo (o si no sirve), el de siempre.
pub fn leer(carpeta: &Path) -> Arranque {
    std::fs::read_to_string(ruta(carpeta)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Escritura atómica: primero a un temporal y luego se renombra.
pub fn guardar(carpeta: &Path, arranque: &Arranque) -> Result<(), String> {
    let destino = ruta(carpeta);
    let temporal = destino.with_extension("json.tmp");
    let texto = serde_json::to_vec_pretty(arranque).map_err(|e| e.to_string())?;
    std::fs::write(&temporal, texto).map_err(|e| format!("{}: {e}", temporal.display()))?;
    std::fs::rename(&temporal, &destino).map_err(|e| format!("{}: {e}", destino.display()))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn sin_archivo_todo_encendido_y_se_guarda() {
        let carpeta = std::env::temp_dir().join(format!("caja-arranque-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).unwrap();
        assert_eq!(leer(&carpeta), Arranque::default());
        let apagado = Arranque { abrir_al_iniciar_sesion: false, pantalla_completa: true };
        guardar(&carpeta, &apagado).unwrap();
        assert_eq!(leer(&carpeta), apagado);
        // Un archivo con un solo campo conserva el otro como siempre.
        std::fs::write(ruta(&carpeta), r#"{"pantalla_completa": false}"#).unwrap();
        assert_eq!(leer(&carpeta), Arranque { abrir_al_iniciar_sesion: true, pantalla_completa: false });
        std::fs::remove_dir_all(&carpeta).unwrap();
    }
}
