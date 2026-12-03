//! "Información del DVR": lo que muestra la ventana de la v2 (`dvr_info.py`), con consultas una
//! por una por el embudo. Sin la muestra de video de cada canal (sería una descarga por canal) ni
//! el ping y los puertos (conexiones fuera del embudo); el resto, igual.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use chrono::{Datelike, Local, NaiveDateTime, NaiveTime};
use serde::Serialize;

use crate::dvr::{Clip, Dvr, pares};
use crate::embudo::{Embudo, ErrorEmbudo, PrioridadConsulta};

pub const CANALES: [u8; 4] = [1, 2, 3, 4];
/// Entre consulta y consulta: van una por una (`QUERY_PAUSE`).
const PAUSA: Duration = Duration::from_millis(150);
const FIRMWARE_VIEJO_ANOS: i32 = 5;
/// Segundos de desfase que aún cuentan como sincronizado (`CLOCK_TOLERANCE`).
const TOLERANCIA_RELOJ: f64 = 2.0;
/// Un salto mayor entre clips seguidos es un hueco (`COVERAGE_GAP_SECONDS`).
const HUECO_S: i64 = 2;
/// Si el último clip terminó hace menos que esto, el canal está grabando (`RECORDING_NOW_SECONDS`).
const GRABANDO_S: i64 = 120;
/// Páginas de búsqueda para el día de hoy (de 100 clips).
const PAGINAS_HOY: u32 = 50;

const NO_DISPONIBLE: &str = "no disponible";

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub enum Origen {
    /// Lo dice el DVR.
    Dvr,
    /// Medido desde la caja.
    Medido,
    /// Calculado con lo anterior.
    Calculado,
    /// Deducido (puede no ser exacto).
    Inferido,
    Ninguno,
}

#[derive(Debug, Clone, Serialize)]
pub struct Fila {
    pub etiqueta: String,
    pub valor: String,
    pub origen: Origen,
}

#[derive(Debug, Clone, Serialize)]
pub struct Seccion {
    pub titulo: String,
    pub filas: Vec<Fila>,
}

impl Seccion {
    fn nueva(titulo: &str) -> Self {
        Seccion { titulo: titulo.into(), filas: Vec::new() }
    }
    fn fila(&mut self, etiqueta: impl Into<String>, valor: impl Into<String>, origen: Origen) {
        self.filas.push(Fila { etiqueta: etiqueta.into(), valor: valor.into(), origen });
    }
}

/// Las consultas de texto, en orden: (paso para el avance, clave, ruta).
const CONSULTAS: [(&str, &str, &str); 15] = [
    ("Identificando el equipo", "sysinfo", "/cgi-bin/magicBox.cgi?action=getSystemInfo"),
    ("Identificando el equipo", "name", "/cgi-bin/magicBox.cgi?action=getMachineName"),
    ("Identificando el equipo", "type", "/cgi-bin/magicBox.cgi?action=getDeviceType"),
    ("Identificando el equipo", "class", "/cgi-bin/magicBox.cgi?action=getDeviceClass"),
    ("Identificando el equipo", "software", "/cgi-bin/magicBox.cgi?action=getSoftwareVersion"),
    ("Identificando el equipo", "hardware", "/cgi-bin/magicBox.cgi?action=getHardwareVersion"),
    ("Identificando el equipo", "vendor", "/cgi-bin/magicBox.cgi?action=getVendor"),
    ("Consultando la hora", "time", "/cgi-bin/global.cgi?action=getCurrentTime"),
    ("Consultando la hora", "locales", "/cgi-bin/configManager.cgi?action=getConfig&name=Locales"),
    ("Consultando la red", "network", "/cgi-bin/configManager.cgi?action=getConfig&name=Network"),
    ("Consultando la red", "ntp", "/cgi-bin/configManager.cgi?action=getConfig&name=NTP"),
    ("Consultando los canales", "titles", "/cgi-bin/configManager.cgi?action=getConfig&name=ChannelTitle"),
    ("Consultando los canales", "encode", "/cgi-bin/configManager.cgi?action=getConfig&name=Encode"),
    ("Consultando los canales", "recordmode", "/cgi-bin/configManager.cgi?action=getConfig&name=RecordMode"),
    ("Consultando el almacenamiento", "storage", "/cgi-bin/storageDevice.cgi?action=getDeviceAllInfo"),
];

/// Todo lo obtenido, tal cual; `None` = ese paso falló.
#[derive(Debug, Default, Clone)]
pub struct Crudo {
    pub textos: HashMap<&'static str, Option<String>>,
    /// (PC antes, PC después) de pedir la hora.
    pub reloj: Option<(NaiveDateTime, NaiveDateTime)>,
    pub antiguas: BTreeMap<u8, Option<Vec<Clip>>>,
    pub hoy: BTreeMap<u8, Option<Vec<Clip>>>,
    pub latencias: Vec<f64>,
}

pub fn pasos() -> usize {
    CONSULTAS.len() + 2 * CANALES.len()
}

/// Hace todas las consultas, una tras otra. Un paso que falla queda en `None` y se sigue; solo se
/// detiene si lo cancelan.
pub fn recolectar(embudo: &Embudo<Dvr>, cancelar: &AtomicBool, mut avance: impl FnMut(usize, &str)) -> Result<Crudo, ErrorEmbudo> {
    let mut crudo = Crudo::default();
    let mut hecho = 0;
    let mut paso = |nombre: &str, hecho: &mut usize| {
        avance(*hecho, nombre);
        *hecho += 1;
    };
    let ahora = || Local::now().naive_local();
    for (nombre, clave, ruta) in CONSULTAS {
        paso(nombre, &mut hecho);
        let antes = ahora();
        let inicio = Instant::now();
        let r = embudo.consultar(PrioridadConsulta::Usuario, cancelar, |d| d.consulta(ruta));
        if r == Err(ErrorEmbudo::Cancelada) {
            return Err(ErrorEmbudo::Cancelada);
        }
        crudo.latencias.push(inicio.elapsed().as_secs_f64());
        if clave == "time" {
            crudo.reloj = Some((antes, ahora()));
        }
        crudo.textos.insert(clave, r.ok());
        std::thread::sleep(PAUSA);
    }
    let fin = ahora();
    let inicio_epoca = NaiveDateTime::parse_from_str("2000-01-01 00:00:00", "%Y-%m-%d %H:%M:%S").unwrap();
    for canal in CANALES {
        paso("Buscando la grabación más antigua", &mut hecho);
        let r = embudo.consultar(PrioridadConsulta::Usuario, cancelar, |d| d.buscar(canal, inicio_epoca, fin, 1));
        if r == Err(ErrorEmbudo::Cancelada) {
            return Err(ErrorEmbudo::Cancelada);
        }
        crudo.antiguas.insert(canal, r.ok());
        std::thread::sleep(PAUSA);
    }
    let medianoche = fin.date().and_time(NaiveTime::MIN);
    let fin_del_dia = fin.date().and_hms_opt(23, 59, 59).unwrap();
    for canal in CANALES {
        paso("Revisando las grabaciones de hoy", &mut hecho);
        let r = embudo.consultar(PrioridadConsulta::Usuario, cancelar, |d| d.buscar(canal, medianoche, fin_del_dia, PAGINAS_HOY));
        if r == Err(ErrorEmbudo::Cancelada) {
            return Err(ErrorEmbudo::Cancelada);
        }
        crudo.hoy.insert(canal, r.ok());
        std::thread::sleep(PAUSA);
    }
    Ok(crudo)
}

/// Las respuestas de `configManager` y `storageDevice` traen `table.` o `list.` delante de cada
/// clave (`table.Network.eth0.IPAddress=…`); las de `magicBox` no. Se quita, como la v2.
fn mapa(crudo: &Crudo, clave: &str) -> Option<HashMap<String, String>> {
    crudo.textos.get(clave)?.as_ref().map(|t| {
        pares(t)
            .into_iter()
            .map(|(k, v)| (k.strip_prefix("table.").or_else(|| k.strip_prefix("list.")).map(str::to_string).unwrap_or(k), v))
            .collect()
    })
}

fn primero(m: &Option<HashMap<String, String>>, clave: &str) -> String {
    m.as_ref().and_then(|m| m.get(clave).cloned()).unwrap_or_else(|| NO_DISPONIBLE.into())
}

pub fn bytes(n: f64) -> String {
    let mut v = n;
    for unidad in ["B", "KB", "MB", "GB", "TB"] {
        if v < 1024.0 || unidad == "TB" {
            return if unidad == "B" { format!("{v:.0} {unidad}") } else { format!("{v:.1} {unidad}") };
        }
        v /= 1024.0;
    }
    unreachable!()
}

pub fn dias(d: f64) -> String {
    if d >= 2.0 { format!("{d:.1} días") } else { format!("{:.1} horas", d * 24.0) }
}

/// Bytes por segundo, sumando los canales, sobre la primera página de clips de cada uno.
fn consumo(antiguas: &BTreeMap<u8, Option<Vec<Clip>>>) -> Option<f64> {
    let total: f64 = antiguas
        .values()
        .flatten()
        .filter(|c| !c.is_empty())
        .map(|c| {
            let s = (c[c.len() - 1].fin - c[0].inicio).num_seconds() as f64;
            if s > 0.0 { c.iter().map(|x| x.bytes as f64).sum::<f64>() / s } else { 0.0 }
        })
        .sum();
    (total > 0.0).then_some(total)
}

/// (fracción de lo transcurrido hoy que tiene grabación, huecos).
fn cobertura(clips: &[Clip], ahora: NaiveDateTime) -> (f64, usize) {
    let medianoche = ahora.date().and_time(NaiveTime::MIN);
    let transcurrido = (ahora - medianoche).num_seconds() as f64;
    let (mut cubierto, mut huecos, mut anterior): (f64, usize, Option<NaiveDateTime>) = (0.0, 0, None);
    for c in clips {
        let (i, f) = (c.inicio.max(medianoche), c.fin.min(ahora));
        if f > i {
            cubierto += (f - i).num_seconds() as f64;
        }
        if anterior.is_some_and(|a| (i - a).num_seconds() > HUECO_S) {
            huecos += 1;
        }
        anterior = Some(anterior.map_or(f, |a| a.max(f)));
    }
    (if transcurrido > 0.0 { cubierto / transcurrido } else { 0.0 }, huecos)
}

/// Arma las secciones (como `build_sections` de la v2). La primera es el resumen, tipo semáforo:
/// cada fila lleva ✔, ⚠ o ✖ en la etiqueta.
pub fn armar(crudo: &Crudo, ahora: NaiveDateTime) -> Vec<Seccion> {
    let m = |k| mapa(crudo, k);
    let (sysinfo, nombre, tipo, clase, software, hardware, fabricante) = (m("sysinfo"), m("name"), m("type"), m("class"), m("software"), m("hardware"), m("vendor"));
    let (red, ntp, locales, titulos, codif, modo, almac) = (m("network"), m("ntp"), m("locales"), m("titles"), m("encode"), m("recordmode"), m("storage"));
    let mut resumen = Seccion::nueva("Resumen");
    let mut secciones = Vec::new();

    let mut equipo = Seccion::nueva("Equipo");
    equipo.fila("Fabricante", primero(&fabricante, "vendor"), Origen::Dvr);
    equipo.fila("Modelo", primero(&tipo, "type"), Origen::Dvr);
    equipo.fila("Clase", primero(&clase, "class"), Origen::Dvr);
    equipo.fila("Nombre", primero(&nombre, "name"), Origen::Dvr);
    equipo.fila("Número de serie", primero(&sysinfo, "serialNumber"), Origen::Dvr);
    equipo.fila("Procesador", primero(&sysinfo, "processor"), Origen::Dvr);
    let firmware = primero(&software, "version");
    equipo.fila("Firmware", firmware.clone(), Origen::Dvr);
    let ano = firmware.split(|c: char| !c.is_ascii_digit() && c != '/').find_map(|p| {
        let partes: Vec<&str> = p.split('/').collect();
        (partes.len() == 3 && partes[2].len() == 4).then(|| partes[2].parse::<i32>().ok()).flatten()
    });
    let firmware_viejo = ano.is_some_and(|a| ahora.year() - a >= FIRMWARE_VIEJO_ANOS);
    if let Some(a) = ano {
        equipo.fila("Antigüedad del firmware", format!("compilación de {a} (≈ {} años)", ahora.year() - a), Origen::Calculado);
    }
    equipo.fila("Hardware", primero(&hardware, "version"), Origen::Dvr);
    secciones.push(equipo);

    let mut s_red = Seccion::nueva("Red");
    let interfaz = primero(&red, "Network.DefaultInterface");
    let pre = if red.is_some() && interfaz != NO_DISPONIBLE { format!("Network.{interfaz}.") } else { "Network.eth0.".into() };
    s_red.fila("Dirección IP", primero(&red, &format!("{pre}IPAddress")), Origen::Dvr);
    s_red.fila("Máscara", primero(&red, &format!("{pre}SubnetMask")), Origen::Dvr);
    s_red.fila("Puerta de enlace", primero(&red, &format!("{pre}DefaultGateway")), Origen::Dvr);
    let dhcp = primero(&red, &format!("{pre}DhcpEnable"));
    s_red.fila(
        "DHCP",
        match dhcp.as_str() {
            "false" => "desactivado (IP fija)".to_string(),
            "true" => "activado".to_string(),
            o => o.to_string(),
        },
        Origen::Dvr,
    );
    s_red.fila("Dirección MAC", primero(&red, &format!("{pre}PhysicalAddress")), Origen::Dvr);
    if let Some(n) = &ntp {
        let estado = if n.get("NTP.Enable").map(String::as_str) == Some("true") { "activada" } else { "desactivada" };
        s_red.fila("Sincronización NTP", format!("{estado}, servidor {}", n.get("NTP.Address").map_or(NO_DISPONIBLE, String::as_str)), Origen::Dvr);
    }
    secciones.push(s_red);

    let mut hora = Seccion::nueva("Hora");
    let del_dvr = crudo
        .textos
        .get("time")
        .and_then(|t| t.as_deref())
        .and_then(|t| pares(t).into_iter().find(|(k, _)| k == "result"))
        .and_then(|(_, v)| NaiveDateTime::parse_from_str(&v, "%Y-%m-%d %H:%M:%S").ok());
    hora.fila("Hora del DVR", del_dvr.map_or(NO_DISPONIBLE.into(), |h| h.format("%d/%m/%Y %H:%M:%S").to_string()), Origen::Dvr);
    if let Some(l) = &locales {
        hora.fila("Horario de verano", if l.get("Locales.DSTEnable").map(String::as_str) == Some("true") { "activado" } else { "desactivado" }, Origen::Dvr);
    }
    let desfase = del_dvr.zip(crudo.reloj).map(|(d, (a, b))| (d - (a + (b - a) / 2)).num_milliseconds() as f64 / 1000.0);
    if let Some(d) = desfase {
        hora.fila("Desfase con este equipo", format!("{d:+.1} s"), Origen::Medido);
    }
    secciones.push(hora);

    let mut disco = Seccion::nueva("Almacenamiento");
    let mut disco_bien = None;
    let mut total_kb = 0f64;
    if let Some(a) = &almac {
        let estado = primero(&almac, "info[0].State");
        disco.fila("Disco", format!("{} — estado {estado}", primero(&almac, "info[0].Name")), Origen::Dvr);
        let (mut errores, mut llenas, mut i) = (0, true, 0);
        while let Some(ruta) = a.get(&format!("info[0].Detail[{i}].Path")) {
            let base = format!("info[0].Detail[{i}].");
            let total: f64 = a.get(&format!("{base}TotalBytes")).and_then(|v| v.parse().ok()).unwrap_or(0.0);
            let usado: f64 = a.get(&format!("{base}UsedBytes")).and_then(|v| v.parse().ok()).unwrap_or(0.0);
            total_kb += total;
            llenas &= total > 0.0 && usado >= total;
            if a.get(&format!("{base}IsError")).map(String::as_str) == Some("true") {
                errores += 1;
            }
            // El DVR los llama "Bytes" pero son KB (con bytes no cabría ni una hora de video).
            let pct = if total > 0.0 { format!("{:.0} %", 100.0 * usado / total) } else { "—".into() };
            disco.fila(format!("Partición {ruta}"), format!("{}, usado {pct}", bytes(total * 1024.0)), Origen::Dvr);
            i += 1;
        }
        disco.fila("Capacidad total", bytes(total_kb * 1024.0), Origen::Calculado);
        if i > 0 && llenas {
            disco.fila("Ocupación", "100 %: el DVR sobrescribe lo más antiguo (grabación circular)", Origen::Inferido);
        }
        disco_bien = Some(estado == "Success" && errores == 0);
    } else {
        disco.fila("Disco", NO_DISPONIBLE, Origen::Ninguno);
    }
    let mas_antigua = crudo.antiguas.values().flatten().filter_map(|c| c.first()).map(|c| c.inicio).min();
    let mut retencion = None;
    if let Some(a) = mas_antigua {
        let d = (ahora - a).num_seconds() as f64 / 86400.0;
        retencion = Some(d);
        disco.fila("Grabación más antigua", a.format("%d/%m/%Y %H:%M").to_string(), Origen::Medido);
        disco.fila("Retención real", dias(d), Origen::Medido);
    }
    if let Some(r) = consumo(&crudo.antiguas) {
        let por_dia = r * 86400.0;
        disco.fila("Consumo estimado", format!("{} por día ({} canales)", bytes(por_dia), CANALES.len()), Origen::Calculado);
        if total_kb > 0.0 {
            let capacidad = total_kb * 1024.0 / por_dia;
            disco.fila("Capacidad según ese consumo", dias(capacidad), Origen::Calculado);
            if retencion.is_some_and(|r| r < 0.6 * capacidad) {
                disco.fila("Nota", "la retención real es menor que la capacidad (posible límite de grabación configurado)", Origen::Inferido);
            }
        }
    }
    secciones.push(disco);

    let mut grabando = 0;
    let mut alguna_hoy = false;
    for (i, canal) in CANALES.iter().enumerate() {
        let mut s = Seccion::nueva(&format!("Canal {canal}"));
        s.fila("Nombre", primero(&titulos, &format!("ChannelTitle[{i}].Name")), Origen::Dvr);
        for (flujo, etiqueta) in [("MainFormat", "Flujo principal"), ("ExtraFormat", "Subflujo")] {
            let b = format!("Encode[{i}].{flujo}[0].Video.");
            let v = |k: &str| codif.as_ref().and_then(|c| c.get(&format!("{b}{k}")).cloned());
            match v("resolution") {
                Some(res) => s.fila(
                    etiqueta,
                    format!(
                        "{res} a {} fps, {}, {} kbps {}",
                        v("FPS").unwrap_or("?".into()),
                        v("Compression").unwrap_or("?".into()),
                        v("BitRate").unwrap_or("?".into()),
                        v("BitRateControl").unwrap_or_default()
                    )
                    .trim()
                    .to_string(),
                    Origen::Dvr,
                ),
                None => s.fila(etiqueta, NO_DISPONIBLE, Origen::Ninguno),
            }
        }
        let modo_c = primero(&modo, &format!("RecordMode[{i}].Mode"));
        s.fila("Modo de grabación", if modo_c == "0" { "automático".into() } else { modo_c }, Origen::Dvr);
        match crudo.hoy.get(canal) {
            Some(Some(clips)) if !clips.is_empty() => {
                alguna_hoy = true;
                let ultimo = clips.iter().map(|c| c.fin).max().unwrap();
                let si = (ahora - ultimo).num_seconds() <= GRABANDO_S;
                grabando += si as usize;
                s.fila("Grabando ahora", if si { "sí" } else { "no" }, Origen::Inferido);
                s.fila("Última grabación", ultimo.format("%H:%M:%S").to_string(), Origen::Medido);
                let (c, h) = cobertura(clips, ahora);
                s.fila("Cobertura de hoy", format!("{:.2} % ({h} {} de más de {HUECO_S} s)", 100.0 * c, if h == 1 { "hueco" } else { "huecos" }), Origen::Calculado);
            }
            Some(Some(_)) => {
                alguna_hoy = true;
                s.fila("Grabando ahora", "no (sin grabaciones hoy)", Origen::Inferido);
            }
            _ => s.fila("Grabando ahora", NO_DISPONIBLE, Origen::Ninguno),
        }
        secciones.push(s);
    }

    let mut enlace = Seccion::nueva("Conectividad");
    if !crudo.latencias.is_empty() {
        enlace.fila(
            "Respuesta de las consultas",
            format!("{:.0} ms en promedio por consulta", 1000.0 * crudo.latencias.iter().sum::<f64>() / crudo.latencias.len() as f64),
            Origen::Medido,
        );
    }
    enlace.fila("Límites de la caja", "4 cámaras en vivo, 2 descargas y 2 consultas a la vez, conexiones de una en una", Origen::Calculado);
    secciones.push(enlace);

    let alcanzable = crudo.textos.get("sysinfo").is_some_and(Option::is_some);
    resumen.fila(if alcanzable { "✔" } else { "✖" }, "DVR alcanzable", Origen::Ninguno);
    if let Some(d) = desfase {
        let bien = d.abs() <= TOLERANCIA_RELOJ;
        resumen.fila(if bien { "✔" } else { "⚠" }, format!("Hora {} ({d:+.1} s)", if bien { "sincronizada" } else { "desfasada" }), Origen::Ninguno);
    }
    if let Some(b) = disco_bien {
        resumen.fila(if b { "✔" } else { "⚠" }, if b { "Disco sin errores" } else { "Disco con errores o estado anormal" }, Origen::Ninguno);
    }
    if alguna_hoy {
        resumen.fila(if grabando == CANALES.len() { "✔" } else { "⚠" }, format!("Grabando {grabando} de {} canales", CANALES.len()), Origen::Ninguno);
    }
    if firmware_viejo {
        resumen.fila("⚠", "Firmware antiguo", Origen::Ninguno);
    }
    let mut todo = vec![resumen];
    todo.extend(secciones);
    todo
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap()
    }

    fn clip(canal: u8, i: &str, f: &str, bytes: u64) -> Clip {
        Clip { canal, inicio: t(i), fin: t(f), bytes }
    }

    #[test]
    fn arma_el_informe_como_la_v2() {
        let ahora = t("2026-12-03 12:00:00");
        let mut c = Crudo::default();
        c.textos.insert("sysinfo", Some("serialNumber=ABC\r\nprocessor=ARM\r\n".into()));
        c.textos.insert("type", Some("type=DH-XVR\r\n".into()));
        c.textos.insert("software", Some("version=3.218.0000002.5,build:01/03/2019\r\n".into()));
        c.textos.insert("time", Some("result=2026-12-03 12:00:01\r\n".into()));
        c.reloj = Some((t("2026-12-03 12:00:00"), t("2026-12-03 12:00:00")));
        // Como responde el DVR: `list.` en el almacenamiento y `table.` en la configuración.
        c.textos.insert(
            "storage",
            Some("list.info[0].Name=/dev/sda\r\nlist.info[0].State=Success\r\nlist.info[0].Detail[0].Path=/dev/sda0\r\nlist.info[0].Detail[0].TotalBytes=1000\r\nlist.info[0].Detail[0].UsedBytes=1000\r\nlist.info[0].Detail[0].IsError=false\r\n".into()),
        );
        c.textos.insert("titles", Some("table.ChannelTitle[0].Name=Mostrador\r\n".into()));
        c.textos.insert("ntp", Some("table.NTP.Enable=true\r\ntable.NTP.Address=pool.ntp.org\r\n".into()));
        for canal in CANALES {
            c.antiguas.insert(canal, Some(vec![clip(canal, "2026-11-01 00:00:00", "2026-11-01 01:00:00", 3600)]));
            let fin = if canal == 4 { "2026-12-03 08:00:00" } else { "2026-12-03 11:59:30" };
            c.hoy.insert(canal, Some(vec![clip(canal, "2026-12-03 00:00:00", "2026-12-03 06:00:00", 1), clip(canal, "2026-12-03 06:00:10", fin, 1)]));
        }
        let s = armar(&c, ahora);
        let valor = |sec: &str, fila: &str| s.iter().find(|x| x.titulo == sec).unwrap().filas.iter().find(|f| f.etiqueta == fila).map(|f| f.valor.clone());
        let resumen: Vec<String> = s[0].filas.iter().map(|f| format!("{} {}", f.etiqueta, f.valor)).collect();
        assert_eq!(resumen, ["✔ DVR alcanzable", "✔ Hora sincronizada (+1.0 s)", "✔ Disco sin errores", "⚠ Grabando 3 de 4 canales", "⚠ Firmware antiguo"]);
        assert_eq!(valor("Equipo", "Número de serie").unwrap(), "ABC");
        assert_eq!(valor("Almacenamiento", "Ocupación").unwrap(), "100 %: el DVR sobrescribe lo más antiguo (grabación circular)");
        assert_eq!(valor("Almacenamiento", "Retención real").unwrap(), "32.5 días");
        assert_eq!(valor("Almacenamiento", "Consumo estimado").unwrap(), "337.5 KB por día (4 canales)");
        assert_eq!(valor("Canal 1", "Nombre").unwrap(), "Mostrador");
        assert_eq!(valor("Canal 1", "Grabando ahora").unwrap(), "sí");
        assert_eq!(valor("Canal 4", "Grabando ahora").unwrap(), "no");
        assert_eq!(valor("Canal 1", "Cobertura de hoy").unwrap(), "99.91 % (1 hueco de más de 2 s)");
        assert_eq!(valor("Red", "Dirección IP").unwrap(), NO_DISPONIBLE);
        assert_eq!(valor("Red", "Sincronización NTP").unwrap(), "activada, servidor pool.ntp.org");
    }

    #[test]
    fn sin_respuestas_no_se_cae() {
        let s = armar(&Crudo::default(), t("2026-12-03 12:00:00"));
        assert_eq!(s[0].filas[0].etiqueta, "✖");
        assert!(s.iter().any(|x| x.titulo == "Canal 4"));
    }
}
