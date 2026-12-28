//! Cambios de prenda (2026-12-28, esquema 10; reglas decididas con el usuario):
//!
//! - Se parte del ticket: su código de barras o, en los anteriores al código, su fecha y hora.
//! - El cambio es una venta nueva con un renglón que resta lo que se PAGÓ por la prenda. La venta
//!   original no se toca y cada pieza se cambia una sola vez.
//! - Nunca se regresa dinero: el total del cambio no puede ser negativo.
//! - Quien no tiene "abrir caja sin límite" cambia sin código solo lo que dice "pantalón de
//!   mezclilla" (con o sin acento); cualquier otra prenda gasta un código de caja.
//! - Una venta sin ticket (F4) solo la cambia quien tiene "abrir caja sin límite".

use std::collections::BTreeMap;

use chrono::NaiveTime;
use getrandom::fill;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::base::{Base, ErrorBase};
use crate::caja::{ErrorCaja, Permiso};
use crate::carrito::FilaCarrito;
use crate::catalogo::sin_acentos;
use crate::ventas::Momento;

/// Con lo que empieza el código de un ticket (lo distingue de los códigos de los productos).
pub const PREFIJO_TICKET: &str = "TK";
/// Con lo que empieza el nombre de la prenda que regresa. No "Cambio:": así se llaman las filas del
/// dinero que deja el corte.
pub const PREFIJO_REGRESA: &str = "Regresa: ";
/// El evento que queda en VENTAS REALIZADAS por cada cambio.
pub const EVENTO_CAMBIO: &str = "CAMBIO DE PRENDA";

/// Una prenda de una venta, para elegir cuál se cambia.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PrendaDeTicket {
    pub item_id: i64,
    pub producto: String,
    pub precio: f64,
    pub cantidad: i64,
    /// Cuántas piezas quedan por cambiar.
    pub disponible: i64,
    /// Dice "pantalón de mezclilla".
    pub mezclilla: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TicketVenta {
    pub venta_id: i64,
    pub fecha: String,
    pub hora: String,
    pub sin_ticket: bool,
    pub prendas: Vec<PrendaDeTicket>,
}

/// Una prenda que regresa: cuántas piezas de qué renglón de una venta.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct PrendaQueRegresa {
    pub item_id: i64,
    pub cantidad: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum ErrorCambio {
    #[error("La prenda que regresa ya no está en una venta registrada: vuelve a escanear el ticket.")]
    PrendaDesconocida,
    #[error("De \"{producto}\" solo quedan {disponible} por cambiar en ese ticket.")]
    YaCambiada { producto: String, disponible: i64 },
    #[error("Esa venta se cobró sin ticket: solo la puede cambiar alguien con permiso para abrir la caja sin límite.")]
    SinTicket,
    #[error("No se regresa dinero: faltan ${faltan:.2} para igualar lo que regresa.")]
    NoSeRegresaDinero { faltan: f64 },
    #[error("Escribe la hora como en el ticket: 17:44:03.")]
    HoraInvalida,
    #[error("Para cambiar algo que no dice \"pantalón de mezclilla\" hace falta un código de caja (también si hay un precio negativo).")]
    FaltaCodigo,
    #[error("Un precio negativo necesita un código de caja.")]
    FaltaCodigoNegativo,
    #[error(transparent)]
    Caja(#[from] ErrorCaja),
}

impl From<ErrorBase> for ErrorCambio {
    fn from(e: ErrorBase) -> Self {
        Self::Caja(e.into())
    }
}
impl From<rusqlite::Error> for ErrorCambio {
    fn from(e: rusqlite::Error) -> Self {
        Self::Caja(e.into())
    }
}

/// ¿Dice "pantalón de mezclilla"? Con o sin acento, en mayúsculas o minúsculas, y con lo que siga
/// ("… skini"). "pantalon", "pantalon mezclilla" o "short de mezclilla" no cuentan.
pub fn es_pantalon_de_mezclilla(producto: &str) -> bool {
    let nombre = sin_acentos(producto).split_whitespace().collect::<Vec<_>>().join(" ");
    format!(" {nombre} ").contains(" pantalon de mezclilla ")
}

/// Lo que se va a cobrar en una venta con cambio.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PagoCambio {
    pub recibido: f64,
    pub cambio: f64,
    pub sin_ticket: bool,
    pub tarjeta: bool,
}

struct Original {
    producto: String,
    precio: f64,
    disponible: i64,
    sin_ticket: bool,
}

/// Centavos exactos: sumar y restar precios no debe dejar -0.0000001.
fn a_centavos(v: f64) -> f64 {
    let c = (v * 100.0).round() / 100.0;
    if c == 0.0 { 0.0 } else { c }
}

/// Lo que suma un carrito con sus prendas que regresan.
pub fn total_con_cambios(regresan: &[FilaCarrito], nuevas: &[FilaCarrito]) -> Result<f64, ErrorCambio> {
    let total = a_centavos(regresan.iter().chain(nuevas).map(|f| f.subtotal).sum());
    if total < 0.0 { Err(ErrorCambio::NoSeRegresaDinero { faltan: -total }) } else { Ok(total) }
}

/// ¿Hay algún renglón que reste, escrito a mano (un descuento, dinero que sale)?
pub fn restan_a_mano(filas: &[FilaCarrito]) -> bool {
    filas.iter().any(|f| f.subtotal < 0.0)
}

impl Base {
    /// Una venta con un precio negativo escrito a mano: quien no tiene "abrir caja sin límite" gasta un
    /// código de caja (2026-12-28). Llamarla justo antes de registrar la venta. En un cambio de prenda
    /// lo hace `registrar_cambio`, y un solo código vale para todo.
    pub fn autorizar_negativos(&mut self, usuario_id: i64, filas: &[FilaCarrito], codigo_caja: Option<&str>, momento: &Momento, sesion_id: Option<i64>) -> Result<(), ErrorCambio> {
        if !restan_a_mano(filas) || self.tiene_permiso(usuario_id, Permiso::AbrirCajaSinLimite)? {
            return Ok(());
        }
        let codigo = codigo_caja.map(str::trim).filter(|c| !c.is_empty()).ok_or(ErrorCambio::FaltaCodigoNegativo)?;
        Ok(self.usar_codigo(codigo, momento, sesion_id)?)
    }

    /// Le pone a la venta su código de ticket (`TK` y 8 dígitos al azar) y lo devuelve.
    pub fn asignar_codigo_ticket(&mut self, venta_id: i64) -> Result<String, ErrorCambio> {
        loop {
            let mut bytes = [0u8; 8];
            fill(&mut bytes).map_err(|e| ErrorCaja::Aleatorio(e.to_string()))?;
            let codigo = format!("{PREFIJO_TICKET}{:08}", u64::from_le_bytes(bytes) % 100_000_000);
            let ocupado: bool = self.con.query_row(
                "SELECT EXISTS(SELECT 1 FROM ventas WHERE codigo_ticket = ?1) OR EXISTS(SELECT 1 FROM codigos_barras_registrados WHERE codigo_barras = ?1)",
                params![codigo],
                |f| f.get(0),
            )?;
            if !ocupado {
                self.con.execute("UPDATE ventas SET codigo_ticket = ?1 WHERE id = ?2", params![codigo, venta_id])?;
                return Ok(codigo);
            }
        }
    }

    /// La venta de un ticket, por su código de barras.
    pub fn ticket_por_codigo(&self, codigo: &str) -> Result<Option<TicketVenta>, ErrorCambio> {
        let id: Option<i64> = self
            .con
            .query_row("SELECT id FROM ventas WHERE codigo_ticket = ?1", params![codigo.trim().to_uppercase()], |f| f.get(0))
            .optional()?;
        id.map(|id| self.ticket_de(id)).transpose()
    }

    /// Los tickets de una fecha y hora (la impresa en el ticket; puede diferir un segundo de la
    /// registrada). Para los anteriores al código. Quien no tiene "sin límite" necesita los segundos, y
    /// no encuentra por hora ni las ventas sin ticket ni las que sí llevan código.
    pub fn tickets_por_hora(&self, usuario_id: i64, fecha: &str, hora: &str) -> Result<Vec<TicketVenta>, ErrorCambio> {
        let sin_limite = self.tiene_permiso(usuario_id, Permiso::AbrirCajaSinLimite)?;
        let hora = hora.trim();
        let (desde, hasta) = if let Ok(h) = NaiveTime::parse_from_str(hora, "%H:%M:%S") {
            let dos = chrono::Duration::seconds(2);
            let texto = |h: NaiveTime| h.format("%H:%M:%S").to_string();
            // Sin dar la vuelta a la medianoche.
            let (antes, vuelta_a) = h.overflowing_sub_signed(dos);
            let (despues, vuelta_d) = h.overflowing_add_signed(dos);
            (if vuelta_a == 0 { texto(antes) } else { "00:00:00".into() }, if vuelta_d == 0 { texto(despues) } else { "23:59:59".into() })
        } else if let (true, Ok(h)) = (sin_limite, NaiveTime::parse_from_str(hora, "%H:%M")) {
            (h.format("%H:%M:00").to_string(), h.format("%H:%M:59").to_string())
        } else {
            return Err(ErrorCambio::HoraInvalida);
        };
        let mut consulta = self.con.prepare(
            "SELECT id FROM ventas WHERE fecha = ?1 AND hora BETWEEN ?2 AND ?3 AND (?4 OR (sin_ticket = 0 AND codigo_ticket IS NULL)) ORDER BY id",
        )?;
        let ids: Vec<i64> = consulta.query_map(params![fecha, desde, hasta, sin_limite], |f| f.get(0))?.collect::<Result<_, _>>()?;
        ids.into_iter().map(|id| self.ticket_de(id)).collect()
    }

    /// Una venta con lo que se compró (sin los renglones que restan: un cambio anterior, un descuento).
    fn ticket_de(&self, venta_id: i64) -> Result<TicketVenta, ErrorCambio> {
        let (fecha, hora, sin_ticket) =
            self.con.query_row("SELECT fecha, hora, sin_ticket FROM ventas WHERE id = ?1", params![venta_id], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)))?;
        let mut consulta = self.con.prepare(
            "SELECT i.id, i.producto, i.precio, i.cantidad,
                    i.cantidad - COALESCE((SELECT sum(c.cantidad) FROM cambios_prenda c WHERE c.item_original_id = i.id), 0)
             FROM venta_items i WHERE i.venta_id = ?1 AND i.subtotal > 0 ORDER BY i.id",
        )?;
        let prendas = consulta
            .query_map(params![venta_id], |f| {
                let producto: String = f.get(1)?;
                Ok(PrendaDeTicket { item_id: f.get(0)?, mezclilla: es_pantalon_de_mezclilla(&producto), producto, precio: f.get(2)?, cantidad: f.get(3)?, disponible: f.get(4)? })
            })?
            .collect::<Result<_, _>>()?;
        Ok(TicketVenta { venta_id, fecha, hora, sin_ticket, prendas })
    }

    fn original(&self, item_id: i64) -> Result<Original, ErrorCambio> {
        self.con
            .query_row(
                "SELECT i.producto, i.precio, i.cantidad - COALESCE((SELECT sum(c.cantidad) FROM cambios_prenda c WHERE c.item_original_id = i.id), 0), v.sin_ticket
                 FROM venta_items i JOIN ventas v ON v.id = i.venta_id WHERE i.id = ?1 AND i.subtotal > 0",
                params![item_id],
                |f| Ok(Original { producto: f.get(0)?, precio: f.get(1)?, disponible: f.get(2)?, sin_ticket: f.get(3)? }),
            )
            .optional()?
            .ok_or(ErrorCambio::PrendaDesconocida)
    }

    /// Los renglones que restan, con el nombre y el precio de la venta original (nunca los que diga la
    /// vista). Comprueba que queden piezas por cambiar.
    pub fn filas_que_regresan(&self, regresan: &[PrendaQueRegresa]) -> Result<Vec<FilaCarrito>, ErrorCambio> {
        let mut juntas: BTreeMap<i64, i64> = BTreeMap::new();
        for r in regresan {
            if r.cantidad <= 0 {
                return Err(ErrorCambio::PrendaDesconocida);
            }
            *juntas.entry(r.item_id).or_default() += r.cantidad;
        }
        for (&item, &cantidad) in &juntas {
            let o = self.original(item)?;
            if cantidad > o.disponible {
                return Err(ErrorCambio::YaCambiada { producto: o.producto, disponible: o.disponible });
            }
        }
        regresan
            .iter()
            .map(|r| {
                let o = self.original(r.item_id)?;
                Ok(FilaCarrito { producto: format!("{PREFIJO_REGRESA}{}", o.producto), precio: o.precio, cantidad: -r.cantidad, subtotal: -o.precio * r.cantidad as f64 })
            })
            .collect()
    }

    /// Registra la venta de un cambio, todo o nada: gasta el código de caja (si hizo falta), guarda la
    /// venta con lo que regresa y lo que se lleva, qué piezas se cambiaron y el evento con quién.
    #[allow(clippy::too_many_arguments)]
    pub fn registrar_cambio(
        &mut self,
        usuario_id: i64,
        regresan: &[PrendaQueRegresa],
        nuevas: &[FilaCarrito],
        codigo_caja: Option<&str>,
        pago: PagoCambio,
        momento: &Momento,
        sesion_id: Option<i64>,
    ) -> Result<i64, ErrorCambio> {
        let filas = self.filas_que_regresan(regresan)?;
        if filas.is_empty() {
            return Err(ErrorCambio::PrendaDesconocida);
        }
        let total = total_con_cambios(&filas, nuevas)?;
        let sin_limite = self.tiene_permiso(usuario_id, Permiso::AbrirCajaSinLimite)?;
        let mut autorizaciones = Vec::new();
        for r in regresan {
            let o = self.original(r.item_id)?;
            if o.sin_ticket && !sin_limite {
                return Err(ErrorCambio::SinTicket);
            }
            autorizaciones.push(if sin_limite {
                "permiso"
            } else if es_pantalon_de_mezclilla(&o.producto) {
                "mezclilla"
            } else {
                "codigo"
            });
        }
        let con_codigo = autorizaciones.contains(&"codigo") || (!sin_limite && restan_a_mano(nuevas));
        let codigo_id = if con_codigo {
            let codigo = codigo_caja.map(str::trim).filter(|c| !c.is_empty()).ok_or(ErrorCambio::FaltaCodigo)?;
            Some(self.codigo_disponible(codigo)?)
        } else {
            None
        };
        let usuario: String = self.con.query_row("SELECT nombre_usuario FROM usuarios_sistema WHERE id = ?1", params![usuario_id], |f| f.get(0))?;
        let como = if con_codigo {
            "con código de caja"
        } else if sin_limite {
            "con permiso"
        } else {
            "pantalón de mezclilla"
        };

        let tx = self.con.transaction()?;
        if let Some(id) = codigo_id {
            let gastado = tx.execute(
                "UPDATE codigos_caja SET usado_en = ?1, usado_sesion_id = ?2 WHERE id = ?3 AND usado_en IS NULL AND retirado_en IS NULL",
                params![format!("{} {}", momento.fecha, momento.hora), sesion_id, id],
            )?;
            if gastado == 0 {
                return Err(ErrorCaja::CodigoUsado.into());
            }
        }
        tx.execute(
            "INSERT INTO ventas (fecha, hora, total, recibido, cambio, sesion_id, sin_ticket, metodo_pago) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![momento.fecha, momento.hora, total, pago.recibido, pago.cambio, sesion_id, pago.sin_ticket, if pago.tarjeta { "tarjeta" } else { "efectivo" }],
        )?;
        let venta_id = tx.last_insert_rowid();
        for f in filas.iter().chain(nuevas) {
            tx.execute(
                "INSERT INTO venta_items (venta_id, producto, precio, cantidad, subtotal) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![venta_id, f.producto, f.precio, f.cantidad, f.subtotal],
            )?;
        }
        for (r, autorizacion) in regresan.iter().zip(&autorizaciones) {
            tx.execute(
                "INSERT INTO cambios_prenda (venta_id, item_original_id, cantidad, autorizacion) VALUES (?1, ?2, ?3, ?4)",
                params![venta_id, r.item_id, r.cantidad, autorizacion],
            )?;
        }
        let detalle = filas.iter().map(|f| format!("{} × {}", -f.cantidad, &f.producto[PREFIJO_REGRESA.len()..])).collect::<Vec<_>>().join(", ");
        tx.execute(
            "INSERT INTO eventos_especiales (fecha, hora, evento, detalle, sesion_id) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![momento.fecha, momento.hora, format!("{EVENTO_CAMBIO} por {usuario} ({como})"), format!("Venta #{venta_id}. Regresó: {detalle}."), sesion_id],
        )?;
        tx.commit()?;
        Ok(venta_id)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    struct Caso {
        base: Base,
        duena: i64,
        empleada: i64,
        /// Renglones: pantalón de mezclilla ×2 a 250, blusa ×1 a 150.
        pantalon: i64,
        blusa: i64,
        venta: i64,
    }

    fn fila(p: &str, precio: f64, cantidad: i64) -> FilaCarrito {
        FilaCarrito { producto: p.into(), precio, cantidad, subtotal: precio * cantidad as f64 }
    }
    fn m(hora: &str) -> Momento {
        Momento::nuevo("2026-12-28", hora)
    }
    const EXACTO: PagoCambio = PagoCambio { recibido: 0.0, cambio: 0.0, sin_ticket: false, tarjeta: false };

    fn caso() -> Caso {
        let mut base = Base::en_memoria_v3().unwrap();
        let mut alta = |n: &str, p: Permiso| {
            base.con.execute("INSERT INTO usuarios_sistema (nombre_usuario, sistema_operativo) VALUES (?1, 'Linux')", params![n]).unwrap();
            let id = base.con.last_insert_rowid();
            base.otorgar_permiso(id, p).unwrap();
            id
        };
        let duena = alta("duena", Permiso::AbrirCajaSinLimite);
        let empleada = alta("empleada", Permiso::Empleada);
        let venta = base.registrar_venta(&[fila("Pantalón de mezclilla skini", 250.0, 2), fila("blusa", 150.0, 1)], 650.0, 0.0, &m("10:00:05"), None).unwrap().unwrap();
        let ids: Vec<i64> = base.ticket_de(venta).unwrap().prendas.iter().map(|p| p.item_id).collect();
        Caso { base, duena, empleada, pantalon: ids[0], blusa: ids[1], venta }
    }
    fn r(item_id: i64, cantidad: i64) -> PrendaQueRegresa {
        PrendaQueRegresa { item_id, cantidad }
    }
    fn cuenta(b: &Base, tabla: &str) -> i64 {
        b.con.query_row(&format!("SELECT count(*) FROM {tabla}"), [], |f| f.get(0)).unwrap()
    }

    #[test]
    fn solo_cuenta_la_frase_pantalon_de_mezclilla() {
        for si in ["Pantalón de mezclilla", "pantalon de mezclilla", "PANTALÓN  DE MEZCLILLA skini", "pantalon de mezclilla cargo"] {
            assert!(es_pantalon_de_mezclilla(si), "{si}");
        }
        for no in ["pantalon", "pantalon mezclilla", "short de mezclilla", "chaleco de mezclilla", "pantalón de vestir", "mezclilla"] {
            assert!(!es_pantalon_de_mezclilla(no), "{no}");
        }
    }

    #[test]
    fn la_empleada_cambia_mezclilla_sin_codigo_y_se_cobra_la_diferencia() {
        let mut c = caso();
        let id = c.base.registrar_cambio(c.empleada, &[r(c.pantalon, 1)], &[fila("pantalón de mezclilla recto", 350.0, 1)], None, PagoCambio { recibido: 100.0, ..EXACTO }, &m("10:05:00"), None).unwrap();
        let total: f64 = c.base.con.query_row("SELECT total FROM ventas WHERE id = ?1", params![id], |f| f.get(0)).unwrap();
        assert_eq!(total, 100.0);
        let original: f64 = c.base.con.query_row("SELECT total FROM ventas WHERE id = ?1", params![c.venta], |f| f.get(0)).unwrap();
        assert_eq!(original, 650.0, "la venta original no se toca");
        // Queda una pieza; pedir dos ya no se puede, ni repitiendo el renglón.
        assert_eq!(c.base.ticket_de(c.venta).unwrap().prendas[0].disponible, 1);
        for pedido in [vec![r(c.pantalon, 2)], vec![r(c.pantalon, 1), r(c.pantalon, 1)]] {
            assert!(matches!(c.base.filas_que_regresan(&pedido), Err(ErrorCambio::YaCambiada { disponible: 1, .. })));
        }
        // El ticket del cambio ofrece lo nuevo, no lo que regresó; y queda quién.
        assert_eq!(c.base.ticket_de(id).unwrap().prendas.len(), 1);
        let filas = c.base.ventas_del_dia("2026-12-28", false).unwrap();
        assert!(filas.iter().any(|f| f.producto == "CAMBIO DE PRENDA por empleada (pantalón de mezclilla)"));
        assert!(filas.iter().any(|f| f.producto == "Regresa: Pantalón de mezclilla skini" && f.subtotal == Some(-250.0)));
    }

    #[test]
    fn otra_prenda_gasta_un_codigo_de_caja_solo_si_el_cambio_se_registra() {
        let mut c = caso();
        c.base.agregar_codigo(c.duena, "wy85", &m("09:00:00"), None).unwrap();
        let nueva = [fila("vestido", 200.0, 1)];
        let mut pedir = |codigo, nuevas: &[FilaCarrito]| c.base.registrar_cambio(c.empleada, &[r(c.blusa, 1)], nuevas, codigo, EXACTO, &m("10:05:00"), None);
        assert!(matches!(pedir(None, &nueva), Err(ErrorCambio::FaltaCodigo)));
        assert!(matches!(pedir(Some("0000"), &nueva), Err(ErrorCambio::Caja(ErrorCaja::CodigoIncorrecto))));
        assert!(matches!(pedir(Some("wy85"), &[]), Err(ErrorCambio::NoSeRegresaDinero { faltan }) if faltan == 150.0));
        assert_eq!(c.base.estado_codigos().unwrap().disponibles, 1, "un intento fallido no lo gasta");
        assert_eq!((cuenta(&c.base, "ventas"), cuenta(&c.base, "cambios_prenda")), (1, 0));
        c.base.registrar_cambio(c.empleada, &[r(c.blusa, 1)], &nueva, Some("wy85"), EXACTO, &m("10:06:00"), None).unwrap();
        assert_eq!(c.base.estado_codigos().unwrap().disponibles, 0);
    }

    #[test]
    fn un_precio_negativo_de_la_empleada_gasta_un_codigo_y_en_un_cambio_basta_uno() {
        let mut c = caso();
        for k in ["wy85", "qz59"] {
            c.base.agregar_codigo(c.duena, k, &m("09:00:00"), None).unwrap();
        }
        let resta = [fila("pijama", 200.0, 1), fila("descuento", -50.0, 1)];
        assert!(matches!(c.base.autorizar_negativos(c.empleada, &resta, None, &m("10:00:00"), None), Err(ErrorCambio::FaltaCodigoNegativo)));
        c.base.autorizar_negativos(c.empleada, &resta[..1], None, &m("10:00:00"), None).unwrap();
        c.base.autorizar_negativos(c.duena, &resta, None, &m("10:00:00"), None).unwrap();
        assert_eq!(c.base.estado_codigos().unwrap().disponibles, 2);
        c.base.autorizar_negativos(c.empleada, &resta, Some("wy85"), &m("10:00:00"), None).unwrap();
        assert_eq!(c.base.estado_codigos().unwrap().disponibles, 1);
        // Mezclilla no pide código, pero un descuento a mano en el mismo cambio sí.
        let nuevas = [fila("pantalón de mezclilla", 350.0, 1), fila("descuento", -50.0, 1)];
        assert!(matches!(c.base.registrar_cambio(c.empleada, &[r(c.pantalon, 1)], &nuevas, None, EXACTO, &m("10:05:00"), None), Err(ErrorCambio::FaltaCodigo)));
        c.base.registrar_cambio(c.empleada, &[r(c.pantalon, 1), r(c.blusa, 1)], &[fila("x", 500.0, 1), fila("descuento", -50.0, 1)], Some("qz59"), EXACTO, &m("10:06:00"), None).unwrap();
        assert_eq!(c.base.estado_codigos().unwrap().disponibles, 0);
    }

    #[test]
    fn la_duena_cambia_todo_sin_codigo_y_parejo_queda_en_cero() {
        let mut c = caso();
        let id = c.base.registrar_cambio(c.duena, &[r(c.blusa, 1)], &[fila("a", 50.1, 1), fila("b", 99.9, 1)], None, EXACTO, &m("10:05:00"), None).unwrap();
        let total: f64 = c.base.con.query_row("SELECT total FROM ventas WHERE id = ?1", params![id], |f| f.get(0)).unwrap();
        assert_eq!(total, 0.0);
    }

    #[test]
    fn el_ticket_se_encuentra_por_su_codigo_y_los_viejos_por_su_hora() {
        let mut c = caso();
        // Sin código (ticket anterior): por fecha y hora, con un segundo de diferencia.
        assert_eq!(c.base.tickets_por_hora(c.empleada, "2026-12-28", "10:00:06").unwrap().len(), 1);
        assert!(matches!(c.base.tickets_por_hora(c.empleada, "2026-12-28", "10:00"), Err(ErrorCambio::HoraInvalida)));
        assert_eq!(c.base.tickets_por_hora(c.duena, "2026-12-28", "10:00").unwrap().len(), 1);
        // Con código: la empleada lo necesita.
        let codigo = c.base.asignar_codigo_ticket(c.venta).unwrap();
        assert!(codigo.len() == 10 && codigo.starts_with("TK") && codigo[2..].bytes().all(|b| b.is_ascii_digit()));
        assert_eq!(c.base.ticket_por_codigo(&codigo.to_lowercase()).unwrap().unwrap().venta_id, c.venta);
        assert!(c.base.ticket_por_codigo("TK").unwrap().is_none());
        assert!(c.base.tickets_por_hora(c.empleada, "2026-12-28", "10:00:05").unwrap().is_empty());
        assert_eq!(c.base.tickets_por_hora(c.duena, "2026-12-28", "10:00:05").unwrap().len(), 1);
    }

    #[test]
    fn una_venta_sin_ticket_solo_la_cambia_quien_tiene_permiso() {
        let mut c = caso();
        let venta = c.base.registrar_venta_sin_ticket(&[fila("pantalon de mezclilla", 200.0, 1)], &m("11:00:00"), None).unwrap().unwrap();
        let item = c.base.ticket_de(venta).unwrap().prendas[0].item_id;
        assert!(c.base.tickets_por_hora(c.empleada, "2026-12-28", "11:00:00").unwrap().is_empty());
        let nueva = [fila("falda", 200.0, 1)];
        assert!(matches!(c.base.registrar_cambio(c.empleada, &[r(item, 1)], &nueva, None, EXACTO, &m("11:05:00"), None), Err(ErrorCambio::SinTicket)));
        c.base.registrar_cambio(c.duena, &[r(item, 1)], &nueva, None, EXACTO, &m("11:05:00"), None).unwrap();
    }
}
