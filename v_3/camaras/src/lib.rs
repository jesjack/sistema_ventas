//! Cámaras de la caja V3 (fase 5). Ver `v_3/docs/camaras_v3.md`.
//!
//! Todo acceso al DVR pasa por [`embudo::Embudo`]: es el único que tiene el transporte y decide
//! cuándo y cuántas conexiones se abren. Los límites, con su origen, están en [`limites`].

pub mod credenciales;
pub mod dvr;
pub mod embudo;
pub mod exportar;
pub mod grabaciones;
pub mod http;
pub mod informe;
pub mod limites;
pub mod servidor;
pub mod vivo;
