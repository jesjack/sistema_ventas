//! Etiquetas de prueba en la NIIMBOT, una por densidad (no registra nada en la base). Antes, el puerto en crudo:
//! `stty -F /dev/ttyACM0 115200 raw -echo clocal min 0 time 1`
//! Uso: cargo run --example etiqueta_prueba -- /dev/ttyACM0 [densidades, p. ej. 5 o 5,3] [código, p. ej. DENS2]
//! Cada línea lleva los segundos desde el inicio; al final, lo que tardó cada etiqueta.
//! Con `CAJA_IMAGEN=ruta` imprime esa imagen (PBM de texto, P1, 384 x 224) en lugar del código.
//! Con `CAJA_PBM=ruta` solo guarda la imagen, sin imprimir.

use std::fs::File;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

use nucleo::etiqueta::{ALTO_PX, ANCHO_PX, MARGENES_TIENDA, Mapa, Niimbot, PIEZAS_POR_ETIQUETA, SUBIR_AL_CORTE_TIENDA, Transporte, etiqueta_vertical, etiquetas_de_una_impresion, leyenda_con_precio};

struct Puerto(File, Instant);

impl Transporte for Puerto {
    fn escribir(&mut self, datos: &[u8]) -> Result<(), String> {
        self.0.write_all(datos).map_err(|e| e.to_string())?;
        // Cada paquete sale solo (la app usa tcdrain, ver etiquetadora.rs).
        std::thread::sleep(Duration::from_millis(3));
        if datos[2] != 0x85 {
            println!("{:7.3} ENVÍA  {:02x?}", self.1.elapsed().as_secs_f64(), &datos[2..datos.len().min(14)]);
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
            println!("{:7.3} RECIBE {todo:02x?}", self.1.elapsed().as_secs_f64());
        }
        Ok(todo)
    }
}

fn leer_pbm(texto: &str) -> Result<Mapa, String> {
    let mut partes = texto.split_whitespace();
    if (partes.next(), partes.next(), partes.next()) != (Some("P1"), Some("384"), Some("224")) {
        return Err("La imagen debe ser PBM de texto (P1) de 384 x 224.".into());
    }
    let negro: Vec<bool> = partes.map(|p| p == "1").collect();
    if negro.len() != ANCHO_PX * ALTO_PX {
        return Err("La imagen está incompleta.".into());
    }
    Ok(Mapa { ancho: ANCHO_PX, alto: ALTO_PX, negro })
}

fn main() -> Result<(), String> {
    let ruta = std::env::args().nth(1).ok_or("Falta el puerto, p. ej. /dev/ttyACM0")?;
    let densidades: Vec<u8> = match std::env::args().nth(2) {
        Some(d) => d.split(',').map(|x| x.trim().parse().map_err(|_| "Densidad: 1 a 5")).collect::<Result<_, _>>()?,
        None => vec![1],
    };
    if densidades.iter().any(|d| !(1..=5).contains(d)) {
        return Err("Densidad: 1 a 5".into());
    }
    let texto = std::env::args().nth(3).unwrap_or_else(|| "PRUEBA".into());
    let t = texto.as_str();
    // Igual que una de verdad: el acomodo de la caja y la leyenda con precio.
    let mapa = etiqueta_vertical(&[Some(t); PIEZAS_POR_ETIQUETA], &[(t, &leyenda_con_precio(t, 200.0))])?;
    // Una imagen cualquiera (un sticker): PBM de texto (P1) de 384 x 224.
    let mapa = match std::env::var("CAJA_IMAGEN") {
        Ok(imagen) => leer_pbm(&std::fs::read_to_string(&imagen).map_err(|e| format!("{imagen}: {e}"))?)?,
        Err(_) => mapa,
    };
    if let Ok(salida) = std::env::var("CAJA_PBM") {
        let puntos: String = mapa.negro.iter().map(|n| if *n { "1 " } else { "0 " }).collect();
        return std::fs::write(salida, format!("P1\n{} {}\n{puntos}\n", mapa.ancho, mapa.alto)).map_err(|e| e.to_string());
    }
    let puerto = File::options().read(true).write(true).open(&ruta).map_err(|e| format!("{ruta}: {e}"))?;
    let mut n = Niimbot::nueva(Puerto(puerto, Instant::now()));
    if !n.responde()? {
        return Err("La etiquetadora no contesta.".into());
    }
    // Como en la caja: la última (la que se corta) con los códigos más arriba.
    let al_corte = match std::env::var("CAJA_IMAGEN") {
        Ok(_) => mapa.clone(),
        Err(_) => etiquetas_de_una_impresion(&[vec![Some(t); PIEZAS_POR_ETIQUETA]], &[(t, &leyenda_con_precio(t, 200.0))], MARGENES_TIENDA, SUBIR_AL_CORTE_TIENDA)?.remove(0),
    };
    let ultima = densidades.len() - 1;
    for (i, d) in densidades.into_iter().enumerate() {
        let inicio = Instant::now();
        n.imprimir(if i == ultima { &al_corte } else { &mapa }, d)?;
        println!("== densidad {d}: {:.1} s en total", inicio.elapsed().as_secs_f64());
    }
    Ok(())
}
