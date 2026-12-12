//! UNA etiqueta de prueba en la NIIMBOT (no registra nada en la base). Antes, el puerto en crudo:
//! `stty -F /dev/ttyACM0 115200 raw -echo clocal min 0 time 1`
//! Uso: cargo run --example etiqueta_prueba -- /dev/ttyACM0 [densidad, 1 a 5] [código, p. ej. DENS2] [piezas, 3 o 4]
//! Con `CAJA_PBM=ruta` solo guarda la imagen, sin imprimir.

use std::fs::File;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

use nucleo::etiqueta::{Acomodo, Niimbot, Transporte, etiqueta_vertical, etiqueta_vertical_de, leyenda_con_precio};

struct Puerto(File);

impl Transporte for Puerto {
    fn escribir(&mut self, datos: &[u8]) -> Result<(), String> {
        self.0.write_all(datos).map_err(|e| e.to_string())?;
        // Cada paquete sale solo (la app usa tcdrain, ver etiquetadora.rs).
        std::thread::sleep(Duration::from_millis(3));
        if datos[2] != 0x85 {
            println!("ENVÍA  {:02x?}", &datos[2..datos.len().min(14)]);
        }
        Ok(())
    }
    fn leer(&mut self) -> Result<Vec<u8>, String> {
        let limite = Instant::now() + Duration::from_millis(500);
        let mut todo = Vec::new();
        while Instant::now() < limite {
            let mut b = [0u8; 1024];
            let n = self.0.read(&mut b).map_err(|e| e.to_string())?;
            todo.extend_from_slice(&b[..n]);
        }
        if !todo.is_empty() {
            println!("RECIBE {todo:02x?}");
        }
        Ok(todo)
    }
}

fn main() -> Result<(), String> {
    let ruta = std::env::args().nth(1).ok_or("Falta el puerto, p. ej. /dev/ttyACM0")?;
    let densidad: u8 = std::env::args().nth(2).map_or(Ok(1), |d| d.parse()).map_err(|_| "Densidad: 1 a 5")?;
    if !(1..=5).contains(&densidad) {
        return Err("Densidad: 1 a 5".into());
    }
    let texto = std::env::args().nth(3).unwrap_or_else(|| "PRUEBA".into());
    let t = texto.as_str();
    let mapa = match std::env::args().nth(4).as_deref() {
        // 4 piezas, a 2 mm y 2 mm arriba del borde: con la leyenda de precio, como una de verdad.
        Some("4") => etiqueta_vertical_de(&[Some(t); 4], &[(t, &leyenda_con_precio(t, 200.0))], Acomodo { piezas: 4, separacion: 16, subir: 16 })?,
        _ => etiqueta_vertical(&[Some(t); 3], &[(t, t)])?,
    };
    if let Ok(salida) = std::env::var("CAJA_PBM") {
        let puntos: String = mapa.negro.iter().map(|n| if *n { "1 " } else { "0 " }).collect();
        return std::fs::write(salida, format!("P1\n{} {}\n{puntos}\n", mapa.ancho, mapa.alto)).map_err(|e| e.to_string());
    }
    let puerto = File::options().read(true).write(true).open(&ruta).map_err(|e| format!("{ruta}: {e}"))?;
    let mut n = Niimbot::nueva(Puerto(puerto));
    if !n.responde()? {
        return Err("La etiquetadora no contesta.".into());
    }
    n.imprimir(&mapa, densidad, true)
}
