//! El acceso directo "Sistema de ventas" en el escritorio de CADA usuario, incluidos los nuevos.
//!
//! El paquete instala `/etc/xdg/autostart/sistema-de-ventas-escritorio.desktop`, que al iniciar sesión
//! cualquier usuario corre `caja --preparar-escritorio`. La primera vez de cada usuario, copia el
//! acceso directo del menú a su escritorio, ejecutable, y lo marca de confianza (`metadata::trusted`,
//! lo que pide la extensión de iconos de Zorin para abrirlo con doble clic). Esa marca vive en la
//! sesión de cada usuario: el instalador (root) no puede ponerla; este proceso, que corre en la
//! sesión, sí. Deja una marca propia: si el usuario borra el icono a propósito, no se le vuelve a
//! poner.

use std::path::PathBuf;
use std::process::Command;

const ACCESO_DEL_MENU: &str = "/usr/share/applications/Sistema de ventas.desktop";
const NOMBRE_EN_ESCRITORIO: &str = "sistema-de-ventas.desktop";

/// La carpeta del escritorio del usuario (la de su idioma: Escritorio, Desktop…).
fn escritorio() -> Option<PathBuf> {
    let dicho = Command::new("xdg-user-dir").arg("DESKTOP").output().ok().filter(|s| s.status.success());
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let ruta = dicho.map(|s| PathBuf::from(String::from_utf8_lossy(&s.stdout).trim().to_string())).filter(|p| p.as_os_str().len() > 1 && *p != home);
    ruta.or_else(|| ["Escritorio", "Desktop"].iter().map(|n| home.join(n)).find(|p| p.is_dir()))
}

/// Pone el acceso directo una sola vez por usuario. Devuelve qué hizo (para la terminal).
pub fn preparar() -> String {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return "Sin HOME.".into() };
    let marca = home.join(".local/state/sistema-de-ventas/escritorio-listo");
    if marca.exists() {
        return "Ya estaba hecho para este usuario.".into();
    }
    let Some(carpeta) = escritorio() else { return "No se encontró la carpeta del escritorio.".into() };
    let destino = carpeta.join(NOMBRE_EN_ESCRITORIO);
    let hecho = (|| -> Result<(), String> {
        std::fs::create_dir_all(&carpeta).map_err(|e| e.to_string())?;
        std::fs::copy(ACCESO_DEL_MENU, &destino).map_err(|e| format!("{ACCESO_DEL_MENU}: {e}"))?;
        use std::os::unix::fs::PermissionsExt;
        // Ejecutable y NO escribible por otros: si no, la extensión de iconos no lo deja abrir.
        std::fs::set_permissions(&destino, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        let confianza = Command::new("gio").args(["set"]).arg(&destino).args(["metadata::trusted", "true"]).status().map_err(|e| e.to_string())?;
        if !confianza.success() {
            return Err("gio no pudo marcarlo de confianza".into());
        }
        Ok(())
    })();
    match hecho {
        Ok(()) => {
            if let Some(padre) = marca.parent() {
                let _ = std::fs::create_dir_all(padre);
            }
            let _ = std::fs::write(&marca, "");
            format!("Acceso directo puesto en {}.", destino.display())
        }
        Err(e) => format!("No se pudo poner el acceso directo: {e}"),
    }
}
