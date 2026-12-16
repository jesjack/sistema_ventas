//! Etiquetas de código de barras para la NIIMBOT B1, como la v2 (`v_2/hardware/barcode_printer.py`
//! y la librería `niimprint`): Code 128, la etiqueta vertical de 4 piezas (la v2: 3) para recortar y el
//! protocolo de la impresora. Solo arma imágenes y bytes; el puerto serie es de la app.
//!
//! Se prueba contra `pruebas_v2/etiquetas_v2.json` (código real de la v2): los módulos de Code 128,
//! las imágenes (pixel por pixel, también el texto: FreeType como PIL) y los paquetes son idénticos.
//!
//! Solo Code 128 en vertical: en la base real, las 106 impresiones son así (2026-11-26).

use std::time::Duration;

// ---- Code 128 (transcrito de python-barcode 0.16.1, `barcode/codex.py`) ------------------------

// GENERADO desde python-barcode 0.16.1 (barcode/charsets/code128.py): no editar a mano.
/// Patrón de módulos de cada valor.
const PATRONES: [&str; 106] = ["11011001100", "11001101100", "11001100110", "10010011000", "10010001100", "10001001100", "10011001000", "10011000100", "10001100100", "11001001000", "11001000100", "11000100100", "10110011100", "10011011100", "10011001110", "10111001100", "10011101100", "10011100110", "11001110010", "11001011100", "11001001110", "11011100100", "11001110100", "11101101110", "11101001100", "11100101100", "11100100110", "11101100100", "11100110100", "11100110010", "11011011000", "11011000110", "11000110110", "10100011000", "10001011000", "10001000110", "10110001000", "10001101000", "10001100010", "11010001000", "11000101000", "11000100010", "10110111000", "10110001110", "10001101110", "10111011000", "10111000110", "10001110110", "11101110110", "11010001110", "11000101110", "11011101000", "11011100010", "11011101110", "11101011000", "11101000110", "11100010110", "11101101000", "11101100010", "11100011010", "11101111010", "11001000010", "11110001010", "10100110000", "10100001100", "10010110000", "10010000110", "10000101100", "10000100110", "10110010000", "10110000100", "10011010000", "10011000010", "10000110100", "10000110010", "11000010010", "11001010000", "11110111010", "11000010100", "10001111010", "10100111100", "10010111100", "10010011110", "10111100100", "10011110100", "10011110010", "11110100100", "11110010100", "11110010010", "11011011110", "11011110110", "11110110110", "10101111000", "10100011110", "10001011110", "10111101000", "10111100010", "11110101000", "11110100010", "10111011110", "10111101110", "11101011110", "11110101110", "11010000100", "11010010000", "11010011100"];
const PARADA: &str = "11000111010";
const INICIO: [(char, u8); 3] = [('A', 103), ('B', 104), ('C', 105)];
/// Un cambio de juego justo después del inicio se fusiona en el inicio (TO).
const FUSIONAR: [(u8, u8); 3] = [(99, 105), (100, 104), (101, 103)];
const JUEGO_A: [(char, u8); 100] = [('\u{0000}', 64), ('\u{0001}', 65), ('\u{0002}', 66), ('\u{0003}', 67), ('\u{0004}', 68), ('\u{0005}', 69), ('\u{0006}', 70), ('\u{0007}', 71), ('\u{0008}', 72), ('\u{0009}', 73), ('\u{000a}', 74), ('\u{000b}', 75), ('\u{000c}', 76), ('\u{000d}', 77), ('\u{000e}', 78), ('\u{000f}', 79), ('\u{0010}', 80), ('\u{0011}', 81), ('\u{0012}', 82), ('\u{0013}', 83), ('\u{0014}', 84), ('\u{0015}', 85), ('\u{0016}', 86), ('\u{0017}', 87), ('\u{0018}', 88), ('\u{0019}', 89), ('\u{001a}', 90), ('\u{001b}', 91), ('\u{001c}', 92), ('\u{001d}', 93), ('\u{001e}', 94), ('\u{001f}', 95), ('\u{0020}', 0), ('\u{0021}', 1), ('\u{0022}', 2), ('\u{0023}', 3), ('\u{0024}', 4), ('\u{0025}', 5), ('\u{0026}', 6), ('\u{0027}', 7), ('\u{0028}', 8), ('\u{0029}', 9), ('\u{002a}', 10), ('\u{002b}', 11), ('\u{002c}', 12), ('\u{002d}', 13), ('\u{002e}', 14), ('\u{002f}', 15), ('\u{0030}', 16), ('\u{0031}', 17), ('\u{0032}', 18), ('\u{0033}', 19), ('\u{0034}', 20), ('\u{0035}', 21), ('\u{0036}', 22), ('\u{0037}', 23), ('\u{0038}', 24), ('\u{0039}', 25), ('\u{003a}', 26), ('\u{003b}', 27), ('\u{003c}', 28), ('\u{003d}', 29), ('\u{003e}', 30), ('\u{003f}', 31), ('\u{0040}', 32), ('\u{0041}', 33), ('\u{0042}', 34), ('\u{0043}', 35), ('\u{0044}', 36), ('\u{0045}', 37), ('\u{0046}', 38), ('\u{0047}', 39), ('\u{0048}', 40), ('\u{0049}', 41), ('\u{004a}', 42), ('\u{004b}', 43), ('\u{004c}', 44), ('\u{004d}', 45), ('\u{004e}', 46), ('\u{004f}', 47), ('\u{0050}', 48), ('\u{0051}', 49), ('\u{0052}', 50), ('\u{0053}', 51), ('\u{0054}', 52), ('\u{0055}', 53), ('\u{0056}', 54), ('\u{0057}', 55), ('\u{0058}', 56), ('\u{0059}', 57), ('\u{005a}', 58), ('\u{005b}', 59), ('\u{005c}', 60), ('\u{005d}', 61), ('\u{005e}', 62), ('\u{005f}', 63), ('\u{00f1}', 102), ('\u{00f2}', 97), ('\u{00f3}', 96), ('\u{00f4}', 101)];
const JUEGO_A_TO: [(char, u8); 3] = [('T', 98), ('B', 100), ('C', 99)];
const JUEGO_B: [(char, u8); 100] = [('\u{0020}', 0), ('\u{0021}', 1), ('\u{0022}', 2), ('\u{0023}', 3), ('\u{0024}', 4), ('\u{0025}', 5), ('\u{0026}', 6), ('\u{0027}', 7), ('\u{0028}', 8), ('\u{0029}', 9), ('\u{002a}', 10), ('\u{002b}', 11), ('\u{002c}', 12), ('\u{002d}', 13), ('\u{002e}', 14), ('\u{002f}', 15), ('\u{0030}', 16), ('\u{0031}', 17), ('\u{0032}', 18), ('\u{0033}', 19), ('\u{0034}', 20), ('\u{0035}', 21), ('\u{0036}', 22), ('\u{0037}', 23), ('\u{0038}', 24), ('\u{0039}', 25), ('\u{003a}', 26), ('\u{003b}', 27), ('\u{003c}', 28), ('\u{003d}', 29), ('\u{003e}', 30), ('\u{003f}', 31), ('\u{0040}', 32), ('\u{0041}', 33), ('\u{0042}', 34), ('\u{0043}', 35), ('\u{0044}', 36), ('\u{0045}', 37), ('\u{0046}', 38), ('\u{0047}', 39), ('\u{0048}', 40), ('\u{0049}', 41), ('\u{004a}', 42), ('\u{004b}', 43), ('\u{004c}', 44), ('\u{004d}', 45), ('\u{004e}', 46), ('\u{004f}', 47), ('\u{0050}', 48), ('\u{0051}', 49), ('\u{0052}', 50), ('\u{0053}', 51), ('\u{0054}', 52), ('\u{0055}', 53), ('\u{0056}', 54), ('\u{0057}', 55), ('\u{0058}', 56), ('\u{0059}', 57), ('\u{005a}', 58), ('\u{005b}', 59), ('\u{005c}', 60), ('\u{005d}', 61), ('\u{005e}', 62), ('\u{005f}', 63), ('\u{0060}', 64), ('\u{0061}', 65), ('\u{0062}', 66), ('\u{0063}', 67), ('\u{0064}', 68), ('\u{0065}', 69), ('\u{0066}', 70), ('\u{0067}', 71), ('\u{0068}', 72), ('\u{0069}', 73), ('\u{006a}', 74), ('\u{006b}', 75), ('\u{006c}', 76), ('\u{006d}', 77), ('\u{006e}', 78), ('\u{006f}', 79), ('\u{0070}', 80), ('\u{0071}', 81), ('\u{0072}', 82), ('\u{0073}', 83), ('\u{0074}', 84), ('\u{0075}', 85), ('\u{0076}', 86), ('\u{0077}', 87), ('\u{0078}', 88), ('\u{0079}', 89), ('\u{007a}', 90), ('\u{007b}', 91), ('\u{007c}', 92), ('\u{007d}', 93), ('\u{007e}', 94), ('\u{007f}', 95), ('\u{00f1}', 102), ('\u{00f2}', 97), ('\u{00f3}', 96), ('\u{00f4}', 100)];
const JUEGO_B_TO: [(char, u8); 3] = [('T', 98), ('A', 101), ('C', 99)];
const JUEGO_C: [(char, u8); 1] = [('\u{00f1}', 102)];
const JUEGO_C_TO: [(char, u8); 2] = [('A', 101), ('B', 100)];

fn valor(tabla: &[(char, u8)], c: char) -> Option<u8> {
    tabla.iter().find(|(k, _)| *k == c).map(|(_, v)| *v)
}

#[derive(Clone, Copy, PartialEq)]
enum Juego {
    A,
    B,
    C,
}

struct Codificador {
    juego: Juego,
    pendiente: Option<char>,
}

impl Codificador {
    fn tabla(&self) -> (&'static [(char, u8)], &'static [(char, u8)]) {
        match self.juego {
            Juego::A => (&JUEGO_A, &JUEGO_A_TO),
            Juego::B => (&JUEGO_B, &JUEGO_B_TO),
            Juego::C => (&JUEGO_C, &JUEGO_C_TO),
        }
    }
    /// `_new_charset`: el valor de cambio (en el juego ACTUAL) y el cambio.
    fn cambiar(&mut self, a: Juego) -> u8 {
        let letra = match a {
            Juego::A => 'A',
            Juego::B => 'B',
            Juego::C => 'C',
        };
        let v = valor(self.tabla().1, letra).expect("cambio de juego");
        self.juego = a;
        v
    }
    /// `_convert`: el valor del carácter; en C, los dígitos van de dos en dos.
    fn convertir(&mut self, c: char) -> Result<Option<u8>, String> {
        let (tabla, _) = self.tabla();
        if self.juego != Juego::C {
            return valor(tabla, c).map(Some).ok_or_else(|| format!("el carácter {c:?} no existe en Code 128"));
        }
        if let Some(v) = valor(tabla, c) {
            return Ok(Some(v));
        }
        if c.is_ascii_digit() {
            match self.pendiente.take() {
                Some(primero) => return Ok(Some(((primero as u8 - b'0') * 10 + (c as u8 - b'0')) as u8)),
                None => {
                    self.pendiente = Some(c);
                    return Ok(None);
                }
            }
        }
        Err(format!("el carácter {c:?} no se puede convertir"))
    }
}

/// El patrón de módulos (`1` = barra) de un código, idéntico al de `Code128.build()` de la v2.
pub fn code128(texto: &str) -> Result<String, String> {
    if texto.is_empty() {
        return Err("Escriba el código.".into());
    }
    let caracteres: Vec<char> = texto.chars().collect();
    if let Some(c) = caracteres.iter().find(|c| valor(&JUEGO_A, **c).is_none() && valor(&JUEGO_B, **c).is_none() && valor(&JUEGO_C, **c).is_none()) {
        return Err(format!("Code 128 no acepta el código '{texto}': el carácter {c:?} no existe en Code 128."));
    }
    let mut cod = Codificador { juego: Juego::C, pendiente: None };
    let mut valores: Vec<u8> = vec![valor(&INICIO, 'C').expect("inicio")];
    for (pos, &c) in caracteres.iter().enumerate() {
        // `_maybe_switch_charset`
        let siguientes = &caracteres[pos..(pos + 10).min(caracteres.len())];
        let muchos_digitos = siguientes.iter().take_while(|c| c.is_ascii_digit()).count() > 3;
        match cod.juego {
            Juego::C if !c.is_ascii_digit() => {
                if valor(&JUEGO_B, c).is_some() {
                    valores.push(cod.cambiar(Juego::B));
                } else if valor(&JUEGO_A, c).is_some() {
                    valores.push(cod.cambiar(Juego::A));
                }
                if let Some(p) = cod.pendiente.take() {
                    valores.extend(cod.convertir(p)?);
                }
            }
            Juego::B => {
                if muchos_digitos {
                    valores.push(cod.cambiar(Juego::C));
                } else if valor(&JUEGO_B, c).is_none() && valor(&JUEGO_A, c).is_some() {
                    valores.push(cod.cambiar(Juego::A));
                }
            }
            Juego::A => {
                if muchos_digitos {
                    valores.push(cod.cambiar(Juego::C));
                } else if valor(&JUEGO_A, c).is_none() && valor(&JUEGO_B, c).is_some() {
                    valores.push(cod.cambiar(Juego::B));
                }
            }
            Juego::C => {}
        }
        valores.extend(cod.convertir(c)?);
    }
    if let Some(p) = cod.pendiente.take() {
        valores.push(cod.cambiar(Juego::B));
        valores.extend(cod.convertir(p)?);
    }
    // `_try_to_optimize`: un cambio justo después del inicio se vuelve el inicio de ese juego.
    if let Some(&(_, inicio)) = valores.get(1).and_then(|v| FUSIONAR.iter().find(|(k, _)| k == v)) {
        valores.splice(0..2, [inicio]);
    }
    let suma = valores.iter().enumerate().map(|(i, v)| if i == 0 { *v as usize } else { i * *v as usize }).sum::<usize>() % 103;
    valores.push(suma as u8);
    let mut modulos: String = valores.iter().map(|v| PATRONES[*v as usize]).collect();
    modulos.push_str(PARADA);
    modulos.push_str("11");
    Ok(modulos)
}

// ---- La imagen ------------------------------------------------------------------------------

/// Una imagen en blanco y negro (true = negro), por renglones.
#[derive(Debug, Clone, PartialEq)]
pub struct Mapa {
    pub ancho: usize,
    pub alto: usize,
    pub negro: Vec<bool>,
}

impl Mapa {
    pub fn blanco(ancho: usize, alto: usize) -> Self {
        Self { ancho, alto, negro: vec![false; ancho * alto] }
    }
    pub fn en(&self, x: usize, y: usize) -> bool {
        self.negro[y * self.ancho + x]
    }
    pub(crate) fn pintar(&mut self, x: i64, y: i64) {
        if x >= 0 && y >= 0 && (x as usize) < self.ancho && (y as usize) < self.alto {
            self.negro[y as usize * self.ancho + x as usize] = true;
        }
    }
    pub(crate) fn rectangulo(&mut self, x0: i64, y0: i64, x1: i64, y1: i64) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.pintar(x, y);
            }
        }
    }
    fn pegar(&mut self, otro: &Mapa, x0: usize, y0: usize) {
        for y in 0..otro.alto {
            for x in 0..otro.ancho {
                if x0 + x < self.ancho && y0 + y < self.alto {
                    self.negro[(y0 + y) * self.ancho + x0 + x] = otro.en(x, y);
                }
            }
        }
    }
    /// Girada 90° a la izquierda (como `Image.rotate(90, expand=True)` de PIL).
    pub fn girada_izquierda(&self) -> Mapa {
        let mut g = Mapa::blanco(self.alto, self.ancho);
        for y in 0..g.alto {
            for x in 0..g.ancho {
                g.negro[y * g.ancho + x] = self.en(self.ancho - 1 - y, x);
            }
        }
        g
    }
}

/// La fuente de la v2 (la que trae python-barcode), para el texto bajo las barras.
const FUENTE: &[u8] = include_bytes!("../fuentes/DejaVuSansMono.ttf");
const TAMANO_TEXTO_PX: u32 = 18;
const SEPARACION_TEXTO_PX: usize = 3;
pub const ANCHO_PX: usize = 384;
pub const ALTO_PX: usize = 224;
pub const PX_POR_MM: usize = 8;
pub const PIEZAS_POR_ETIQUETA: usize = 4;
/// Los de la v2 (`MARGENES` de la v2: arriba, derecha, abajo, izquierda).
pub const MARGENES_V2: Margenes = Margenes { arriba: 3 * PX_POR_MM, derecha: 2 * PX_POR_MM, abajo: 0, izquierda: 3 * PX_POR_MM };
/// Los de la tienda mientras no se cambien en la caja: los de la v2.
pub const MARGENES_TIENDA: Margenes = MARGENES_V2;
/// Cuánto se suben los códigos en la ÚLTIMA etiqueta de cada impresión, la que se corta del rollo:
/// el corte de los rollos genéricos se come el borde de abajo (elegido con muestras impresas,
/// 2026-12-11). Las anteriores no se cortan y no lo necesitan (2026-12-16).
pub const SUBIR_AL_CORTE_TIENDA: usize = PX_POR_MM;
/// Lo más que puede medir un margen: con todos al máximo todavía caben los códigos más largos.
pub const MARGEN_MAXIMO_PX: usize = 6 * PX_POR_MM;
/// El de la tienda: 4 piezas a 2 mm.
pub const ACOMODO: Acomodo = Acomodo { piezas: PIEZAS_POR_ETIQUETA, separacion: 2 * PX_POR_MM, margenes: MARGENES_TIENDA };
/// El de la v2: 3 piezas a 3 mm, pegadas al borde de abajo (para comparar con ella en las pruebas).
pub const ACOMODO_V2: Acomodo = Acomodo { piezas: 3, separacion: 3 * PX_POR_MM, margenes: MARGENES_V2 };

/// `round()` de Python: a la mitad, al par.
fn redondear(x: f64) -> i64 {
    let r = x.round();
    if (x - x.trunc()).abs() == 0.5 && (r as i64) % 2 != 0 { (r - x.signum()) as i64 } else { r as i64 }
}

/// Un texto rasterizado como lo hace PIL con `fontmode = "1"`: cada letra con FreeType en
/// monocromático (FT_LOAD_TARGET_MONO, render MONO), y las letras separadas por el avance SIN
/// hinting en 1/64 de píxel (10.84 px a 18 px, no 11), redondeando la posición de cada una, como
/// PIL. Los píxeles negros, con el origen en la línea de ascenso.
pub(crate) struct Texto {
    pixeles: Vec<(i64, i64)>,
    pub(crate) largo: f64,
}

impl Texto {
    pub(crate) fn nuevo(cara: &freetype::Face, texto: &str, tamano: u32) -> Result<Self, String> {
        cara.set_pixel_sizes(0, tamano).map_err(|e| e.to_string())?;
        let ascenso = cara.size_metrics().map_or(tamano as i64, |m| (m.ascender >> 6) as i64);
        // La pluma en 1/64 de píxel (26.6 de FreeType), como PIL: sumar en decimales se desvía.
        let (mut pixeles, mut pluma) = (Vec::new(), 0i64);
        for c in texto.chars() {
            cara.load_char(c as usize, freetype::face::LoadFlag::TARGET_MONO).map_err(|e| e.to_string())?;
            let glifo = cara.glyph();
            glifo.render_glyph(freetype::RenderMode::Mono).map_err(|e| e.to_string())?;
            let bitmap = glifo.bitmap();
            // La posición de la letra: la pluma redondeada (PIXEL de PIL: `((x + 32) & -64) >> 6`).
            let x = (pluma + 32).div_euclid(64);
            let (izq, arriba) = (x + glifo.bitmap_left() as i64, ascenso - glifo.bitmap_top() as i64);
            let (paso, datos) = (bitmap.pitch().unsigned_abs() as usize, bitmap.buffer());
            for y in 0..bitmap.rows() as usize {
                for x in 0..bitmap.width() as usize {
                    if datos[y * paso + x / 8] & (0x80 >> (x % 8)) != 0 {
                        pixeles.push((izq + x as i64, arriba + y as i64));
                    }
                }
            }
            // El avance sin hinting, de 16.16 a 26.6.
            pluma += (glifo.linear_hori_advance() as i64 + 512) >> 10;
        }
        Ok(Self { pixeles, largo: pluma as f64 / 64.0 })
    }
    /// La caja como `textbbox` de PIL: a lo ancho, de 0 al largo por avances (truncado), no por la
    /// tinta; a lo alto, la tinta (izq, arriba, der, abajo).
    fn caja(&self) -> (i64, i64, i64, i64) {
        let (mut arriba, mut abajo) = (i64::MAX, i64::MIN);
        for &(_, y) in &self.pixeles {
            (arriba, abajo) = (arriba.min(y), abajo.max(y + 1));
        }
        if arriba == i64::MAX { (0, 0, 0, 0) } else { (0, arriba, self.largo.floor() as i64, abajo) }
    }
    pub(crate) fn dibujar(&self, mapa: &mut Mapa, x0: i64, y0: i64) {
        for &(x, y) in &self.pixeles {
            mapa.pintar(x0 + x, y0 + y);
        }
    }
}

/// Barras y, debajo, la leyenda, en exactamente `ancho` × `alto` (`dibujar_codigo` de la v2).
pub fn dibujar_codigo(texto: &str, ancho: usize, alto: usize, leyenda: Option<&str>) -> Result<Mapa, String> {
    let modulos = code128(texto)?;
    let leyenda = leyenda.unwrap_or(texto);
    let biblioteca = freetype::Library::init().map_err(|e| e.to_string())?;
    let cara = biblioteca.new_memory_face(std::rc::Rc::new(FUENTE.to_vec()), 0).map_err(|e| e.to_string())?;
    let mut tamano = TAMANO_TEXTO_PX;
    let mut t = Texto::nuevo(&cara, leyenda, tamano)?;
    while tamano > 8 && t.largo > ancho as f64 {
        tamano -= 1;
        t = Texto::nuevo(&cara, leyenda, tamano)?;
    }
    let (izq, arriba, der, abajo) = t.caja();
    let alto_texto = (abajo - arriba) as usize;
    let alto_barras = (alto as i64 - alto_texto as i64 - SEPARACION_TEXTO_PX as i64).max(1);

    let mut mapa = Mapa::blanco(ancho, alto);
    // Módulos de ancho entero (mínimo 2 px): las barras del mismo grosor salen idénticas.
    let n = modulos.len();
    if ancho < n {
        return Err(format!("El código {texto} no cabe con estos márgenes: reduce el de arriba o el de abajo."));
    }
    let entero = ancho / n;
    let paso = if entero >= 2 { entero as f64 } else { ancho as f64 / n as f64 };
    let inicio = (ancho as f64 - paso * n as f64) / 2.0;
    for (i, m) in modulos.chars().enumerate() {
        if m == '1' {
            let x0 = redondear(inicio + i as f64 * paso);
            let x1 = redondear(inicio + (i + 1) as f64 * paso);
            mapa.rectangulo(x0, 0, x1 - 1, alto_barras - 1);
        }
    }
    // Como PIL (medido): la x se trunca y su fracción no mueve las letras.
    let x_texto = (ancho as f64 - (der - izq) as f64) / 2.0 - izq as f64;
    t.dibujar(&mut mapa, x_texto.trunc() as i64, alto as i64 - alto_texto as i64 - arriba);
    Ok(mapa)
}

/// Línea punteada horizontal de 2 px de grueso (guía para recortar).
fn linea_punteada(mapa: &mut Mapa, x0: i64, x1: i64, y: i64) {
    let (trazo, hueco) = (6, 4);
    let mut x = x0;
    while x < x1 {
        mapa.rectangulo(x, y, (x + trazo - 1).min(x1), y + 1);
        x += trazo + hueco;
    }
}

/// La etiqueta en vertical: 4 piezas apiladas (None = hueco), con líneas punteadas entre ellas, y
/// girada 90° a la izquierda (`componer_vertical` de la v2). `leyendas`: el texto bajo cada código.
pub fn etiqueta_vertical(textos: &[Option<&str>], leyendas: &[(&str, &str)]) -> Result<Mapa, String> {
    etiqueta_vertical_de(textos, leyendas, ACOMODO)
}

/// Cómo se reparten las piezas en la etiqueta, en píxeles (8 por mm).
#[derive(Debug, Clone, Copy)]
pub struct Acomodo {
    pub piezas: usize,
    pub separacion: usize,
    pub margenes: Margenes,
}

/// Lo que se deja en blanco en cada lado, en píxeles (8 por mm), de la etiqueta COMO SALE de la
/// impresora: en horizontal, con las piezas de izquierda a derecha (leyendo los códigos, izquierda y
/// derecha son arriba y abajo). El rollo no siempre entra derecho y la impresión sale cargada a un
/// lado: se corrige en la caja (Imprimir códigos → Márgenes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Margenes {
    pub arriba: usize,
    pub derecha: usize,
    pub abajo: usize,
    pub izquierda: usize,
}

impl Margenes {
    /// Los de la etiqueta que se corta: los códigos `subir` px más arriba (a costa del margen de
    /// arriba; si no alcanza, se queda en 0).
    pub fn al_corte(self, subir: usize) -> Margenes {
        Margenes { abajo: self.abajo + subir, arriba: self.arriba.saturating_sub(subir), ..self }
    }
    pub fn validar(&self) -> Result<(), String> {
        for (lado, px) in [("arriba", self.arriba), ("derecha", self.derecha), ("abajo", self.abajo), ("izquierda", self.izquierda)] {
            if px > MARGEN_MAXIMO_PX {
                return Err(format!("El margen de {lado} puede ser de {} mm como máximo.", MARGEN_MAXIMO_PX / PX_POR_MM));
            }
        }
        Ok(())
    }
}

/// `etiqueta_vertical` con otro acomodo.
pub fn etiqueta_vertical_de(textos: &[Option<&str>], leyendas: &[(&str, &str)], acomodo: Acomodo) -> Result<Mapa, String> {
    let Acomodo { piezas, separacion, margenes } = acomodo;
    margenes.validar()?;
    // Se dibuja en vertical (los códigos se leen derecho) y al final se gira a la izquierda: el
    // margen izquierdo de la etiqueta es el de arriba aquí, el de abajo es el izquierdo, etc.
    let (ancho_d, alto_d) = (ALTO_PX, ANCHO_PX);
    let (arriba_d, abajo_d, izquierda_d, derecha_d) = (margenes.izquierda, margenes.derecha, margenes.abajo, margenes.arriba);
    let ancho_util = ancho_d - izquierda_d - derecha_d;
    let alto_util = alto_d - arriba_d - abajo_d;
    let alto_parte = (alto_util - separacion * (piezas - 1)) / piezas;
    let mut lienzo = Mapa::blanco(ancho_d, alto_d);
    let mut hechas: Vec<(&str, Mapa)> = Vec::new();
    for (i, texto) in textos.iter().take(piezas).enumerate() {
        let y = arriba_d + i * (alto_parte + separacion);
        if i > 0 && textos[i - 1].is_some() {
            linea_punteada(&mut lienzo, 0, ancho_d as i64 - 1, (y - separacion / 2) as i64);
        }
        let Some(texto) = texto else { continue };
        if !hechas.iter().any(|(t, _)| t == texto) {
            let leyenda = leyendas.iter().find(|(c, _)| c == texto).map(|(_, l)| *l);
            hechas.push((texto, dibujar_codigo(texto, ancho_util, alto_parte, leyenda)?));
        }
        let pieza = &hechas.iter().find(|(t, _)| t == texto).expect("dibujada").1;
        lienzo.pegar(pieza, izquierda_d, y);
    }
    Ok(lienzo.girada_izquierda())
}

/// Las etiquetas de una impresión, en orden: todas con `margenes`, y la última (la que se corta del
/// rollo) con los códigos `subir_al_corte` px más arriba (`Margenes::al_corte`).
pub fn etiquetas_de_una_impresion(etiquetas: &[Vec<Option<&str>>], leyendas: &[(&str, &str)], margenes: Margenes, subir_al_corte: usize) -> Result<Vec<Mapa>, String> {
    let ultima = etiquetas.len().saturating_sub(1);
    etiquetas
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let margenes = if i == ultima { margenes.al_corte(subir_al_corte) } else { margenes };
            etiqueta_vertical_de(e, leyendas, Acomodo { margenes, ..ACOMODO })
        })
        .collect()
}

/// [("ABC", 2), ("XYZ", 4)] → etiquetas de 4 piezas en orden; la última con huecos (`None`).
pub fn repartir_en_etiquetas<'a>(piezas: &[(&'a str, usize)]) -> Vec<Vec<Option<&'a str>>> {
    let seguidas: Vec<&str> = piezas.iter().flat_map(|(c, n)| std::iter::repeat_n(*c, *n)).collect();
    let mut etiquetas: Vec<Vec<Option<&str>>> = seguidas.chunks(PIEZAS_POR_ETIQUETA).map(|c| c.iter().map(|x| Some(*x)).collect()).collect();
    if let Some(ultima) = etiquetas.last_mut() {
        ultima.resize(PIEZAS_POR_ETIQUETA, None);
    }
    etiquetas
}

/// Lo que se lee bajo las barras: el precio en centavos pegado al código (`leyenda_con_precio` de
/// la v2): "ABCDEF" a $100 → "10000ABCDEF". El precio va en la etiqueta sin que se note.
pub fn leyenda_con_precio(codigo: &str, precio: f64) -> String {
    format!("{}{codigo}", redondear(precio * 100.0))
}

/// Una impresión de códigos (todo lo que se mandó de una vez) para el historial.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct LoteImpreso {
    pub fecha: String,
    pub hora: String,
    pub codigos: Vec<CodigoImpreso>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CodigoImpreso {
    pub codigo: String,
    pub piezas: i64,
    /// Su producto y precio de HOY (None si ya no está registrado).
    pub producto: Option<String>,
    pub precio: Option<f64>,
}

impl crate::base::Base {
    /// Las últimas `limite` impresiones, de la más nueva a la más vieja. Cada código de una misma
    /// impresión queda anotado con la misma fecha, hora y sesión (ver `registrar_impresion`); las
    /// de la v2 traen solo las copias, que se toman como piezas.
    pub fn historial_impresiones(&self, limite: usize) -> Result<Vec<LoteImpreso>, crate::base::ErrorBase> {
        let mut consulta = self.con.prepare_cached(
            "SELECT i.fecha, i.hora, COALESCE(i.sesion_id, -1), i.codigo_barras, COALESCE(i.piezas, i.copias), c.producto, b.precio_venta
             FROM impresiones_codigos_barras i
             LEFT JOIN codigos_barras_registrados b ON b.codigo_barras = i.codigo_barras COLLATE NOCASE
             LEFT JOIN catalogo_autocompletado c ON c.id = b.producto_id
             ORDER BY i.fecha DESC, i.hora DESC, i.id ASC",
        )?;
        let filas = consulta.query_map([], |f| {
            Ok((f.get::<_, String>(0)?, f.get::<_, String>(1)?, f.get::<_, i64>(2)?, CodigoImpreso { codigo: f.get(3)?, piezas: f.get(4)?, producto: f.get(5)?, precio: f.get(6)? }))
        })?;
        let mut lotes: Vec<(String, String, i64, LoteImpreso)> = Vec::new();
        for fila in filas {
            let (fecha, hora, sesion, codigo) = fila?;
            match lotes.last_mut() {
                Some((f, h, s, lote)) if *f == fecha && *h == hora && *s == sesion => lote.codigos.push(codigo),
                _ => {
                    if lotes.len() == limite {
                        break;
                    }
                    lotes.push((fecha.clone(), hora.clone(), sesion, LoteImpreso { fecha, hora, codigos: vec![codigo] }));
                }
            }
        }
        Ok(lotes.into_iter().map(|(_, _, _, l)| l).collect())
    }

    /// Deja constancia de que se mandó a imprimir un código (`registrar_impresion` de la v2):
    /// `etiquetas` en cuántas salió, `piezas` cuántas veces en total. Siempre Code 128 en vertical.
    pub fn registrar_impresion(&mut self, codigo: &str, etiquetas: usize, piezas: usize, momento: &crate::ventas::Momento, sesion_id: Option<i64>) -> Result<(), crate::base::ErrorBase> {
        self.con.execute(
            "INSERT INTO impresiones_codigos_barras (fecha, hora, codigo_barras, copias, horizontal, codificador, sesion_id, piezas)
             VALUES (?1, ?2, ?3, ?4, 0, 'Code 128', ?5, ?6)",
            rusqlite::params![momento.fecha, momento.hora, codigo.trim(), etiquetas as i64, sesion_id, piezas as i64],
        )?;
        Ok(())
    }
}

// ---- El protocolo de la NIIMBOT (niimprint) --------------------------------------------------

/// `55 55 · tipo · largo · datos · XOR · AA AA`.
pub fn paquete(tipo: u8, datos: &[u8]) -> Vec<u8> {
    let suma = datos.iter().fold(tipo ^ datos.len() as u8, |s, b| s ^ b);
    let mut p = vec![0x55, 0x55, tipo, datos.len() as u8];
    p.extend(datos);
    p.extend([suma, 0xAA, 0xAA]);
    p
}

/// Los renglones de la imagen: 1 = negro, 0x85 con el número de renglón.
fn paquetes_imagen(mapa: &Mapa) -> Vec<Vec<u8>> {
    let bytes = mapa.ancho.div_ceil(8);
    (0..mapa.alto)
        .map(|y| {
            let mut datos = vec![(y >> 8) as u8, y as u8, 0, 0, 0, 1];
            let mut fila = vec![0u8; bytes];
            for x in 0..mapa.ancho {
                if mapa.en(x, y) {
                    fila[x / 8] |= 0x80 >> (x % 8);
                }
            }
            datos.extend(fila);
            paquete(0x85, &datos)
        })
        .collect()
}

/// ¿La respuesta al "¿cómo vas?" (0xA3) dice que la etiqueta ya terminó?
/// - 4 bytes (la que espera la v2, `struct.unpack(">HBB")`): página, impreso 0 y avance 0. Aceptar
///   cualquier largo con 0 y 0 cerraba al empezar: la B1 se detenía a un tercio de la etiqueta.
/// - 10 bytes (la B1 con el firmware 5.22, `niimbot.log` del 2026-12-15): página (2 bytes), impreso
///   (%), avance del papel (%) y seis más. Mientras imprime: página 0, impreso 1..98, avance 0.
///   Al terminar: página 1, impreso 100 y avance 100. Antes solo se aceptaban 4 bytes, así que con
///   esta respuesta siempre se esperaban los 15 s completos.
pub fn termino(d: &[u8]) -> bool {
    match d.len() {
        4 => d[2] == 0 && d[3] == 0,
        10 => u16::from_be_bytes([d[0], d[1]]) >= 1 && d[2] == 100 && d[3] == 100,
        _ => false,
    }
}

/// Por donde habla con la impresora (el puerto serie en la app; uno falso en las pruebas).
pub trait Transporte {
    fn escribir(&mut self, datos: &[u8]) -> Result<(), String>;
    /// Lo que haya llegado (hasta 1024 bytes), esperando un poco.
    fn leer(&mut self) -> Result<Vec<u8>, String>;
    fn esperar(&mut self, tiempo: Duration) {
        std::thread::sleep(tiempo);
    }
}

/// El cliente de la v2 (`PrinterClientFixed` sobre `PrinterClient` de niimprint).
pub struct Niimbot<T: Transporte> {
    transporte: T,
    recibido: Vec<u8>,
}

impl<T: Transporte> Niimbot<T> {
    pub fn nueva(transporte: T) -> Self {
        Self { transporte, recibido: Vec::new() }
    }
    pub fn transporte(&self) -> &T {
        &self.transporte
    }
    fn enviar(&mut self, tipo: u8, datos: &[u8]) -> Result<(), String> {
        self.transporte.escribir(&paquete(tipo, datos))
    }
    /// Los paquetes completos que hayan llegado.
    fn recibir(&mut self) -> Result<Vec<(u8, Vec<u8>)>, String> {
        self.recibido.extend(self.transporte.leer()?);
        let mut paquetes = Vec::new();
        while self.recibido.len() > 4 {
            let largo = self.recibido[3] as usize + 7;
            if self.recibido.len() < largo {
                break;
            }
            let p: Vec<u8> = self.recibido.drain(..largo).collect();
            paquetes.push((p[2], p[4..4 + p[3] as usize].to_vec()));
        }
        Ok(paquetes)
    }
    /// Manda y espera la respuesta `tipo + desplazamiento` (6 intentos, como niimprint).
    fn preguntar(&mut self, tipo: u8, datos: &[u8], desplazamiento: u8) -> Result<Vec<u8>, String> {
        let respuesta = tipo.wrapping_add(desplazamiento);
        self.enviar(tipo, datos)?;
        for _ in 0..6 {
            let mut hallada = None;
            for (t, d) in self.recibir()? {
                match t {
                    219 => return Err("La etiquetadora rechazó la orden.".into()),
                    0 => return Err("La etiquetadora no entiende la orden.".into()),
                    t if t == respuesta => hallada = Some(d),
                    _ => {}
                }
            }
            if let Some(d) = hallada {
                return Ok(d);
            }
            self.transporte.esperar(Duration::from_millis(100));
        }
        Err("La etiquetadora no respondió.".into())
    }
    fn enviar_y_vaciar(&mut self, tipo: u8, datos: &[u8], espera: u64) -> Result<(), String> {
        self.enviar(tipo, datos)?;
        self.transporte.esperar(Duration::from_millis(espera));
        let _ = self.recibir();
        Ok(())
    }

    /// ¿Contesta? Manda la misma orden con que empieza cada etiqueta (no imprime nada) y dice si
    /// llegó una respuesta. A veces la B1, tras un rato sin usarse, sigue conectada pero no contesta.
    pub fn responde(&mut self) -> Result<bool, String> {
        self.enviar(0x54, &[1])?;
        self.transporte.esperar(Duration::from_millis(50));
        Ok(!self.recibir()?.is_empty())
    }

    /// Imprime una etiqueta (`PrinterClientFixed.print_image`) y espera a que termine antes de devolver.
    /// Cada etiqueta debe cerrarse por completo; si se empieza la siguiente enseguida, la B1 se detiene
    /// después de la primera y deja sin imprimir las restantes.
    pub fn imprimir(&mut self, mapa: &Mapa, densidad: u8) -> Result<(), String> {
        self.enviar_y_vaciar(0x54, &[1], 50)?;
        self.preguntar(0x21, &[densidad], 16)?;
        self.preguntar(0x23, &[1], 16)?;
        self.enviar_y_vaciar(0x01, &[0, 1, 0, 0, 0, 0, 0], 100)?;
        self.preguntar(0x03, &[1], 1)?;
        let (alto, ancho) = (mapa.alto as u16, mapa.ancho as u16);
        self.enviar_y_vaciar(0x13, &[(alto >> 8) as u8, alto as u8, (ancho >> 8) as u8, ancho as u8, 0, 1], 100)?;
        for p in paquetes_imagen(mapa) {
            self.transporte.escribir(&p)?;
        }
        self.preguntar(0xE3, &[1], 1)?;
        // Hasta que la B1 diga que terminó (ver `termino`), máximo 15 s; luego cerrar la impresión.
        let limite = std::time::Instant::now() + Duration::from_secs(15);
        while std::time::Instant::now() < limite {
            if let Ok(d) = self.preguntar(0xA3, &[1], 16) {
                if termino(&d) {
                    break;
                }
            }
            self.transporte.esperar(Duration::from_millis(100));
        }
        for _ in 0..100 {
            if self.preguntar(0xF3, &[1], 1)?.first().is_some_and(|b| *b != 0) {
                return Ok(());
            }
            self.transporte.esperar(Duration::from_millis(100));
        }
        Err("La etiquetadora no terminó la impresión.".into())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::Value;

    fn casos() -> Value {
        serde_json::from_str(include_str!("../pruebas_v2/etiquetas_v2.json")).unwrap()
    }
    fn mapa_de(v: &Value) -> Mapa {
        let renglones: Vec<&str> = v["renglones"].as_array().unwrap().iter().map(|r| r.as_str().unwrap()).collect();
        Mapa { ancho: renglones[0].len(), alto: renglones.len(), negro: renglones.iter().flat_map(|r| r.chars().map(|c| c == '1')).collect() }
    }
    /// Píxeles distintos entre dos mapas del mismo tamaño.
    fn distintos(a: &Mapa, b: &Mapa) -> usize {
        a.negro.iter().zip(&b.negro).filter(|(x, y)| x != y).count()
    }

    #[test]
    fn code128_identico_a_la_v2() {
        for (codigo, modulos) in casos()["modulos"].as_object().unwrap() {
            assert_eq!(code128(codigo).unwrap(), modulos.as_str().unwrap(), "{codigo}");
        }
        assert!(code128("ä").is_err());
    }

    #[test]
    fn la_pieza_es_identica_a_la_de_la_v2() {
        let c = casos();
        let v2 = mapa_de(&c["pieza"]);
        let v3 = dibujar_codigo("A1B2C3", 200, 98, Some("15000A1B2C3")).unwrap();
        assert_eq!((v3.ancho, v3.alto), (v2.ancho, v2.alto));
        assert_eq!(distintos(&v2, &v3), 0, "píxeles distintos (barras y texto)");
    }

    #[test]
    fn la_etiqueta_vertical_es_identica_a_la_de_la_v2() {
        let c = casos();
        let v2 = mapa_de(&c["etiqueta"]);
        let leyendas: Vec<(&str, &str)> = c["etiqueta"]["leyendas"].as_object().unwrap().iter().map(|(k, v)| (k.as_str(), v.as_str().unwrap())).collect();
        let v3 = etiqueta_vertical_de(&[Some("A1B2C3"), None, Some("123456")], &leyendas, ACOMODO_V2).unwrap();
        assert_eq!((v3.ancho, v3.alto), (ANCHO_PX, ALTO_PX));
        assert_eq!(distintos(&v2, &v3), 0, "píxeles distintos");
    }

    /// Una NIIMBOT falsa que responde "OK" (como la del generador de la v2).
    struct Falsa {
        enviado: Vec<u8>,
        respuestas: Vec<u8>,
    }
    impl Transporte for Falsa {
        fn escribir(&mut self, datos: &[u8]) -> Result<(), String> {
            self.enviado.extend(datos);
            let tipo = datos[2];
            match tipo {
                0x85 => {}
                0xA3 => self.respuestas.extend(paquete(tipo + 16, &[0, 1, 0, 0])),
                0x21 | 0x23 => self.respuestas.extend(paquete(tipo + 16, &[1])),
                _ => self.respuestas.extend(paquete(tipo.wrapping_add(1), &[1])),
            }
            Ok(())
        }
        fn leer(&mut self) -> Result<Vec<u8>, String> {
            let n = self.respuestas.len().min(1024);
            Ok(self.respuestas.drain(..n).collect())
        }
        fn esperar(&mut self, _: Duration) {}
    }

    #[test]
    fn los_paquetes_son_identicos_a_los_de_la_v2() {
        let c = casos();
        let v2 = mapa_de(&c["etiqueta"]);
        let mut n = Niimbot::nueva(Falsa { enviado: Vec::new(), respuestas: Vec::new() });
        n.imprimir(&v2, 1).unwrap();
        let hex: String = n.transporte().enviado.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, c["paquetes"]["hex"].as_str().unwrap());
    }

    #[test]
    fn varias_etiquetas_cierran_y_esperan_cada_impresion() {
        let c = casos();
        let mapa = mapa_de(&c["etiqueta"]);
        let mut n = Niimbot::nueva(Falsa { enviado: Vec::new(), respuestas: Vec::new() });
        n.imprimir(&mapa, 5).unwrap();
        n.imprimir(&mapa, 5).unwrap();
        let mut tipos = Vec::new();
        let mut i = 0;
        while i + 4 < n.transporte().enviado.len() {
            let p = &n.transporte().enviado[i..];
            if p[0] != 0x55 || p[1] != 0x55 { i += 1; continue; }
            tipos.push(p[2]);
            i += p[3] as usize + 7;
        }
        assert_eq!(tipos.iter().filter(|&&t| t == 0x54).count(), 2);
        assert_eq!(tipos.iter().filter(|&&t| t == 0xF3).count(), 2);
    }

    /// Las respuestas REALES de la B1 (firmware 5.22) a 0xA3 durante una etiqueta, de `niimbot.log`.
    const AVANCE_B1: [&str; 9] = [
        "00000100024300010000", "00001200026700010000", "00002100028b00010000", "0000320002af00010000",
        "0000410002d200010000", "0000510002f600010000", "00006200031b00010000", "00016464031f00000000",
        "00016464031f00000000",
    ];
    fn hex(h: &str) -> Vec<u8> {
        (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn el_fin_se_lee_de_la_respuesta_de_la_b1() {
        let avance: Vec<bool> = AVANCE_B1.iter().map(|h| termino(&hex(h))).collect();
        assert_eq!(avance, [false, false, false, false, false, false, false, true, true]);
        assert!(termino(&[0, 1, 0, 0]), "la de 4 bytes de la v2 sigue valiendo");
        assert!(!termino(&[0, 0, 0, 0, 2, 0x43, 0, 1, 0, 0]), "0 y 0 en la de 10 bytes es el arranque, no el fin");
    }

    #[test]
    fn deja_de_preguntar_en_cuanto_la_b1_termina() {
        struct B1 {
            preguntas: usize,
            respuestas: Vec<u8>,
        }
        impl Transporte for B1 {
            fn escribir(&mut self, datos: &[u8]) -> Result<(), String> {
                let tipo = datos[2];
                match tipo {
                    0x85 => {}
                    0xA3 => {
                        let d = hex(AVANCE_B1[self.preguntas.min(AVANCE_B1.len() - 1)]);
                        self.preguntas += 1;
                        self.respuestas.extend(paquete(tipo + 16, &d));
                    }
                    0x21 | 0x23 => self.respuestas.extend(paquete(tipo + 16, &[1])),
                    _ => self.respuestas.extend(paquete(tipo.wrapping_add(1), &[1])),
                }
                Ok(())
            }
            fn leer(&mut self) -> Result<Vec<u8>, String> {
                Ok(std::mem::take(&mut self.respuestas))
            }
            fn esperar(&mut self, _: Duration) {}
        }
        let c = casos();
        let mut n = Niimbot::nueva(B1 { preguntas: 0, respuestas: Vec::new() });
        let inicio = std::time::Instant::now();
        n.imprimir(&mapa_de(&c["etiqueta"]), 5).unwrap();
        assert_eq!(n.transporte().preguntas, 8, "pregunta hasta la primera respuesta de 100 y 100");
        assert!(inicio.elapsed() < Duration::from_secs(1), "no se queda esperando los 15 s");
    }

    #[test]
    fn se_sabe_si_la_etiquetadora_contesta() {
        struct Muda;
        impl Transporte for Muda {
            fn escribir(&mut self, _: &[u8]) -> Result<(), String> {
                Ok(())
            }
            fn leer(&mut self) -> Result<Vec<u8>, String> {
                Ok(Vec::new())
            }
            fn esperar(&mut self, _: Duration) {}
        }
        assert!(!Niimbot::nueva(Muda).responde().unwrap());
        let mut n = Niimbot::nueva(Falsa { enviado: Vec::new(), respuestas: Vec::new() });
        assert!(n.responde().unwrap());
        assert_eq!(n.transporte().enviado, paquete(0x54, &[1]), "solo el saludo: nada que imprima");
    }

    #[test]
    fn caben_4_piezas_completas_a_1_mm_del_borde() {
        let leyendas = [("ABCDEF", "20000ABCDEF")];
        let m = etiqueta_vertical_de(&[Some("ABCDEF"); 4], &leyendas, Acomodo { margenes: MARGENES_TIENDA.al_corte(SUBIR_AL_CORTE_TIENDA), ..ACOMODO }).unwrap();
        let v2 = etiqueta_vertical_de(&[Some("ABCDEF"); 3], &[("ABCDEF", "20000ABCDEF")], ACOMODO_V2).unwrap();
        assert_eq!((m.ancho, m.alto), (ANCHO_PX, ALTO_PX));
        // En la primera pieza (a la izquierda, sin líneas punteadas): renglones con tinta.
        let tinta = |m: &Mapa| {
            let y: Vec<usize> = (0..m.alto).filter(|&y| (0..90).any(|x| m.en(x, y))).collect();
            (y[0], *y.last().unwrap())
        };
        let (arriba, abajo) = tinta(&m);
        let (arriba_v2, abajo_v2) = tinta(&v2);
        assert_eq!((arriba_v2 - arriba, abajo_v2 - abajo), (PX_POR_MM, PX_POR_MM), "subido 1 mm, del mismo largo");
    }

    #[test]
    fn los_margenes_mueven_la_tinta_hacia_donde_dicen() {
        let leyendas = [("ABCDEF", "20000ABCDEF")];
        let con = |m: Margenes| etiqueta_vertical_de(&[Some("ABCDEF"); 4], &leyendas, Acomodo { margenes: m, ..ACOMODO }).unwrap();
        // Columnas y renglones con tinta (la etiqueta como sale: 384 x 224). Los renglones, solo en la
        // primera pieza: las líneas punteadas de corte van de borde a borde.
        let caja = |m: &Mapa| {
            let xs: Vec<usize> = (0..m.ancho).filter(|&x| (0..m.alto).any(|y| m.en(x, y))).collect();
            let ys: Vec<usize> = (0..m.alto).filter(|&y| (0..90).any(|x| m.en(x, y))).collect();
            (xs[0], *xs.last().unwrap(), ys[0], *ys.last().unwrap())
        };
        assert_eq!(caja(&etiqueta_vertical(&[Some("ABCDEF"); 4], &leyendas).unwrap()), caja(&con(MARGENES_TIENDA)), "sin cambiar nada, la de siempre");
        // Un rollo cargado a la derecha: 2 mm menos a la izquierda y 2 mm más a la derecha.
        let (x0, x1, y0, y1) = caja(&con(MARGENES_TIENDA));
        let corrida = Margenes { izquierda: PX_POR_MM, derecha: 4 * PX_POR_MM, ..MARGENES_TIENDA };
        let (cx0, cx1, cy0, cy1) = caja(&con(corrida));
        assert_eq!((cy0, cy1), (y0, y1), "arriba y abajo no se mueven");
        assert!(cx0 < x0 && cx1 < x1, "toda la tinta se corre a la izquierda: {x0}-{x1} → {cx0}-{cx1}");
        assert!(cx0 >= PX_POR_MM && cx1 < ANCHO_PX - 4 * PX_POR_MM, "y respeta los márgenes nuevos");
        // Y arriba/abajo, igual.
        let subida = Margenes { arriba: 0, abajo: 3 * PX_POR_MM, ..MARGENES_TIENDA };
        let (_, _, sy0, sy1) = caja(&con(subida));
        assert!(sy0 < y0 && sy1 < y1 && sy1 < ALTO_PX - 3 * PX_POR_MM);
        // Todos al máximo: todavía cabe un código de 6; más del máximo, no.
        let maximos = Margenes { arriba: MARGEN_MAXIMO_PX, derecha: MARGEN_MAXIMO_PX, abajo: MARGEN_MAXIMO_PX, izquierda: MARGEN_MAXIMO_PX };
        etiqueta_vertical_de(&[Some("ABCDEF"); 4], &leyendas, Acomodo { margenes: maximos, ..ACOMODO }).unwrap();
        assert!(Margenes { abajo: MARGEN_MAXIMO_PX + 1, ..MARGENES_TIENDA }.validar().is_err());
    }

    #[test]
    fn solo_la_ultima_etiqueta_sube_para_el_corte() {
        let leyendas = [("ABCDEF", "20000ABCDEF")];
        let piezas = vec![Some("ABCDEF"); 4];
        let normal = etiqueta_vertical_de(&piezas, &leyendas, ACOMODO).unwrap();
        let al_corte = etiqueta_vertical_de(&piezas, &leyendas, Acomodo { margenes: MARGENES_TIENDA.al_corte(SUBIR_AL_CORTE_TIENDA), ..ACOMODO }).unwrap();
        assert_ne!(normal.negro, al_corte.negro);
        let tres = etiquetas_de_una_impresion(&[piezas.clone(), piezas.clone(), piezas.clone()], &leyendas, MARGENES_TIENDA, SUBIR_AL_CORTE_TIENDA).unwrap();
        assert_eq!(tres.iter().map(|m| m.negro == normal.negro).collect::<Vec<_>>(), [true, true, false]);
        assert_eq!(tres[2].negro, al_corte.negro);
        let una = etiquetas_de_una_impresion(&[piezas.clone()], &leyendas, MARGENES_TIENDA, SUBIR_AL_CORTE_TIENDA).unwrap();
        assert_eq!(una[0].negro, al_corte.negro, "si es una sola, es la que se corta");
        assert_eq!(MARGENES_V2.al_corte(SUBIR_AL_CORTE_TIENDA), Margenes { arriba: 2 * PX_POR_MM, abajo: PX_POR_MM, ..MARGENES_V2 }, "la que se corta queda como hasta hoy");
        assert_eq!(Margenes { arriba: 0, ..MARGENES_V2 }.al_corte(PX_POR_MM).arriba, 0);
    }

    #[test]
    fn repartir_de_a_4_y_leyenda_como_la_v2() {
        let e = repartir_en_etiquetas(&[("ABC", 2), ("XYZ", 4)]);
        assert_eq!(e, vec![vec![Some("ABC"), Some("ABC"), Some("XYZ"), Some("XYZ")], vec![Some("XYZ"), Some("XYZ"), None, None]]);
        assert_eq!(repartir_en_etiquetas(&[("A", 1)]), vec![vec![Some("A"), None, None, None]]);
        assert_eq!(leyenda_con_precio("ABCDEF", 100.0), "10000ABCDEF");
        assert_eq!(leyenda_con_precio("X", 99.5), "9950X");
    }

    #[test]
    fn el_historial_agrupa_cada_impresion() {
        use crate::ventas::Momento;
        let mut b = crate::base::Base::en_memoria_v3().unwrap();
        let faja = b.agregar_producto("faja", None).unwrap();
        b.registrar_codigo("A1", faja, 200.0, None).unwrap();
        let m = |h: &str| Momento { fecha: "2026-12-10".into(), hora: h.into() };
        b.registrar_impresion("A1", 1, 2, &m("10:00:00"), None).unwrap();
        b.registrar_impresion("ZZ", 1, 1, &m("10:00:00"), None).unwrap();
        b.registrar_impresion("a1", 2, 4, &m("11:30:00"), None).unwrap();
        let h = b.historial_impresiones(10).unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].hora, "11:30:00", "la más nueva primero");
        assert_eq!((h[0].codigos[0].piezas, h[0].codigos[0].producto.as_deref(), h[0].codigos[0].precio), (4, Some("faja"), Some(200.0)));
        assert_eq!(h[1].codigos.iter().map(|c| c.codigo.as_str()).collect::<Vec<_>>(), ["A1", "ZZ"]);
        assert_eq!(h[1].codigos[1].producto, None, "ya no registrado");
        assert_eq!(b.historial_impresiones(1).unwrap().len(), 1);
    }
}

