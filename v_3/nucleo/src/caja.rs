//! Turno de caja, permisos, código de autorización y aperturas del cajón (D8, D20, D21, D23 en
//! `v_3/docs/mapa_v2.md`; tablas en `esquema/v2.sql`).
//!
//! - **Turno (D8):** una sola caja activa por equipo. `tomar_turno` suma 1 al número vigente; cada
//!   caja guarda el número que tomó y comprueba con `turno_vigente` (cada ~3 s y antes de cada
//!   acción con efecto) que sigue siendo el suyo. Si no, otra caja tomó el turno: no hace nada más
//!   y se cierra (D23: entera, cámaras incluidas).
//! - **Permisos (D21):** por usuario, no por nombre en el código.
//! - **Apertura del cajón:** `como_abrir` decide (permiso, ventana diaria o código) y
//!   `registrar_apertura` deja constancia SOLO después de que el cajón se abrió de verdad (como la
//!   v2: un fallo de la impresora no debe dejar un evento que diga que se abrió).
//! - **Código (D20/D21):** uno solo, como hash con sal, de un solo uso: al usarse queda bloqueado
//!   hasta que alguien con "abrir caja sin límite" ponga uno nuevo.

use getrandom::fill;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::base::{Base, ErrorBase};
use crate::ventas::Momento;

/// Evento que deja cada apertura en VENTAS REALIZADAS (el mismo texto que la v2).
pub const EVENTO_APERTURA: &str = "APERTURA DE CAJA";

/// Permisos de D21.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Permiso {
    /// Menú de administración: botones, configuración, permisos.
    Desarrollador,
    /// "Abrir caja" siempre, sin código; pone el código de autorización.
    AbrirCajaSinLimite,
    /// "Abrir caja" para contar el dinero: una vez por cada corte sin verificar (aunque ya se haya
    /// vendido después), y una vez al día o tras un corte antes de la siguiente venta.
    Empleada,
    /// Cambiar un código de barras registrado: su texto, su producto (nombre) y su precio (VER
    /// CÓDIGOS y el menú del carrito). Solo a mano: DEFAULT no lo puede llevar ni se hereda.
    EditarCodigos,
}

impl Permiso {
    pub const TODOS: [Permiso; 4] = [Permiso::Desarrollador, Permiso::AbrirCajaSinLimite, Permiso::Empleada, Permiso::EditarCodigos];

    /// Permisos que solo se dan a una persona, a mano: ni la plantilla (DEFAULT) los lleva ni un
    /// usuario nuevo los recibe.
    pub const SOLO_A_MANO: [Permiso; 2] = [Permiso::Desarrollador, Permiso::EditarCodigos];

    pub fn clave(self) -> &'static str {
        match self {
            Permiso::Desarrollador => "desarrollador",
            Permiso::AbrirCajaSinLimite => "abrir_caja_sin_limite",
            Permiso::Empleada => "empleada",
            Permiso::EditarCodigos => "editar_codigos",
        }
    }

    pub fn de_clave(clave: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|p| p.clave() == clave)
    }
}

/// Cómo se autoriza (o se autorizó) una apertura del cajón.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Autorizacion {
    /// El usuario tiene "abrir caja sin límite".
    Permiso,
    /// La empleada, al empezar el día o tras un corte, antes de vender (para contar el cambio).
    VentanaDiaria,
    /// Con el código de un solo uso.
    Codigo,
    /// Al cobrar una venta (D23: también entra al registro).
    Venta,
    /// Al hacer el corte de caja (para contar el cambio), como la v2. Desde el esquema 5.
    Corte,
}

impl Autorizacion {
    pub fn clave(self) -> &'static str {
        match self {
            Autorizacion::Permiso => "permiso",
            Autorizacion::VentanaDiaria => "ventana_diaria",
            Autorizacion::Codigo => "codigo",
            Autorizacion::Venta => "venta",
            Autorizacion::Corte => "corte",
        }
    }

    fn detalle(self) -> &'static str {
        match self {
            Autorizacion::Permiso => "Se abrió la caja (permiso sin límite).",
            Autorizacion::VentanaDiaria => "Se abrió la caja para contar el cambio (al empezar el día o tras un corte, antes de vender).",
            Autorizacion::Codigo => "Se abrió la caja con el código autorizado.",
            Autorizacion::Venta => "Se abrió la caja al cobrar una venta.",
            Autorizacion::Corte => "Se abrió la caja para hacer un corte de caja.",
        }
    }
}

/// Una apertura del cajón en la tabla APERTURAS DE CAJA de "Ver ventas".
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AperturaDelDia {
    pub fecha: String,
    pub hora: String,
    /// La clave de `Autorizacion` ("permiso", "venta"…). `None`: una apertura importada de la v2,
    /// que solo dejó el evento; su `detalle` dice cómo fue.
    pub causa: Option<String>,
    pub detalle: Option<String>,
    /// El nombre de usuario de quien la hizo, si se sabe.
    pub usuario: Option<String>,
    /// Si se abrió al cobrar: el total de esa venta.
    pub total_venta: Option<f64>,
}

/// Cuántos códigos de caja quedan y el último uso (para el aviso y el botón CÓDIGOS DE CAJA).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EstadoCodigos {
    pub disponibles: i64,
    /// Cuándo se usó el último código y quién (nombre de usuario), si alguno se ha usado.
    pub ultimo_uso: Option<UsoCodigo>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UsoCodigo {
    pub en: String,
    pub usuario: Option<String>,
}

/// Un código de la reserva, sin el código (solo se guarda su hash).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CodigoCaja {
    pub id: i64,
    pub creado_en: String,
    pub creado_por: Option<String>,
    pub usado: Option<UsoCodigo>,
    pub retirado: Option<UsoCodigo>,
}

/// Un usuario en la pantalla de permisos.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UsuarioPermisos {
    /// `None`: usuario de este equipo que todavía no abre la caja (se registra al darle un permiso).
    pub id: Option<i64>,
    pub nombre: String,
    /// La plantilla (DEFAULT): lo que recibe un usuario nuevo.
    pub plantilla: bool,
    pub de_este_equipo: bool,
    pub permisos: Vec<&'static str>,
}

/// Con esta cantidad de códigos disponibles o menos, el botón avisa que quedan pocos.
pub const POCOS_CODIGOS: i64 = 2;

#[derive(Debug, thiserror::Error)]
pub enum ErrorCaja {
    #[error("El código debe tener al menos {0} caracteres.")]
    CodigoCorto(usize),
    #[error("Solo alguien con permiso para abrir la caja sin límite puede administrar los códigos.")]
    SinPermisoParaElCodigo,
    #[error("Solo un desarrollador puede cambiar los permisos.")]
    SoloDesarrollador,
    #[error("No puedes quitarte a ti mismo el permiso de desarrollador: pídeselo a otro desarrollador.")]
    PropioDesarrollador,
    #[error("DEFAULT no puede llevar \"Desarrollador\": todo usuario nuevo de la PC administraría la caja.")]
    PlantillaDesarrollador,
    #[error("DEFAULT no puede llevar \"Editar códigos\": ese permiso se da a cada persona, a mano.")]
    PlantillaEditarCodigos,
    /// No queda ningún código disponible (nunca hubo, o todos se usaron o retiraron).
    #[error("No hay códigos de caja disponibles. Pide a quien tenga permiso para abrir la caja sin límite que la abra o agregue códigos.")]
    SinCodigo,
    /// El código escrito es uno que ya se usó (cada código sirve una sola vez).
    #[error("Ese código ya se usó: cada código sirve una sola vez.")]
    CodigoUsado,
    #[error("El código no es correcto.")]
    CodigoIncorrecto,
    #[error("Ese código ya está entre los disponibles.")]
    CodigoRepetido,
    #[error("Ese código no existe o ya no está disponible.")]
    CodigoNoDisponible,
    #[error("No se pudo generar la sal del código: {0}")]
    Aleatorio(String),
    #[error(transparent)]
    Base(#[from] ErrorBase),
}

impl From<rusqlite::Error> for ErrorCaja {
    fn from(e: rusqlite::Error) -> Self {
        Self::Base(ErrorBase::from(e))
    }
}

/// Largo mínimo del código de autorización.
pub const LARGO_MINIMO_CODIGO: usize = 4;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash_codigo(sal: &str, codigo: &str) -> String {
    let mut h = Sha256::new();
    h.update(sal.as_bytes());
    h.update(codigo.trim().as_bytes());
    hex(&h.finalize())
}

/// Compara sin cortar en el primer carácter distinto (no deja adivinar por el tiempo).
fn iguales(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

impl Base {
    // ---- Turno (D8) -------------------------------------------------------------------------

    /// Toma el turno para esta sesión. Devuelve el número tomado; la caja que tenía el anterior
    /// deja de ser la vigente.
    pub fn tomar_turno(&mut self, sesion_id: Option<i64>, momento: &Momento) -> Result<i64, ErrorBase> {
        let tx = self.con.transaction()?;
        tx.execute(
            "UPDATE turno_caja SET numero = numero + 1, sesion_id = ?1, desde = ?2 WHERE id = 1",
            params![sesion_id, format!("{} {}", momento.fecha, momento.hora)],
        )?;
        let numero = tx.query_row("SELECT numero FROM turno_caja WHERE id = 1", [], |f| f.get(0))?;
        tx.commit()?;
        Ok(numero)
    }

    /// ¿Sigue siendo `numero` el turno vigente?
    pub fn turno_vigente(&self, numero: i64) -> Result<bool, ErrorBase> {
        let vigente: i64 = self.con.query_row("SELECT numero FROM turno_caja WHERE id = 1", [], |f| f.get(0))?;
        Ok(vigente == numero)
    }

    // ---- Permisos (D21) ---------------------------------------------------------------------

    pub fn permisos(&self, usuario_id: i64) -> Result<Vec<Permiso>, ErrorBase> {
        let mut consulta = self.con.prepare_cached("SELECT permiso FROM permisos_usuario WHERE usuario_id = ?1 ORDER BY permiso")?;
        let claves: Vec<String> = consulta.query_map(params![usuario_id], |f| f.get(0))?.collect::<Result<_, _>>()?;
        Ok(claves.iter().filter_map(|c| Permiso::de_clave(c)).collect())
    }

    /// Los usuarios activos (sin la plantilla) con sus permisos, para administrarlos.
    pub fn usuarios_con_permisos(&self) -> Result<Vec<(i64, String, Vec<Permiso>)>, ErrorBase> {
        let mut consulta = self.con.prepare(
            "SELECT id, nombre_usuario FROM usuarios_sistema WHERE activo = 1 AND nombre_usuario <> '__default__' ORDER BY nombre_usuario",
        )?;
        let usuarios: Vec<(i64, String)> = consulta.query_map([], |f| Ok((f.get(0)?, f.get(1)?)))?.collect::<Result<_, _>>()?;
        usuarios.into_iter().map(|(id, nombre)| Ok((id, nombre, self.permisos(id)?))).collect()
    }

    pub fn tiene_permiso(&self, usuario_id: i64, permiso: Permiso) -> Result<bool, ErrorBase> {
        Ok(self.permisos(usuario_id)?.contains(&permiso))
    }

    pub fn otorgar_permiso(&mut self, usuario_id: i64, permiso: Permiso) -> Result<(), ErrorBase> {
        // ON CONFLICT y no OR IGNORE: OR IGNORE también calla un CHECK que falla (así se perdía
        // "editar_codigos" antes del esquema 9, sin ningún error).
        self.con.execute(
            "INSERT INTO permisos_usuario (usuario_id, permiso) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
            params![usuario_id, permiso.clave()],
        )?;
        Ok(())
    }

    pub fn quitar_permiso(&mut self, usuario_id: i64, permiso: Permiso) -> Result<(), ErrorBase> {
        self.con.execute("DELETE FROM permisos_usuario WHERE usuario_id = ?1 AND permiso = ?2", params![usuario_id, permiso.clave()])?;
        Ok(())
    }

    /// Los usuarios de la pantalla de permisos: los de este equipo (`equipo`), hayan abierto la caja
    /// o no, y los del historial que tengan algún permiso. Los de este equipo se reconocen con los
    /// MISMOS datos que al abrir la caja (`asegurar_usuario`), no solo por el nombre: un homónimo de
    /// otra PC es otro usuario y no debe recibir el permiso.
    pub fn usuarios_permisos(&self, equipo: &[String], datos: &crate::sesiones::DatosUsuario) -> Result<Vec<UsuarioPermisos>, ErrorBase> {
        let mut usuarios: Vec<UsuarioPermisos> = Vec::new();
        // Primero la plantilla (DEFAULT): lo que recibe un usuario nuevo la primera vez que abre la caja.
        let plantilla: Option<i64> = self
            .con
            .query_row(
                "SELECT id FROM usuarios_sistema WHERE nombre_usuario = ?1 ORDER BY id LIMIT 1",
                params![crate::sesiones::USUARIO_PLANTILLA],
                |f| f.get(0),
            )
            .optional()?;
        if let Some(id) = plantilla {
            let permisos = self.permisos(id)?.iter().map(|p| p.clave()).collect();
            usuarios.push(UsuarioPermisos { id: Some(id), nombre: crate::sesiones::USUARIO_PLANTILLA.into(), plantilla: true, de_este_equipo: false, permisos });
        }
        for nombre in equipo {
            let id: Option<i64> = self
                .con
                .query_row(
                    "SELECT id FROM usuarios_sistema WHERE nombre_usuario = ?1 AND sistema_operativo = ?2
                     AND COALESCE(nombre_equipo, '') = ?3 AND COALESCE(dominio, '') = ?4",
                    params![nombre, datos.sistema_operativo, datos.nombre_equipo, datos.dominio],
                    |f| f.get(0),
                )
                .optional()?;
            let permisos = id.map(|id| self.permisos(id)).transpose()?.unwrap_or_default();
            usuarios.push(UsuarioPermisos { id, nombre: nombre.clone(), plantilla: false, de_este_equipo: true, permisos: permisos.iter().map(|p| p.clave()).collect() });
        }
        let mut consulta = self.con.prepare(
            "SELECT id, nombre_usuario FROM usuarios_sistema WHERE id IN (SELECT usuario_id FROM permisos_usuario) ORDER BY nombre_usuario, id",
        )?;
        let con_permisos: Vec<(i64, String)> = consulta.query_map([], |f| Ok((f.get(0)?, f.get(1)?)))?.collect::<Result<_, _>>()?;
        for (id, nombre) in con_permisos {
            if !usuarios.iter().any(|u| u.id == Some(id)) {
                let permisos = self.permisos(id)?.iter().map(|p| p.clave()).collect();
                usuarios.push(UsuarioPermisos { id: Some(id), nombre, plantilla: false, de_este_equipo: false, permisos });
            }
        }
        Ok(usuarios)
    }

    /// Da o quita un permiso a nombre de `quien` (D21: solo un desarrollador). Nadie se quita a sí
    /// mismo "desarrollador": así siempre queda al menos uno que pueda administrar.
    pub fn cambiar_permiso(&mut self, quien: i64, usuario_id: i64, permiso: Permiso, dar: bool) -> Result<(), ErrorCaja> {
        if !self.tiene_permiso(quien, Permiso::Desarrollador)? {
            return Err(ErrorCaja::SoloDesarrollador);
        }
        if !dar && quien == usuario_id && permiso == Permiso::Desarrollador {
            return Err(ErrorCaja::PropioDesarrollador);
        }
        if dar && Permiso::SOLO_A_MANO.contains(&permiso) {
            let es_plantilla: bool = self.con.query_row(
                "SELECT EXISTS(SELECT 1 FROM usuarios_sistema WHERE id = ?1 AND nombre_usuario = ?2)",
                params![usuario_id, crate::sesiones::USUARIO_PLANTILLA],
                |f| f.get(0),
            )?;
            if es_plantilla {
                return Err(if permiso == Permiso::Desarrollador { ErrorCaja::PlantillaDesarrollador } else { ErrorCaja::PlantillaEditarCodigos });
            }
        }
        if dar { self.otorgar_permiso(usuario_id, permiso)? } else { self.quitar_permiso(usuario_id, permiso)? }
        Ok(())
    }

    // ---- Apertura del cajón (D21, D23) ------------------------------------------------------

    /// Cómo puede abrir el cajón este usuario ahora (botón "Abrir caja", o Intro con el carrito
    /// vacío, que sigue las mismas reglas por D23):
    /// - con "abrir caja sin límite": `Permiso`;
    /// - empleada, si el corte de hoy está sin verificar y no ha usado su apertura desde él:
    ///   `VentanaDiaria` (aunque se haya vendido después: hay que contar el dinero);
    /// - empleada, si hoy todavía no hay ventas ni se usó la ventana diaria: `VentanaDiaria`. Si hoy
    ///   ya hubo un corte, solo cuenta lo posterior al último: el corte renueva la ventana (tras él
    ///   se vuelve a contar el dinero desde cero);
    /// - en cualquier otro caso (también sin ningún permiso de caja, D23): `Codigo`.
    pub fn como_abrir(&self, usuario_id: i64, hoy: &str) -> Result<Autorizacion, ErrorBase> {
        let permisos = self.permisos(usuario_id)?;
        if permisos.contains(&Permiso::AbrirCajaSinLimite) {
            return Ok(Autorizacion::Permiso);
        }
        if permisos.contains(&Permiso::Empleada) {
            // Un corte sin verificar: una apertura para contar el dinero, aunque ya se haya vendido
            // después (lo esperado al verificar incluye ese efectivo).
            if let Some(corte) = self.corte_de_hoy(hoy)?.filter(|c| c.verificacion.is_none()) {
                let usada: i64 = self.con.query_row(
                    "SELECT count(*) FROM aperturas_caja WHERE autorizacion = 'ventana_diaria'
                     AND COALESCE(evento_id, 0) > (SELECT ultimo_evento_id FROM cortes_caja WHERE id = ?1)",
                    params![corte.id],
                    |f| f.get(0),
                )?;
                if usada == 0 {
                    return Ok(Autorizacion::VentanaDiaria);
                }
            }
            // Lo que ya existía al hacer el último corte de hoy queda antes de él (0, 0: sin corte).
            let (ultima_venta, ultimo_evento): (i64, i64) = self
                .con
                .query_row(
                    "SELECT ultima_venta_id, ultimo_evento_id FROM cortes_caja WHERE fecha = ?1 ORDER BY id DESC LIMIT 1",
                    params![hoy],
                    |f| Ok((f.get(0)?, f.get(1)?)),
                )
                .optional()?
                .unwrap_or((0, 0));
            let ventas: i64 =
                self.con.query_row("SELECT count(*) FROM ventas WHERE fecha = ?1 AND id > ?2", params![hoy, ultima_venta], |f| f.get(0))?;
            let ventana_usada: i64 = self.con.query_row(
                "SELECT count(*) FROM aperturas_caja WHERE fecha = ?1 AND autorizacion = 'ventana_diaria' AND COALESCE(evento_id, 0) > ?2",
                params![hoy, ultimo_evento],
                |f| f.get(0),
            )?;
            if ventas == 0 && ventana_usada == 0 {
                return Ok(Autorizacion::VentanaDiaria);
            }
        }
        Ok(Autorizacion::Codigo)
    }

    /// Deja constancia de una apertura que YA ocurrió: un evento "APERTURA DE CAJA" en el historial
    /// (lo que se ve en VENTAS REALIZADAS, como en la v2) y su fila en `aperturas_caja` con cómo se
    /// autorizó. Nunca guarda el código. Devuelve el id de la apertura.
    pub fn registrar_apertura(
        &mut self,
        autorizacion: Autorizacion,
        venta_id: Option<i64>,
        momento: &Momento,
        sesion_id: Option<i64>,
    ) -> Result<i64, ErrorBase> {
        let tx = self.con.transaction()?;
        tx.execute(
            "INSERT INTO eventos_especiales (fecha, hora, evento, detalle, sesion_id) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![momento.fecha, momento.hora, EVENTO_APERTURA, autorizacion.detalle(), sesion_id],
        )?;
        let evento_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO aperturas_caja (fecha, hora, sesion_id, autorizacion, venta_id, evento_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![momento.fecha, momento.hora, sesion_id, autorizacion.clave(), venta_id, evento_id],
        )?;
        let apertura_id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(apertura_id)
    }

    /// Las aperturas del cajón de un día completo, en orden. Sale de los eventos "APERTURA DE CAJA"
    /// (así entran también las de la v2) con su fila de `aperturas_caja`, si la tiene.
    pub fn aperturas_del_dia(&self, fecha: &str) -> Result<Vec<AperturaDelDia>, ErrorBase> {
        let mut consulta = self.con.prepare(
            "SELECT e.fecha, e.hora, a.autorizacion, e.detalle, u.nombre_usuario,
                    (SELECT sum(i.subtotal) FROM venta_items i WHERE i.venta_id = a.venta_id)
             FROM eventos_especiales e
             LEFT JOIN aperturas_caja a ON a.evento_id = e.id
             LEFT JOIN sesiones_sistema s ON s.id = COALESCE(a.sesion_id, e.sesion_id)
             LEFT JOIN usuarios_sistema u ON u.id = s.usuario_id
             WHERE e.fecha = ?1 AND e.evento = ?2
             ORDER BY e.hora, e.id",
        )?;
        let filas = consulta.query_map(params![fecha, EVENTO_APERTURA], |f| {
            Ok(AperturaDelDia {
                fecha: f.get(0)?,
                hora: f.get(1)?,
                causa: f.get(2)?,
                detalle: f.get(3)?,
                usuario: f.get(4)?,
                total_venta: f.get(5)?,
            })
        })?;
        Ok(filas.collect::<Result<_, _>>()?)
    }

    // ---- Códigos de caja (D20, D21; reserva desde el esquema 4) --------------------------------

    fn uso(en: Option<String>, usuario: Option<String>) -> Option<UsoCodigo> {
        en.map(|en| UsoCodigo { en, usuario })
    }

    /// Cuántos códigos quedan y cuándo se usó el último.
    pub fn estado_codigos(&self) -> Result<EstadoCodigos, ErrorBase> {
        let disponibles: i64 = self.con.query_row(
            "SELECT count(*) FROM codigos_caja WHERE usado_en IS NULL AND retirado_en IS NULL",
            [],
            |f| f.get(0),
        )?;
        let ultimo_uso = self
            .con
            .query_row(
                "SELECT c.usado_en, u.nombre_usuario FROM codigos_caja c
                 LEFT JOIN sesiones_sistema s ON s.id = c.usado_sesion_id
                 LEFT JOIN usuarios_sistema u ON u.id = s.usuario_id
                 WHERE c.usado_en IS NOT NULL ORDER BY c.usado_en DESC, c.id DESC LIMIT 1",
                [],
                |f| Ok(Self::uso(f.get(0)?, f.get(1)?)),
            )
            .optional()?
            .flatten();
        Ok(EstadoCodigos { disponibles, ultimo_uso })
    }

    /// La reserva: los disponibles y los últimos `historial` usados o retirados, más recientes
    /// primero. Solo para quien tiene "abrir caja sin límite".
    pub fn codigos_caja(&self, usuario_id: i64, historial: u32) -> Result<Vec<CodigoCaja>, ErrorCaja> {
        if !self.tiene_permiso(usuario_id, Permiso::AbrirCajaSinLimite)? {
            return Err(ErrorCaja::SinPermisoParaElCodigo);
        }
        let mut consulta = self.con.prepare(
            "SELECT * FROM (
                 SELECT c.id, c.creado_en, uc.nombre_usuario, c.usado_en, uu.nombre_usuario, c.retirado_en, ur.nombre_usuario,
                        (c.usado_en IS NULL AND c.retirado_en IS NULL) AS disponible,
                        COALESCE(c.usado_en, c.retirado_en, c.creado_en) AS momento
                 FROM codigos_caja c
                 LEFT JOIN sesiones_sistema sc ON sc.id = c.creado_sesion_id LEFT JOIN usuarios_sistema uc ON uc.id = sc.usuario_id
                 LEFT JOIN sesiones_sistema su ON su.id = c.usado_sesion_id LEFT JOIN usuarios_sistema uu ON uu.id = su.usuario_id
                 LEFT JOIN sesiones_sistema sr ON sr.id = c.retirado_sesion_id LEFT JOIN usuarios_sistema ur ON ur.id = sr.usuario_id
             )
             WHERE disponible OR id IN (
                 SELECT id FROM codigos_caja WHERE usado_en IS NOT NULL OR retirado_en IS NOT NULL
                 ORDER BY COALESCE(usado_en, retirado_en) DESC, id DESC LIMIT ?1)
             ORDER BY disponible DESC, momento DESC, id DESC",
        )?;
        let filas = consulta.query_map(params![historial], |f| {
            Ok(CodigoCaja {
                id: f.get(0)?,
                creado_en: f.get(1)?,
                creado_por: f.get(2)?,
                usado: Self::uso(f.get(3)?, f.get(4)?),
                retirado: Self::uso(f.get(5)?, f.get(6)?),
            })
        })?;
        Ok(filas.collect::<Result<_, _>>()?)
    }

    /// Agrega un código a la reserva. Solo un usuario con "abrir caja sin límite". Se guarda como
    /// hash con una sal nueva; queda disponible para un uso. No se repite uno ya disponible.
    pub fn agregar_codigo(&mut self, usuario_id: i64, codigo: &str, momento: &Momento, sesion_id: Option<i64>) -> Result<i64, ErrorCaja> {
        if !self.tiene_permiso(usuario_id, Permiso::AbrirCajaSinLimite)? {
            return Err(ErrorCaja::SinPermisoParaElCodigo);
        }
        let codigo = codigo.trim();
        if codigo.chars().count() < LARGO_MINIMO_CODIGO {
            return Err(ErrorCaja::CodigoCorto(LARGO_MINIMO_CODIGO));
        }
        if self.buscar_codigo_caja(codigo, true)?.is_some() {
            return Err(ErrorCaja::CodigoRepetido);
        }
        let mut bytes = [0u8; 16];
        fill(&mut bytes).map_err(|e| ErrorCaja::Aleatorio(e.to_string()))?;
        let sal = hex(&bytes);
        self.con.execute(
            "INSERT INTO codigos_caja (hash, sal, creado_en, creado_sesion_id) VALUES (?1, ?2, ?3, ?4)",
            params![hash_codigo(&sal, codigo), sal, format!("{} {}", momento.fecha, momento.hora), sesion_id],
        )?;
        Ok(self.con.last_insert_rowid())
    }

    /// Retira un código disponible (p. ej. porque se filtró): ya no sirve, pero queda en el historial.
    pub fn retirar_codigo(&mut self, usuario_id: i64, id: i64, momento: &Momento, sesion_id: Option<i64>) -> Result<(), ErrorCaja> {
        if !self.tiene_permiso(usuario_id, Permiso::AbrirCajaSinLimite)? {
            return Err(ErrorCaja::SinPermisoParaElCodigo);
        }
        let cambios = self.con.execute(
            "UPDATE codigos_caja SET retirado_en = ?1, retirado_sesion_id = ?2
             WHERE id = ?3 AND usado_en IS NULL AND retirado_en IS NULL",
            params![format!("{} {}", momento.fecha, momento.hora), sesion_id, id],
        )?;
        if cambios == 0 { Err(ErrorCaja::CodigoNoDisponible) } else { Ok(()) }
    }

    /// El id del código que coincide con `codigo`: entre los disponibles, o entre los ya usados.
    fn buscar_codigo_caja(&self, codigo: &str, disponibles: bool) -> Result<Option<i64>, ErrorBase> {
        let filtro = if disponibles { "usado_en IS NULL AND retirado_en IS NULL" } else { "usado_en IS NOT NULL" };
        let mut consulta = self.con.prepare(&format!("SELECT id, hash, sal FROM codigos_caja WHERE {filtro}"))?;
        let filas = consulta.query_map([], |f| Ok((f.get::<_, i64>(0)?, f.get::<_, String>(1)?, f.get::<_, String>(2)?)))?;
        let mut encontrado = None;
        // Se comparan todos (sin cortar en el primero que coincide): no deja adivinar por el tiempo.
        for fila in filas {
            let (id, hash, sal) = fila?;
            if iguales(&hash_codigo(&sal, codigo), &hash) && encontrado.is_none() {
                encontrado = Some(id);
            }
        }
        Ok(encontrado)
    }

    /// El id de un código de caja disponible, sin gastarlo; si no sirve, por qué.
    pub fn codigo_disponible(&self, codigo: &str) -> Result<i64, ErrorCaja> {
        if self.estado_codigos()?.disponibles == 0 {
            return Err(ErrorCaja::SinCodigo);
        }
        match self.buscar_codigo_caja(codigo.trim(), true)? {
            Some(id) => Ok(id),
            None => Err(if self.buscar_codigo_caja(codigo.trim(), false)?.is_some() { ErrorCaja::CodigoUsado } else { ErrorCaja::CodigoIncorrecto }),
        }
    }

    /// Comprueba el código y, si es uno disponible, lo gasta. Uno incorrecto no gasta nada.
    /// Después, el cajón se abre y se llama a `registrar_apertura(Autorizacion::Codigo, …)`.
    pub fn usar_codigo(&mut self, codigo: &str, momento: &Momento, sesion_id: Option<i64>) -> Result<(), ErrorCaja> {
        let id = self.codigo_disponible(codigo)?;
        // Gastarlo solo si nadie lo gastó (o retiró) entre la lectura y ahora.
        let cambios = self.con.execute(
            "UPDATE codigos_caja SET usado_en = ?1, usado_sesion_id = ?2 WHERE id = ?3 AND usado_en IS NULL AND retirado_en IS NULL",
            params![format!("{} {}", momento.fecha, momento.hora), sesion_id, id],
        )?;
        if cambios == 0 { Err(ErrorCaja::CodigoUsado) } else { Ok(()) }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn base_con_usuarios() -> (Base, i64, i64, i64) {
        let mut base = Base::en_memoria_v3().unwrap();
        let alta = |b: &mut Base, n: &str| {
            b.con.execute("INSERT INTO usuarios_sistema (nombre_usuario, sistema_operativo) VALUES (?1, 'Linux')", params![n]).unwrap();
            b.con.last_insert_rowid()
        };
        let duena = alta(&mut base, "nancy");
        let empleada = alta(&mut base, "emilymaya");
        let otro = alta(&mut base, "visita");
        base.otorgar_permiso(duena, Permiso::AbrirCajaSinLimite).unwrap();
        base.otorgar_permiso(empleada, Permiso::Empleada).unwrap();
        (base, duena, empleada, otro)
    }

    fn m(hora: &str) -> Momento {
        Momento::nuevo("2026-11-25", hora)
    }

    #[test]
    fn turno_el_ultimo_que_abre_se_queda() {
        let mut base = Base::en_memoria_v3().unwrap();
        let primera = base.tomar_turno(None, &m("09:00:00")).unwrap();
        assert!(base.turno_vigente(primera).unwrap());
        let segunda = base.tomar_turno(None, &m("09:30:00")).unwrap();
        assert!(!base.turno_vigente(primera).unwrap(), "la primera caja ya no es la vigente");
        assert!(base.turno_vigente(segunda).unwrap());
    }

    #[test]
    fn permisos_se_otorgan_y_se_quitan() {
        let (mut base, duena, _, _) = base_con_usuarios();
        base.otorgar_permiso(duena, Permiso::AbrirCajaSinLimite).unwrap(); // repetido: no duplica
        assert_eq!(base.permisos(duena).unwrap(), vec![Permiso::AbrirCajaSinLimite]);
        base.quitar_permiso(duena, Permiso::AbrirCajaSinLimite).unwrap();
        assert!(base.permisos(duena).unwrap().is_empty());
    }

    #[test]
    fn cada_permiso_se_guarda_y_se_lee() {
        // Que la tabla acepte TODOS los permisos (el CHECK del esquema 2 no conocía "editar_codigos").
        let (mut base, _, _, otro) = base_con_usuarios();
        let dev = {
            base.con.execute("INSERT INTO usuarios_sistema (nombre_usuario, sistema_operativo) VALUES ('dev', 'Linux')", []).unwrap();
            base.con.last_insert_rowid()
        };
        base.otorgar_permiso(dev, Permiso::Desarrollador).unwrap();
        for permiso in Permiso::TODOS {
            base.cambiar_permiso(dev, otro, permiso, true).unwrap();
            assert!(base.tiene_permiso(otro, permiso).unwrap(), "no se guardó {}", permiso.clave());
        }
        let mut todos = base.permisos(otro).unwrap();
        todos.sort_by_key(|p| p.clave());
        assert_eq!(todos.len(), Permiso::TODOS.len());
        base.cambiar_permiso(dev, otro, Permiso::EditarCodigos, false).unwrap();
        assert!(!base.tiene_permiso(otro, Permiso::EditarCodigos).unwrap());
    }

    #[test]
    fn solo_un_desarrollador_cambia_permisos_y_no_se_quita_el_suyo() {
        let (mut base, duena, empleada, otro) = base_con_usuarios();
        assert!(matches!(base.cambiar_permiso(duena, otro, Permiso::Empleada, true), Err(ErrorCaja::SoloDesarrollador)));
        assert!(base.permisos(otro).unwrap().is_empty());
        base.otorgar_permiso(otro, Permiso::Desarrollador).unwrap();
        base.cambiar_permiso(otro, empleada, Permiso::Empleada, false).unwrap();
        assert!(base.permisos(empleada).unwrap().is_empty());
        assert!(matches!(base.cambiar_permiso(otro, otro, Permiso::Desarrollador, false), Err(ErrorCaja::PropioDesarrollador)));
        assert_eq!(base.permisos(otro).unwrap(), vec![Permiso::Desarrollador]);
        // Otro desarrollador sí se lo puede quitar.
        base.cambiar_permiso(otro, duena, Permiso::Desarrollador, true).unwrap();
        base.cambiar_permiso(duena, otro, Permiso::Desarrollador, false).unwrap();
        assert!(base.permisos(otro).unwrap().is_empty());
    }

    #[test]
    fn un_usuario_nuevo_recibe_los_permisos_de_la_plantilla_menos_desarrollador() {
        let (mut base, _, _, otro) = base_con_usuarios();
        base.otorgar_permiso(otro, Permiso::Desarrollador).unwrap();
        let plantilla: i64 = base.con.query_row("SELECT id FROM usuarios_sistema WHERE nombre_usuario = '__default__'", [], |f| f.get(0)).unwrap();
        base.cambiar_permiso(otro, plantilla, Permiso::Empleada, true).unwrap();
        assert!(matches!(base.cambiar_permiso(otro, plantilla, Permiso::Desarrollador, true), Err(ErrorCaja::PlantillaDesarrollador)));
        assert!(matches!(base.cambiar_permiso(otro, plantilla, Permiso::EditarCodigos, true), Err(ErrorCaja::PlantillaEditarCodigos)));
        // Aunque alguien los pusiera a mano en la base, no se copian.
        base.otorgar_permiso(plantilla, Permiso::Desarrollador).unwrap();
        base.otorgar_permiso(plantilla, Permiso::EditarCodigos).unwrap();
        let datos = |n: &str| crate::sesiones::DatosUsuario { nombre_usuario: n.into(), ..crate::sesiones::DatosUsuario::del_sistema() };
        let (nueva, es_nueva) = base.asegurar_usuario(&datos("nueva")).unwrap();
        assert!(es_nueva);
        assert_eq!(base.permisos(nueva).unwrap(), vec![Permiso::Empleada]);
        // Un usuario que ya existía no recibe nada al volver a entrar.
        base.quitar_permiso(nueva, Permiso::Empleada).unwrap();
        base.asegurar_usuario(&datos("nueva")).unwrap();
        assert!(base.permisos(nueva).unwrap().is_empty());
        let lista = base.usuarios_permisos(&[], &datos("x")).unwrap();
        assert!(lista[0].plantilla && lista[0].id == Some(plantilla));
    }

    #[test]
    fn un_homonimo_de_otra_pc_no_es_el_usuario_de_este_equipo() {
        let (mut base, ajena, empleada, _) = base_con_usuarios(); // sin nombre_equipo: de otra PC
        let datos = crate::sesiones::DatosUsuario::del_sistema();
        let equipo = vec!["nancy".to_string()];
        let lista: Vec<_> = base.usuarios_permisos(&equipo, &datos).unwrap().into_iter().filter(|u| !u.plantilla).collect();
        assert_eq!((lista[0].id, lista[0].de_este_equipo, lista[0].permisos.len()), (None, true, 0));
        let historial: Vec<_> = lista[1..].iter().map(|u| u.id).collect();
        assert_eq!(historial, vec![Some(empleada), Some(ajena)]);
        let (propia, _) = base.usuario_de_este_equipo("nancy").unwrap();
        assert_ne!(propia, ajena);
        assert_eq!(base.usuarios_permisos(&equipo, &datos).unwrap()[1].id, Some(propia));
    }

    #[test]
    fn reglas_para_abrir_el_cajon() {
        let (mut base, duena, empleada, otro) = base_con_usuarios();
        let hoy = "2026-11-25";
        assert_eq!(base.como_abrir(duena, hoy).unwrap(), Autorizacion::Permiso);
        assert_eq!(base.como_abrir(otro, hoy).unwrap(), Autorizacion::Codigo, "sin permisos de caja: código (D23)");
        // La empleada: una vez al día antes de la primera venta (sin cortes ese día).
        assert_eq!(base.como_abrir(empleada, hoy).unwrap(), Autorizacion::VentanaDiaria);
        base.registrar_apertura(Autorizacion::VentanaDiaria, None, &m("08:55:00"), None).unwrap();
        assert_eq!(base.como_abrir(empleada, hoy).unwrap(), Autorizacion::Codigo, "la ventana diaria ya se usó");
        // Otro día vuelve a tener su ventana… salvo que ya haya ventas ese día.
        assert_eq!(base.como_abrir(empleada, "2026-11-26").unwrap(), Autorizacion::VentanaDiaria);
        base.con.execute("INSERT INTO ventas (fecha, hora, total, recibido, cambio) VALUES ('2026-11-26', '08:00:00', 1, 1, 0)", []).unwrap();
        assert_eq!(base.como_abrir(empleada, "2026-11-26").unwrap(), Autorizacion::Codigo, "ya hubo una venta");
        // La dueña siempre.
        assert_eq!(base.como_abrir(duena, "2026-11-26").unwrap(), Autorizacion::Permiso);
        // Un corte renueva la ventana: tras él se cuenta el dinero desde cero…
        let cambio = [crate::corte::PiezaCambio { tipo: "BILLETE".into(), denominacion: 500.0, cantidad: 1 }];
        base.registrar_corte(&cambio, &Momento::nuevo("2026-11-26", "14:00:00"), None).unwrap();
        assert_eq!(base.como_abrir(empleada, "2026-11-26").unwrap(), Autorizacion::VentanaDiaria, "después del corte");
        base.registrar_apertura(Autorizacion::VentanaDiaria, None, &Momento::nuevo("2026-11-26", "14:05:00"), None).unwrap();
        assert_eq!(base.como_abrir(empleada, "2026-11-26").unwrap(), Autorizacion::Codigo, "una sola vez por corte");
        // …y otro corte la renueva otra vez, aunque se venda antes de verificarlo (hay que contar)…
        base.registrar_corte(&cambio, &Momento::nuevo("2026-11-26", "18:00:00"), None).unwrap();
        base.con.execute("INSERT INTO ventas (fecha, hora, total, recibido, cambio) VALUES ('2026-11-26', '18:10:00', 1, 1, 0)", []).unwrap();
        assert_eq!(base.como_abrir(empleada, "2026-11-26").unwrap(), Autorizacion::VentanaDiaria, "corte sin verificar");
        // …pero ya verificado y con ventas después, con código.
        let corte = base.corte_de_hoy("2026-11-26").unwrap().unwrap().id;
        base.verificar_corte(corte, 501.0, &Momento::nuevo("2026-11-26", "18:20:00"), None).unwrap();
        assert_eq!(base.como_abrir(empleada, "2026-11-26").unwrap(), Autorizacion::Codigo, "verificado y ya hubo una venta");
        // Un corte de otro día no renueva la de hoy.
        assert_eq!(base.como_abrir(empleada, "2026-11-25").unwrap(), Autorizacion::Codigo);
    }

    #[test]
    fn una_apertura_queda_en_el_historial_y_en_el_registro() {
        let (mut base, _, _, _) = base_con_usuarios();
        let id = base.registrar_apertura(Autorizacion::Codigo, None, &m("10:00:00"), None).unwrap();
        let (autorizacion, evento): (String, String) = base
            .con
            .query_row(
                "SELECT a.autorizacion, e.evento FROM aperturas_caja a JOIN eventos_especiales e ON e.id = a.evento_id WHERE a.id = ?1",
                params![id],
                |f| Ok((f.get(0)?, f.get(1)?)),
            )
            .unwrap();
        assert_eq!((autorizacion.as_str(), evento.as_str()), ("codigo", EVENTO_APERTURA));
        let filas = base.ventas_del_dia("2026-11-25", false).unwrap();
        assert_eq!(filas[0].producto, EVENTO_APERTURA, "se ve en VENTAS REALIZADAS como en la v2");
    }

    #[test]
    fn las_aperturas_del_dia_dicen_la_causa_y_quien() {
        let (mut base, duena, _, _) = base_con_usuarios();
        let sesion = base.iniciar_sesion(duena, &m("08:00:00"), None, None).unwrap();
        base.registrar_apertura(Autorizacion::Permiso, None, &m("09:00:00"), Some(sesion)).unwrap();
        let item = crate::carrito::FilaCarrito { producto: "blusa".into(), precio: 150.0, cantidad: 2, subtotal: 300.0 };
        let venta = base.registrar_venta(&[item], 300.0, 0.0, &m("10:00:00"), Some(sesion)).unwrap().unwrap();
        base.registrar_apertura(Autorizacion::Venta, Some(venta), &m("10:00:00"), Some(sesion)).unwrap();
        // Como las que vienen de la v2: solo el evento, sin fila en `aperturas_caja`.
        base.registrar_evento(EVENTO_APERTURA, Some("Se abrió la caja desde el botón de la hoja."), &m("11:00:00"), None).unwrap();
        base.registrar_evento("CORTE DE CAJA", None, &m("12:00:00"), None).unwrap();
        let a = base.aperturas_del_dia("2026-11-25").unwrap();
        assert_eq!(a.len(), 3, "solo aperturas");
        assert_eq!((a[0].causa.as_deref(), a[0].usuario.as_deref(), a[0].total_venta), (Some("permiso"), Some("nancy"), None));
        assert_eq!((a[1].causa.as_deref(), a[1].total_venta), (Some("venta"), Some(300.0)));
        assert_eq!((a[2].causa.as_deref(), a[2].usuario.as_deref()), (None, None));
        assert!(base.aperturas_del_dia("2026-11-26").unwrap().is_empty());
    }

    #[test]
    fn la_reserva_de_codigos_se_gasta_de_uno_en_uno_y_no_guarda_el_texto() {
        let (mut base, duena, empleada, _) = base_con_usuarios();
        assert_eq!(base.estado_codigos().unwrap(), EstadoCodigos { disponibles: 0, ultimo_uso: None });
        assert!(matches!(base.usar_codigo("1234", &m("10:00:00"), None), Err(ErrorCaja::SinCodigo)));
        assert!(matches!(base.agregar_codigo(empleada, "1234", &m("10:00:00"), None), Err(ErrorCaja::SinPermisoParaElCodigo)));
        assert!(matches!(base.codigos_caja(empleada, 10), Err(ErrorCaja::SinPermisoParaElCodigo)));
        assert!(matches!(base.agregar_codigo(duena, "12", &m("10:00:00"), None), Err(ErrorCaja::CodigoCorto(4))));
        base.agregar_codigo(duena, " qz59 ", &m("10:00:00"), None).unwrap();
        let segundo = base.agregar_codigo(duena, "wy85", &m("10:00:01"), None).unwrap();
        let tercero = base.agregar_codigo(duena, "vx96", &m("10:00:02"), None).unwrap();
        assert!(matches!(base.agregar_codigo(duena, "wy85", &m("10:00:03"), None), Err(ErrorCaja::CodigoRepetido)));
        assert_eq!(base.estado_codigos().unwrap().disponibles, 3);
        let guardado: String = base.con.query_row("SELECT group_concat(hash || sal) FROM codigos_caja", [], |f| f.get(0)).unwrap();
        assert!(!guardado.contains("qz59") && !guardado.contains("wy85"), "los códigos no se guardan en texto");
        // Uno incorrecto no gasta nada; uno correcto gasta solo ese.
        assert!(matches!(base.usar_codigo("0000", &m("10:05:00"), None), Err(ErrorCaja::CodigoIncorrecto)));
        let sesion = base.iniciar_sesion(empleada, &m("09:00:00"), None, None).unwrap();
        base.usar_codigo("wy85", &m("10:06:00"), Some(sesion)).unwrap();
        let estado = base.estado_codigos().unwrap();
        assert_eq!(estado.disponibles, 2);
        assert_eq!(estado.ultimo_uso.unwrap().en, "2026-11-25 10:06:00");
        assert!(matches!(base.usar_codigo("wy85", &m("10:07:00"), None), Err(ErrorCaja::CodigoUsado)));
        // Retirar uno: ya no sirve y queda en el historial.
        base.retirar_codigo(duena, tercero, &m("10:08:00"), None).unwrap();
        assert!(matches!(base.retirar_codigo(duena, segundo, &m("10:08:30"), None), Err(ErrorCaja::CodigoNoDisponible)));
        assert!(matches!(base.usar_codigo("vx96", &m("10:09:00"), None), Err(ErrorCaja::CodigoIncorrecto)));
        let lista = base.codigos_caja(duena, 10).unwrap();
        assert_eq!(lista.len(), 3);
        assert!(lista[0].usado.is_none() && lista[0].retirado.is_none(), "primero los disponibles");
        assert!(lista.iter().any(|c| c.id == tercero && c.retirado.is_some()));
        assert!(lista.iter().any(|c| c.id == segundo && c.usado.is_some()));
        base.usar_codigo("qz59", &m("10:10:00"), None).unwrap();
        assert!(matches!(base.usar_codigo("qz59", &m("10:11:00"), None), Err(ErrorCaja::SinCodigo)));
    }
}
