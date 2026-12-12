//! Catálogo de productos y códigos de barras (`v_2/services/catalogo_service.py`,
//! `v_2/services/codigos_barras_service.py` y `filtrar_productos` de `v_2/dialogs/varios_codigos.py`).
//!
//! - Los productos se guardan en minúsculas y sin espacios en los extremos; el nombre es único sin
//!   distinguir mayúsculas (la columna es `COLLATE NOCASE`).
//! - Se muestran con `formatear_nombre` ("mayon de faja" → "Mayon de Faja").
//! - La búsqueda de la caja es la del selector de la v2: el nombre **contiene** lo escrito o
//!   **empieza con esas iniciales** ("bb" → "blusa básica"), sin mayúsculas ni acentos. Las
//!   iniciales se saltan "de", "la", "y"… ("Blusa Básica de Licra" son "bbl").

use chrono::Local;
use rusqlite::{ErrorCode, OptionalExtension, params};
use serde::Serialize;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::base::{Base, ErrorBase};

/// Palabras que no cuentan para las iniciales ni se capitalizan.
pub const PREPOSICIONES: &[&str] = &["de", "del", "la", "el", "los", "las", "un", "una", "unos", "unas", "y", "o"];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Producto {
    pub id: i64,
    pub nombre: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CodigoBarras {
    pub id: i64,
    pub codigo: String,
    pub producto_id: i64,
    pub producto: String,
    pub precio: f64,
    /// Cuándo se registró (texto de la base, como lo guarda la v2).
    pub creado_en: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ErrorCatalogo {
    #[error("El producto no puede estar vacío.")]
    ProductoVacio,
    #[error("Ya hay un producto con ese nombre en el catálogo.")]
    ProductoDuplicado,
    #[error("El código de barras no puede estar vacío.")]
    CodigoVacio,
    #[error("Ese código de barras ya está registrado.")]
    CodigoDuplicado,
    #[error(transparent)]
    Base(#[from] ErrorBase),
}

impl From<rusqlite::Error> for ErrorCatalogo {
    fn from(e: rusqlite::Error) -> Self {
        Self::Base(ErrorBase::from(e))
    }
}

fn es_unico_violado(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _) if f.code == ErrorCode::ConstraintViolation)
}

/// Minúsculas y sin acentos (NFD sin marcas combinantes), como `_sin_acentos` de la v2.
pub fn sin_acentos(texto: &str) -> String {
    texto.to_lowercase().nfd().filter(|c| !is_combining_mark(*c)).collect()
}

/// Las iniciales de un nombre, sin las preposiciones: "Blusa Básica de Licra" → "bbl".
pub fn iniciales(nombre: &str) -> String {
    sin_acentos(nombre)
        .split_whitespace()
        .filter(|p| !PREPOSICIONES.contains(p))
        .filter_map(|p| p.chars().next())
        .collect()
}

/// Un código nuevo para un producto, como los que ya usa la tienda: el principio de su primera
/// palabra y el número que sigue, sin pasar de `largo` ("falda de lentejuelas" → "falda3"; del 10 en
/// adelante se recorta la palabra: "fald10"). Sigue al número más alto usado, sin rellenar huecos.
/// `usados`: en minúsculas. `None` si el nombre no tiene con qué armarlo.
pub fn codigo_nuevo(nombre: &str, usados: &std::collections::HashSet<String>, largo: usize) -> Option<String> {
    let nombre = sin_acentos(nombre);
    let palabra: String = nombre
        .split_whitespace()
        .filter(|p| !PREPOSICIONES.contains(p))
        .map(|p| p.chars().filter(char::is_ascii_alphanumeric).collect::<String>())
        .find(|p| !p.is_empty())?;
    for cifras in 1..largo {
        let raiz = &palabra[..palabra.len().min(largo - cifras)];
        let primero = if cifras == 1 { 1 } else { 10u64.pow(cifras as u32 - 1) };
        let ultimo = 10u64.pow(cifras as u32) - 1;
        let mayor = usados
            .iter()
            .filter_map(|u| u.strip_prefix(raiz))
            .filter(|n| n.len() == cifras && n.bytes().all(|b| b.is_ascii_digit()))
            .filter_map(|n| n.parse::<u64>().ok())
            .max();
        let n = mayor.map_or(primero, |m| (m + 1).max(primero));
        if n <= ultimo {
            return Some(format!("{raiz}{n}"));
        }
    }
    None
}

/// "mayon de faja" → "Mayon de Faja": capitaliza cada palabra menos las preposiciones.
pub fn formatear_nombre(texto: &str) -> String {
    texto
        .split_whitespace()
        .map(|palabra| {
            let minusculas = palabra.to_lowercase();
            if PREPOSICIONES.contains(&minusculas.as_str()) {
                minusculas
            } else {
                let mut letras = palabra.chars();
                match letras.next() {
                    Some(primera) => primera.to_uppercase().chain(letras.flat_map(char::to_lowercase)).collect(),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// ¿El producto coincide con lo escrito? Contiene el texto o empieza con esas iniciales.
/// Texto vacío: todos.
pub fn coincide(nombre: &str, texto: &str) -> bool {
    let buscado = sin_acentos(texto.trim());
    if buscado.is_empty() {
        return true;
    }
    let sin_espacios: String = buscado.chars().filter(|c| *c != ' ').collect();
    sin_acentos(nombre).contains(&buscado) || iniciales(nombre).starts_with(&sin_espacios)
}

/// Lo escrito como palabra(s) completa(s) con que empiezan otros productos: "blusa" si no hay una
/// "blusa" sola pero sí "blusa manga larga", para ofrecerla primero (y completarla con Tab). Con
/// los acentos del catálogo ("pantalon" → "pantalón"). `None` si ya existe tal cual o si es una
/// palabra incompleta ("blu").
pub fn palabra_completa(productos: &[Producto], texto: &str) -> Option<String> {
    let buscado = sin_acentos(texto).split_whitespace().collect::<Vec<_>>().join(" ");
    if buscado.is_empty() {
        return None;
    }
    let palabras = buscado.split(' ').count();
    let normal = |n: &str| sin_acentos(n).split_whitespace().collect::<Vec<_>>().join(" ");
    if productos.iter().any(|p| normal(&p.nombre) == buscado) {
        return None;
    }
    let p = productos.iter().find(|p| normal(&p.nombre).starts_with(&format!("{buscado} ")))?;
    Some(p.nombre.split_whitespace().take(palabras).collect::<Vec<_>>().join(" "))
}

/// Qué tan bien coincide (menor es mejor), para ordenar lo que `coincide`: el nombre exacto, las
/// iniciales exactas ("pm" → "pantalón de mezclilla" antes que "pantalón de mezclilla cargo"),
/// el nombre que empieza así, las iniciales que empiezan así (las más cortas antes), una palabra
/// que empieza así y, al final, lo que solo lo contiene.
fn rango(nombre: &str, texto: &str) -> (u8, usize) {
    let buscado = sin_acentos(texto.trim());
    let sin_espacios: String = buscado.chars().filter(|c| *c != ' ').collect();
    let nombre = sin_acentos(nombre);
    let ini = iniciales(&nombre);
    let nivel = if buscado.is_empty() {
        0
    } else if nombre == buscado {
        0
    } else if ini == sin_espacios {
        1
    } else if nombre.starts_with(&buscado) {
        2
    } else if ini.starts_with(&sin_espacios) {
        3
    } else if nombre.match_indices(&buscado).any(|(i, _)| i == 0 || nombre[..i].ends_with(' ')) {
        4
    } else {
        5
    };
    (nivel, nombre.split_whitespace().count())
}

fn ahora_local() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

const SELECT_CODIGOS: &str = "SELECT b.id, b.codigo_barras, c.id, c.producto, b.precio_venta, b.creado_en
     FROM codigos_barras_registrados b JOIN catalogo_autocompletado c ON c.id = b.producto_id";

impl Base {
    /// Todo el catálogo, en orden alfabético sin distinguir mayúsculas.
    pub fn productos(&self) -> Result<Vec<Producto>, ErrorBase> {
        let mut consulta = self.con.prepare_cached("SELECT id, producto FROM catalogo_autocompletado ORDER BY producto COLLATE NOCASE ASC")?;
        let filas = consulta.query_map([], |f| Ok(Producto { id: f.get(0)?, nombre: f.get(1)? }))?;
        Ok(filas.collect::<Result<_, _>>()?)
    }

    /// Los productos que coinciden con lo escrito (ver `coincide`), los que mejor coinciden
    /// primero (ver `rango`; a igual rango, los de menos palabras y luego en orden alfabético),
    /// hasta `limite`.
    pub fn buscar_productos(&self, texto: &str, limite: usize) -> Result<Vec<Producto>, ErrorBase> {
        let mut lista: Vec<_> = self.productos()?.into_iter().filter(|p| coincide(&p.nombre, texto)).map(|p| (rango(&p.nombre, texto), p)).collect();
        // Estable: lo de igual rango queda en el orden alfabético de `productos`.
        lista.sort_by_key(|(r, _)| *r);
        Ok(lista.into_iter().take(limite).map(|(_, p)| p).collect())
    }

    /// Agrega un producto (en minúsculas, sin espacios en los extremos). Devuelve su id.
    pub fn agregar_producto(&mut self, nombre: &str, sesion_id: Option<i64>) -> Result<i64, ErrorCatalogo> {
        let nombre = nombre.trim().to_lowercase();
        if nombre.is_empty() {
            return Err(ErrorCatalogo::ProductoVacio);
        }
        match self.con.execute(
            "INSERT INTO catalogo_autocompletado (producto, creado_en, sesion_id) VALUES (?1, ?2, ?3)",
            params![nombre, ahora_local(), sesion_id],
        ) {
            Ok(_) => Ok(self.con.last_insert_rowid()),
            Err(e) if es_unico_violado(&e) => Err(ErrorCatalogo::ProductoDuplicado),
            Err(e) => Err(e.into()),
        }
    }

    /// Cambia el nombre de un producto. `false` si no existe.
    pub fn editar_producto(&mut self, id: i64, nombre: &str, sesion_id: Option<i64>) -> Result<bool, ErrorCatalogo> {
        let nombre = nombre.trim().to_lowercase();
        if nombre.is_empty() {
            return Err(ErrorCatalogo::ProductoVacio);
        }
        match self.con.execute(
            "UPDATE catalogo_autocompletado SET producto = ?1, actualizado_en = ?2, actualizado_sesion_id = ?3 WHERE id = ?4",
            params![nombre, ahora_local(), sesion_id, id],
        ) {
            Ok(cambios) => Ok(cambios > 0),
            Err(e) if es_unico_violado(&e) => Err(ErrorCatalogo::ProductoDuplicado),
            Err(e) => Err(e.into()),
        }
    }

    /// El producto y precio de un código registrado (sin distinguir mayúsculas), o `None`.
    pub fn buscar_codigo(&self, codigo: &str) -> Result<Option<CodigoBarras>, ErrorBase> {
        let codigo = codigo.trim();
        if codigo.is_empty() {
            return Ok(None);
        }
        let mut consulta = self.con.prepare_cached(&format!("{SELECT_CODIGOS} WHERE b.codigo_barras = ?1"))?;
        Ok(consulta.query_row(params![codigo], fila_codigo).optional()?)
    }

    /// Un código nuevo para `nombre` (ver `codigo_nuevo`) que no esté registrado, ni se haya impreso
    /// alguna vez (aunque ya se haya borrado: puede quedar una etiqueta pegada), ni en `ocupados`.
    pub fn sugerir_codigo(&self, nombre: &str, ocupados: &[String], largo: usize) -> Result<Option<String>, ErrorBase> {
        let mut consulta = self.con.prepare_cached("SELECT codigo_barras FROM codigos_barras_registrados UNION SELECT codigo_barras FROM impresiones_codigos_barras")?;
        let mut usados = consulta.query_map([], |f| f.get::<_, String>(0))?.map(|c| c.map(|c| c.trim().to_lowercase())).collect::<Result<std::collections::HashSet<_>, _>>()?;
        usados.extend(ocupados.iter().map(|c| c.trim().to_lowercase()));
        Ok(codigo_nuevo(nombre, &usados, largo))
    }

    /// Todos los códigos, por producto y código; `filtro` se busca (sin mayúsculas ni acentos) en
    /// el código y en el nombre del producto.
    pub fn codigos(&self, filtro: &str) -> Result<Vec<CodigoBarras>, ErrorBase> {
        let mut consulta = self.con.prepare_cached(&format!(
            "{SELECT_CODIGOS} ORDER BY c.producto COLLATE NOCASE ASC, b.codigo_barras COLLATE NOCASE ASC"
        ))?;
        let todos: Vec<CodigoBarras> = consulta.query_map([], fila_codigo)?.collect::<Result<_, _>>()?;
        let buscado = sin_acentos(filtro.trim());
        Ok(todos
            .into_iter()
            .filter(|c| buscado.is_empty() || sin_acentos(&c.codigo).contains(&buscado) || sin_acentos(&c.producto).contains(&buscado))
            .collect())
    }

    /// Registra un código con su producto y precio. Devuelve su id.
    pub fn registrar_codigo(&mut self, codigo: &str, producto_id: i64, precio: f64, sesion_id: Option<i64>) -> Result<i64, ErrorCatalogo> {
        let codigo = codigo.trim();
        if codigo.is_empty() {
            return Err(ErrorCatalogo::CodigoVacio);
        }
        match self.con.execute(
            "INSERT INTO codigos_barras_registrados (codigo_barras, producto_id, precio_venta, creado_en, sesion_id) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![codigo, producto_id, precio, ahora_local(), sesion_id],
        ) {
            Ok(_) => Ok(self.con.last_insert_rowid()),
            Err(e) if es_unico_violado(&e) => Err(ErrorCatalogo::CodigoDuplicado),
            Err(e) => Err(e.into()),
        }
    }

    /// Cambia el texto, el producto o el precio de un código. `false` si no existe.
    pub fn actualizar_codigo(
        &mut self,
        id: i64,
        codigo: &str,
        producto_id: i64,
        precio: f64,
        sesion_id: Option<i64>,
    ) -> Result<bool, ErrorCatalogo> {
        let codigo = codigo.trim();
        if codigo.is_empty() {
            return Err(ErrorCatalogo::CodigoVacio);
        }
        match self.con.execute(
            "UPDATE codigos_barras_registrados SET codigo_barras = ?1, producto_id = ?2, precio_venta = ?3,
                 actualizado_en = ?4, actualizado_sesion_id = ?5 WHERE id = ?6",
            params![codigo, producto_id, precio, ahora_local(), sesion_id, id],
        ) {
            Ok(cambios) => Ok(cambios > 0),
            Err(e) if es_unico_violado(&e) => Err(ErrorCatalogo::CodigoDuplicado),
            Err(e) => Err(e.into()),
        }
    }
}

fn fila_codigo(f: &rusqlite::Row<'_>) -> rusqlite::Result<CodigoBarras> {
    Ok(CodigoBarras { id: f.get(0)?, codigo: f.get(1)?, producto_id: f.get(2)?, producto: f.get(3)?, precio: f.get(4)?, creado_en: f.get(5)? })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_codigo_nuevo_sigue_la_costumbre_de_la_tienda() {
        let nuevo = |nombre: &str, usados: &[&str]| codigo_nuevo(nombre, &usados.iter().map(|u| u.to_string()).collect(), 6);
        let es = |t: &str| Some(t.to_string());
        assert_eq!(nuevo("falda de lentejuelas", &[]), es("falda1"));
        assert_eq!(nuevo("Falda", &["falda", "falda1", "falda4", "faldax"]), es("falda5"), "sigue al mayor, sin rellenar huecos");
        assert_eq!(nuevo("falda", &["falda9"]), es("fald10"), "nunca más de 6");
        assert_eq!(nuevo("falda", &["falda9", "fald10"]), es("fald11"));
        assert_eq!(nuevo("top", &["top9"]), es("top10"));
        assert_eq!(nuevo("el pantalón", &[]), es("panta1"), "sin artículos ni acentos");
        assert_eq!(nuevo("niño", &[]), es("nino1"));
        assert_eq!(nuevo("  ", &[]), None);
        assert_eq!(nuevo("de ¡!", &[]), None);
    }

    #[test]
    fn el_codigo_sugerido_no_repite_registrados_impresos_ni_los_de_la_lista() {
        let mut b = Base::en_memoria_v3().unwrap();
        let falda = b.agregar_producto("falda", None).unwrap();
        b.registrar_codigo("FALDA1", falda, 100.0, None).unwrap();
        assert_eq!(b.sugerir_codigo("falda", &[], 6).unwrap().as_deref(), Some("falda2"));
        assert_eq!(b.sugerir_codigo("falda", &["Falda2".into()], 6).unwrap().as_deref(), Some("falda3"));
        let m = crate::ventas::Momento { fecha: "2026-12-11".into(), hora: "10:00:00".into() };
        b.registrar_impresion("falda6", 1, 1, &m, None).unwrap();
        assert_eq!(b.sugerir_codigo("falda", &[], 6).unwrap().as_deref(), Some("falda7"));
    }

    #[test]
    fn lo_que_mejor_coincide_sale_primero() {
        let mut b = Base::en_memoria_v3().unwrap();
        for n in ["pantalón de mezclilla cargo", "pantalón de mezclilla", "playera manga larga", "pantalón de mezclilla acampanado", "camisa para mujer"] {
            b.agregar_producto(n, None).unwrap();
        }
        let nombres = |t: &str| b.buscar_productos(t, 8).unwrap().into_iter().map(|p| p.nombre).collect::<Vec<_>>();
        assert_eq!(nombres("pm"), ["pantalón de mezclilla", "playera manga larga", "pantalón de mezclilla acampanado", "pantalón de mezclilla cargo"]);
        assert_eq!(nombres("pantalon de mezclilla")[0], "pantalón de mezclilla");
        // Una palabra que empieza así va antes que lo que solo la contiene.
        assert_eq!(nombres("ca"), ["camisa para mujer", "pantalón de mezclilla cargo", "pantalón de mezclilla acampanado"]);
    }

    #[test]
    fn la_palabra_suelta_completa_se_ofrece() {
        let p = |id, n: &str| Producto { id, nombre: n.into() };
        let catalogo = [p(1, "blusa manga larga"), p(2, "blusa holgada"), p(3, "pantalón de mezclilla"), p(4, "faja")];
        assert_eq!(palabra_completa(&catalogo, "blusa").as_deref(), Some("blusa"));
        assert_eq!(palabra_completa(&catalogo, " Blusa  manga ").as_deref(), Some("blusa manga"));
        assert_eq!(palabra_completa(&catalogo, "pantalon").as_deref(), Some("pantalón"));
        assert_eq!(palabra_completa(&catalogo, "blu"), None, "incompleta");
        assert_eq!(palabra_completa(&catalogo, "faja"), None, "ya existe tal cual");
        assert_eq!(palabra_completa(&catalogo, "manga"), None, "solo al principio del nombre");
    }
}
