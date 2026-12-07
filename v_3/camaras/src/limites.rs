//! Límites del DVR (Dahua XVR51xxHS-S2, gama baja: un SoC y Ethernet de 100 Mbps), medidos con la
//! v2. Las fuentes están en `v_2/camera_viewer/informes/` y en las constantes de la v2 que se citan.
//! Pasarse de ellos lo deja sin responder, incluso a otros clientes, hasta reiniciarlo.

use std::time::Duration;

/// Los límites con que trabaja un embudo. Los reales son [`Limites::DVR`]; las pruebas usan unos
/// más cortos para no esperar segundos.
#[derive(Debug, Clone, Copy)]
pub struct Limites {
    /// Sesiones en vivo a la vez: una por canal (4 canales).
    pub vivos: usize,
    /// Entre el fin de un intento de conexión en vivo y el siguiente
    /// (`CONNECTION_SERIALIZATION_GAP`, `dvr_client.py`): abrir los 4 a la vez lo tumbaba.
    pub pausa_entre_conexiones: Duration,
    /// Descargas a la vez (`MAX_CONCURRENT_DOWNLOADS`): 3 `loadfile` van bien, 4 fallan.
    pub descargas: usize,
    /// Pausa tras cada descarga antes de que ese lugar tome otra (`POST_DOWNLOAD_GAP`).
    pub pausa_tras_descarga: Duration,
    /// Tras cerrar el vivo, antes de la primera descarga (`LIVE_TO_RECORDINGS_SETTLE`).
    pub reposo_tras_vivo: Duration,
    /// Cuánto espera el vivo a que terminen las descargas en curso (`LIVE_LEASE_WAIT`).
    pub espera_vivo: Duration,
    /// Consultas ligeras (CGI de texto) a la vez, en su propio carril (`LIGHT_THREADS`).
    pub consultas: usize,
    /// Intentos de una descarga o consulta, y la pausa entre ellos (`LIGHT_MAX_ATTEMPTS`,
    /// `LIGHT_RETRY_DELAY`, `DOWNLOAD_RETRY_DELAY`).
    pub intentos: u32,
    pub pausa_entre_intentos: Duration,
    /// Una descarga que tarda más que esto, o un intento que falla tras tardar más que esto, es
    /// señal de que el DVR se está ahogando: no se reintenta y las descargas y consultas esperan
    /// `respiro` antes de seguir (el vivo no). El 2026-12-07 se trabó tras varios minutos de
    /// bloques de casi un minuto y reintentos seguidos.
    pub lento: Duration,
    pub respiro: Duration,
    /// Cada cuánto revisa una espera si la cancelaron.
    pub sondeo: Duration,
}

impl Limites {
    pub const DVR: Limites = Limites {
        vivos: 4,
        pausa_entre_conexiones: Duration::from_millis(1500),
        descargas: 2,
        pausa_tras_descarga: Duration::from_secs(1),
        reposo_tras_vivo: Duration::from_millis(1500),
        espera_vivo: Duration::from_secs(60),
        consultas: 2,
        intentos: 3,
        pausa_entre_intentos: Duration::from_secs(1),
        lento: Duration::from_secs(15),
        respiro: Duration::from_secs(60),
        sondeo: Duration::from_millis(200),
    };
}

impl Default for Limites {
    fn default() -> Self {
        Limites::DVR
    }
}
