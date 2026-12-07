//! El embudo: el único camino hacia el DVR (diseño en `v_3/docs/camaras_v3.md` §4, sobre el de la
//! v2: `download_manager.py`, `light_query_manager.py`, `dvr_client.py`).
//!
//! Tres carriles, y ninguno presta lugares a otro:
//! - **Vivo** ([`Embudo::vivo`]): cada sesión es una [`Concesion`]; al soltarla se cierra. Como
//!   máximo `Limites::vivos`, abiertas DE UNA EN UNA con `pausa_entre_conexiones` entre el fin de
//!   un intento y el siguiente. Desde que se pide, no arranca ninguna descarga nueva, y no se abre
//!   hasta que terminen las que ya corrían: con el vivo abierto las descargas fallan y degradan al
//!   DVR (v2, Adenda 6).
//! - **Descargas** ([`Embudo::descargar`]): cola por prioridad, `Limites::descargas` a la vez,
//!   reintentos, y una pausa de cortesía tras cada una (también si se canceló). Tras cerrar el
//!   vivo, esperan `reposo_tras_vivo`.
//! - **Consultas** ([`Embudo::consultar`]): CGI de texto, su propio carril y su cola.
//!
//! El transporte (HTTP con digest y RTSP) solo lo toca el embudo: las descargas y consultas son
//! funciones que reciben `&T` dentro de su turno.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::limites::Limites;

/// Lo que sabe hacer el DVR. Las descargas y consultas se hacen dentro de las funciones que se le
/// pasan al embudo; abrir el vivo lo hace el embudo mismo.
pub trait Transporte: Send + Sync + 'static {
    /// Una sesión en vivo abierta; al soltarla se cierra.
    type Vivo: Send + 'static;
    fn abrir_vivo(&self, canal: u8) -> Result<Self::Vivo, String>;
}

/// Menor = más urgente. Una de más prioridad que llega mientras otra espera en la cola le gana el
/// turno; una que ya corre no se interrumpe (como `DownloadPriority` de la v2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Prioridad {
    /// Alguien espera este bloque ahora mismo.
    Interactiva = 0,
    /// El siguiente bloque de un canal que ya se reproduce.
    Adelanto = 1,
    /// Un clip que el usuario pidió guardar.
    Exportar = 2,
    /// Exportar horas o días: nunca le gana a lo de arriba.
    Fondo = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PrioridadConsulta {
    Usuario = 0,
    Periodica = 1,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorEmbudo {
    /// Quien la pidió la canceló antes de que terminara.
    Cancelada,
    /// El vivo no pudo empezar a tiempo: había descargas que no terminaban o ya estaban todas las
    /// sesiones abiertas. No se abrió nada.
    Ocupado,
    /// El DVR falló (tras los reintentos, si los hay).
    Dvr(String),
}

impl fmt::Display for ErrorEmbudo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErrorEmbudo::Cancelada => write!(f, "Cancelada."),
            ErrorEmbudo::Ocupado => write!(f, "El DVR está ocupado; vuelve a intentar en un momento."),
            ErrorEmbudo::Dvr(e) => write!(f, "El DVR no respondió bien: {e}"),
        }
    }
}

impl std::error::Error for ErrorEmbudo {}

/// Cómo está el embudo, para mostrarlo ("Descargando…", "En pausa por el vivo").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Resumen {
    pub descargas_en_curso: usize,
    pub descargas_en_cola: usize,
    pub consultas_en_curso: usize,
    pub consultas_en_cola: usize,
    pub vivos_abiertos: usize,
    /// Pedidos de vivo (abiertos o esperando): mientras haya, las descargas esperan.
    pub vivos_pedidos: usize,
}

#[derive(Default)]
struct Estado {
    siguiente: u64,
    cola_descargas: BinaryHeap<Reverse<(u8, u64)>>,
    descargas_en_curso: usize,
    cola_consultas: BinaryHeap<Reverse<(u8, u64)>>,
    consultas_en_curso: usize,
    vivos_abiertos: usize,
    vivos_pedidos: usize,
    abriendo_vivo: bool,
    fin_ultima_conexion: Option<Instant>,
    fin_ultimo_vivo: Option<Instant>,
    /// Hasta cuándo descargas y consultas esperan, para que el DVR se recupere (ver `Limites::lento`).
    respiro_hasta: Option<Instant>,
}

struct Interno<T: Transporte> {
    dvr: T,
    limites: Limites,
    estado: Mutex<Estado>,
    cambio: Condvar,
}

/// El único dueño del transporte. Se clona barato (todos los clones son el mismo embudo).
pub struct Embudo<T: Transporte> {
    interno: Arc<Interno<T>>,
}

/// Referencia que no mantiene vivo al embudo: sirve para recuperarlo si alguien aún lo usa.
pub struct EmbudoDebil<T: Transporte>(std::sync::Weak<Interno<T>>);

impl<T: Transporte> EmbudoDebil<T> {
    /// El embudo, si alguna operación todavía lo tiene vivo.
    pub fn recuperar(&self) -> Option<Embudo<T>> {
        self.0.upgrade().map(|interno| Embudo { interno })
    }
}

impl<T: Transporte> Embudo<T> {
    pub fn debil(&self) -> EmbudoDebil<T> {
        EmbudoDebil(Arc::downgrade(&self.interno))
    }
}

impl<T: Transporte> Clone for Embudo<T> {
    fn clone(&self) -> Self {
        Embudo { interno: Arc::clone(&self.interno) }
    }
}

fn ya_paso(desde: Option<Instant>, pausa: Duration) -> bool {
    desde.is_none_or(|t| t.elapsed() >= pausa)
}

fn sin_respiro(e: &Estado) -> bool {
    e.respiro_hasta.is_none_or(|t| Instant::now() >= t)
}

fn quitar(cola: &mut BinaryHeap<Reverse<(u8, u64)>>, turno: u64) {
    cola.retain(|Reverse((_, t))| *t != turno);
}

fn es_el_siguiente(cola: &BinaryHeap<Reverse<(u8, u64)>>, turno: u64) -> bool {
    cola.peek().is_some_and(|Reverse((_, t))| *t == turno)
}

impl<T: Transporte> Embudo<T> {
    pub fn nuevo(dvr: T, limites: Limites) -> Self {
        Embudo { interno: Arc::new(Interno { dvr, limites, estado: Mutex::new(Estado::default()), cambio: Condvar::new() }) }
    }

    pub fn limites(&self) -> Limites {
        self.interno.limites
    }

    pub fn resumen(&self) -> Resumen {
        let e = self.bloquear();
        Resumen {
            descargas_en_curso: e.descargas_en_curso,
            descargas_en_cola: e.cola_descargas.len(),
            consultas_en_curso: e.consultas_en_curso,
            consultas_en_cola: e.cola_consultas.len(),
            vivos_abiertos: e.vivos_abiertos,
            vivos_pedidos: e.vivos_pedidos,
        }
    }

    fn bloquear(&self) -> MutexGuard<'_, Estado> {
        // Un pánico dentro de una sección crítica no deja el estado a medias (solo hay contadores),
        // así que se sigue con él antes que dejar a la caja sin cámaras.
        self.interno.estado.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Espera (soltando el candado) hasta que `listo` se cumpla, o la cancelen, o venza `hasta`.
    fn esperar<'a>(
        &'a self,
        mut e: MutexGuard<'a, Estado>,
        cancelar: &AtomicBool,
        hasta: Option<Instant>,
        listo: impl Fn(&Estado) -> bool,
    ) -> (MutexGuard<'a, Estado>, Result<(), ErrorEmbudo>) {
        loop {
            if listo(&e) {
                return (e, Ok(()));
            }
            if cancelar.load(Ordering::Relaxed) {
                return (e, Err(ErrorEmbudo::Cancelada));
            }
            if hasta.is_some_and(|h| Instant::now() >= h) {
                return (e, Err(ErrorEmbudo::Ocupado));
            }
            // Las pausas dependen del reloj, no de un aviso: se vuelve a mirar cada `sondeo`.
            e = self.interno.cambio.wait_timeout(e, self.interno.limites.sondeo).map(|(g, _)| g).unwrap_or_else(|p| p.into_inner().0);
        }
    }

    /// Descargas y consultas esperan `respiro` (si no esperaban ya).
    fn dar_respiro(&self, que: &str) {
        let l = self.interno.limites;
        let mut e = self.bloquear();
        if sin_respiro(&e) {
            log::info!("embudo: {que} lenta o fallida: descargas y consultas en pausa {:.0} s para que el DVR se recupere", l.respiro.as_secs_f32());
        }
        e.respiro_hasta = Some(Instant::now() + l.respiro);
    }

    fn reintentar<R>(&self, cancelar: &AtomicBool, lento: Duration, mut hacer: impl FnMut(&T) -> Result<R, String>) -> (Result<R, ErrorEmbudo>, u32) {
        let l = self.interno.limites;
        let mut ultimo = String::new();
        for intento in 1..=l.intentos.max(1) {
            if cancelar.load(Ordering::Relaxed) {
                return (Err(ErrorEmbudo::Cancelada), intento - 1);
            }
            let empezo = Instant::now();
            match hacer(&self.interno.dvr) {
                Ok(r) => return (Ok(r), intento),
                Err(e) => ultimo = e,
            }
            // Falló tras tardar mucho: el DVR se está ahogando; reintentar enseguida lo empeora.
            if empezo.elapsed() > lento {
                return (Err(ErrorEmbudo::Dvr(ultimo)), intento);
            }
            if intento < l.intentos {
                std::thread::sleep(l.pausa_entre_intentos);
            }
        }
        (Err(ErrorEmbudo::Dvr(ultimo)), l.intentos.max(1))
    }

    /// Una descarga de grabación. `hacer` corre dentro de su turno (y se repite en cada intento).
    pub fn descargar<R>(&self, prioridad: Prioridad, cancelar: &AtomicBool, hacer: impl FnMut(&T) -> Result<R, String>) -> Result<R, ErrorEmbudo> {
        let l = self.interno.limites;
        let pedida = Instant::now();
        let mut e = self.bloquear();
        let turno = e.siguiente;
        e.siguiente += 1;
        e.cola_descargas.push(Reverse((prioridad as u8, turno)));
        let (mut e, listo) = self.esperar(e, cancelar, None, |e| {
            es_el_siguiente(&e.cola_descargas, turno)
                && e.descargas_en_curso < l.descargas
                && e.vivos_pedidos == 0
                && ya_paso(e.fin_ultimo_vivo, l.reposo_tras_vivo)
                && sin_respiro(e)
        });
        quitar(&mut e.cola_descargas, turno);
        if let Err(error) = listo {
            drop(e);
            self.interno.cambio.notify_all();
            return Err(error);
        }
        e.descargas_en_curso += 1;
        drop(e);
        self.interno.cambio.notify_all();

        let empezo = Instant::now();
        // Los trozos de exportar son de 2 min (4 bloques): su "lento" es mayor.
        let lento = if prioridad == Prioridad::Exportar { l.lento * 3 } else { l.lento };
        let (resultado, intentos) = self.reintentar(cancelar, lento, hacer);
        let lenta = empezo.elapsed() > lento;
        if lenta || matches!(resultado, Err(ErrorEmbudo::Dvr(_))) {
            self.dar_respiro("descarga");
        }
        log::info!(
            "embudo: descarga {prioridad:?} espera {:.1} s, total {:.1} s, intentos {intentos}, {}",
            (empezo - pedida).as_secs_f32(),
            empezo.elapsed().as_secs_f32(),
            match &resultado { Ok(_) => "bien".to_string(), Err(e) => e.to_string() }
        );
        // Cortesía: el lugar sigue ocupado un momento, para que el DVR suelte la sesión.
        std::thread::sleep(l.pausa_tras_descarga);
        self.bloquear().descargas_en_curso -= 1;
        self.interno.cambio.notify_all();
        resultado
    }

    /// Una consulta ligera (búsqueda de clips, días con grabación, datos del equipo), completa.
    pub fn consultar<R>(&self, prioridad: PrioridadConsulta, cancelar: &AtomicBool, hacer: impl FnMut(&T) -> Result<R, String>) -> Result<R, ErrorEmbudo> {
        let l = self.interno.limites;
        let pedida = Instant::now();
        let mut e = self.bloquear();
        let turno = e.siguiente;
        e.siguiente += 1;
        e.cola_consultas.push(Reverse((prioridad as u8, turno)));
        let (mut e, listo) = self.esperar(e, cancelar, None, |e| es_el_siguiente(&e.cola_consultas, turno) && e.consultas_en_curso < l.consultas && sin_respiro(e));
        quitar(&mut e.cola_consultas, turno);
        if let Err(error) = listo {
            drop(e);
            self.interno.cambio.notify_all();
            return Err(error);
        }
        e.consultas_en_curso += 1;
        drop(e);
        self.interno.cambio.notify_all();

        let empezo = Instant::now();
        let (resultado, intentos) = self.reintentar(cancelar, l.lento, hacer);
        // Una consulta lenta es normal con descargas en curso; solo un fallo pide respiro.
        if matches!(resultado, Err(ErrorEmbudo::Dvr(_))) {
            self.dar_respiro("consulta");
        }
        if intentos > 1 || resultado.is_err() || empezo.elapsed() > Duration::from_secs(3) {
            log::info!(
                "embudo: consulta {prioridad:?} espera {:.1} s, total {:.1} s, intentos {intentos}, {}",
                (empezo - pedida).as_secs_f32(),
                empezo.elapsed().as_secs_f32(),
                match &resultado { Ok(_) => "bien".to_string(), Err(e) => e.to_string() }
            );
        }
        self.bloquear().consultas_en_curso -= 1;
        self.interno.cambio.notify_all();
        resultado
    }

    /// Abre la sesión en vivo de un canal. Desde que se pide, las descargas nuevas esperan; se abre
    /// cuando terminan las que corrían, hay lugar y pasó la pausa desde la última conexión.
    pub fn vivo(&self, canal: u8, cancelar: &AtomicBool) -> Result<Concesion<T>, ErrorEmbudo> {
        let l = self.interno.limites;
        let pedida = Instant::now();
        let mut e = self.bloquear();
        e.vivos_pedidos += 1;
        let (mut e, listo) = self.esperar(e, cancelar, Some(pedida + l.espera_vivo), |e| {
            e.descargas_en_curso == 0
                && e.vivos_abiertos < l.vivos
                && !e.abriendo_vivo
                && ya_paso(e.fin_ultima_conexion, l.pausa_entre_conexiones)
        });
        if let Err(error) = listo {
            e.vivos_pedidos -= 1;
            drop(e);
            self.interno.cambio.notify_all();
            log::info!("embudo: vivo canal {canal} no se abrió: {error}");
            return Err(error);
        }
        e.abriendo_vivo = true;
        drop(e);

        let abierto = self.interno.dvr.abrir_vivo(canal);

        let mut e = self.bloquear();
        e.abriendo_vivo = false;
        e.fin_ultima_conexion = Some(Instant::now());
        let resultado = match abierto {
            Ok(sesion) => {
                e.vivos_abiertos += 1;
                Ok(Concesion { sesion: Some(sesion), embudo: self.clone() })
            }
            Err(error) => {
                e.vivos_pedidos -= 1;
                Err(ErrorEmbudo::Dvr(error))
            }
        };
        drop(e);
        self.interno.cambio.notify_all();
        log::info!("embudo: vivo canal {canal} tras {:.1} s: {}", pedida.elapsed().as_secs_f32(), if resultado.is_ok() { "abierto" } else { "falló" });
        resultado
    }
}

/// Una sesión en vivo concedida. Al soltarla, se cierra y el embudo deja pasar lo que esperaba.
pub struct Concesion<T: Transporte> {
    sesion: Option<T::Vivo>,
    embudo: Embudo<T>,
}

impl<T: Transporte> Concesion<T> {
    pub fn sesion(&mut self) -> &mut T::Vivo {
        self.sesion.as_mut().expect("la sesión vive lo que la concesión")
    }
}

impl<T: Transporte> Drop for Concesion<T> {
    fn drop(&mut self) {
        // Primero se cierra la conexión; después se avisa que hay lugar.
        drop(self.sesion.take());
        let mut e = self.embudo.bloquear();
        e.vivos_abiertos -= 1;
        e.vivos_pedidos -= 1;
        e.fin_ultimo_vivo = Some(Instant::now());
        drop(e);
        self.embudo.interno.cambio.notify_all();
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::thread;

    /// Límites cortos: la misma lógica, en milisegundos.
    const RAPIDOS: Limites = Limites {
        vivos: 4,
        pausa_entre_conexiones: Duration::from_millis(30),
        descargas: 2,
        pausa_tras_descarga: Duration::from_millis(10),
        reposo_tras_vivo: Duration::from_millis(30),
        espera_vivo: Duration::from_millis(600),
        consultas: 2,
        intentos: 3,
        pausa_entre_intentos: Duration::from_millis(5),
        lento: Duration::from_millis(200),
        respiro: Duration::from_millis(150),
        sondeo: Duration::from_millis(2),
    };

    /// Un DVR falso que mide lo que el real no aguanta.
    #[derive(Default)]
    struct Falso {
        descargas: AtomicUsize,
        max_descargas: AtomicUsize,
        consultas: AtomicUsize,
        max_consultas: AtomicUsize,
        vivos: Arc<AtomicUsize>,
        max_vivos: AtomicUsize,
        abriendo: AtomicUsize,
        solape_vivo_descarga: AtomicBool,
        aperturas: Mutex<Vec<(Instant, Instant)>>,
        orden: Mutex<Vec<String>>,
    }

    struct VivoFalso(Arc<AtomicUsize>);
    impl Drop for VivoFalso {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn subir(contador: &AtomicUsize, maximo: &AtomicUsize) {
        let n = contador.fetch_add(1, Ordering::SeqCst) + 1;
        maximo.fetch_max(n, Ordering::SeqCst);
    }

    impl Transporte for Falso {
        type Vivo = VivoFalso;
        fn abrir_vivo(&self, _canal: u8) -> Result<VivoFalso, String> {
            assert_eq!(self.abriendo.fetch_add(1, Ordering::SeqCst), 0, "dos conexiones en vivo abriéndose a la vez");
            let inicio = Instant::now();
            if self.descargas.load(Ordering::SeqCst) > 0 {
                self.solape_vivo_descarga.store(true, Ordering::SeqCst);
            }
            thread::sleep(Duration::from_millis(5));
            let n = self.vivos.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_vivos.fetch_max(n, Ordering::SeqCst);
            self.aperturas.lock().unwrap().push((inicio, Instant::now()));
            self.abriendo.fetch_sub(1, Ordering::SeqCst);
            Ok(VivoFalso(Arc::clone(&self.vivos)))
        }
    }

    impl Falso {
        fn descargar(&self, nombre: &str, dura: Duration) -> Result<String, String> {
            subir(&self.descargas, &self.max_descargas);
            if self.vivos.load(Ordering::SeqCst) > 0 {
                self.solape_vivo_descarga.store(true, Ordering::SeqCst);
            }
            self.orden.lock().unwrap().push(nombre.to_string());
            thread::sleep(dura);
            self.descargas.fetch_sub(1, Ordering::SeqCst);
            Ok(nombre.to_string())
        }
    }

    fn embudo() -> Embudo<Falso> {
        Embudo::nuevo(Falso::default(), RAPIDOS)
    }

    static NO: AtomicBool = AtomicBool::new(false);

    #[test]
    fn nunca_mas_de_dos_descargas_a_la_vez() {
        let e = embudo();
        let hilos: Vec<_> = (0..8)
            .map(|i| {
                let e = e.clone();
                thread::spawn(move || e.descargar(Prioridad::Adelanto, &NO, |d| d.descargar(&format!("d{i}"), Duration::from_millis(15))))
            })
            .collect();
        for h in hilos {
            assert!(h.join().unwrap().is_ok());
        }
        assert_eq!(e.interno.dvr.max_descargas.load(Ordering::SeqCst), 2);
        assert_eq!(e.resumen(), Resumen::default());
    }

    #[test]
    fn la_prioridad_gana_el_turno_en_la_cola() {
        let e = embudo();
        // Ocupan los dos lugares.
        let largas: Vec<_> = (0..2)
            .map(|i| {
                let e = e.clone();
                thread::spawn(move || e.descargar(Prioridad::Fondo, &NO, |d| d.descargar(&format!("larga{i}"), Duration::from_millis(80))))
            })
            .collect();
        thread::sleep(Duration::from_millis(20));
        let fondo = {
            let e = e.clone();
            thread::spawn(move || e.descargar(Prioridad::Fondo, &NO, |d| d.descargar("fondo", Duration::from_millis(5))))
        };
        thread::sleep(Duration::from_millis(10));
        let urgente = {
            let e = e.clone();
            thread::spawn(move || e.descargar(Prioridad::Interactiva, &NO, |d| d.descargar("urgente", Duration::from_millis(5))))
        };
        for h in largas.into_iter().chain([fondo, urgente]) {
            h.join().unwrap().unwrap();
        }
        let orden = e.interno.dvr.orden.lock().unwrap().clone();
        let pos = |n: &str| orden.iter().position(|x| x == n).unwrap();
        assert!(pos("urgente") < pos("fondo"), "{orden:?}");
    }

    #[test]
    fn el_vivo_espera_las_descargas_y_las_detiene_mientras_dura() {
        let e = embudo();
        let en_curso: Vec<_> = (0..2)
            .map(|i| {
                let e = e.clone();
                thread::spawn(move || e.descargar(Prioridad::Adelanto, &NO, |d| d.descargar(&format!("antes{i}"), Duration::from_millis(60))))
            })
            .collect();
        thread::sleep(Duration::from_millis(10));
        let mut vivo = e.vivo(1, &NO).expect("se abre al terminar las descargas");
        assert_eq!(e.interno.dvr.descargas.load(Ordering::SeqCst), 0);
        // Con el vivo abierto, una descarga nueva espera en la cola.
        let despues = {
            let e = e.clone();
            thread::spawn(move || e.descargar(Prioridad::Interactiva, &NO, |d| d.descargar("despues", Duration::from_millis(5))))
        };
        thread::sleep(Duration::from_millis(50));
        assert!(!e.interno.dvr.orden.lock().unwrap().contains(&"despues".to_string()));
        assert_eq!(e.resumen().descargas_en_cola, 1);
        let _ = vivo.sesion();
        drop(vivo);
        let cerrado = Instant::now();
        despues.join().unwrap().unwrap();
        assert!(cerrado.elapsed() >= RAPIDOS.reposo_tras_vivo);
        for h in en_curso {
            h.join().unwrap().unwrap();
        }
        assert!(!e.interno.dvr.solape_vivo_descarga.load(Ordering::SeqCst));
    }

    #[test]
    fn como_maximo_cuatro_vivos_abiertos_de_uno_en_uno() {
        let e = embudo();
        let hilos: Vec<_> = (1..=6u8)
            .map(|canal| {
                let e = e.clone();
                thread::spawn(move || {
                    let c = e.vivo(canal, &NO);
                    if c.is_ok() {
                        thread::sleep(Duration::from_millis(400));
                    }
                    c.map(|_| ())
                })
            })
            .collect();
        let resultados: Vec<_> = hilos.into_iter().map(|h| h.join().unwrap()).collect();
        let dvr = &e.interno.dvr;
        assert!(dvr.max_vivos.load(Ordering::SeqCst) <= 4);
        assert!(resultados.iter().filter(|r| r.is_ok()).count() >= 4);
        // Entre el fin de una apertura y el inicio de la siguiente, la pausa completa.
        let mut aperturas = dvr.aperturas.lock().unwrap().clone();
        aperturas.sort();
        for par in aperturas.windows(2) {
            assert!(par[1].0 - par[0].1 >= RAPIDOS.pausa_entre_conexiones, "aperturas demasiado juntas");
        }
        assert_eq!(e.resumen(), Resumen::default());
    }

    #[test]
    fn el_vivo_no_se_abre_si_las_descargas_no_terminan() {
        let e = embudo();
        let larga = {
            let e = e.clone();
            thread::spawn(move || e.descargar(Prioridad::Fondo, &NO, |d| d.descargar("eterna", Duration::from_millis(900))))
        };
        thread::sleep(Duration::from_millis(20));
        assert_eq!(e.vivo(1, &NO).err(), Some(ErrorEmbudo::Ocupado));
        assert_eq!(e.resumen().vivos_pedidos, 0, "el pedido fallido no se queda deteniendo descargas");
        larga.join().unwrap().unwrap();
        assert!(!e.interno.dvr.solape_vivo_descarga.load(Ordering::SeqCst));
    }

    #[test]
    fn reintenta_y_luego_se_rinde() {
        let e = embudo();
        let mut fallas = 0;
        let r = e.descargar(Prioridad::Interactiva, &NO, |_| {
            fallas += 1;
            if fallas < 3 { Err("atasco".to_string()) } else { Ok(fallas) }
        });
        assert_eq!(r, Ok(3));
        let mut intentos = 0;
        let r: Result<(), _> = e.consultar(PrioridadConsulta::Usuario, &NO, |_| {
            intentos += 1;
            Err("sin respuesta".to_string())
        });
        assert_eq!(r, Err(ErrorEmbudo::Dvr("sin respuesta".into())));
        assert_eq!(intentos, 3);
    }

    #[test]
    fn cancelar_en_la_cola_no_deja_rastro() {
        let e = embudo();
        let largas: Vec<_> = (0..2)
            .map(|i| {
                let e = e.clone();
                thread::spawn(move || e.descargar(Prioridad::Adelanto, &NO, |d| d.descargar(&format!("l{i}"), Duration::from_millis(60))))
            })
            .collect();
        thread::sleep(Duration::from_millis(10));
        let cancelar = Arc::new(AtomicBool::new(false));
        let esperando = {
            let (e, c) = (e.clone(), Arc::clone(&cancelar));
            thread::spawn(move || e.descargar(Prioridad::Adelanto, &c, |d| d.descargar("nunca", Duration::from_millis(5))))
        };
        thread::sleep(Duration::from_millis(10));
        cancelar.store(true, Ordering::SeqCst);
        assert_eq!(esperando.join().unwrap(), Err(ErrorEmbudo::Cancelada));
        for h in largas {
            h.join().unwrap().unwrap();
        }
        assert!(!e.interno.dvr.orden.lock().unwrap().contains(&"nunca".to_string()));
        assert_eq!(e.resumen(), Resumen::default());
    }

    #[test]
    fn las_consultas_tienen_su_carril_y_no_esperan_al_vivo() {
        let e = embudo();
        let _vivo = e.vivo(1, &NO).unwrap();
        let hilos: Vec<_> = (0..6)
            .map(|_| {
                let e = e.clone();
                thread::spawn(move || {
                    e.consultar(PrioridadConsulta::Periodica, &NO, |d| {
                        subir(&d.consultas, &d.max_consultas);
                        thread::sleep(Duration::from_millis(10));
                        d.consultas.fetch_sub(1, Ordering::SeqCst);
                        Ok(())
                    })
                })
            })
            .collect();
        for h in hilos {
            h.join().unwrap().unwrap();
        }
        assert_eq!(e.interno.dvr.max_consultas.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn tras_una_descarga_lenta_o_fallida_el_dvr_respira() {
        let e = embudo();
        // Lenta (más que `lento`): sale bien, pero la siguiente espera el respiro.
        e.descargar(Prioridad::Adelanto, &NO, |d| d.descargar("lenta", Duration::from_millis(250))).unwrap();
        let antes = Instant::now();
        e.descargar(Prioridad::Adelanto, &NO, |d| d.descargar("despues", Duration::from_millis(1))).unwrap();
        assert!(antes.elapsed() >= Duration::from_millis(120), "esperó {:?}", antes.elapsed());
        // Rápidas: sin respiro.
        let antes = Instant::now();
        e.descargar(Prioridad::Adelanto, &NO, |d| d.descargar("rapida", Duration::from_millis(1))).unwrap();
        assert!(antes.elapsed() < Duration::from_millis(100), "{:?}", antes.elapsed());
        // Falla tras tardar: no se reintenta (un intento) y también pide respiro.
        let mut intentos = 0;
        let r = e.descargar(Prioridad::Adelanto, &NO, |_| {
            intentos += 1;
            thread::sleep(Duration::from_millis(250));
            Err::<(), _>("atorada".to_string())
        });
        assert_eq!((r, intentos), (Err(ErrorEmbudo::Dvr("atorada".into())), 1));
        let antes = Instant::now();
        e.consultar(PrioridadConsulta::Usuario, &NO, |_| Ok(())).unwrap();
        assert!(antes.elapsed() >= Duration::from_millis(120), "la consulta también esperó: {:?}", antes.elapsed());
        // Falla rápido: sí se reintenta (3 intentos).
        let mut intentos = 0;
        let _ = e.consultar(PrioridadConsulta::Usuario, &NO, |_| {
            intentos += 1;
            Err::<(), _>("no".to_string())
        });
        assert_eq!(intentos, 3);
    }
}
