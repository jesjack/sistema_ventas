//! Muestra (solo el cuerpo del ticket) del formato alineado: × en vez de x, cantidades y signos $
//! en columna, = y subtotal a la derecha. Los centavos: normales, o en superíndice dibujados como
//! imagen dentro del renglón (`ESC *`, 24 puntos de alto y 24 de ancho = 2 letras), con o sin
//! subrayado. Uso: `muestra_alineado <dispositivo>`.

use std::io::Write;

const ESC: u8 = 27;
const ANCHO: usize = 32;

#[derive(Clone, Copy, PartialEq)]
enum Centavos {
    #[allow(dead_code)]
    Normales,
    /// `escala`: cuánto se separan los puntos del dígito de 5×7 (cada punto se pinta de 2×2, así
    /// el trazo queda parejo aunque la escala no sea entera).
    Superindice { subrayado: bool, escala: (f32, f32) },
}

/// Dígitos de 5×7 (cada renglón, los 5 bits bajos; el más alto a la izquierda).
const DIGITOS: [[u8; 7]; 10] = [
    [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
    [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
    [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
    [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
    [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
    [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
    [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
];

/// Los dos centavos como imagen de 24×24 puntos: los dígitos arriba, juntos (a `SEPARACION`) y
/// centrados como par, y, si se pide, una raya debajo del par. `ESC * 33`: columnas de 3 bytes, el bit alto arriba.
fn centavos_imagen(cent: &str, subrayado: bool, (ex, ey): (f32, f32)) -> Vec<u8> {
    let mut puntos = [[false; 24]; 24]; // [fila][columna]
    let ancho = (4.0 * ex).round() as usize + 2;
    let alto = (6.0 * ey).round() as usize + 2;
    const SEPARACION: usize = 2;
    let inicio = (24 - (2 * ancho + SEPARACION)) / 2;
    let fin = inicio + 2 * ancho + SEPARACION;
    for (k, d) in cent.chars().enumerate() {
        let g = DIGITOS[d.to_digit(10).unwrap_or(0) as usize];
        let x0 = inicio + k * (ancho + SEPARACION);
        for (fila, bits) in g.iter().enumerate() {
            for col in 0..5 {
                if bits & (0x10 >> col) != 0 {
                    let (x, y) = (x0 + (col as f32 * ex).round() as usize, 1 + (fila as f32 * ey).round() as usize);
                    for dy in 0..2 {
                        for dx in 0..2 {
                            puntos[y + dy][x + dx] = true;
                        }
                    }
                }
            }
        }
    }
    if subrayado {
        let y = 1 + alto + 2;
        for x in inicio.saturating_sub(1)..(fin + 1).min(24) {
            puntos[y][x] = true;
            puntos[y + 1][x] = true;
        }
    }
    let mut b = vec![ESC, b'*', 33, 24, 0];
    for x in 0..24 {
        for byte in 0..3 {
            let mut v = 0u8;
            for bit in 0..8 {
                if puntos[byte * 8 + bit][x] {
                    v |= 0x80 >> bit;
                }
            }
            b.push(v);
        }
    }
    b
}

/// Un renglón por partes: (bytes, cómo van los centavos).
struct Renglon(Vec<u8>, Centavos);

impl Renglon {
    fn texto(&mut self, t: &str) {
        for c in t.chars() {
            self.0.push(match c {
                '×' => 0x9E,
                c => c as u8,
            });
        }
    }
    /// "$" y el importe con `ancho` caracteres, alineado a la derecha.
    fn dinero(&mut self, v: f64, ancho: usize) {
        let s = format!("{v:>ancho$.2}");
        match self.1 {
            Centavos::Normales => {
                self.texto("$");
                self.texto(&s);
            }
            Centavos::Superindice { subrayado, escala } => {
                // Sin punto: un espacio antes del $ para que todo quede en las mismas columnas.
                let (entero, cent) = s.split_at(s.len() - 3);
                self.texto(" $");
                self.texto(entero);
                self.0.extend(centavos_imagen(&cent[1..], subrayado, escala));
            }
        }
    }
}

fn cuerpo(b: &mut Vec<u8>, chicos: Centavos) {
    let filas = [("PANTALON DE MEZCLILLA", 1, 350.0), ("PLAYERA MANGA LARGA", 2, 120.0), ("CALCETAS", 12, 35.0), ("CHAMARRA", 1, 1250.0)];
    let mut total = 0.0;
    for (nombre, cant, precio) in filas {
        let sub = precio * cant as f64;
        total += sub;
        b.extend(nombre.as_bytes());
        b.push(b'\n');
        // "  2 × $ 120.00" + espacio + "= $  240.00" (cantidad 3, precio 7 y subtotal 8 caracteres).
        let izquierda = 3 + 3 + 1 + 7;
        let derecha = 3 + 8;
        let mut r = Renglon(Vec::new(), chicos);
        r.texto(&format!("{cant:>3} × "));
        r.dinero(precio, 7);
        r.texto(&" ".repeat(ANCHO - izquierda - derecha));
        r.texto("= ");
        r.dinero(sub, 8);
        b.extend(r.0);
        b.push(b'\n');
    }
    b.extend(b"--------------------------------\n");
    for (rotulo, v) in [("TOTAL:", total), ("RECIBIDO:", 3000.0), ("CAMBIO:", 3000.0 - total)] {
        let mut r = Renglon(Vec::new(), chicos);
        r.texto(rotulo);
        r.texto(&" ".repeat(ANCHO - rotulo.len() - 9));
        r.dinero(v, 8);
        b.extend(r.0);
        b.push(b'\n');
    }
    b.extend(b"--------------------------------\n\n");
}

fn main() {
    let dispositivo = std::env::args().nth(1).expect("uso: muestra_alineado <dispositivo>");
    // ESC @, sin modo chino, CP850 (como el ticket de la caja).
    let mut b = vec![ESC, 64, 28, 46, ESC, 116, 2];
    for (rotulo, escala) in [("ANTES (10x14)", (2.0, 2.0)), ("MEDIANO (8x11)", (1.5, 1.5)), ("CHICO (7x9)", (1.25, 1.17))] {
        b.extend(format!("{rotulo}\n--------------------------------\n").as_bytes());
        cuerpo(&mut b, Centavos::Superindice { subrayado: true, escala });
    }
    b.extend(b"\n\n\n\n");
    let mut f = std::fs::OpenOptions::new().write(true).open(&dispositivo).expect("abrir la impresora");
    f.write_all(&b).and_then(|()| f.flush()).expect("escribir");
    println!("impreso ({} bytes)", b.len());
}
