//! Actualizar la caja desde las Releases de GitHub, a mano y con la contraseña de administrador.
//!
//! Sólo desde el panel de Desarrollador, cuando la PC tiene internet (casi nunca: se comparte el
//! del celular). Nada se instala solo:
//! 1. `buscar`: pregunta a GitHub por la Release `caja-vX.Y.Z` más nueva (no borrador ni
//!    preliminar) y la compara con la versión instalada.
//! 2. `instalar`: baja su `.deb` y su `.deb.sha256`, comprueba que el archivo llegó completo y
//!    corre `pkexec apt-get install` sobre él: el sistema pide la contraseña de administrador en su
//!    propio diálogo. Sin ella no pasa nada.
//!
//! Las Releases las crea `scripts/publicar_version.sh` desde la PC del desarrollador. La suma
//! SHA-256 comprueba la descarga, no al autor: de eso se encarga que sólo el dueño del repositorio
//! puede publicar Releases, y que quien instala es quien escribe la contraseña.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

pub const REPOSITORIO: &str = "jesjack/sistema_ventas";
const PREFIJO_ETIQUETA: &str = "caja-v";

#[derive(Debug, Clone, Serialize)]
pub struct Version {
    pub version: String,
    pub notas: String,
    pub fecha: String,
    pub url_deb: String,
    pub url_suma: String,
}

#[derive(Debug, Serialize)]
pub struct Busqueda {
    pub actual: String,
    pub nueva: Option<Version>,
}

fn numeros(v: &str) -> Option<(u64, u64, u64)> {
    let mut p = v.trim().trim_start_matches('v').split('.').map(|n| n.parse::<u64>().ok());
    Some((p.next()??, p.next()??, p.next()??))
}

/// ¿`otra` es más nueva que `actual`? Versiones `X.Y.Z`; lo que no se entiende, no.
pub fn es_mas_nueva(otra: &str, actual: &str) -> bool {
    matches!((numeros(otra), numeros(actual)), (Some(a), Some(b)) if a > b)
}

fn curl(url: &str, destino: Option<&Path>) -> Result<Vec<u8>, String> {
    let mut c = Command::new("curl");
    c.args(["--fail", "--silent", "--show-error", "--location", "--max-time", "600", "--connect-timeout", "15"])
        .args(["-H", "Accept: application/vnd.github+json", "-H", "User-Agent: sistema-de-ventas"]);
    if let Some(d) = destino {
        c.arg("--output").arg(d);
    }
    let salida = c.arg(url).output().map_err(|e| format!("No se pudo ejecutar curl: {e}"))?;
    if !salida.status.success() {
        let error = String::from_utf8_lossy(&salida.stderr);
        return Err(if error.contains("resolve host") || error.contains("connect") {
            "Sin internet: conecta el celular y vuelve a intentar.".into()
        } else {
            format!("GitHub no respondió bien: {}", error.trim())
        });
    }
    Ok(salida.stdout)
}

/// La Release `caja-v*` más nueva de una lista de la API de GitHub.
pub fn elegir(releases: &serde_json::Value) -> Option<Version> {
    let mut mejor: Option<Version> = None;
    for r in releases.as_array()? {
        if r["draft"].as_bool() == Some(true) || r["prerelease"].as_bool() == Some(true) {
            continue;
        }
        let Some(version) = r["tag_name"].as_str().and_then(|t| t.strip_prefix(PREFIJO_ETIQUETA)) else { continue };
        if numeros(version).is_none() {
            continue;
        }
        let archivos = r["assets"].as_array().cloned().unwrap_or_default();
        let url = |fin: &str| archivos.iter().find(|a| a["name"].as_str().is_some_and(|n| n.ends_with(fin))).and_then(|a| a["browser_download_url"].as_str()).map(String::from);
        let (Some(url_deb), Some(url_suma)) = (url(".deb"), url(".deb.sha256")) else { continue };
        if mejor.as_ref().is_some_and(|m| !es_mas_nueva(version, &m.version)) {
            continue;
        }
        mejor = Some(Version {
            version: version.to_string(),
            notas: r["body"].as_str().unwrap_or_default().to_string(),
            fecha: r["published_at"].as_str().unwrap_or_default().chars().take(10).collect(),
            url_deb,
            url_suma,
        });
    }
    mejor
}

pub fn buscar(actual: &str) -> Result<Busqueda, String> {
    let cuerpo = curl(&format!("https://api.github.com/repos/{REPOSITORIO}/releases?per_page=30"), None)?;
    let lista: serde_json::Value = serde_json::from_slice(&cuerpo).map_err(|e| format!("Respuesta rara de GitHub: {e}"))?;
    let nueva = elegir(&lista).filter(|v| es_mas_nueva(&v.version, actual));
    Ok(Busqueda { actual: actual.to_string(), nueva })
}

fn suma_sha256(archivo: &Path) -> Result<String, String> {
    let s = Command::new("sha256sum").arg(archivo).output().map_err(|e| format!("sha256sum: {e}"))?;
    String::from_utf8_lossy(&s.stdout).split_whitespace().next().map(str::to_lowercase).ok_or_else(|| "sha256sum no respondió".into())
}

/// Baja, comprueba e instala (con el diálogo de contraseña del sistema). Devuelve la versión instalada.
pub fn instalar(version: &Version) -> Result<String, String> {
    // Carpeta propia en /tmp, legible por el usuario `_apt` (si no, apt avisa y baja "sin sandbox").
    let carpeta = std::env::temp_dir().join(format!("sistema-de-ventas-{}-{}", version.version, std::process::id()));
    std::fs::create_dir_all(&carpeta).map_err(|e| e.to_string())?;
    let deb: PathBuf = carpeta.join(format!("sistema-de-ventas_{}_amd64.deb", version.version));
    let resultado = (|| {
        let suma = String::from_utf8_lossy(&curl(&version.url_suma, None)?).split_whitespace().next().unwrap_or_default().to_lowercase();
        if suma.len() != 64 {
            return Err("La Release no trae una suma SHA-256 válida.".to_string());
        }
        curl(&version.url_deb, Some(&deb))?;
        if suma_sha256(&deb)? != suma {
            return Err("El archivo descargado no coincide con su suma: se descargó incompleto o alterado. No se instaló.".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&carpeta, std::fs::Permissions::from_mode(0o755));
            let _ = std::fs::set_permissions(&deb, std::fs::Permissions::from_mode(0o644));
        }
        let s = Command::new("pkexec")
            .args(["/usr/bin/apt-get", "install", "-y", "--reinstall"])
            .arg(&deb)
            .output()
            .map_err(|e| format!("No se pudo ejecutar pkexec: {e}"))?;
        match s.status.code() {
            Some(0) => Ok(version.version.clone()),
            Some(126) | Some(127) => Err("No se instaló: se canceló o la contraseña no fue aceptada.".into()),
            _ => {
                let error = String::from_utf8_lossy(&s.stderr);
                let ultimas: Vec<&str> = error.lines().rev().take(4).collect();
                Err(format!("apt no pudo instalarla: {}", ultimas.into_iter().rev().collect::<Vec<_>>().join(" ")))
            }
        }
    })();
    let _ = std::fs::remove_dir_all(&carpeta);
    resultado
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    #[test]
    fn compara_versiones() {
        assert!(es_mas_nueva("0.1.1", "0.1.0"));
        assert!(es_mas_nueva("0.10.0", "0.9.9"));
        assert!(!es_mas_nueva("0.1.0", "0.1.0"));
        assert!(!es_mas_nueva("0.0.9", "0.1.0"));
        assert!(!es_mas_nueva("rara", "0.1.0"));
    }

    #[test]
    fn elige_la_mas_nueva_completa_y_publicada() {
        let archivos = |v: &str| json!([
            { "name": format!("sistema-de-ventas_{v}_amd64.deb"), "browser_download_url": format!("https://x/{v}.deb") },
            { "name": format!("sistema-de-ventas_{v}_amd64.deb.sha256"), "browser_download_url": format!("https://x/{v}.sha256") },
        ]);
        let lista = json!([
            { "tag_name": "caja-v0.3.0", "draft": true, "prerelease": false, "assets": archivos("0.3.0") },
            { "tag_name": "caja-v0.2.5", "draft": false, "prerelease": true, "assets": archivos("0.2.5") },
            { "tag_name": "caja-v0.2.1", "draft": false, "prerelease": false, "assets": [] },
            { "tag_name": "v2-algo", "draft": false, "prerelease": false, "assets": archivos("9.9.9") },
            { "tag_name": "caja-v0.1.2", "draft": false, "prerelease": false, "assets": archivos("0.1.2"), "body": "Notas", "published_at": "2026-12-04T10:00:00Z" },
            { "tag_name": "caja-v0.1.10", "draft": false, "prerelease": false, "assets": archivos("0.1.10") },
        ]);
        let v = elegir(&lista).unwrap();
        assert_eq!(v.version, "0.1.10");
        assert_eq!(v.url_deb, "https://x/0.1.10.deb");
        assert_eq!(v.url_suma, "https://x/0.1.10.sha256");
    }
}
