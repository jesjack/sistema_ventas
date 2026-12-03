//! Primer contacto de la v3 con el DVR real: tres consultas ligeras por el embudo (tipo, versión y
//! hora). Nunca muestra las credenciales. Uso: `cargo run --release --bin consulta_dvr [carpeta]`
//! (por defecto, la carpeta compartida de la caja).

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn main() {
    let carpeta = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/var/lib/sistema-ventas"));
    let embudo = match camaras::dvr::abrir(&carpeta) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("ALTO: {e}");
            std::process::exit(1);
        }
    };
    let inicio = Instant::now();
    match camaras::dvr::datos_basicos(&embudo, &AtomicBool::new(false)) {
        Ok(datos) => {
            for (k, v) in datos {
                println!("{k}: {v}");
            }
            println!("({:.1} s)", inicio.elapsed().as_secs_f32());
        }
        Err(e) => {
            eprintln!("Falló tras {:.1} s: {e}", inicio.elapsed().as_secs_f32());
            std::process::exit(1);
        }
    }
}
