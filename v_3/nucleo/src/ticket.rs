//! Tickets ESC/POS: el de venta, el del corte de caja y la apertura del cajón, BYTE POR BYTE como
//! la v2 (`v_2/hardware/ticket_printer.py`; se comprueba contra `pruebas_v2/tickets_v2.json`).
//!
//! Aquí solo se arman los bytes: escribirlos a la impresora es de la app. Los datos de la tienda
//! (encabezado con dirección y RFC, logo, QR) vienen de afuera (`Tienda`): el repositorio es público
//! y esos datos no van en el código.

use chrono::NaiveDateTime;

use crate::carrito::FilaCarrito;
use crate::corte::{PiezaCambio, dinero, texto_denominacion, total_del_cambio};

const ESC: u8 = 27;
const GS: u8 = 29;
/// Ancho del logo en bytes (384 puntos) y los renglones en blanco que se le agregan abajo.
const ANCHO_LOGO: usize = 48;
const MARGEN_LOGO: usize = 24;
const LINEA: &str = "--------------------------------";

/// Una imagen de 1 bit lista para `GS v 0`: renglones de `ancho_bytes` bytes, 1 = negro.
#[derive(Debug, Clone, PartialEq)]
pub struct Imagen {
    pub ancho_bytes: u16,
    pub alto: u16,
    pub datos: Vec<u8>,
}

/// Lo que el ticket dice de la tienda.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Tienda {
    /// Nombre (título del ticket de corte).
    pub nombre: String,
    /// Las líneas bajo el logo del ticket de venta (dirección, RFC…).
    pub encabezado: Vec<String>,
    /// El logo: 48 bytes de ancho; si su largo no es múltiplo de 48, se toman 180 renglones (v2).
    pub logo: Option<Vec<u8>>,
    /// El QR del sitio web, ya dibujado.
    pub qr: Option<Imagen>,
}

/// La mitad alta de la página de códigos 850 (bytes 0x80–0xFF), del códec de Python.
const CP850_ALTA: &str = "\u{00c7}\u{00fc}\u{00e9}\u{00e2}\u{00e4}\u{00e0}\u{00e5}\u{00e7}\u{00ea}\u{00eb}\u{00e8}\u{00ef}\u{00ee}\u{00ec}\u{00c4}\u{00c5}\u{00c9}\u{00e6}\u{00c6}\u{00f4}\u{00f6}\u{00f2}\u{00fb}\u{00f9}\u{00ff}\u{00d6}\u{00dc}\u{00f8}\u{00a3}\u{00d8}\u{00d7}\u{0192}\u{00e1}\u{00ed}\u{00f3}\u{00fa}\u{00f1}\u{00d1}\u{00aa}\u{00ba}\u{00bf}\u{00ae}\u{00ac}\u{00bd}\u{00bc}\u{00a1}\u{00ab}\u{00bb}\u{2591}\u{2592}\u{2593}\u{2502}\u{2524}\u{00c1}\u{00c2}\u{00c0}\u{00a9}\u{2563}\u{2551}\u{2557}\u{255d}\u{00a2}\u{00a5}\u{2510}\u{2514}\u{2534}\u{252c}\u{251c}\u{2500}\u{253c}\u{00e3}\u{00c3}\u{255a}\u{2554}\u{2569}\u{2566}\u{2560}\u{2550}\u{256c}\u{00a4}\u{00f0}\u{00d0}\u{00ca}\u{00cb}\u{00c8}\u{0131}\u{00cd}\u{00ce}\u{00cf}\u{2518}\u{250c}\u{2588}\u{2584}\u{00a6}\u{00cc}\u{2580}\u{00d3}\u{00df}\u{00d4}\u{00d2}\u{00f5}\u{00d5}\u{00b5}\u{00fe}\u{00de}\u{00da}\u{00db}\u{00d9}\u{00fd}\u{00dd}\u{00af}\u{00b4}\u{00ad}\u{00b1}\u{2017}\u{00be}\u{00b6}\u{00a7}\u{00f7}\u{00b8}\u{00b0}\u{00a8}\u{00b7}\u{00b9}\u{00b3}\u{00b2}\u{25a0}\u{00a0}";

/// Texto → CP850, como `str.encode("cp850", errors="replace")`: lo que no existe sale como `?`.
fn cp850(texto: &str) -> Vec<u8> {
    texto
        .chars()
        .map(|c| {
            if (c as u32) < 0x80 {
                c as u8
            } else {
                CP850_ALTA.chars().position(|x| x == c).map_or(b'?', |i| 0x80 + i as u8)
            }
        })
        .collect()
}

/// El buffer de un ticket, con los mismos pasos que `TicketPrinter` de la v2.
struct Buffer(Vec<u8>);

impl Buffer {
    /// `reset`: ESC @, sale del modo chino (FS .) y elige CP850 (ESC t 2).
    fn nuevo() -> Self {
        Self(vec![ESC, 64, 28, 46, ESC, 116, 2])
    }
    fn linea(&mut self, texto: &str) {
        self.0.extend(cp850(texto));
        self.0.push(b'\n');
    }
    fn alinear(&mut self, centro: bool) {
        self.0.extend([ESC, 97, u8::from(centro)]);
    }
    fn cajon(&mut self) {
        self.0.extend([ESC, 112, 0, 25, 250]);
    }
    /// `GS v 0` centrado.
    fn imagen(&mut self, ancho_bytes: usize, alto: usize, datos: &[u8]) {
        self.alinear(true);
        self.0.extend([GS, 118, 48, 0, (ancho_bytes & 0xFF) as u8, ((ancho_bytes >> 8) & 0xFF) as u8, (alto & 0xFF) as u8, ((alto >> 8) & 0xFF) as u8]);
        self.0.extend(datos);
        self.alinear(false);
    }
    fn logo(&mut self, logo: &[u8]) {
        if logo.is_empty() {
            return;
        }
        let alto = if logo.len() % ANCHO_LOGO == 0 { logo.len() / ANCHO_LOGO } else { 180 };
        let mut datos = logo[..(ANCHO_LOGO * alto).min(logo.len())].to_vec();
        datos.resize(ANCHO_LOGO * alto, 0);
        datos.extend(std::iter::repeat_n(0, ANCHO_LOGO * MARGEN_LOGO));
        self.imagen(ANCHO_LOGO, alto + MARGEN_LOGO, &datos);
    }
}

/// La fuente del encabezado (dirección, RFC…) dibujado como imagen: más chico y más fino que la
/// letra de la impresora (la única que tiene: 12×24). Elegida por la tienda el 2026-12-08 entre
/// muestras impresas (normal, no negrita, de 19 puntos).
const FUENTE_ENCABEZADO: &[u8] = include_bytes!("../fuentes/DejaVuSans.ttf");
const FUENTE_NEGRITA: &[u8] = include_bytes!("../fuentes/DejaVuSans-Bold.ttf");
/// Su tamaño en puntos de la impresora (la letra de la impresora mide 24 de alto).
pub const ENCABEZADO_PX: u32 = 19;

/// Renglones centrados como imagen de 384 puntos de ancho (para `GS v 0`), con FreeType en
/// monocromático (ver `etiqueta::Texto`). El renglón que no cabe se achica hasta caber.
pub fn texto_como_imagen(lineas: &[String], px: u32) -> Result<Imagen, String> {
    texto_como_imagen_con(FUENTE_ENCABEZADO, lineas, px)
}

/// Como [`texto_como_imagen`], con otra fuente (para probar).
pub fn texto_como_imagen_con(fuente: &[u8], lineas: &[String], px: u32) -> Result<Imagen, String> {
    use crate::etiqueta::{Mapa, Texto};
    let biblioteca = freetype::Library::init().map_err(|e| e.to_string())?;
    let cara = biblioteca.new_memory_face(std::rc::Rc::new(fuente.to_vec()), 0).map_err(|e| e.to_string())?;
    let ancho = ANCHO_LOGO * 8;
    let alto_renglon = (px as f64 * 1.3).round() as usize;
    let mut mapa = Mapa::blanco(ancho, alto_renglon * lineas.len() + 2);
    for (i, l) in lineas.iter().enumerate() {
        let mut tamano = px;
        let mut t = Texto::nuevo(&cara, l, tamano)?;
        while tamano > 8 && t.largo > ancho as f64 {
            tamano -= 1;
            t = Texto::nuevo(&cara, l, tamano)?;
        }
        t.dibujar(&mut mapa, ((ancho as f64 - t.largo) / 2.0).floor() as i64, (i * alto_renglon) as i64);
    }
    Ok(a_imagen(&mapa))
}

/// Un mapa de 384 de ancho → imagen para `GS v 0`.
fn a_imagen(mapa: &crate::etiqueta::Mapa) -> Imagen {
    let bytes = mapa.ancho.div_ceil(8);
    let mut datos = vec![0u8; bytes * mapa.alto];
    for y in 0..mapa.alto {
        for x in 0..mapa.ancho {
            if mapa.en(x, y) {
                datos[y * bytes + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    Imagen { ancho_bytes: bytes as u16, alto: mapa.alto as u16, datos }
}

/// El QR guardado (cuadritos de varios puntos) redibujado con cuadritos de `modulo` puntos: se
/// mide el cuadrito por el buscador de arriba a la izquierda (7 cuadritos de ancho) y se lee el
/// centro de cada uno. `None` si no parece un QR.
fn qr_reducido(qr: &Imagen, modulo: usize) -> Option<crate::etiqueta::Mapa> {
    let ancho = qr.ancho_bytes as usize * 8;
    let negro = |x: usize, y: usize| qr.datos.get(y * qr.ancho_bytes as usize + x / 8).is_some_and(|b| b & (0x80 >> (x % 8)) != 0);
    let (x0, y0) = (0..qr.alto as usize).find_map(|y| (0..ancho).find(|&x| negro(x, y)).map(|x| (x, y)))?;
    let corrida = (x0..ancho).take_while(|&x| negro(x, y0)).count();
    if corrida < 7 || corrida % 7 != 0 {
        return None;
    }
    let m = corrida / 7;
    let x1 = (0..ancho).rev().find(|&x| (0..qr.alto as usize).any(|y| negro(x, y)))?;
    let n = (x1 + 1 - x0) / m;
    let mut mapa = crate::etiqueta::Mapa::blanco(n * modulo, n * modulo);
    for j in 0..n {
        for i in 0..n {
            if negro(x0 + i * m + m / 2, y0 + j * m + m / 2) {
                mapa.rectangulo((i * modulo) as i64, (j * modulo) as i64, ((i + 1) * modulo - 1) as i64, ((j + 1) * modulo - 1) as i64);
            }
        }
    }
    Some(mapa)
}

/// La tarjeta del QR al pie del ticket de venta (elegida por la tienda el 2026-12-08: cuadritos de
/// 4 puntos, ~15 mm de alto; se comprobó que el celular la lee).
const TEXTO_TARJETA: &[(&str, bool, u32)] = &[("¡Visítanos en", false, 19), ("nuestra página", false, 19), ("de Facebook!", true, 22)];
const MODULO_TARJETA: usize = 4;

/// Una tarjeta de 384 de ancho con marco redondeado: el QR (cuadritos de `modulo` puntos) a la
/// izquierda y, a la derecha, los renglones `(texto, negrita, tamaño)` centrados.
pub fn tarjeta_qr(qr: &Imagen, renglones: &[(&str, bool, u32)], modulo: usize) -> Result<Imagen, String> {
    use crate::etiqueta::{Mapa, Texto};
    const BORDE: usize = 2;
    const MARGEN: usize = 10;
    const RADIO: f64 = 12.0;
    let q = qr_reducido(qr, modulo).ok_or("El QR guardado no se pudo leer.")?;
    let ancho = ANCHO_LOGO * 8;
    let biblioteca = freetype::Library::init().map_err(|e| e.to_string())?;
    let normal = biblioteca.new_memory_face(std::rc::Rc::new(FUENTE_ENCABEZADO.to_vec()), 0).map_err(|e| e.to_string())?;
    let negrita = biblioteca.new_memory_face(std::rc::Rc::new(FUENTE_NEGRITA.to_vec()), 0).map_err(|e| e.to_string())?;
    let x_texto = BORDE + MARGEN + q.ancho + MARGEN;
    let ancho_texto = ancho - x_texto - MARGEN - BORDE;
    let mut textos = Vec::new();
    for &(t, gruesa, px) in renglones {
        let cara = if gruesa { &negrita } else { &normal };
        let mut tamano = px;
        let mut texto = Texto::nuevo(cara, t, tamano)?;
        while tamano > 8 && texto.largo > ancho_texto as f64 {
            tamano -= 1;
            texto = Texto::nuevo(cara, t, tamano)?;
        }
        textos.push((texto, (tamano as f64 * 1.25).round() as usize));
    }
    let alto_texto: usize = textos.iter().map(|(_, h)| h).sum();
    let alto = 2 * (BORDE + MARGEN) + q.alto.max(alto_texto);
    let mut mapa = Mapa::blanco(ancho, alto);
    // El marco: lo que queda entre dos rectángulos redondeados.
    let dentro = |x: f64, y: f64, x0: f64, y0: f64, x1: f64, y1: f64, r: f64| {
        let cx = x.clamp(x0 + r, x1 - r);
        let cy = y.clamp(y0 + r, y1 - r);
        x >= x0 && x <= x1 && y >= y0 && y <= y1 && (x - cx).powi(2) + (y - cy).powi(2) <= r * r
    };
    let (w, h, b) = (ancho as f64 - 1.0, alto as f64 - 1.0, BORDE as f64);
    for y in 0..alto {
        for x in 0..ancho {
            let (fx, fy) = (x as f64, y as f64);
            if dentro(fx, fy, 0.0, 0.0, w, h, RADIO) && !dentro(fx, fy, b, b, w - b, h - b, RADIO - b) {
                mapa.pintar(x as i64, y as i64);
            }
        }
    }
    let y_qr = (alto - q.alto) / 2;
    for y in 0..q.alto {
        for x in 0..q.ancho {
            if q.en(x, y) {
                mapa.pintar((BORDE + MARGEN + x) as i64, (y_qr + y) as i64);
            }
        }
    }
    let mut y = (alto - alto_texto) / 2;
    for (texto, h) in &textos {
        texto.dibujar(&mut mapa, x_texto as i64 + ((ancho_texto as f64 - texto.largo) / 2.0).floor() as i64, y as i64);
        y += h;
    }
    Ok(a_imagen(&mapa))
}

/// Alto del código de barras del ticket con su texto debajo, en puntos (~11 mm).
const ALTO_CODIGO: usize = 88;

/// Ancho del ticket en letras (58 mm, letra A de 12 puntos).
const ANCHO: usize = 32;

/// Dígitos de 5×7 para los centavos (cada renglón, los 5 bits bajos; el alto a la izquierda).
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

/// Los centavos en superíndice subrayados, como imagen dentro del renglón (`ESC * 33`: 24×24
/// puntos, el ancho de dos letras, columnas de 3 bytes con el bit alto arriba). Cada dígito de 5×7
/// se dibuja de 7×9 (sus puntos separados ×1.25 y ×1.17, pintados de 2×2 para un trazo parejo),
/// los dos juntos y centrados, con una raya debajo. Elegido por la tienda el 2026-12-08 entre
/// varias muestras impresas (`examples/muestra_alineado.rs`).
fn centavos(cent: &str) -> Vec<u8> {
    const SEPARACION: usize = 2;
    let (ex, ey) = (1.25f32, 1.17f32);
    let ancho = (4.0 * ex).round() as usize + 2;
    let alto = (6.0 * ey).round() as usize + 2;
    let inicio = (24 - (2 * ancho + SEPARACION)) / 2;
    let fin = inicio + 2 * ancho + SEPARACION;
    let mut puntos = [[false; 24]; 24];
    for (k, d) in cent.chars().take(2).enumerate() {
        let g = DIGITOS[d.to_digit(10).unwrap_or(0) as usize];
        let x0 = inicio + k * (ancho + SEPARACION);
        for (fila, bits) in g.iter().enumerate() {
            for col in 0..5 {
                if bits & (0x10 >> col) != 0 {
                    let (x, y) = (x0 + (col as f32 * ex).round() as usize, 1 + (fila as f32 * ey).round() as usize);
                    for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                        puntos[y + dy][x + dx] = true;
                    }
                }
            }
        }
    }
    let y = 1 + alto + 2;
    for x in inicio.saturating_sub(1)..(fin + 1).min(24) {
        puntos[y][x] = true;
        puntos[y + 1][x] = true;
    }
    let mut b = vec![ESC, b'*', 33, 24, 0];
    for x in 0..24 {
        for byte in 0..3 {
            b.push((0..8).filter(|bit| puntos[byte * 8 + bit][x]).fold(0u8, |v, bit| v | (0x80 >> bit)));
        }
    }
    b
}

/// La leyenda a la izquierda de TOTAL, RECIBIDO y CAMBIO (un renglón junto a cada uno), con la
/// letra del encabezado (pedido de la tienda, 2026-12-08).
const LEYENDA_TOTALES: [&str; 3] = ["No se aceptan", "cambios ni", "devoluciones"];
/// Cuántas letras de ancho ocupa la leyenda (el resto del renglón: rótulo de 10 e importe de 9).
const LETRAS_LEYENDA: usize = 13;

/// Un renglón de texto como imagen dentro del renglón (`ESC * 33`, 24 puntos de alto y
/// `letras` × 12 de ancho), alineado a la izquierda. `None` si no se pudo dibujar.
fn texto_en_renglon(texto: &str, px: u32, letras: usize) -> Option<Vec<u8>> {
    use crate::etiqueta::{Mapa, Texto};
    let ancho = letras * 12;
    let biblioteca = freetype::Library::init().ok()?;
    let cara = biblioteca.new_memory_face(std::rc::Rc::new(FUENTE_ENCABEZADO.to_vec()), 0).ok()?;
    let mut tamano = px;
    let mut t = Texto::nuevo(&cara, texto, tamano).ok()?;
    while tamano > 8 && t.largo > ancho as f64 {
        tamano -= 1;
        t = Texto::nuevo(&cara, texto, tamano).ok()?;
    }
    let mut mapa = Mapa::blanco(ancho, 24);
    t.dibujar(&mut mapa, 0, 0);
    let mut b = vec![ESC, b'*', 33, (ancho & 0xFF) as u8, (ancho >> 8) as u8];
    for x in 0..ancho {
        for byte in 0..3 {
            b.push((0..8).filter(|bit| mapa.en(x, byte * 8 + bit)).fold(0u8, |v, bit| v | (0x80 >> bit)));
        }
    }
    Some(b)
}

/// " $1250" + centavos: `ancho + 1` letras (como "$" y el importe con `ancho` letras, punto
/// incluido), alineado a la derecha, para que los $ y las cifras queden en columna.
fn importe(v: f64, ancho: usize) -> Vec<u8> {
    let s = format!("{v:>ancho$.2}");
    let (entero, cent) = s.split_at(s.len() - 3);
    let mut b = cp850(&format!(" ${entero}"));
    b.extend(centavos(&cent[1..]));
    b
}

/// El ticket de una venta. `abrir_cajon`: la v2 siempre lo abre al imprimir; con tarjeta, no.
/// `atendio`: quién estaba en la caja (el nombre de su cuenta), bajo la fecha.
/// `codigo`: el del ticket (`cambios.rs`), como código de barras bajo los totales, para los cambios.
#[allow(clippy::too_many_arguments)]
pub fn ticket_venta(tienda: &Tienda, items: &[FilaCarrito], total: f64, recibido: f64, cambio: f64, cuando: NaiveDateTime, atendio: Option<&str>, abrir_cajon: bool, codigo: Option<&str>) -> Vec<u8> {
    let mut b = Buffer::nuevo();
    if abrir_cajon {
        b.cajon();
    }
    if let Some(logo) = &tienda.logo {
        b.logo(logo);
    }
    match texto_como_imagen(&tienda.encabezado, ENCABEZADO_PX) {
        Ok(img) if !tienda.encabezado.is_empty() => b.imagen(img.ancho_bytes as usize, img.alto as usize, &img.datos),
        _ => {
            for l in &tienda.encabezado {
                b.linea(l);
            }
        }
    }
    b.linea("");
    b.linea(&cuando.format("%d/%m/%Y  %H:%M:%S").to_string());
    if let Some(nombre) = atendio.map(str::trim).filter(|n| !n.is_empty()) {
        let renglon = format!("Le atendió: {nombre}");
        if renglon.chars().count() <= ANCHO {
            b.linea(&renglon);
        } else {
            b.linea("Le atendió:");
            b.linea(&nombre.chars().take(ANCHO).collect::<String>());
        }
    }
    b.linea(LINEA);
    // "  2 × $120⁰⁰        = $240⁰⁰": cantidad (3), precio (7) y subtotal (8) a la derecha de su
    // columna; el = y el subtotal pegados a la orilla derecha; los $ de los totales, bajo los de
    // los subtotales.
    let (izquierda, derecha) = (3 + 3 + 8, 3 + 8);
    for i in items {
        // En mayúsculas solo en el ticket (los nombres se capturan a mano).
        b.linea(&i.producto.to_uppercase());
        b.0.extend(cp850(&format!("{:>3} × ", i.cantidad)));
        b.0.extend(importe(i.precio, 7));
        b.0.extend(cp850(&format!("{}=", " ".repeat(ANCHO - izquierda - derecha + 1))));
        b.0.extend(importe(i.subtotal, 8));
        b.0.push(b'\n');
    }
    // Sin rayas entre los productos y los totales ni antes de la tarjeta (pedido de la tienda).
    b.linea("");
    for ((rotulo, v), leyenda) in [("TOTAL:", total), ("RECIBIDO:", recibido), ("CAMBIO:", cambio)].into_iter().zip(LEYENDA_TOTALES) {
        match texto_en_renglon(leyenda, ENCABEZADO_PX, LETRAS_LEYENDA) {
            Some(img) => b.0.extend(img),
            None => b.0.extend(cp850(&format!("{leyenda:<LETRAS_LEYENDA$}"))),
        }
        b.0.extend(cp850(&format!("{rotulo:>w$}", w = ANCHO - 9 - LETRAS_LEYENDA)));
        b.0.extend(importe(v, 8));
        b.0.push(b'\n');
    }
    b.0.push(10);
    if let Some(m) = codigo.and_then(|c| crate::etiqueta::dibujar_codigo(c, ANCHO_LOGO * 8, ALTO_CODIGO, None).ok()) {
        let img = a_imagen(&m);
        b.imagen(img.ancho_bytes as usize, img.alto as usize, &img.datos);
        b.0.push(10);
    }
    if let Some(qr) = &tienda.qr {
        // La tarjeta (QR chico + texto); si el QR guardado no se pudo leer, el QR tal cual.
        match tarjeta_qr(qr, TEXTO_TARJETA, MODULO_TARJETA) {
            Ok(t) => b.imagen(t.ancho_bytes as usize, t.alto as usize, &t.datos),
            Err(_) => b.imagen(qr.ancho_bytes as usize, qr.alto as usize, &qr.datos),
        }
    }
    b.0.push(10);
    for _ in 0..3 {
        b.linea("");
    }
    b.0
}

/// El ticket del corte de caja: el cambio que queda en la caja.
pub fn ticket_corte(tienda: &Tienda, cambio: &[PiezaCambio], usuario: Option<&str>, cuando: NaiveDateTime) -> Vec<u8> {
    let mut b = Buffer::nuevo();
    b.alinear(true);
    b.linea(&tienda.nombre);
    b.linea("CORTE DE CAJA");
    b.alinear(false);
    b.linea(LINEA);
    b.linea(&cuando.format("Fecha: %d/%m/%Y").to_string());
    b.linea(&cuando.format("Hora:  %H:%M:%S").to_string());
    if let Some(u) = usuario {
        b.linea(&format!("Hizo el corte: {u}"));
    }
    b.linea(LINEA);
    b.linea("CAMBIO QUE QUEDA EN LA CAJA");
    for p in cambio.iter().filter(|p| p.cantidad != 0) {
        let subtotal = p.denominacion * p.cantidad as f64;
        b.linea(&format!("{} x {} {} = {}", p.cantidad, p.tipo, texto_denominacion(p.denominacion), dinero(subtotal)));
    }
    b.linea(LINEA);
    b.linea(&format!("TOTAL CAMBIO: {}", dinero(total_del_cambio(cambio))));
    b.linea(LINEA);
    for _ in 0..3 {
        b.linea("");
    }
    b.0
}

/// Solo abrir el cajón (ABRIR CAJA, el corte, sin ticket).
pub fn abrir_cajon() -> Vec<u8> {
    let mut b = Buffer::nuevo();
    b.cajon();
    b.0
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use chrono::NaiveDate;
    use serde_json::Value;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    /// Los bytes de la v2 contra los de la v3: el corte y el cajón (con encabezado, logo y QR de prueba).
    #[test]
    fn tickets_identicos_a_la_v2() {
        let casos: Value = serde_json::from_str(include_str!("../pruebas_v2/tickets_v2.json")).unwrap();
        let qr = &casos["qr"];
        let tienda = Tienda {
            nombre: "Yaeli's Boutique".into(),
            encabezado: casos["encabezado"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect(),
            logo: Some(hex(casos["logo_hex"].as_str().unwrap())),
            qr: Some(Imagen { ancho_bytes: qr["ancho_bytes"].as_u64().unwrap() as u16, alto: qr["alto"].as_u64().unwrap() as u16, datos: hex(qr["hex"].as_str().unwrap()) }),
        };
        let cuando = NaiveDate::from_ymd_opt(2026, 11, 26).unwrap().and_hms_opt(17, 44, 3).unwrap();
        // El de venta ya no es como el de la v2 (alineado, con × y centavos en superíndice desde
        // 2026-12-08): ver `el_ticket_de_venta_queda_alineado`.
        let _ = &tienda;
        for c in casos["cortes"].as_array().unwrap() {
            let cambio: Vec<PiezaCambio> = c["cambio"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| PiezaCambio { tipo: p[0].as_str().unwrap().into(), denominacion: p[1].as_f64().unwrap(), cantidad: p[2].as_i64().unwrap() })
                .collect();
            let v3 = ticket_corte(&tienda, &cambio, c["usuario"].as_str(), cuando);
            assert_eq!(v3, hex(c["hex"].as_str().unwrap()), "corte {:?}", c["cambio"]);
        }
        assert_eq!(abrir_cajon(), hex(casos["cajon_hex"].as_str().unwrap()));
    }

    #[test]
    fn con_tarjeta_el_ticket_no_abre_el_cajon_y_sin_logo_ni_qr_tambien_sale() {
        let cuando = NaiveDate::from_ymd_opt(2026, 11, 26).unwrap().and_hms_opt(9, 0, 0).unwrap();
        let item = [FilaCarrito { producto: "faja".into(), precio: 200.0, cantidad: 1, subtotal: 200.0 }];
        let t = ticket_venta(&Tienda::default(), &item, 200.0, 200.0, 0.0, cuando, None, false, None);
        assert!(!t.windows(2).any(|w| w == [ESC, 112]), "sin ESC p");
        assert!(t.windows(4).any(|w| w == b"FAJA"));
        assert_eq!(cp850("ñ€"), [0xA4, b'?']);
    }

    /// Cada renglón de importes mide 32 letras (la imagen de los centavos cuenta como 2) y los $
    /// caen en la misma columna.
    #[test]
    fn el_ticket_de_venta_queda_alineado() {
        let cuando = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap().and_hms_opt(9, 0, 0).unwrap();
        let fila = |p: &str, precio: f64, cantidad: i64| FilaCarrito { producto: p.into(), precio, cantidad, subtotal: precio * cantidad as f64 };
        let items = [fila("faja", 350.5, 1), fila("calcetas", 35.0, 12)];
        let t = ticket_venta(&Tienda::default(), &items, 770.5, 1000.0, 229.5, cuando, Some("María López Pérez"), false, None);
        assert!(t.windows(11).any(|w| w == cp850("Le atendió:").as_slice()));
        // Se cambia cada imagen dentro del renglón (ESC * 33 nL nH + 3 bytes por columna) por un
        // "#" cada 12 columnas (una letra) y se miden los renglones.
        let mut texto = Vec::new();
        let mut k = 0;
        while k < t.len() {
            if t[k..].starts_with(&[ESC, b'*', 33]) {
                let columnas = t[k + 3] as usize + 256 * t[k + 4] as usize;
                texto.extend(std::iter::repeat_n(b'#', columnas / 12));
                k += 5 + 3 * columnas;
            } else {
                texto.push(t[k]);
                k += 1;
            }
        }
        let renglones: Vec<&[u8]> = texto.split(|b| *b == b'\n').filter(|l| l.contains(&b'$')).collect();
        assert_eq!(renglones.len(), 5, "2 productos y 3 totales");
        for l in &renglones {
            assert_eq!(l.len(), 32, "{:?}", String::from_utf8_lossy(l));
            assert_eq!(l.iter().rposition(|b| *b == b'$'), Some(24), "{:?}", String::from_utf8_lossy(l));
        }
        assert!(renglones[0].starts_with(&[b' ', b' ', b'1', b' ', 0x9E, b' ', b' ', b'$', b' ', b'3', b'5', b'0', b'#', b'#']));
        assert!(renglones[1].starts_with(b" 12 \x9e  $  35##"));
        assert!(renglones[2].ends_with(b"TOTAL: $  770##") && renglones[2].starts_with(b"#############    "), "{:?}", String::from_utf8_lossy(renglones[2]));
    }

    /// El código sale como imagen de 384 puntos, y la prenda que regresa resta en el ticket.
    #[test]
    fn el_ticket_lleva_su_codigo_de_barras() {
        let cuando = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap().and_hms_opt(9, 0, 0).unwrap();
        let regresa = [FilaCarrito { producto: "Regresa: blusa".into(), precio: 150.0, cantidad: -1, subtotal: -150.0 }];
        let ticket = |c| ticket_venta(&Tienda::default(), &regresa, 0.0, 0.0, 0.0, cuando, None, false, c);
        let imagen = [GS, 118, 48, 0, 48, 0, ALTO_CODIGO as u8, 0];
        assert!(ticket(Some("TK12345678")).windows(8).any(|w| w == imagen));
        assert!(!ticket(None).windows(8).any(|w| w == imagen));
        assert!(ticket(None).windows(5).any(|w| w == [b' ', b'-', b'1', b' ', 0x9E]));
        // Barras de 3 puntos: las más gruesas que caben en el papel.
        assert_eq!(ANCHO_LOGO * 8 / crate::etiqueta::code128("TK12345678").unwrap().len(), 3);
    }
}
