//! Respaldo automático de la base: una copia completa por día en `respaldos/` (junto a la base),
//! hecha con `VACUUM INTO` (copia consistente aunque la caja esté trabajando). Se escribe a un
//! temporal y se renombra: un corte de luz nunca deja un respaldo a medias con el nombre bueno.
//! Se conservan los últimos `conservar` días.

use std::path::{Path, PathBuf};

use crate::base::{Base, ErrorBase};

/// Cuántos días de respaldos se conservan.
pub const DIAS_DE_RESPALDO: usize = 30;

const PREFIJO: &str = "ventas-";
const EXTENSION: &str = ".db";

#[derive(Debug, thiserror::Error)]
pub enum ErrorRespaldo {
    #[error("{0}")]
    Base(#[from] ErrorBase),
    #[error("no se pudo escribir el respaldo en {0}: {1}")]
    Archivo(PathBuf, std::io::Error),
}

impl Base {
    /// Copia completa y consistente de la base en `destino` (lo reemplaza si existe).
    pub fn respaldar(&self, destino: &Path) -> Result<(), ErrorRespaldo> {
        let temporal = destino.with_extension("db.tmp");
        let _ = std::fs::remove_file(&temporal); // uno que quedó de un intento interrumpido
        self.con
            .execute("VACUUM INTO ?1", [temporal.to_string_lossy()])
            .map_err(ErrorBase::from)?;
        std::fs::rename(&temporal, destino).map_err(|e| ErrorRespaldo::Archivo(destino.to_path_buf(), e))
    }

    /// El respaldo del día `fecha` (AAAA-MM-DD) en `carpeta`. Si ya existe y no se pide `forzar`,
    /// no hace nada y devuelve `None`. Después borra los más viejos que los últimos `conservar`.
    pub fn respaldo_del_dia(&self, carpeta: &Path, fecha: &str, forzar: bool, conservar: usize) -> Result<Option<PathBuf>, ErrorRespaldo> {
        std::fs::create_dir_all(carpeta).map_err(|e| ErrorRespaldo::Archivo(carpeta.to_path_buf(), e))?;
        let destino = carpeta.join(format!("{PREFIJO}{fecha}{EXTENSION}"));
        if destino.exists() && !forzar {
            return Ok(None);
        }
        self.respaldar(&destino)?;
        podar(carpeta, conservar);
        Ok(Some(destino))
    }
}

/// Borra los respaldos más viejos que los últimos `conservar` (por nombre: la fecha ordena bien).
/// Solo toca archivos con el nombre de un respaldo.
fn podar(carpeta: &Path, conservar: usize) {
    let Ok(entradas) = std::fs::read_dir(carpeta) else { return };
    let mut respaldos: Vec<PathBuf> = entradas
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                n.strip_prefix(PREFIJO).and_then(|r| r.strip_suffix(EXTENSION)).is_some_and(|f| f.len() == 10 && f.chars().all(|c| c.is_ascii_digit() || c == '-'))
            })
        })
        .collect();
    respaldos.sort();
    let sobran = respaldos.len().saturating_sub(conservar);
    for viejo in &respaldos[..sobran] {
        let _ = std::fs::remove_file(viejo);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn carpeta_de_prueba(nombre: &str) -> PathBuf {
        let c = std::env::temp_dir().join(format!("nucleo_respaldo_{nombre}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        c
    }

    #[test]
    fn un_respaldo_por_dia_que_se_puede_abrir_y_se_podan_los_viejos() {
        let carpeta = carpeta_de_prueba("dia");
        let base = Base::en_memoria_v3().unwrap();
        base.con.execute("INSERT INTO catalogo_autocompletado (producto) VALUES ('blusa')", []).unwrap();

        let hecho = base.respaldo_del_dia(&carpeta, "2026-12-01", false, 2).unwrap().unwrap();
        let copia = Base::abrir_solo_lectura(&hecho).unwrap();
        let n: i64 = copia.con.query_row("SELECT COUNT(*) FROM catalogo_autocompletado WHERE producto = 'blusa'", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 1, "el respaldo trae los datos");
        drop(copia);

        // El mismo día, sin forzar: no se repite; forzado (tras el corte): se reemplaza.
        assert!(base.respaldo_del_dia(&carpeta, "2026-12-01", false, 2).unwrap().is_none());
        assert!(base.respaldo_del_dia(&carpeta, "2026-12-01", true, 2).unwrap().is_some());

        std::fs::write(carpeta.join("notas.txt"), "no es un respaldo").unwrap();
        base.respaldo_del_dia(&carpeta, "2026-12-02", false, 2).unwrap();
        base.respaldo_del_dia(&carpeta, "2026-12-03", false, 2).unwrap();
        let mut quedan: Vec<String> = std::fs::read_dir(&carpeta).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        quedan.sort();
        assert_eq!(quedan, vec!["notas.txt", "ventas-2026-12-02.db", "ventas-2026-12-03.db"]);
        let _ = std::fs::remove_dir_all(&carpeta);
    }
}
