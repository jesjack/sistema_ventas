//! Lee el registro interno del DVR (`log.cgi`) entre dos horas, POR EL EMBUDO (candado, una
//! consulta a la vez). Credenciales de `dvr.env`; nunca se imprimen. Escribe el texto crudo que
//! devuelve el DVR en el archivo de salida (puede traer IPs: no publicarlo).
//!
//! cargo run --example registro_dvr -- /var/lib/sistema-ventas "2026-12-07 00:00:00" "2026-12-07 23:59:59" salida.txt
use std::sync::atomic::AtomicBool;

use camaras::embudo::PrioridadConsulta;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let [_, carpeta, desde, hasta, salida] = &a[..] else {
        eprintln!("uso: registro_dvr <carpeta compartida> <desde> <hasta> <salida>");
        std::process::exit(2);
    };
    let embudo = camaras::dvr::abrir(std::path::Path::new(carpeta)).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    });
    let no = AtomicBool::new(false);
    let fecha = |t: &str| t.replace(' ', "%20");
    let pedir = |ruta: String| embudo.consultar(PrioridadConsulta::Usuario, &no, |d| d.consulta(&ruta));
    let inicio = pedir(format!("/cgi-bin/log.cgi?action=startFind&condition.StartTime={}&condition.EndTime={}", fecha(desde), fecha(hasta)));
    let texto = match inicio {
        Ok(t) => t,
        Err(e) => {
            eprintln!("startFind falló: {e}");
            std::process::exit(1)
        }
    };
    let Some(token) = texto.lines().find_map(|l| l.trim().strip_prefix("token=")).map(str::to_string) else {
        eprintln!("startFind sin token: {texto}");
        std::process::exit(1)
    };
    let mut todo = String::new();
    for pagina in 0..30 {
        match pedir(format!("/cgi-bin/log.cgi?action=doFind&token={token}&count=100")) {
            Ok(t) => {
                let encontrados = t.lines().find_map(|l| l.trim().strip_prefix("found=")).and_then(|n| n.trim().parse::<u32>().ok()).unwrap_or(0);
                todo.push_str(&format!("# página {pagina}: {encontrados}\n{t}\n"));
                if encontrados == 0 {
                    break;
                }
            }
            Err(e) => {
                todo.push_str(&format!("# doFind falló: {e}\n"));
                break;
            }
        }
    }
    let _ = pedir(format!("/cgi-bin/log.cgi?action=stopFind&token={token}"));
    std::fs::write(salida, todo).expect("no se pudo escribir la salida");
    eprintln!("listo");
}
