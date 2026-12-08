//! Imprime un ticket de venta de MUESTRA (no registra nada ni abre el cajón), con los datos de la
//! tienda de `<carpeta>/tienda.json`, igual que la caja. Uso:
//! `ticket_muestra <carpeta> <dispositivo> [--tamanos]` (la impresora de tickets, no la
//! etiquetadora). Con `--tamanos`, además, el encabezado en varios tamaños para elegir.

use std::io::Write;

use nucleo::carrito::FilaCarrito;
use nucleo::ticket::{Imagen, Tienda, ticket_venta};

#[derive(serde::Deserialize)]
struct Qr {
    ancho_bytes: u16,
    alto: u16,
    hex: String,
}

#[derive(serde::Deserialize)]
struct Archivo {
    nombre: String,
    encabezado: Vec<String>,
    logo_hex: Option<String>,
    qr: Option<Qr>,
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (carpeta, dispositivo, tamanos) = match args.as_slice() {
        [_, c, d] => (c, d, false),
        [_, c, d, t] if t == "--tamanos" => (c, d, true),
        _ => {
        eprintln!("uso: ticket_muestra <carpeta> <dispositivo> [--tamanos]");
        std::process::exit(2);
        }
    };
    let texto = std::fs::read_to_string(std::path::Path::new(carpeta).join("tienda.json")).expect("tienda.json");
    let a: Archivo = serde_json::from_str(&texto).expect("tienda.json válido");
    let tienda = Tienda {
        nombre: a.nombre,
        encabezado: a.encabezado,
        logo: a.logo_hex.as_deref().map(hex),
        qr: a.qr.map(|q| Imagen { ancho_bytes: q.ancho_bytes, alto: q.alto, datos: hex(&q.hex) }),
    };
    let fila = |producto: &str, precio: f64, cantidad: i64| FilaCarrito { producto: producto.into(), precio, cantidad, subtotal: precio * cantidad as f64 };
    let items = [fila("pantalón de mezclilla", 350.0, 1), fila("playera manga larga", 120.0, 2), fila("calcetas", 35.0, 3)];
    let total: f64 = items.iter().map(|i| i.subtotal).sum();
    let mut bytes = ticket_venta(&tienda, &items, total, 700.0, 700.0 - total, chrono::Local::now().naive_local(), false);
    if tamanos {
        for px in [13, 16, 19] {
            bytes.extend(format!("ENCABEZADO DE {px} PUNTOS:\n").as_bytes());
            let img = nucleo::ticket::texto_como_imagen(&tienda.encabezado, px).expect("imagen");
            bytes.extend([29, 118, 48, 0, img.ancho_bytes as u8, 0, (img.alto & 0xFF) as u8, (img.alto >> 8) as u8]);
            bytes.extend(&img.datos);
            bytes.extend(b"\n");
        }
        bytes.extend(b"\n\n\n\n");
    }
    let mut f = std::fs::OpenOptions::new().write(true).open(dispositivo).expect("abrir la impresora");
    f.write_all(&bytes).and_then(|()| f.flush()).expect("escribir");
    println!("impreso ({} bytes)", bytes.len());
}
