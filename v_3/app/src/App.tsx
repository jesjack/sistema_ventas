import { useCallback, useEffect, type CSSProperties, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { NexBadge, NexButton, type NexMenuItem, NexCheckbox, NexDatePicker, NexMorph, NexProvider, NexSegmented, NexSelect, NexToaster, nexToast, toIsoDate, NEX_CURSORS } from '@nexfluid/react'
import { NexSheets, cellKey, type Workbook } from '@nexfluid/react/sheets'
import { ALTO_FILA_HOJA, CARRIL_HOJA, FORMATOS_CARRITO, ID_HOJA_CARRITO, FORMATOS_VENTAS, IDIOMA_HOJAS, altoHojaCarrito, filasVentasQueCaben, altoHojaVentas, anchosCarrito, anchosVentas, libroDeCarrito, libroDeVentas, medidorDeTexto, type LineaVenta } from './hojas.ts'
import { useAltoDisponible, useMarcoHoja } from './marcoHoja.ts'
import { Icono } from './iconos.tsx'
import { EditarCodigo, PanelCodigos, PanelRegistro, type CodigoBarras } from './codigos.tsx'
import { COLUMNA_CANTIDAD, FilasDelCarrito, MenuCarrito, type ControlCarrito } from './carritoHoja.tsx'
import { CurvaHoja } from './curvaHoja.tsx'
import { PanelCatalogo } from './catalogo.tsx'
import { PanelCambio, esCodigoDeTicket, type TicketVenta } from './cambioPrenda.tsx'
import { PanelBotones } from './adminBotones.tsx'
import { PanelPermisos } from './adminPermisos.tsx'
import { PanelCamaras } from './camaras.tsx'
import { ANTES_DE_LA_APERTURA_MS, TablaAperturas, momentoDe, type Apertura } from './aperturas.tsx'
import { PanelImprimirCodigos, destinoEscaneo } from './imprimirCodigos.tsx'
import type { NexCorner, NexMotion, NexRadius } from '@nexfluid/react'
import { agregarAlCarrito, cambiarCantidad, cambiarFilas, codigoDelCarrito, dinero, leerCantidad, leerNumero, totalDelCarrito, type FilaCarrito } from './carrito.ts'
import { Campo, CampoConSugerencias } from './campos.tsx'
import { soltarTabDeLasHojas } from './foco.ts'
import { DetectorEscaner, type Escaneo } from './escaner.ts'
import { iniciarDepuracionGota } from './depurarGota.ts'
import { medirConsulta, medirTecla, Serie, type Resumen } from './medicion.ts'

interface InfoBase {
  ruta: string
  productos: number
  codigos: number
  usuario: string | null
  sesion_id: number | null
}

/** Producto del catálogo (núcleo: `nucleo::Producto`). */
interface Producto {
  id: number
  nombre: string
}

/** Una denominación del corte de caja (comando `denominaciones`). */
interface Denominacion {
  tipo: 'BILLETE' | 'MONEDA'
  valor: number
  texto: string
}

/** Un botón configurable (núcleo: `nucleo::botones::Boton`). */
interface Boton {
  id: number
  nombre_interno: string
  etiqueta: string
  accion: string
  orden: number
}

/** Cuándo y quién (núcleo: `UsoCodigo`). */
interface UsoCodigo {
  en: string
  usuario: string | null
}

/** Un código de la reserva, sin el código (núcleo: `CodigoCaja`). */
interface CodigoCaja {
  id: number
  creado_en: string
  creado_por: string | null
  usado: UsoCodigo | null
  retirado: UsoCodigo | null
}

/** Lo que devuelve `estado_caja` (D21, D23). */
interface EstadoCaja {
  permisos: string[]
  como_abrir: 'permiso' | 'ventana_diaria' | 'codigo'
  codigos: { disponibles: number; ultimo_uso: UsoCodigo | null }
  pocos_codigos: number
  administra_codigos: boolean
  ve_otros_dias: boolean
  /** El último corte, si nadie ha vendido después (badge de CORTE DE CAJA). */
  corte_listo: { id: number; fecha: string; hora: string; total: number } | null
  /** El corte con el que empieza hoy y su verificación (la empleada cuenta el cambio). */
  corte_de_hoy: {
    id: number
    fecha: string
    hora: string
    total: number
    usuario: string | null
    verificacion: { en: string; esperado: number; contado: number; usuario: string | null } | null
    /** Ventas en efectivo después del corte, lo que suman y cambio + eso (lo que debe haber). */
    ventas_despues: number
    efectivo_despues: number
    esperado: number
  } | null
}

/** Ancho de los modales; el alto es el de su contenido (NexMorph `size="content"`). */
const ESTILO_MODAL: CSSProperties = { width: 'min(460px, calc(100vw - 32px))' }

/** Cómo se cobra: Intro (normal), F4 (sin ticket) o F6 (tarjeta: a Mercado Pago, sin abrir el cajón). */
type ModoCobro = 'normal' | 'sinTicket' | 'tarjeta'

/** Las pantallas de la caja (arriba de todo): la venta, las ventas realizadas y el desarrollador. */
type Vista = 'carrito' | 'ventas' | 'botones' | 'permisos' | 'camaras' | 'configuracion' | 'desarrollador'

const TEXTO_AUTORIZACION: Record<string, string> = {
  permiso: 'con tu permiso sin límite',
  ventana_diaria: 'para contar el cambio (al empezar el día o tras un corte, antes de vender)',
  codigo: 'con el código autorizado',
}

/** Venta registrada por el comando `cobrar`. */
interface VentaRegistrada {
  venta_id: number
  total: number
  recibido: number
  cambio: number
  /** Si el ticket o el cajón fallaron (la venta ya quedó registrada). */
  aviso: string | null
}

interface ProductoConPrecio {
  producto: string
  precio: number
}

type VersionNueva = { version: string; notas: string; fecha: string }
type EstadoActualizacion =
  | { paso: 'quieto' | 'buscando' }
  | { paso: 'al-dia'; actual: string }
  | { paso: 'hay'; actual: string; nueva: VersionNueva }
  | { paso: 'instalando'; nueva: VersionNueva }
  | { paso: 'instalada'; version: string }
  | { paso: 'error'; texto: string }
/** Elementos que ya hacen algo con Intro: con el foco en ellos, Intro no cobra ni abre la caja.
 *  Las casillas, opciones de un segmentado, pestañas, interruptores y deslizadores no usan Intro (solo
 *  Espacio o las flechas): con el foco ahí, Intro cobra o abre la caja. */
const USAN_INTRO = [
  'input:not([type="checkbox"], [type="radio"], [type="range"])', 'textarea', 'select', 'summary',
  '[contenteditable]:not([contenteditable="false"])', '.nx-sheets', '[role="menuitem"]', '[role="option"]',
  '[role="combobox"]', '[role="listbox"]', '[role="grid"]', '[role="gridcell"]', '[role="spinbutton"]',
  '[role="textbox"]', '[role="treeitem"]',
].join(', ')
/** Botones y enlaces: Intro los activa solo si se llegó a ellos con el teclado (Tab). Si el foco se
 *  quedó ahí tras un clic (p. ej. LIMPIAR), Intro cobra o abre la caja como en Producto. */
const BOTONES = 'button, a[href], [role="button"], [role="link"]'
/** El borde de la hoja del carrito (`border` en caja.css): las columnas empiezan después de él. */
const BORDE_HOJA = 1
/** Atajos de los botones configurables: Alt + letra (`KeyboardEvent.code`, igual con cualquier
 *  distribución de teclado). Hacen clic en el botón mismo: respetan sus permisos, su modal y que esté
 *  a la vista (COBRAR y LIMPIAR solo en la vista Carrito). Ver `alAtajo`. */
const ATAJOS: Record<string, string> = {
  cobrar_carrito: 'C',
  limpiar_carrito: 'L',
  abrir_caja: 'A',
  ver_ventas: 'V',
  corte_de_caja: 'T',
  autocompletado: 'P',
  ver_codigos_de_barras: 'B',
  imprimir_varios_codigos: 'I',
  imprimir_codigo_de_barras: 'I',
  ver_camaras: 'M',
}
/** Cada cuánto busca el desarrollador una versión nueva en segundo plano (GitHub: 60 consultas/h). */
const BUSCAR_ACTUALIZACION_MS = 20 * 60 * 1000
type Aviso = { tono: 'success' | 'warning' | 'danger' | 'neutral'; texto: string }

const TEMAS = ['editorial-light', 'editorial-dark', 'pulse-light', 'pulse-dark', 'monochrome-ink', 'chromatic-fluid']
const MOVIMIENTOS: NexMotion[] = ['none', 'subtle', 'fluid', 'elastic']
const NOMBRE_TEMA: Record<string, string> = {
  'editorial-light': 'Editorial claro',
  'editorial-dark': 'Editorial oscuro',
  'pulse-light': 'Pulse claro',
  'pulse-dark': 'Pulse oscuro',
  'monochrome-ink': 'Tinta (blanco y negro)',
  'chromatic-fluid': 'Cromático',
}
const NOMBRE_MOVIMIENTO: Record<NexMotion, string> = { none: 'Sin animaciones', subtle: 'Discreto', fluid: 'Fluido', elastic: 'Elástico' }
const REDONDECES = [
  { value: 'tema', label: 'La del tema (cápsula)' },
  { value: 'none', label: 'Cuadrados' },
  { value: 'sm', label: 'Poco redondeados' },
  { value: 'md', label: 'Redondeados' },
  { value: 'lg', label: 'Muy redondeados' },
  { value: 'pill', label: 'Cápsula' },
]
const ESQUINAS = [
  { value: 'tema', label: 'La del tema (círculo)' },
  { value: 'round', label: 'Círculo' },
  { value: 'squircle', label: 'Suave (superelipse)' },
]

const serieTeclas = new Serie()
const serieConsultas = new Serie()

interface Dispositivo {
  conectado: boolean
  simulado: boolean
}

/** Pie de la columna de botones: la versión y si cada aparato está conectado (sin hablarles: solo
    mira el sistema). */
function EstadoDispositivos({ actualizacion }: { actualizacion?: { estado: EstadoActualizacion; instalar: (n: VersionNueva) => void } }) {
  const [d, setD] = useState<{ version: string; impresora: Dispositivo; etiquetadora: Dispositivo; escaner: Dispositivo } | null>(null)
  useEffect(() => {
    const leer = () => invoke<typeof d>('dispositivos').then(setD, () => {})
    leer()
    const id = setInterval(leer, 3000)
    return () => clearInterval(id)
  }, [])
  if (!d) return null
  const renglon = (nombre: string, x: Dispositivo, si: string, no: string, nota: string) => (
    <li className="caja__dispositivo" data-conectado={x.conectado ? '' : undefined}>
      <span className="caja__dispositivo-punto" aria-hidden="true" />
      <span>{nombre}</span>
      <span className="caja__nota">
        {x.conectado ? si : no}
        {x.simulado ? ` · ${nota}` : ''}
      </span>
    </li>
  )
  return (
    <div className="caja__dispositivos">
      <ul aria-label="Dispositivos">
        {renglon('Impresora de tickets', d.impresora, 'conectada', 'desconectada', 'simulada')}
        {renglon('Etiquetadora', d.etiquetadora, 'conectada', 'apagada', 'simulada')}
        {renglon('Escáner', d.escaner, 'conectado', 'desconectado', 'sin lectura directa')}
      </ul>
      <span className="caja__nota">Versión {d.version}</span>
      {actualizacion && <AvisoActualizacion estado={actualizacion.estado} instalar={actualizacion.instalar} />}
    </div>
  )
}

/** Solo el desarrollador: la versión nueva que encontró la búsqueda de fondo, para instalarla ahí
    mismo (el detalle y las notas siguen en Desarrollador → Actualización). */
function AvisoActualizacion({ estado, instalar }: { estado: EstadoActualizacion; instalar: (n: VersionNueva) => void }) {
  if (estado.paso === 'hay')
    return (
      <div className="caja__actualizacion">
        <span className="caja__nota">
          Hay una versión nueva: <strong>{estado.nueva.version}</strong>
        </span>
        <NexButton appearance="filled" density="compact" onClick={() => instalar(estado.nueva)}>
          Actualizar
        </NexButton>
      </div>
    )
  if (estado.paso === 'instalando') return <span className="caja__nota">Instalando la {estado.nueva.version}… escribe la contraseña cuando el sistema la pida.</span>
  if (estado.paso === 'instalada')
    return (
      <div className="caja__actualizacion">
        <span className="caja__nota">Quedó instalada la {estado.version}.</span>
        <NexButton appearance="filled" density="compact" onClick={() => void invoke('reiniciar_caja')}>
          Reiniciar la caja
        </NexButton>
      </div>
    )
  if (estado.paso === 'error') return <span className="caja__nota caja__nota--error">{estado.texto}</span>
  return null
}

export default function App() {
  const [tema, setTema] = useState('editorial-light')
  const [movimiento, setMovimiento] = useState<NexMotion>('fluid')
  const [depurarGota, setDepurarGota] = useState(false)
  const [gotaSimetrica, setGotaSimetrica] = useState(true)
  const [hoverMembrana, setHoverMembrana] = useState(true)
  const [redondez, setRedondez] = useState<NexRadius | 'tema'>('md')
  const [esquina, setEsquina] = useState<NexCorner | 'tema'>('tema')
  const [gotaAncho, setGotaAncho] = useState(0.6)
  const [gotaEstiramiento, setGotaEstiramiento] = useState(0.35)

  const [producto, setProducto] = useState('')
  const [precio, setPrecio] = useState('')
  const [cantidad, setCantidad] = useState('1')
  const [sugerencias, setSugerencias] = useState<Producto[]>([])
  const [carrito, setCarrito] = useState<FilaCarrito[]>([])
  // Menú de un producto del carrito (clic derecho), y sus modales: precio solo en esta venta y
  // editar el código de barras con el que entró (permiso "Editar códigos").
  const controlCarrito = useRef<ControlCarrito | null>(null)
  const [menuCarrito, setMenuCarrito] = useState<{ fila: number; x: number; y: number } | null>(null)
  const [precioFila, setPrecioFila] = useState<{ fila: number; texto: string; error: string | null } | null>(null)
  // Un precio negativo de quien no tiene "sin límite": pide un código de caja antes de entrar al carrito.
  const [negativo, setNegativo] = useState<{ codigo: string; error: string | null; aplicar: (codigo: string) => void } | null>(null)
  const [editandoCodigo, setEditandoCodigo] = useState<CodigoBarras | null>(null)
  // Botones configurables de la columna derecha (P1) y el panel de desarrollador.
  const [botones, setBotones] = useState<Boton[]>([])
  const [vista, setVista] = useState<Vista>('carrito')
  // Códigos de barras: el escaneado que no estaba (se registra) y VER CÓDIGOS.
  const [registroCodigo, setRegistroCodigo] = useState<string | null>(null)
  const [verCodigosBarras, setVerCodigosBarras] = useState(false)
  const [verCatalogo, setVerCatalogo] = useState(false)
  // Cambio de prenda: los tickets encontrados (se escaneó su código), o 'buscar' para encontrarlo a mano.
  const [cambioPrenda, setCambioPrenda] = useState<TicketVenta[] | 'buscar' | null>(null)
  const [verImprimir, setVerImprimir] = useState(false)
  // Pago exacto: se pide una segunda confirmación (Intro otra vez).
  const [confirmarExacto, setConfirmarExacto] = useState<null | ModoCobro>(null)
  // Se deriva del carrito; solo la cantidad se edita (ver `carritoHoja.tsx`). Los anchos se
  // ajustan al contenido y al ancho disponible (Producto ocupa lo que sobra: sin hueco a la derecha).
  const refHoja = useRef<HTMLDivElement>(null)
  const marcoHoja = useMarcoHoja(refHoja, [vista])
  const anchosHojaCarrito = useMemo(() => {
    const nodo = refHoja.current
    if (!nodo || !marcoHoja.anchoUtil) return null
    return anchosCarrito(carrito, marcoHoja.anchoUtil, medidorDeTexto(nodo))
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `fuentes`: al cargar, se vuelve a medir
  }, [carrito, marcoHoja.anchoUtil, marcoHoja.fuentes])
  const libroCarrito = useMemo<Workbook>(
    () => (anchosHojaCarrito ? libroDeCarrito(carrito, anchosHojaCarrito) : libroDeCarrito(carrito)),
    [carrito, anchosHojaCarrito],
  )
  // Los campos de captura, alineados con las columnas de la hoja: Producto sobre los rótulos y
  // Producto, Precio sobre Precio, Cantidad sobre C. y Subtotal (el resto). Sin medidas aún, las
  // proporciones de siempre (caja.css).
  const columnasEntrada: CSSProperties | undefined = anchosHojaCarrito
    ? { gridTemplateColumns: `${BORDE_HOJA + marcoHoja.anchoRotulos + anchosHojaCarrito[0]}px ${anchosHojaCarrito[1]}px minmax(0, 1fr)` }
    : undefined
  const [fechas, setFechas] = useState<string[]>([])
  const [fecha, setFecha] = useState<string | null>(null)
  const [lineasVenta, setLineasVenta] = useState<LineaVenta[]>([])
  // "Ver ventas" tiene dos tablas: las ventas y las aperturas del cajón (con causa y quién).
  const [tablaVentas, setTablaVentas] = useState<'ventas' | 'aperturas'>('ventas')
  const [aperturas, setAperturas] = useState<Apertura[]>([])
  // Al pedir las cámaras desde una apertura: el momento (ms) donde empiezan las grabaciones.
  const [irCamaras, setIrCamaras] = useState<number | null>(null)
  // Los avisos son notificaciones de NexFluid (NexToaster, abajo a la izquierda): las de éxito se van
  // solas, las advertencias duran más y los errores se quedan hasta cerrarlos.
  const setAviso = useCallback((a: Aviso) => {
    nexToast({ tone: a.tono, title: a.texto })
  }, [])
  const [cobro, setCobro] = useState<string | null>(null)
  // Lo que está mal en un campo se dice en el campo mismo y se quita al corregirlo.
  const [errorCobro, setErrorCobro] = useState<string | null>(null)
  const [errorCodigo, setErrorCodigo] = useState<string | null>(null)
  const [errorCaptura, setErrorCaptura] = useState<{ campo: 'producto' | 'precio' | 'cantidad'; texto: string } | null>(null)
  const errorDe = (campo: 'producto' | 'precio' | 'cantidad') => (errorCaptura?.campo === campo ? errorCaptura.texto : undefined)
  // Apertura del cajón y código de autorización (D21, D23).
  const [estadoCaja, setEstadoCaja] = useState<EstadoCaja | null>(null)
  const [pruebaFrente, setPruebaFrente] = useState<string | null>(null)
  const [actualizacion, setActualizacion] = useState<EstadoActualizacion>({ paso: 'quieto' })
  // Cuadros negros (2026-12-03): WebKitGTK los deja con la sombra `filter` de las membranas SVG.
  // Por defecto, la sombra CSS de NexFluid (`membraneShadow="box"`); el panel de Desarrollador puede
  // volver a la original para comparar.
  const [sombraMembranas, setSombraMembranas] = useState<'box' | 'filter'>(() =>
    localStorage.getItem('caja.sombraMembranas') === 'filter' ? 'filter' : 'box',
  )
  useEffect(() => localStorage.setItem('caja.sombraMembranas', sombraMembranas), [sombraMembranas])
  // Configuración de esta cuenta (archivo en la carpeta de configuración del usuario, ver
  // `leer_configuracion`): se lee al abrir y se guarda en cuanto cambia algo. Hasta leerla no se
  // guarda, para no pisarla con lo de siempre.
  const configuracionLeida = useRef(false)
  useEffect(() => {
    invoke<Record<string, unknown>>('leer_configuracion').then(
      (c) => {
        if (typeof c.tema === 'string' && TEMAS.includes(c.tema)) setTema(c.tema)
        if (typeof c.movimiento === 'string' && (MOVIMIENTOS as string[]).includes(c.movimiento)) setMovimiento(c.movimiento as NexMotion)
        if (typeof c.redondez === 'string' && REDONDECES.some((r) => r.value === c.redondez)) setRedondez(c.redondez as NexRadius | 'tema')
        if (typeof c.esquina === 'string' && ESQUINAS.some((e) => e.value === c.esquina)) setEsquina(c.esquina as NexCorner | 'tema')
        configuracionLeida.current = true
      },
      () => (configuracionLeida.current = true),
    )
  }, [])
  useEffect(() => {
    if (!configuracionLeida.current) return
    invoke('guardar_configuracion', { valor: { tema, movimiento, redondez, esquina } }).catch((e) =>
      setAviso({ tono: 'danger', texto: `No se pudo guardar la configuración: ${e}` }),
    )
  }, [tema, movimiento, redondez, esquina, setAviso])
  const [pideCodigo, setPideCodigo] = useState<string | null>(null)
  // CÓDIGOS DE CAJA: el modal para administrar la reserva (quien tiene "sin límite").
  const [verCodigos, setVerCodigos] = useState(false)
  const [listaCodigos, setListaCodigos] = useState<CodigoCaja[]>([])
  const [codigoNuevo, setCodigoNuevo] = useState('')
  const [turnoPerdido, setTurnoPerdido] = useState(false)
  const refCodigo = useRef<HTMLInputElement>(null)
  const refCodigoNuevo = useRef<HTMLInputElement>(null)

  const [info, setInfo] = useState<InfoBase | null>(null)
  const [errorBase, setErrorBase] = useState<string | null>(null)
  const [resumenTeclas, setResumenTeclas] = useState<Resumen | null>(null)
  const [resumenConsultas, setResumenConsultas] = useState<Resumen | null>(null)
  const [escaneos, setEscaneos] = useState<(Escaneo & { encontrado: boolean })[]>([])

  const refProducto = useRef<HTMLInputElement>(null)
  const refPrecio = useRef<HTMLInputElement>(null)
  const refRecibido = useRef<HTMLInputElement>(null)
  const consultaActual = useRef(0)

  const total = useMemo(() => totalDelCarrito(carrito), [carrito])
  // El valor lleva la posición: si cambia el orden (p. ej. entra "blusa" arriba de "blusa de licra"),
  // la marca vuelve a la primera en lugar de quedarse en la que estaba.
  const opciones = useMemo(() => sugerencias.map((p, i) => ({ value: `${i}:${p.id}`, label: p.nombre })), [sugerencias])

  useEffect(() => (depurarGota ? iniciarDepuracionGota() : undefined), [depurarGota])

  // VENTAS REALIZADAS: hoy (desde el último corte) y los días anteriores. Se recargan al cobrar.
  const [recargaVentas, setRecargaVentas] = useState(0)
  useEffect(() => {
    invoke<string[]>('fechas_con_ventas').then(
      (lista) => {
        setFechas(lista)
        setFecha((f) => f ?? lista[0] ?? null)
      },
      (e) => setAviso({ tono: 'danger', texto: `No se pudieron leer las fechas de venta: ${e}` }),
    )
  }, [recargaVentas])
  const veAperturas = estadoCaja?.ve_otros_dias ?? false
  useEffect(() => {
    if (!fecha) return
    invoke<LineaVenta[]>('ventas_del_dia', { fecha }).then(setLineasVenta, (e) =>
      setAviso({ tono: 'danger', texto: `No se pudieron leer las ventas: ${e}` }),
    )
    // Las aperturas, solo los administradores (la empleada no las ve; Rust también lo exige).
    if (veAperturas)
      invoke<Apertura[]>('aperturas_del_dia', { fecha }).then(setAperturas, (e) =>
        setAviso({ tono: 'danger', texto: `No se pudieron leer las aperturas de caja: ${e}` }),
      )
    else setAperturas([])
  }, [fecha, recargaVentas, veAperturas])
  // VENTAS REALIZADAS como hoja de solo lectura, igual que el carrito.
  const refVentas = useRef<HTMLDivElement>(null)
  const marcoVentas = useMarcoHoja(refVentas, [lineasVenta.length > 0, vista])
  const altoVentas = useAltoDisponible(refVentas, 24 + 44, [lineasVenta.length > 0, vista])
  const libroVentas = useMemo<Workbook>(() => {
    const nodo = refVentas.current
    if (!nodo || !marcoVentas.anchoUtil) return libroDeVentas(lineasVenta)
    // Si no caben todas las filas habrá carril vertical: se le reserva su ancho desde ya, para que
    // las columnas no se desborden a lo ancho cuando aparezca.
    const desborda = lineasVenta.length > filasVentasQueCaben(marcoVentas.extraAlto, altoVentas)
    const ancho = marcoVentas.anchoUtil - (desborda ? CARRIL_HOJA : 0)
    return libroDeVentas(lineasVenta, anchosVentas(lineasVenta, ancho, medidorDeTexto(nodo)))
  }, [lineasVenta, marcoVentas.anchoUtil, marcoVentas.extraAlto, marcoVentas.fuentes, altoVentas])
  // Lo más reciente abajo, como en la hoja de la v2: al cargar o al cobrar, se baja al final.
  useEffect(() => {
    const vista = refVentas.current?.querySelector<HTMLElement>('.nx-sheet__viewport')
    if (vista) requestAnimationFrame(() => (vista.scrollTop = vista.scrollHeight))
  }, [lineasVenta, vista])

  useEffect(() => {
    invoke<InfoBase>('info_base').then(setInfo, (e) => setErrorBase(String(e)))
  }, [])

  // Lee las mediciones cada medio segundo (medir no provoca renders).
  useEffect(() => {
    const id = setInterval(() => {
      setResumenTeclas(serieTeclas.resumen())
      setResumenConsultas(serieConsultas.resumen())
    }, 500)
    return () => clearInterval(id)
  }, [])

  // Autocompletado: Rust busca en el catálogo en cada cambio; se descartan las respuestas viejas.
  // NexCombobox decide cuándo mostrar la lista (se abre al escribir, no al elegir).
  useEffect(() => {
    const texto = producto.trim()
    const numero = ++consultaActual.current
    if (!texto) {
      setSugerencias([])
      return
    }
    medirConsulta(serieConsultas, () => invoke<Producto[]>('buscar_productos', { texto })).then(
      (lista) => {
        if (numero !== consultaActual.current) return
        setSugerencias(lista)
      },
      (e) => setAviso({ tono: 'danger', texto: `Error al buscar: ${e}` }),
    )
  }, [producto])

  const enfocarProducto = () => requestAnimationFrame(() => refProducto.current?.focus())
  // Al cerrar un modal sin terminar, el foco vuelve a donde se estaba en la venta (un campo de captura o
  // la hoja del carrito); si no se estaba en ninguno, a Producto.
  const ultimoFoco = useRef<HTMLElement | null>(null)
  useEffect(() => {
    const recordar = (e: globalThis.FocusEvent) => {
      const el = e.target instanceof HTMLElement ? e.target : null
      if (el?.closest('.caja__entrada--hoja')) ultimoFoco.current = el
      else if (el?.closest('[data-tab-propio]')) ultimoFoco.current = el.closest<HTMLElement>('.nx-sheet__viewport')
    }
    document.addEventListener('focusin', recordar)
    return () => document.removeEventListener('focusin', recordar)
  }, [])
  const regresarFoco = () =>
    requestAnimationFrame(() => (ultimoFoco.current?.isConnected ? ultimoFoco.current : refProducto.current)?.focus())
  useEffect(() => soltarTabDeLasHojas(), [])

  const leerBotones = useCallback(() => {
    invoke<Boton[]>('botones').then(setBotones, () => setBotones([]))
  }, [])
  useEffect(() => leerBotones(), [leerBotones])

  // El estado de la caja: permisos, cómo se abriría el cajón y cuántos códigos quedan (el botón
  // CÓDIGOS DE CAJA avisa con su badge; ya no se interrumpe con un modal).
  const leerEstadoCaja = useCallback(() => {
    invoke<EstadoCaja>('estado_caja').then(setEstadoCaja, () => setEstadoCaja(null))
  }, [])
  useEffect(() => leerEstadoCaja(), [leerEstadoCaja])

  // D8: otra caja tomó el turno. Rust cierra la sesión y la app en unos segundos.
  useEffect(() => {
    const quitar = listen('turno-perdido', () => setTurnoPerdido(true))
    return () => void quitar.then((f) => f())
  }, [])

  // Abrir caja (y Intro con el carrito vacío, D23). Fase 3: el cajón real; hoy, simulado.
  const abrirCaja = async (codigo?: string) => {
    try {
      const autorizacion = await invoke<string>('abrir_caja', { codigo: codigo ?? null })
      setPideCodigo(null)
      setAviso({ tono: 'success', texto: `Caja abierta ${TEXTO_AUTORIZACION[autorizacion] ?? autorizacion}${simulado}.` })
      setRecargaVentas((n) => n + 1)
      leerEstadoCaja()
      enfocarProducto()
    } catch (e) {
      if (String(e) === 'PIDE_CODIGO') {
        setPideCodigo('')
        setErrorCodigo(null)
        requestAnimationFrame(() => refCodigo.current?.focus())
        return
      }
      // El código escrito no sirve (`ErrorCaja`): se dice en el campo y se puede escribir otro.
      if (codigo && ['El código no es correcto.', 'Ese código ya se usó: cada código sirve una sola vez.'].includes(String(e))) {
        setErrorCodigo(String(e))
        return
      }
      setAviso({ tono: 'warning', texto: String(e) })
      setPideCodigo(null)
      leerEstadoCaja()
      enfocarProducto()
    }
  }

  const [errorCodigos, setErrorCodigos] = useState<string | null>(null)
  const leerCodigos = () =>
    invoke<CodigoCaja[]>('codigos_caja').then(
      (lista) => {
        setListaCodigos(lista)
        setErrorCodigos(null)
      },
      (e) => setErrorCodigos(String(e)),
    )
  const abrirCodigos = () => {
    setCodigoNuevo('')
    setErrorCodigos(null)
    setVerCodigos(true)
    void leerCodigos()
    requestAnimationFrame(() => refCodigoNuevo.current?.focus())
  }
  const cerrarCodigos = () => {
    setVerCodigos(false)
    regresarFoco()
  }
  const agregarCodigo = async () => {
    try {
      await invoke('agregar_codigo', { codigo: codigoNuevo })
      setCodigoNuevo('')
      await leerCodigos()
      leerEstadoCaja()
      refCodigoNuevo.current?.focus()
    } catch (e) {
      setErrorCodigos(String(e))
    }
  }
  const retirarCodigo = async (id: number) => {
    try {
      await invoke('retirar_codigo', { id })
      await leerCodigos()
      leerEstadoCaja()
    } catch (e) {
      setErrorCodigos(String(e))
    }
  }

  const limpiarEntrada = () => {
    setProducto('')
    setPrecio('')
    setCantidad('1')
    setErrorCaptura(null)
  }

  /** Aplica un precio; si es negativo y hace falta, pide antes el código de caja (uno por venta). */
  const conPrecio = (valor: number, aplicar: (codigo?: string) => void) => {
    if (valor > 0 || estadoCaja?.administra_codigos) return aplicar()
    const previo = codigoDelCarrito(carrito)
    if (previo) return aplicar(previo)
    setNegativo({ codigo: '', error: null, aplicar })
  }
  const aceptarNegativo = async () => {
    if (!negativo) return
    const codigo = negativo.codigo.trim()
    if (!codigo) return setNegativo({ ...negativo, error: 'Falta el código de caja.' })
    try {
      await invoke('comprobar_codigo_caja', { codigo })
    } catch (e) {
      return setNegativo({ ...negativo, error: String(e) })
    }
    setNegativo(null)
    negativo.aplicar(codigo)
  }

  // ---- Carrito: cantidad, menú del producto ----------------------------------------------------
  const editaCodigos = estadoCaja?.permisos.includes('editar_codigos') ?? false
  const quitarFilas = (filas: number[]) => {
    const nombres = filas.map((i) => carrito[i]?.producto).filter(Boolean)
    const siguiente = carrito.filter((_, i) => !filas.includes(i))
    setCarrito(siguiente)
    if (nombres.length) setAviso({ tono: 'neutral', texto: nombres.length === 1 ? `Se quitó ${nombres[0]} del carrito.` : `Se quitaron ${nombres.length} productos del carrito.` })
    if (siguiente.length === 0) enfocarProducto()
    else requestAnimationFrame(() => controlCarrito.current?.seleccionarFila(Math.min(filas[0] ?? 0, siguiente.length - 1)))
  }
  const fijarCantidad = (fila: number, cantidad: number) => {
    if (carrito[fila]?.regresa) {
      if (cantidad !== 0) setAviso({ tono: 'neutral', texto: 'Lo que regresa no se edita aquí: quítalo (Supr) y vuelve a escanear el ticket.' })
      else quitarFilas([fila])
      return
    }
    if (cantidad <= 0) return quitarFilas([fila])
    setCarrito((c) => cambiarCantidad(c, fila, cantidad))
  }
  // Lo escrito en la columna de cantidad (la única editable de la hoja).
  const alCambiarHojaCarrito = (libro: Workbook) => {
    const celdas = libro.sheets.find((h) => h.id === ID_HOJA_CARRITO)?.cells ?? {}
    const fila = carrito.findIndex((f, i) => (celdas[cellKey(i, COLUMNA_CANTIDAD)]?.input ?? '') !== String(f.cantidad))
    if (fila === -1) return
    const escrito = celdas[cellKey(fila, COLUMNA_CANTIDAD)]?.input ?? ''
    if (escrito.trim() === '') return // vacía: se queda como estaba
    const cantidad = leerCantidad(escrito)
    if (Number.isNaN(cantidad)) {
      setAviso({ tono: 'warning', texto: 'La cantidad debe ser un número entero (0 quita el producto).' })
      return
    }
    fijarCantidad(fila, cantidad)
  }
  const abrirEditarCodigo = async (codigo: string) => {
    try {
      const lista = await invoke<{ codigos: CodigoBarras[] }>('codigos_barras', { filtro: codigo })
      const registro = lista.codigos.find((c) => c.codigo === codigo) ?? lista.codigos.find((c) => c.codigo.toLowerCase() === codigo.toLowerCase())
      if (!registro) {
        setAviso({ tono: 'warning', texto: `El código ${codigo} ya no está registrado.` })
        return
      }
      setEditandoCodigo(registro)
    } catch (e) {
      setAviso({ tono: 'danger', texto: `No se pudo leer el código: ${e}` })
    }
  }
  const guardarPrecioFila = () => {
    if (!precioFila) return
    const valor = leerNumero(precioFila.texto)
    // Como al agregar: cualquier número distinto de cero.
    if (!Number.isFinite(valor) || valor === 0) {
      setPrecioFila({ ...precioFila, error: 'Escribe un precio (distinto de cero).' })
      return
    }
    const fila = precioFila.fila
    setPrecioFila(null)
    conPrecio(valor, (codigoCaja) => {
      setCarrito((c) => cambiarFilas(c, (f, i) => (i === fila ? { producto: f.producto, precio: valor, codigoCaja } : null)))
      requestAnimationFrame(() => controlCarrito.current?.seleccionarFila(Math.min(fila, carrito.length - 1)))
    })
  }
  const filaMenu = menuCarrito ? carrito[menuCarrito.fila] : undefined
  const itemsMenuCarrito: NexMenuItem[] =
    menuCarrito && filaMenu?.regresa
      ? [{ id: 'quitar', label: 'Quitar del carrito', hint: 'Supr', tone: 'danger' as const, onSelect: () => quitarFilas([menuCarrito.fila]) }]
      : menuCarrito && filaMenu
      ? [
          { id: 'cantidad', label: 'Cambiar cantidad', hint: 'Tab', description: '0 lo quita del carrito.', onSelect: () => controlCarrito.current?.editarCantidad(menuCarrito.fila) },
          { id: 'sumar', label: 'Sumar uno', hint: '+', onSelect: () => fijarCantidad(menuCarrito.fila, filaMenu.cantidad + 1) },
          {
            id: 'restar',
            label: filaMenu.cantidad > 1 ? 'Restar uno' : 'Restar uno (lo quita)',
            hint: '−',
            onSelect: () => fijarCantidad(menuCarrito.fila, filaMenu.cantidad - 1),
          },
          {
            id: 'precio',
            label: 'Cambiar precio en esta venta',
            description: 'Solo en este carrito: no cambia el código ni el catálogo.',
            onSelect: () => setPrecioFila({ fila: menuCarrito.fila, texto: filaMenu.precio.toFixed(2), error: null }),
          },
          ...(filaMenu.codigo
            ? [
                {
                  id: 'codigo',
                  label: 'Editar nombre y precio del código',
                  description: editaCodigos
                    ? `Código ${filaMenu.codigo}: queda guardado para las siguientes ventas.`
                    : 'Necesitas el permiso «Editar códigos».',
                  disabled: !editaCodigos,
                  onSelect: () => void abrirEditarCodigo(filaMenu.codigo!),
                },
              ]
            : []),
          { id: 'quitar', label: 'Quitar del carrito', hint: 'Supr', tone: 'danger' as const, onSelect: () => quitarFilas([menuCarrito.fila]) },
        ]
      : []
  const cerrarMenuCarrito = () => {
    setMenuCarrito(null)
    // Sin acción (Escape, clic fuera): el foco vuelve a la hoja si no se fue a otro lado.
    requestAnimationFrame(() => {
      if (document.activeElement === document.body || !document.activeElement?.isConnected) controlCarrito.current?.enfocar()
    })
  }

  const intentarAgregar = () => {
    const nombre = producto.trim()
    const valorPrecio = leerNumero(precio)
    const valorCantidad = leerCantidad(cantidad)
    if (!nombre) {
      setErrorCaptura({ campo: 'producto', texto: 'Falta el producto.' })
      enfocarProducto()
      return
    }
    // Como la v2 y el núcleo: cualquier número distinto de cero (también negativo).
    if (!Number.isFinite(valorPrecio) || valorPrecio === 0) {
      setErrorCaptura({ campo: 'precio', texto: precio.trim() ? 'Escribe un número distinto de cero.' : 'Falta el precio.' })
      refPrecio.current?.focus()
      return
    }
    if (!(valorCantidad > 0)) {
      setErrorCaptura({ campo: 'cantidad', texto: 'Escribe un número entero, de 1 en adelante.' })
      return
    }
    conPrecio(valorPrecio, (codigoCaja) => {
      const siguiente = agregarAlCarrito(carrito, nombre, valorPrecio, valorCantidad)
      if (siguiente) setCarrito(codigoCaja ? siguiente.map((f) => (f.producto === nombre && f.precio === valorPrecio && !f.regresa ? { ...f, codigoCaja } : f)) : siguiente)
      limpiarEntrada()
      enfocarProducto()
    })
  }

  const hayCambio = carrito.some((f) => f.regresa)
  /** Cambio parejo: no hay nada que cobrar (ni se abre el cajón). */
  const cambioParejo = hayCambio && total === 0
  const abrirCobro = () => {
    if (hayCambio && total < 0) {
      setAviso({ tono: 'warning', texto: `No se regresa dinero: faltan ${dinero(-total)} para igualar lo que regresa. Agrega otra prenda.` })
      enfocarProducto()
      return
    }
    setConfirmarExacto(null)
    setErrorCobro(null)
    setCobro('')
    requestAnimationFrame(() => refRecibido.current?.focus())
  }

  // El núcleo valida el cobro (mismas reglas y textos que la v2) y registra la venta en la base.
  const [cobrando, setCobrando] = useState(false)
  const confirmarCobro = async (modo: ModoCobro = 'normal') => {
    if (cobrando) return
    setCobrando(true)
    try {
      const venta = await invoke<VentaRegistrada>('cobrar', {
        items: carrito.filter((f) => !f.regresa).map(({ producto, precio, cantidad }) => ({ producto, precio, cantidad })),
        recibido: cobro ?? '',
        sinTicket: modo === 'sinTicket',
        tarjeta: modo === 'tarjeta',
        regresan: carrito.flatMap((f) => (f.regresa ? [{ item_id: f.regresa.itemId, cantidad: -f.cantidad }] : [])),
        codigoCaja: codigoDelCarrito(carrito),
      })
      setAviso({
        tono: 'success',
        texto:
          cambioParejo
            ? `Cambio #${venta.venta_id} registrado: parejo, sin nada que cobrar.`
            : modo === 'tarjeta'
            ? `Venta #${venta.venta_id} pagada con tarjeta: ${dinero(venta.total)} (a Mercado Pago; no se abrió el cajón).`
            : modo === 'sinTicket'
              ? `Venta #${venta.venta_id} registrada sin ticket: ${dinero(venta.total)}.`
              : `Venta #${venta.venta_id} registrada: ${dinero(venta.total)}, recibido ${dinero(venta.recibido)}, cambio ${dinero(venta.cambio)}.`,
      })
      if (venta.aviso) setAviso({ tono: 'warning', texto: venta.aviso })
      setCarrito([])
      setCobro(null)
      setConfirmarExacto(null)
      setRecargaVentas((n) => n + 1)
      leerEstadoCaja()
      enfocarProducto()
    } catch (e) {
      // Los errores del monto (`ErrorCobro` del núcleo) van en Recibido; los demás, como aviso.
      if (String(e).startsWith('El monto')) setErrorCobro(String(e))
      else setAviso({ tono: 'warning', texto: String(e) })
      requestAnimationFrame(() => refRecibido.current?.select())
    } finally {
      setCobrando(false)
    }
  }

  const procesarEscaneo = useCallback(async (escaneo: Escaneo) => {
    // Con IMPRIMIR CÓDIGOS abierto, el código va a esa pantalla (no al carrito).
    if (destinoEscaneo.actual) {
      destinoEscaneo.actual(escaneo.codigo)
      return
    }
    // El escáner tecleó el código en el campo enfocado: se quita de ahí (en la hoja del carrito,
    // pudo empezar a escribir una cantidad: se descarta).
    controlCarrito.current?.cancelarEdicion()
    const quitar = (v: string) => (v.endsWith(escaneo.codigo) ? v.slice(0, -escaneo.codigo.length) : v)
    setProducto(quitar)
    setPrecio(quitar)
    setCantidad((v) => quitar(v) || '1')
    try {
      // El código de un ticket: cambio de prenda.
      if (esCodigoDeTicket(escaneo.codigo)) {
        const tickets = await invoke<TicketVenta[]>('buscar_ticket', { codigo: escaneo.codigo })
        setEscaneos((lista) => [{ ...escaneo, encontrado: tickets.length > 0 }, ...lista].slice(0, 6))
        if (tickets.length) {
          setCobro(null)
          setVista('carrito')
          setCambioPrenda(tickets)
        } else setAviso({ tono: 'warning', texto: `No hay ninguna venta con el ticket ${escaneo.codigo}.` })
        return
      }
      const registro = await medirConsulta(serieConsultas, () =>
        invoke<ProductoConPrecio | null>('buscar_codigo', { codigo: escaneo.codigo }),
      )
      setEscaneos((lista) => [{ ...escaneo, encontrado: registro !== null }, ...lista].slice(0, 6))
      if (registro) {
        setCarrito((c) => agregarAlCarrito(c, registro.producto, registro.precio, 1, escaneo.codigo) ?? c)
        setAviso({ tono: 'success', texto: `Escaneado: ${registro.producto} (${dinero(registro.precio)})` })
      } else {
        // Como la v2: se registra (producto y precio). Además, la v3 lo agrega al carrito.
        setRegistroCodigo(escaneo.codigo)
      }
    } catch (e) {
      setAviso({ tono: 'danger', texto: `Error al buscar el código: ${e}` })
    }
  }, [])

  // F11: toda la caja en pantalla completa (en Cámaras, F pone solo el reproductor).
  useEffect(() => {
    const alTeclear = (e: KeyboardEvent) => {
      if (e.key !== 'F11' || e.defaultPrevented) return
      e.preventDefault()
      const ventana = getCurrentWindow()
      void ventana.isFullscreen().then((f) => ventana.setFullscreen(!f)).catch(() => {})
    }
    window.addEventListener('keydown', alTeclear)
    return () => window.removeEventListener('keydown', alTeclear)
  }, [])

  // Teclado de toda la ventana: mide cada tecla y separa los escaneos del tecleo.
  useEffect(() => {
    const detector = new DetectorEscaner()
    const alTeclear = (e: KeyboardEvent) => {
      medirTecla(e, serieTeclas)
      const escaneo = detector.tecla(e)
      if (escaneo) {
        e.preventDefault()
        e.stopPropagation()
        void procesarEscaneo(escaneo)
      }
    }
    window.addEventListener('keydown', alTeclear, { capture: true })
    return () => window.removeEventListener('keydown', alTeclear, { capture: true })
  }, [procesarEscaneo])

  // Lectura directa del escáner (Rust, evdev): llega aunque otra app tenga el foco, y la ventana
  // pide pasar al frente. Apagada por defecto mientras la v2 sea la oficial (ver escaner.rs).
  const [escanerDirecto, setEscanerDirecto] = useState<{ activo: boolean; estado: string } | null>(null)
  // Impresora y cajón: simulados por defecto mientras la v2 sea la oficial (ver impresora.rs).
  const [impresora, setImpresora] = useState<{ real: boolean; estado: string } | null>(null)
  useEffect(() => {
    const leer = () => invoke<{ real: boolean; estado: string }>('estado_impresora').then(setImpresora, () => {})
    leer()
    const id = setInterval(leer, 2000)
    return () => clearInterval(id)
  }, [])
  const simulado = impresora?.real ? '' : ' (simulado)'
  const [etiquetadora, setEtiquetadora] = useState<{ real: boolean; estado: string; conectada: boolean } | null>(null)
  useEffect(() => {
    if (vista !== 'desarrollador') return
    const leer = () => invoke<{ real: boolean; estado: string; conectada: boolean }>('estado_etiquetadora').then(setEtiquetadora, () => {})
    leer()
    const id = setInterval(leer, 2000)
    return () => clearInterval(id)
  }, [vista])
  useEffect(() => {
    const quitar = listen<string>('escaneo', (e) => {
      setVista('carrito')
      void procesarEscaneo({ codigo: e.payload, ritmoMs: 0 })
    })
    return () => void quitar.then((f) => f())
  }, [procesarEscaneo])
  useEffect(() => {
    const leer = () => invoke<{ activo: boolean; estado: string }>('estado_escaner').then(setEscanerDirecto, () => {})
    leer()
    const id = setInterval(leer, 2000)
    return () => clearInterval(id)
  }, [])

  // Solo llegan las teclas que NexCombobox no usó: Intro con la lista cerrada.
  const teclaProducto = (e: ReactKeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') {
      e.preventDefault()
      if (producto.trim()) refPrecio.current?.focus()
      else if (carrito.length) abrirCobro()
      else void abrirCaja() // D23: Intro con el carrito vacío sigue las reglas del botón Abrir caja
    }
  }

  // Intro sin nada que lo use (el foco en el fondo, en un texto, tras un clic fuera de los campos)
  // hace lo mismo que en Producto: abrir la caja o cobrar. Antes había que tener Producto enfocado y
  // quien atiende no lo sabía. Va en burbuja: si un campo, botón, hoja o modal lo usó, ya no llega.
  const refIntroLibre = useRef<() => void>(() => {})
  refIntroLibre.current = () => {
    if (producto.trim()) refPrecio.current?.focus()
    else if (carrito.length) abrirCobro()
    else void abrirCaja()
  }
  useEffect(() => {
    if (vista !== 'carrito') return
    const alTeclear = (e: KeyboardEvent) => {
      if (e.key !== 'Enter' || e.defaultPrevented || e.repeat || e.ctrlKey || e.altKey || e.metaKey) return
      const destino = e.target instanceof Element ? e.target : null
      if (destino?.closest(USAN_INTRO)) return
      const boton = destino?.closest(BOTONES)
      if (boton && boton.matches(':focus-visible')) return
      if (document.querySelector('[aria-modal="true"], [role="dialog"], [role="menu"]')) return
      e.preventDefault()
      refIntroLibre.current()
    }
    window.addEventListener('keydown', alTeclear)
    return () => window.removeEventListener('keydown', alTeclear)
  }, [vista])

  // Intro en Precio o Cantidad agrega. Sin producto ni precio escritos no hay nada que agregar:
  // cobra o abre la caja, como Intro en Producto (quien atiende no tiene que volver a Producto).
  // Atajos Alt + letra de los botones (ATAJOS): hacen clic en el botón a la vista. Sin modal ni menú
  // abierto (el cobro, el código de la caja… tienen sus propias teclas). En captura: los campos y la
  // hoja no lo ven. AltGr (Alt derecho en teclados latinos) escribe caracteres: no cuenta.
  useEffect(() => {
    const alAtajo = (e: KeyboardEvent) => {
      if (!e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || e.getModifierState('AltGraph')) return
      const letra = /^Key([A-Z])$/.exec(e.code)?.[1]
      const inicio = e.key === 'Home'
      if (!letra && !inicio) return
      if (document.querySelector('[aria-modal="true"], [role="dialog"], [role="menu"]')) return
      // Alt + Inicio: de cualquier pantalla, de vuelta al Carrito con el foco en Producto.
      if (inicio) {
        e.preventDefault()
        e.stopPropagation()
        if (e.repeat) return
        setIrCamaras(null)
        setVista('carrito')
        enfocarProducto()
        return
      }
      const boton = document.querySelector<HTMLButtonElement>(`button[data-atajo="${letra}"]`)
      if (!boton) return
      e.preventDefault()
      e.stopPropagation()
      if (e.repeat || boton.disabled) return
      boton.click()
    }
    window.addEventListener('keydown', alAtajo, { capture: true })
    return () => window.removeEventListener('keydown', alAtajo, { capture: true })
  }, [])

  const teclaAgregar = (e: ReactKeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') {
      e.preventDefault()
      if (e.repeat) return
      if (!producto.trim() && !precio.trim()) refIntroLibre.current()
      else intentarAgregar()
    }
  }

  // D15/D17: Intro es siempre el cobro normal; sin ticket solo con su tecla (F4) o un clic.
  const teclaCobro = (e: ReactKeyboardEvent<HTMLElement>) => {
    if (e.key === 'Enter') {
      e.preventDefault()
      cobrarCon('normal')
    } else if (e.key === 'F4') {
      e.preventDefault()
      cobrarCon('sinTicket')
    } else if (e.key === 'F6') {
      e.preventDefault()
      cobrarCon('tarjeta')
    } else if (e.key === 'Escape' && confirmarExacto) {
      // Escape en la confirmación vuelve a pedir lo recibido (NexMorph no cierra si se previene).
      e.preventDefault()
      setConfirmarExacto(null)
    }
  }

  // Sin escribir lo recibido (pago exacto), se pide confirmarlo: la misma tecla otra vez (Intro, o
  // F4 sin ticket). Con una cantidad escrita, cobra directo.
  const cobrarCon = (modo: ModoCobro) => {
    if (cambioParejo) return void confirmarCobro('normal')
    const sinCantidad = cobro === null || cobro.trim() === ''
    if (sinCantidad && confirmarExacto !== modo) {
      setConfirmarExacto(modo)
      return
    }
    void confirmarCobro(modo)
  }
  const cerrarCobro = () => {
    setCobro(null)
    setErrorCobro(null)
    setConfirmarExacto(null)
    regresarFoco()
  }

  const hoy = toIsoDate(new Date())
  const recibido = cobro === null || cobro.trim() === '' ? total : leerNumero(cobro)

  // ---- Corte de caja (como la v2): se abre el cajón, se escribe el cambio que se queda en la caja
  // (piezas de cada billete y moneda), se confirma (Intro = Regresar) y VENTAS REALIZADAS de hoy
  // empieza con ese cambio. Rust imprime el ticket del corte.
  const [denominaciones, setDenominaciones] = useState<Denominacion[]>([])
  useEffect(() => {
    invoke<Denominacion[]>('denominaciones').then(setDenominaciones, () => {})
  }, [])
  const [corte, setCorte] = useState<{ cantidades: string[]; confirmar: boolean; error: string | null } | null>(null)
  const refPrimeraPieza = useRef<HTMLInputElement>(null)
  const refRegresar = useRef<HTMLButtonElement>(null)
  const piezas = (texto: string): number | null => (texto.trim() === '' ? 0 : /^\d+$/.test(texto.trim()) ? Number(texto.trim()) : null)
  const totalCorte = corte
    ? denominaciones.reduce((suma, d, i) => suma + d.valor * (piezas(corte.cantidades[i] ?? '') ?? 0), 0)
    : 0
  const abrirCorte = async () => {
    try {
      const fallo = await invoke<string | null>('abrir_caja_para_corte')
      if (fallo) setAviso({ tono: 'warning', texto: `${fallo} Puedes hacer el corte de todos modos.` })
      setRecargaVentas((n) => n + 1)
      setCorte({ cantidades: denominaciones.map(() => ''), confirmar: false, error: null })
      requestAnimationFrame(() => refPrimeraPieza.current?.focus())
    } catch (e) {
      setAviso({ tono: 'warning', texto: String(e) })
    }
  }
  const cerrarCorte = () => {
    setCorte(null)
    regresarFoco()
  }
  // Paso 1 → 2: se revisa lo escrito (mismos textos que la v2) y se pide confirmar.
  const pedirConfirmacionCorte = () => {
    if (!corte) return
    const mala = denominaciones.findIndex((_, i) => piezas(corte.cantidades[i] ?? '') === null)
    if (mala >= 0) {
      const d = denominaciones[mala]!
      setCorte({
        ...corte,
        error: `La cantidad de ${d.tipo.toLowerCase()}s de ${d.texto} no es válida: escriba cuántas piezas hay (un número entero) o déjelo vacío.`,
      })
      return
    }
    setCorte({ ...corte, confirmar: true, error: null })
    requestAnimationFrame(() => refRegresar.current?.focus())
  }
  // ---- Verificar el corte con el que empieza el día: la empleada cuenta el cambio y dice si cuadra.
  const [verificando, setVerificando] = useState<{ noCuadra: boolean; contado: string; error: string | null } | null>(null)
  const refContado = useRef<HTMLInputElement>(null)
  const corteHoy = estadoCaja?.corte_de_hoy ?? null
  const cerrarVerificacion = () => {
    setVerificando(null)
    regresarFoco()
  }
  const guardarVerificacion = async (contado: string) => {
    if (!corteHoy || !verificando) return
    try {
      const evento = await invoke<string>('verificar_corte', { corteId: corteHoy.id, contado })
      setVerificando(null)
      setAviso({ tono: evento.endsWith('CUADRA') ? 'success' : 'warning', texto: `Quedó registrado: ${evento}.` })
      setRecargaVentas((n) => n + 1)
      leerEstadoCaja()
      enfocarProducto()
    } catch (e) {
      setVerificando({ ...verificando, error: String(e) })
    }
  }
  const contadoVerificacion = verificando?.contado.trim() ? leerNumero(verificando.contado) : NaN
  const modalVerificacion = corteHoy && (
              <NexMorph.Target label="Verificar corte" className="caja__modal" size="content" panelStyle={ESTILO_MODAL}>
                {/* El panel se monta en <body>, fuera del NexProvider de la caja: se repite la forma. */}
                <NexProvider radius={redondez === 'tema' ? undefined : redondez} corner={esquina === 'tema' ? undefined : esquina} membraneShadow={sombraMembranas}>
                  <div className="caja__cobro">
                    <p className="caja__cobro-total">Debe haber: {dinero(corteHoy.esperado)}</p>
                    {corteHoy.ventas_despues > 0 && (
                      <p className="caja__nota">
                        Cambio del corte {dinero(corteHoy.total)} + {dinero(corteHoy.efectivo_despues)} de{' '}
                        {corteHoy.ventas_despues === 1 ? '1 venta' : `${corteHoy.ventas_despues} ventas`} en efectivo después del corte.
                      </p>
                    )}
                    <p className="caja__nota">
                      Corte {corteHoy.usuario ? `de ${corteHoy.usuario}, ` : ''}del {corteHoy.fecha} a las {corteHoy.hora.slice(0, 5)}. Cuenta todo
                      el dinero de la caja (puedes abrirla una vez sin código para contar) y di si cuadra. El desglose está en VENTAS REALIZADAS.
                    </p>
                    {verificando?.noCuadra ? (
                      <>
                        <Campo
                          ref={refContado}
                          label="¿Cuánto dinero hay en la caja?"
                          description={
                            Number.isFinite(contadoVerificacion)
                              ? contadoVerificacion < corteHoy.esperado
                                ? `Faltan ${dinero(corteHoy.esperado - contadoVerificacion)}`
                                : contadoVerificacion > corteHoy.esperado
                                  ? `Sobran ${dinero(contadoVerificacion - corteHoy.esperado)}`
                                  : 'Cuadra'
                              : 'Intro guarda · Escape cierra'
                          }
                          error={verificando.error ?? undefined}
                          inputMode="decimal"
                          leading="$"
                          value={verificando.contado}
                          onChange={(e) => setVerificando({ ...verificando, contado: e.target.value, error: null })}
                          onKeyDown={(e) => {
                            if (e.key === 'Enter') {
                              e.preventDefault()
                              void guardarVerificacion(verificando.contado)
                            }
                          }}
                        />
                        <div className="caja__cobro-acciones">
                          <NexButton appearance="filled" onClick={() => void guardarVerificacion(verificando.contado)}>
                            Guardar (Intro)
                          </NexButton>
                          <NexButton appearance="ghost" onClick={() => setVerificando({ noCuadra: false, contado: '', error: null })}>
                            Regresar
                          </NexButton>
                        </div>
                      </>
                    ) : (
                      <>
                        {verificando?.error && (
                          <p className="caja__aviso caja__aviso--danger" role="alert">
                            {verificando.error}
                          </p>
                        )}
                        <div className="caja__cobro-acciones">
                          <NexButton appearance="filled" onClick={() => void guardarVerificacion('')}>
                            Cuadra
                          </NexButton>
                          <NexButton
                            appearance="outlined"
                            tone="danger"
                            onClick={() => {
                              setVerificando({ noCuadra: true, contado: '', error: null })
                              requestAnimationFrame(() => refContado.current?.focus())
                            }}
                          >
                            No cuadra
                          </NexButton>
                          <NexButton appearance="ghost" onClick={() => void abrirCaja()}>
                            Abrir caja para contar
                          </NexButton>
                        </div>
                      </>
                    )}
                  </div>
                </NexProvider>
              </NexMorph.Target>
  )

  const hacerCorte = async () => {
    if (!corte) return
    try {
      const resumen = await invoke<string>('hacer_corte', { cantidades: corte.cantidades })
      setCorte(null)
      leerEstadoCaja()
      setAviso({ tono: 'success', texto: `Corte de caja hecho. Cambio en caja: ${resumen}.` })
      setFecha(hoy)
      setVista('ventas')
      setRecargaVentas((n) => n + 1)
      enfocarProducto()
    } catch (e) {
      setCorte({ ...corte, confirmar: false, error: String(e) })
    }
  }

  // Lo que hace cada acción de botón (`archivo_accion` de la v2). Las que aún no existen en la v3
  // devuelven el motivo y el botón se muestra deshabilitado.
  const accion = (nombre: string): (() => void) | string => {
    switch (nombre) {
      case 'cobrar_carrito':
        // Como la v2: con el carrito vacío, cobrar es abrir la caja (con sus reglas, D23).
        return () => (carrito.length ? abrirCobro() : void abrirCaja())
      case 'limpiar_carrito':
        return () => {
          setCarrito([])
          limpiarEntrada()
          setAviso({ tono: 'neutral', texto: 'Carrito vacío.' })
          enfocarProducto()
        }
      case 'abrir_caja':
        return () => void abrirCaja()
      case 'ver_ventas':
        return () => setVista('ventas')
      case 'ping':
        return () => setAviso({ tono: 'neutral', texto: 'pong' })
      case 'corte_de_caja':
        return () => void abrirCorte()
      case 'ver_codigos_de_barras':
        return () => setVerCodigosBarras(true)
      case 'autocompletado':
        return () => setVerCatalogo(true)
      case 'imprimir_codigo_de_barras':
      case 'imprimir_varios_codigos':
        return () => setVerImprimir(true)
      case 'ver_camaras':
        // Las cámaras de la v3 (fase 5): el vivo para todos; grabaciones, solo los dueños.
        return () => setVista('camaras')
      default:
        return `Acción desconocida en esta versión: ${nombre}.`
    }
  }
  const esDesarrollador = estadoCaja?.permisos.includes('desarrollador') ?? false

  // Actualizaciones. `silenciosa`: la búsqueda de fondo del desarrollador (la PC casi nunca tiene
  // internet): un fallo no se muestra y no pisa lo que ya se sabía ni una instalación en curso.
  const buscarActualizacion = (silenciosa: boolean) => {
    if (!silenciosa) setActualizacion({ paso: 'buscando' })
    invoke<{ actual: string; nueva: VersionNueva | null }>('buscar_actualizacion').then(
      (b) =>
        setActualizacion((antes) =>
          silenciosa && (antes.paso === 'instalando' || antes.paso === 'instalada' || antes.paso === 'buscando')
            ? antes
            : b.nueva
              ? { paso: 'hay', actual: b.actual, nueva: b.nueva }
              : { paso: 'al-dia', actual: b.actual },
        ),
      (e) => !silenciosa && setActualizacion({ paso: 'error', texto: String(e) }),
    )
  }
  const instalarActualizacion = (nueva: VersionNueva) => {
    setActualizacion({ paso: 'instalando', nueva })
    invoke<string>('instalar_actualizacion', { version: nueva.version }).then(
      (version) => setActualizacion({ paso: 'instalada', version }),
      (e) => setActualizacion({ paso: 'error', texto: String(e) }),
    )
  }
  const refBuscarActualizacion = useRef(buscarActualizacion)
  refBuscarActualizacion.current = buscarActualizacion
  useEffect(() => {
    if (!esDesarrollador) return
    const buscar = () => refBuscarActualizacion.current(true)
    buscar()
    const id = setInterval(buscar, BUSCAR_ACTUALIZACION_MS)
    return () => clearInterval(id)
  }, [esDesarrollador])

  // Arranque de esta PC (Desarrollador): abrir al iniciar sesión y pantalla completa (`arranque.rs`).
  const [arranque, setArranque] = useState<{ abrir_al_iniciar_sesion: boolean; pantalla_completa: boolean } | null>(null)
  useEffect(() => {
    if (vista !== 'desarrollador') return
    invoke<typeof arranque>('arranque').then(setArranque, (e) => setAviso({ tono: 'danger', texto: `No se pudo leer el arranque: ${e}` }))
  }, [vista, setAviso])
  const guardarArranque = (nuevo: NonNullable<typeof arranque>) => {
    const antes = arranque
    setArranque(nuevo)
    invoke('guardar_arranque', { ajuste: nuevo }).catch((e) => {
      setArranque(antes)
      setAviso({ tono: 'danger', texto: `No se pudo guardar el arranque: ${e}` })
    })
  }

  const [cambiandoUsuario, setCambiandoUsuario] = useState(false)
  const cambiarUsuario = () => {
    setCambiandoUsuario(true)
    invoke<string>('cambiar_usuario_sistema').then(
      () => setCambiandoUsuario(false),
      (e) => {
        setCambiandoUsuario(false)
        setAviso({ tono: 'danger', texto: String(e) })
      },
    )
  }
  /** Dueños ("abrir caja sin límite") y desarrollo: grabaciones, exportar e información del DVR. */
  const veGrabaciones = esDesarrollador || (estadoCaja?.permisos.includes('abrir_caja_sin_limite') ?? false)

  // Cada acción de botón; las que abren un modal lo hacen desde su botón (NexMorph: la superficie
  // crece desde él). Si el usuario no tiene ese botón, el modal aparece igual, sin origen.
  const tieneBoton = (nombre: string) => botones.some((b) => b.accion === nombre)
  const modalCobro = (
              <NexMorph.Target label="Cobrar" className="caja__modal" size="content" panelStyle={{ width: 'min(540px, calc(100vw - 32px))' }}>
                {/* El panel se monta en <body>, fuera del NexProvider de la caja: se repite la forma. */}
                <NexProvider radius={redondez === 'tema' ? undefined : redondez} corner={esquina === 'tema' ? undefined : esquina} membraneShadow={sombraMembranas}>
                  {/* Intro, F4 y Escape en TODO el modal (no solo en el campo): si el foco quedó en el
                      panel o en un botón, Intro también cobra. */}
                  <div className="caja__cobro" onKeyDown={teclaCobro}>
                    {cambioParejo ? (
                      <>
                        <p className="caja__cobro-total">Cambio parejo</p>
                        <p className="caja__nota">Cuesta lo mismo: no hay nada que cobrar y no se abre el cajón. Sale el ticket del cambio.</p>
                        <div className="caja__cobro-acciones">
                          <NexButton appearance="filled" autoFocus data-nx-autofocus="" onClick={() => cobrarCon('normal')} disabled={cobrando}>
                            Registrar el cambio (Intro)
                          </NexButton>
                          <NexButton appearance="ghost" onClick={cerrarCobro}>Cancelar</NexButton>
                        </div>
                      </>
                    ) : (
                      <>
                    <p className="caja__cobro-total">{hayCambio ? 'Cobrar la diferencia:' : 'Cobrar'} {dinero(total)}</p>
                    <Campo
                      ref={refRecibido}
                      label="Recibido"
                      description="Intro sin escribir nada = pago exacto · F4 sin ticket · F6 tarjeta · Escape cancela"
                      inputMode="decimal"
                      leading="$"
                      value={cobro ?? ''}
                      data-nx-autofocus=""
                      onChange={(e) => {
                        setCobro(e.target.value)
                        setErrorCobro(null)
                        setConfirmarExacto(null)
                      }}
                      error={errorCobro ?? undefined}
                    />
                    <p className="caja__cambio">
                      Cambio: <strong>{recibido >= total ? dinero(recibido - total) : '—'}</strong>
                    </p>
                    {confirmarExacto && (
                      <p className="caja__aviso caja__aviso--warning" role="alert">
                        {confirmarExacto === 'tarjeta'
                          ? `¿Cobrar ${dinero(total)} con tarjeta (a Mercado Pago, sin abrir el cajón)? F6 otra vez para cobrar`
                          : confirmarExacto === 'sinTicket'
                            ? `¿Cobrar ${dinero(total)} sin ticket, pago exacto? F4 otra vez para cobrar`
                            : `¿Pago exacto de ${dinero(total)}, sin cambio? Intro otra vez para cobrar`}{' '}
                        · Escape para escribir lo recibido
                      </p>
                    )}
                    <div className="caja__cobro-acciones">
                      <NexButton appearance="filled" onClick={() => cobrarCon('normal')} disabled={cobrando}>
                        {confirmarExacto === 'normal' ? 'Sí, pago exacto (Intro)' : 'Cobrar (Intro)'}
                      </NexButton>
                      <NexButton appearance="outlined" onClick={() => cobrarCon('sinTicket')} disabled={cobrando}>
                        {confirmarExacto === 'sinTicket' ? 'Sí, sin ticket (F4)' : 'Sin ticket (F4)'}
                      </NexButton>
                      <NexButton appearance="outlined" onClick={() => cobrarCon('tarjeta')} disabled={cobrando}>
                        {confirmarExacto === 'tarjeta' ? 'Sí, con tarjeta (F6)' : 'Tarjeta (F6)'}
                      </NexButton>
                      <NexButton appearance="ghost" onClick={cerrarCobro}>Cancelar</NexButton>
                    </div>
                      </>
                    )}
                  </div>
                </NexProvider>
              </NexMorph.Target>
  )
  const modalCodigo = (
              <NexMorph.Target label="Código de autorización" className="caja__modal" size="content" panelStyle={ESTILO_MODAL}>
                {/* El panel se monta en <body>, fuera del NexProvider de la caja: se repite la forma. */}
                <NexProvider radius={redondez === 'tema' ? undefined : redondez} corner={esquina === 'tema' ? undefined : esquina} membraneShadow={sombraMembranas}>
                  <div className="caja__cobro">
                    <p className="caja__cobro-total">Abrir caja con código</p>
                    <Campo
                      ref={refCodigo}
                      autoFocus
                      label="Código de autorización"
                      description="Lo da quien tiene permiso para abrir la caja. Sirve una sola vez · Escape cancela"
                      type="password"
                      value={pideCodigo ?? ''}
                      error={errorCodigo ?? undefined}
                      onChange={(e) => (setPideCodigo(e.target.value), setErrorCodigo(null))}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') {
                          e.preventDefault()
                          void abrirCaja(pideCodigo ?? '')
                        }
                      }}
                    />
                    <div className="caja__cobro-acciones">
                      <NexButton appearance="filled" onClick={() => void abrirCaja(pideCodigo ?? '')}>
                        Abrir caja (Intro)
                      </NexButton>
                      <NexButton appearance="ghost" onClick={() => (setPideCodigo(null), regresarFoco())}>Cancelar</NexButton>
                    </div>
                  </div>
                </NexProvider>
              </NexMorph.Target>
  )
  // Corte: cinco billetes y las monedas (en pesos) en una cuadrícula de 3 × 2, la etiqueta arriba
  // de cada campo (los $ quedan alineados) y el subtotal debajo.
  const celdasCorte = denominaciones.map((d, i) => {
    const n = piezas(corte?.cantidades[i] ?? '')
    return (
      <Campo
        key={i}
        ref={i === 0 ? refPrimeraPieza : undefined}
        autoFocus={i === 0}
        label={d.tipo === 'MONEDA' ? 'Monedas (pesos)' : `Billetes de ${d.texto}`}
        description={n === null ? undefined : n ? `= ${dinero(d.valor * n)}` : '\u00a0'}
        error={n === null ? 'Solo números enteros' : undefined}
        inputMode="numeric"
        value={corte?.cantidades[i] ?? ''}
        disabled={corte?.confirmar}
        onChange={(e) =>
          corte && setCorte({ ...corte, error: null, cantidades: corte.cantidades.map((c, j) => (j === i ? e.target.value : c)) })
        }
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault()
            pedirConfirmacionCorte()
          }
        }}
      />
    )
  })
  const modalCorte = (
              <NexMorph.Target label="Corte de caja" className="caja__modal" size="content" panelStyle={{ width: 'min(560px, calc(100vw - 32px))' }}>
                {/* El panel se monta en <body>, fuera del NexProvider de la caja: se repite la forma. */}
                <NexProvider radius={redondez === 'tema' ? undefined : redondez} corner={esquina === 'tema' ? undefined : esquina} membraneShadow={sombraMembranas}>
                  <div className="caja__cobro">
                    <p className="caja__cobro-total">Corte de caja</p>
                    <p className="caja__nota">
                      Escriba cuántos billetes de cada uno se quedan en la caja como cambio, y cuánto suman las monedas en pesos.
                      Lo que no haya, déjelo vacío. Intro sigue.
                    </p>
                    <div className="caja__corte" data-fila-campos="">{celdasCorte}</div>
                    <p className="caja__corte-total">Total de cambio: {dinero(totalCorte)}</p>
                    {corte?.error && (
                      <p className="caja__aviso caja__aviso--danger" role="alert">
                        {corte.error}
                      </p>
                    )}
                    {corte?.confirmar ? (
                      <>
                        <p className="caja__aviso caja__aviso--warning" role="alert">
                          Se hará el corte con {dinero(totalCorte)} de cambio en la caja. Las ventas de hoy hechas hasta ahora
                          dejarán de verse en la tabla (siguen guardadas y se pueden revisar eligiendo el día).
                        </p>
                        <div className="caja__cobro-acciones">
                          <NexButton ref={refRegresar} appearance="filled" onClick={() => corte && setCorte({ ...corte, confirmar: false })}>
                            Regresar (Intro)
                          </NexButton>
                          <NexButton appearance="outlined" tone="danger" onClick={() => void hacerCorte()}>
                            Hacer el corte
                          </NexButton>
                        </div>
                      </>
                    ) : (
                      <div className="caja__cobro-acciones">
                        <NexButton appearance="filled" onClick={pedirConfirmacionCorte}>
                          Hacer corte (Intro)
                        </NexButton>
                        <NexButton appearance="ghost" onClick={cerrarCorte}>
                          Cancelar
                        </NexButton>
                      </div>
                    )}
                  </div>
                </NexProvider>
              </NexMorph.Target>
  )
  // LIMPIAR y COBRAR van pegados bajo el carrito (en ese orden), no en la columna. Siguen siendo
  // botones configurables: solo salen si este usuario los tiene.
  const ACCIONES_HOJA = ['limpiar_carrito', 'cobrar_carrito']
  const botonesHoja = ACCIONES_HOJA.flatMap((a) => botones.filter((b) => b.accion === a))
  const botonesColumna = botones.filter((b) => !ACCIONES_HOJA.includes(b.accion))
  const botonDe = (b: Boton, enHoja = false) => {
    const hacer = accion(b.accion)
    const deshabilitado = typeof hacer === 'string' || turnoPerdido
    // LIMPIAR bajo la hoja: solo la escoba.
    const soloIcono = enHoja && b.accion === 'limpiar_carrito'
    const atajo: string | undefined = ATAJOS[b.accion]
    const boton = (
      <NexButton
        key={b.id}
        className={enHoja ? `caja__accion-hoja caja__accion-hoja--${b.accion === 'cobrar_carrito' ? 'cobrar' : 'limpiar'}` : undefined}
        appearance={b.accion === 'cobrar_carrito' ? 'filled' : 'default'}
        // Compactos (como la hoja de la v2): con la densidad normal, 10 botones no caben en una
        // ventana de ~600 px y la página se desplaza (segunda barra junto a la de VENTAS REALIZADAS).
        density="compact"
        fullWidth={!enHoja}
        contentAlign={soloIcono ? 'center' : 'start'}
        // LIMPIAR (solo icono) más grande: la escoba con sus destellos no se distinguía a 18 px.
        iconStart={<Icono nombre={b.accion} tam={soloIcono ? 22 : 18} />}
        disabled={deshabilitado}
        title={typeof hacer === 'string' ? hacer : soloIcono ? `${b.etiqueta}${atajo ? ` (Alt+${atajo})` : ''}` : undefined}
        aria-label={soloIcono ? b.etiqueta : undefined}
        aria-keyshortcuts={atajo ? `Alt+${atajo}` : undefined}
        data-atajo={atajo}
        onClick={typeof hacer === 'string' ? undefined : hacer}
      >
        {soloIcono ? undefined : <span className="caja__boton-texto">{b.etiqueta}</span>}
        {atajo && (
          <span className="caja__atajo" aria-hidden="true">
            Alt+{atajo}
          </span>
        )}
        {enHoja && b.accion === 'cobrar_carrito' && <CurvaHoja />}
      </NexButton>
    )
    if (b.accion === 'cobrar_carrito')
      return (
        <NexMorph key={b.id} open={cobro !== null} onOpenChange={(abierto) => !abierto && cerrarCobro()}>
          <NexMorph.Source>{boton}</NexMorph.Source>
          {modalCobro}
        </NexMorph>
      )
    if (b.accion === 'abrir_caja')
      return (
        <NexMorph key={b.id} open={pideCodigo !== null} onOpenChange={(abierto) => !abierto && (setPideCodigo(null), regresarFoco())}>
          <NexMorph.Source>{boton}</NexMorph.Source>
          {modalCodigo}
        </NexMorph>
      )
    if (b.accion === 'imprimir_varios_codigos' || b.accion === 'imprimir_codigo_de_barras')
      return (
        <NexMorph key={b.id} open={verImprimir} onOpenChange={(abierto) => !abierto && (setVerImprimir(false), regresarFoco())}>
          <NexMorph.Source>{boton}</NexMorph.Source>
          <NexMorph.Target label="Imprimir códigos" className="caja__modal" size="content" panelStyle={{ width: 'min(640px, calc(100vw - 32px))' }}>
            <NexProvider radius={redondez === 'tema' ? undefined : redondez} corner={esquina === 'tema' ? undefined : esquina} membraneShadow={sombraMembranas}>
              {verImprimir && (
                <PanelImprimirCodigos
                  cerrar={() => (setVerImprimir(false), regresarFoco())}
                  listo={(texto) => {
                    setVerImprimir(false)
                    setAviso({ tono: 'success', texto: `Impresas: ${texto}` })
                    enfocarProducto()
                  }}
                />
              )}
            </NexProvider>
          </NexMorph.Target>
        </NexMorph>
      )
    if (b.accion === 'autocompletado')
      return (
        <NexMorph key={b.id} open={verCatalogo} onOpenChange={(abierto) => !abierto && (setVerCatalogo(false), regresarFoco())}>
          <NexMorph.Source>{boton}</NexMorph.Source>
          <NexMorph.Target label="Catálogo" className="caja__modal" size="content" panelStyle={{ width: 'min(720px, calc(100vw - 32px))' }}>
            <NexProvider radius={redondez === 'tema' ? undefined : redondez} corner={esquina === 'tema' ? undefined : esquina} membraneShadow={sombraMembranas}>
              <PanelCatalogo cerrar={() => (setVerCatalogo(false), regresarFoco())} />
            </NexProvider>
          </NexMorph.Target>
        </NexMorph>
      )
    if (b.accion === 'ver_codigos_de_barras')
      return (
        <NexMorph key={b.id} open={verCodigosBarras} onOpenChange={(abierto) => !abierto && (setVerCodigosBarras(false), regresarFoco())}>
          <NexMorph.Source>{boton}</NexMorph.Source>
          <NexMorph.Target label="Códigos de barras" className="caja__modal" size="content" panelStyle={{ width: 'min(760px, calc(100vw - 32px))' }}>
            <NexProvider radius={redondez === 'tema' ? undefined : redondez} corner={esquina === 'tema' ? undefined : esquina} membraneShadow={sombraMembranas}>
              <PanelCodigos puedeEditar={editaCodigos} cerrar={() => (setVerCodigosBarras(false), regresarFoco())} />
            </NexProvider>
          </NexMorph.Target>
        </NexMorph>
      )
    if (b.accion === 'corte_de_caja')
      return (
        <NexMorph key={b.id} open={corte !== null} onOpenChange={(abierto) => !abierto && cerrarCorte()}>
          <NexMorph.Source>
            {/* Badge: "Listo $…" mientras nadie venda después del último corte; si no, "Sin corte". */}
            <div className="caja__con-badge">
              {boton}
              {estadoCaja && (
                <NexBadge
                  className="caja__badge-esquina"
                  appearance="filled"
                  tone={estadoCaja.corte_listo ? 'success' : 'warning'}
                  title={
                    estadoCaja.corte_listo
                      ? `Corte del ${estadoCaja.corte_listo.fecha} a las ${estadoCaja.corte_listo.hora.slice(0, 5)}; nadie ha vendido después`
                      : 'Se vendió después del último corte (o no hay corte)'
                  }
                >
                  {estadoCaja.corte_listo ? `Listo ${dinero(estadoCaja.corte_listo.total)}` : 'Sin corte'}
                </NexBadge>
              )}
            </div>
          </NexMorph.Source>
          {modalCorte}
        </NexMorph>
      )
    return boton
  }

  const conVentas = useMemo(() => new Set(fechas), [fechas])

  return (
    <NexProvider
      theme={tema}
      motion={movimiento}
      density="comfortable"
      liquid={gotaSimetrica ? 'symmetric' : 'spring'}
      hitArea={hoverMembrana ? 'membrane' : 'box'}
      radius={redondez === 'tema' ? undefined : redondez}
      corner={esquina === 'tema' ? undefined : esquina}
      membraneShadow={sombraMembranas}
      canvas
      className="caja"
      style={
        {
          '--nx-liquid-thin': String(gotaAncho),
          '--nx-liquid-stretch': String(gotaEstiramiento),
        } as CSSProperties
      }
    >
      {/* En Cámaras, el video usa todo el ancho: sin la columna de botones. */}
      <main className={vista === 'camaras' ? 'caja__cuerpo caja__cuerpo--camaras' : 'caja__cuerpo'}>
        <section className="caja__venta" aria-label="Caja">
          <NexSegmented
            aria-label="Pantalla"
            density="compact"
            value={vista}
            onValueChange={(v) => {
              setIrCamaras(null)
              setVista(v as Vista)
            }}
            options={[
              {
                value: 'carrito',
                label: (
                  <span title="Volver al carrito (Alt+Inicio)">
                    Carrito <kbd className="caja__atajo-pestana">Alt+Inicio</kbd>
                  </span>
                ),
              },
              { value: 'ventas', label: 'Ver ventas' },
              { value: 'camaras', label: 'Cámaras' },
              { value: 'configuracion', label: 'Configuración' },
              ...(esDesarrollador
                ? [
                    { value: 'botones', label: 'Botones' },
                    { value: 'permisos', label: 'Permisos' },
                    { value: 'desarrollador', label: 'Desarrollador' },
                  ]
                : []),
            ]}
          />

          {turnoPerdido && (
            <p className="caja__aviso caja__aviso--danger" role="alert">
              Otra caja tomó el turno. Esta caja se cierra en unos segundos (las ventas ya registradas quedan guardadas).
            </p>
          )}




          <NexToaster placement="bottom-start" closeLabel="Cerrar aviso" />

          {/* El corte con el que empieza el día: mientras nadie lo verifique, se avisa con su botón. */}
          {vista === 'carrito' && corteHoy && !corteHoy.verificacion && (
            <div className="caja__verificar">
              <span>
                Debe haber en la caja: <strong>{dinero(corteHoy.esperado)}</strong>
                {corteHoy.ventas_despues > 0 ? ` (cambio ${dinero(corteHoy.total)} + ventas ${dinero(corteHoy.efectivo_despues)})` : ''} · corte
                {corteHoy.usuario ? ` de ${corteHoy.usuario}` : ''} del {corteHoy.fecha} a las {corteHoy.hora.slice(0, 5)}, sin verificar
              </span>
              <NexMorph open={verificando !== null} onOpenChange={(abierto) => !abierto && cerrarVerificacion()}>
                <NexMorph.Source>
                  <NexButton appearance="outlined" density="compact" onClick={() => setVerificando({ noCuadra: false, contado: '', error: null })}>
                    Verificar corte
                  </NexButton>
                </NexMorph.Source>
                {modalVerificacion}
              </NexMorph>
            </div>
          )}
          {vista === 'carrito' && corteHoy?.verificacion && (
            <p className="caja__nota">
              Corte del {corteHoy.fecha} verificado
              {corteHoy.verificacion.usuario ? ` por ${corteHoy.verificacion.usuario}` : ''} el {corteHoy.verificacion.en}: se contaron{' '}
              {dinero(corteHoy.verificacion.contado)} de {dinero(corteHoy.verificacion.esperado)}.
            </p>
          )}

          {vista === 'carrito' && (
            <>
              {/* Pegados encima del carrito, en una sola pieza con la hoja (como LIMPIAR y COBRAR abajo). */}
              <div className="caja__entrada caja__entrada--hoja" data-fila-campos="" style={columnasEntrada}>
                <CampoConSugerencias
                  ref={refProducto}
                  label="Producto"
                  value={producto}
                  options={opciones}
                  filter={false}
                  tabSelects
                  autoFocus
                  error={errorDe('producto')}
                  onValueChange={(v) => (setProducto(v), setErrorCaptura(null))}
                  onOptionSelect={() => requestAnimationFrame(() => refPrecio.current?.focus())}
                  onKeyDown={teclaProducto}
                />
                <Campo
                  ref={refPrecio}
                  label="Precio"
                  inputMode="decimal"
                  value={precio}
                  leading="$"
                  error={errorDe('precio')}
                  onChange={(e) => (setPrecio(e.target.value), setErrorCaptura(null))}
                  onKeyDown={teclaAgregar}
                />
                <Campo
                  label="Cantidad"
                  inputMode="numeric"
                  value={cantidad}
                  error={errorDe('cantidad')}
                  onChange={(e) => (setCantidad(e.target.value), setErrorCaptura(null))}
                  onKeyDown={teclaAgregar}
                />
              </div>

              <div
                ref={refHoja}
                data-tab-propio=""
                className={['caja__marco-hoja', !carrito.length && 'caja__marco-hoja--vacio', botonesHoja.length > 0 && 'caja__marco-hoja--con-acciones'].filter(Boolean).join(' ')}
              >
                <NexSheets
                  className="caja__hoja"
                  headerCursors={NEX_CURSORS.adwaita}
                  workbook={libroCarrito}
                  onChange={alCambiarHojaCarrito}
                  canEdit={(a) => a.column === COLUMNA_CANTIDAD && a.row < carrito.length && !carrito[a.row]?.regresa}
                  extent={false}
                  height={altoHojaCarrito(carrito, marcoHoja.extraAlto)}
                  label="Carrito"
                  columnLabels="name"
                  columnFormats={FORMATOS_CARRITO}
                  locale={IDIOMA_HOJAS}
                  tabs={false}
                  statusBar={false}
                  toolbar={false}
                  formulaBar={false}
                >
                  <FilasDelCarrito
                    filas={carrito.length}
                    raiz={refHoja}
                    control={controlCarrito}
                    alMenu={(fila, punto) => setMenuCarrito({ fila, ...punto })}
                    alSalir={enfocarProducto}
                    alQuitar={quitarFilas}
                    alSumar={(fila, cuanto) => carrito[fila] && fijarCantidad(fila, carrito[fila].cantidad + cuanto)}
                    alIntro={() => refIntroLibre.current()}
                  />
                </NexSheets>
                {/* La última fila no dibuja su línea de abajo: la hoja ya tiene borde y se veía doble.
                    (NexSheets no marca la última fila; se elige por su número.) */}
                <style>{`.caja__marco-hoja .nx-sheet__row[aria-rowindex="${Math.max(carrito.length, 1) + 1}"] > :is(*, .nx-sheet__cell[aria-colindex]) { box-shadow: inset -1px 0 var(--nx-sheet-grid); }
.caja__marco-hoja .nx-sheet__row[aria-rowindex="${Math.max(carrito.length, 1) + 1}"] > .nx-sheet__cell[aria-colindex="5"] { box-shadow: none; }`}</style>
                <MenuCarrito
                  abierto={menuCarrito && filaMenu ? { x: menuCarrito.x, y: menuCarrito.y, titulo: filaMenu.producto } : null}
                  items={itemsMenuCarrito}
                  cerrar={cerrarMenuCarrito}
                />
                {/* Como en la v2: con el carrito vacío, la fila se ve como una sola celda con el aviso
                    (NexSheets no fusiona celdas: se cubre la fila). */}
                {carrito.length === 0 && (
                  <div className="caja__carrito-vacio" style={{ height: ALTO_FILA_HOJA - 1, left: marcoHoja.anchoRotulos }}>
                    El carrito está vacío
                  </div>
                )}
              </div>

              {/* LIMPIAR mide lo que la columna de rótulos: la unión con COBRAR cae sobre su línea. */}
              <div className="caja__pie-hoja" style={{ '--caja-ancho-rotulos': `${BORDE_HOJA + marcoHoja.anchoRotulos}px` } as CSSProperties}>
                {botonesHoja.length > 0 && (
                  <div className="caja__acciones-hoja" role="group" aria-label="Carrito">
                    {botonesHoja.map((b) => botonDe(b, true))}
                  </div>
                )}
                <div className="caja__total">
                  <span>Total</span>
                  <strong>{dinero(total)}</strong>
                </div>
              </div>
              {estadoCaja?.administra_codigos && (
                <p className="caja__nota">
                  Recuerda a la empleada: al vender un pantalón de mezclilla debe escribir el nombre completo, «pantalón de mezclilla», o
                  escanear su etiqueta. Solo así puede aceptar el cambio sin pedirles un código de caja.
                </p>
              )}
            </>
          )}

          {vista === 'ventas' && (
            <section className="caja__ventas" aria-label="Ventas realizadas">
              <div className="caja__ventas-cabecera">
                {veAperturas ? <NexSegmented
                  aria-label="Tabla"
                  density="compact"
                  value={tablaVentas}
                  onValueChange={(v) => setTablaVentas(v as typeof tablaVentas)}
                  options={[
                    { value: 'ventas', label: estadoCaja?.ve_otros_dias ? 'Ventas realizadas' : 'Ventas de hoy' },
                    { value: 'aperturas', label: `Aperturas de caja (${aperturas.length})` },
                  ]}
                /> : <h2>Ventas de hoy</h2>}
                {estadoCaja?.ve_otros_dias && (
                  <NexDatePicker
                    label="Día"
                    hideLabel
                    locale="es-MX"
                    value={fecha}
                    onValueChange={setFecha}
                    max={hoy}
                    isDateMarked={(d) => conVentas.has(d)}
                    format={{ weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' }}
                  />
                )}
                <NexButton appearance="outlined" density="compact" onClick={() => setCambioPrenda('buscar')}>
                  Cambio de prenda
                </NexButton>
              </div>
              {veAperturas && tablaVentas === 'aperturas' && (
                <TablaAperturas
                  aperturas={aperturas}
                  verCamaras={
                    veGrabaciones
                      ? (a) => {
                          setIrCamaras(momentoDe(a) - ANTES_DE_LA_APERTURA_MS)
                          setVista('camaras')
                        }
                      : null
                  }
                />
              )}
              {(!veAperturas || tablaVentas === 'ventas') && <div ref={refVentas}>
                {lineasVenta.length ? (
                  <NexSheets
                    className="caja__hoja caja__hoja--ventas"
                    headerCursors={NEX_CURSORS.adwaita}
                    workbook={libroVentas}
                    readOnly
                    extent={false}
                    height={altoHojaVentas(lineasVenta, marcoVentas.extraAlto, altoVentas)}
                    label={`Ventas del ${fecha}`}
                    columnLabels="name"
                    columnFormats={FORMATOS_VENTAS}
                    locale={IDIOMA_HOJAS}
                    tabs={false}
                    statusBar={false}
                    toolbar={false}
                    formulaBar={false}
                  />
                ) : (
                  <p className="caja__nota">No hay ventas ese día.</p>
                )}
              </div>}
              {(!veAperturas || tablaVentas === 'ventas') && lineasVenta.length > 0 && (() => {
                // El total de la tabla (como el TOTAL de la hoja de la v2): con el cambio del corte, si
                // el día empieza con él, es lo que debe haber en la caja.
                // Separado: el efectivo (lo que debe haber en la caja) y lo pagado con tarjeta (Mercado Pago).
                const suma = (filtro: (l: LineaVenta) => boolean) => lineasVenta.filter(filtro).reduce((s, l) => s + (l.subtotal ?? 0), 0)
                const efectivo = suma((l) => !l.tarjeta)
                const tarjeta = suma((l) => l.tarjeta)
                const cambio = suma((l) => l.producto.startsWith('CAMBIO:'))
                return (
                  <div className="caja__total caja__total--ventas">
                    {cambio !== 0 && <span className="caja__nota">incluye {dinero(cambio)} de cambio del corte</span>}
                    {tarjeta !== 0 && (
                      <span className="caja__nota">
                        Tarjeta (Mercado Pago): <strong>{dinero(tarjeta)}</strong>
                      </span>
                    )}
                    <span>{tarjeta !== 0 ? 'Efectivo' : 'Total'}</span>
                    <strong>{dinero(efectivo)}</strong>
                  </div>
                )
              })()}
            </section>
          )}

          {vista === 'botones' && esDesarrollador && <PanelBotones alCambiar={leerBotones} />}

          {vista === 'permisos' && esDesarrollador && <PanelPermisos alCambiar={leerEstadoCaja} />}

          {vista === 'camaras' && estadoCaja && <PanelCamaras key={irCamaras ?? 'normal'} grabaciones={veGrabaciones} ir={irCamaras} />}

          {vista === 'configuracion' && (
            <section className="caja__configuracion" aria-label="Configuración">
              <h3>Aspecto</h3>
              <p className="caja__nota">Se guarda en tu cuenta: cada usuario de la computadora tiene la suya.</p>
              <NexSelect label="Tema" value={tema} onValueChange={setTema} options={TEMAS.map((t) => ({ value: t, label: NOMBRE_TEMA[t] ?? t }))} />
              <NexSelect
                label="Movimiento"
                value={movimiento}
                onValueChange={(v) => setMovimiento(v as NexMotion)}
                options={MOVIMIENTOS.map((m) => ({ value: m, label: NOMBRE_MOVIMIENTO[m] }))}
              />
              <NexSelect label="Redondez de los controles" value={redondez} onValueChange={(v) => setRedondez(v as NexRadius | 'tema')} options={REDONDECES} />
              <NexSelect label="Forma de las esquinas" value={esquina} onValueChange={(v) => setEsquina(v as NexCorner | 'tema')} options={ESQUINAS} />
            </section>
          )}

          {vista === 'desarrollador' && esDesarrollador && (
            <section className="caja__medicion" aria-label="Desarrollador">
              <Medida titulo="Tecla → pantalla" resumen={resumenTeclas} nota="incluye hasta 1 cuadro (≈16 ms)" />
              <Medida titulo="Consulta a Rust" resumen={resumenConsultas} nota="autocompletado y códigos" />

              <h3>Escaneos</h3>
              {escaneos.length === 0 ? (
                <p className="caja__nota">Escanea algo para ver su ritmo.</p>
              ) : (
                <ul className="caja__escaneos">
                  {escaneos.map((e, i) => (
                    <li key={i}>
                      <code>{e.codigo}</code> · {e.ritmoMs.toFixed(1)} ms/tecla · {e.encontrado ? 'registrado' : 'no registrado'}
                    </li>
                  ))}
                </ul>
              )}

              <NexButton
                appearance="outlined"
                tabIndex={-1}
                onClick={() => {
                  serieTeclas.limpiar()
                  serieConsultas.limpiar()
                  setEscaneos([])
                }}
              >
                Reiniciar mediciones
              </NexButton>

              <h3>Impresora y cajón</h3>
              <NexCheckbox
                label="Impresora y cajón reales"
                description="Imprime los tickets y abre el cajón de verdad. Apagado, se simula: el último ticket queda en ultimo_ticket.bin junto a la base. Mientras la v2 sea la oficial, encenderlo imprime tickets de más y abre el cajón en cada venta de prueba."
                checked={impresora?.real ?? false}
                onChange={(e) => void invoke<{ real: boolean; estado: string }>('impresora_real', { activar: e.target.checked }).then(setImpresora)}
              />
              {impresora && <p className="caja__nota">Estado: {impresora.estado}</p>}

              <NexCheckbox
                label="Etiquetadora NIIMBOT real"
                description="Imprime las etiquetas de IMPRIMIR CÓDIGOS. Apagado, se simula: cada etiqueta queda como ultima_etiqueta_N.pbm junto a la base."
                checked={etiquetadora?.real ?? false}
                onChange={(e) =>
                  void invoke<{ real: boolean; estado: string; conectada: boolean }>('etiquetadora_real', { activar: e.target.checked }).then(setEtiquetadora)
                }
              />
              {etiquetadora && (
                <p className="caja__nota">
                  Estado: {etiquetadora.estado} · {etiquetadora.conectada ? 'NIIMBOT conectada' : 'NIIMBOT apagada o desconectada'}
                </p>
              )}

              <h3>Escáner</h3>
              <NexCheckbox
                label="Lectura directa del escáner"
                description="Lo toma en exclusiva y lee aunque otra app tenga el foco (la caja pide pasar al frente). Mientras esté encendido, la v2 NO recibe el escáner."
                checked={escanerDirecto?.activo ?? false}
                onChange={(e) =>
                  void invoke<{ activo: boolean; estado: string }>('escaner_directo', { activar: e.target.checked }).then(setEscanerDirecto)
                }
              />
              {escanerDirecto && <p className="caja__nota">Estado: {escanerDirecto.estado}</p>}
              <div>
                <NexButton
                  appearance="outlined"
                  density="compact"
                  onClick={() => {
                    setPruebaFrente('Cambia a otra ventana: en 5 s la caja intenta pasar al frente…')
                    invoke<string>('probar_al_frente').then(setPruebaFrente, (e) => setPruebaFrente(String(e)))
                  }}
                >
                  Probar pasar al frente (en 5 s)
                </NexButton>
              </div>
              {pruebaFrente && <p className="caja__nota">{pruebaFrente}</p>}

              <h3>Actualización</h3>
              <p className="caja__nota">
                Busca una versión nueva en GitHub (hace falta internet: conecta el celular). Para
                instalarla, el sistema pide la contraseña de administrador.
              </p>
              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                <NexButton
                  disabled={actualizacion.paso === 'buscando' || actualizacion.paso === 'instalando'}
                  onClick={() => buscarActualizacion(false)}
                >
                  {actualizacion.paso === 'buscando' ? 'Buscando…' : 'Buscar actualización'}
                </NexButton>
                {actualizacion.paso === 'hay' && (
                  <NexButton
                    appearance="filled"
                    onClick={() => instalarActualizacion(actualizacion.nueva)}
                  >
                    Instalar la {actualizacion.nueva.version}
                  </NexButton>
                )}
                {actualizacion.paso === 'instalada' && (
                  <NexButton appearance="filled" onClick={() => void invoke('reiniciar_caja')}>
                    Reiniciar la caja
                  </NexButton>
                )}
              </div>
              {actualizacion.paso === 'al-dia' && <p className="caja__nota">Ya tienes la versión más nueva ({actualizacion.actual}).</p>}
              {actualizacion.paso === 'hay' && (
                <div className="caja__nota">
                  <p>
                    Tienes la {actualizacion.actual}; hay una nueva: <strong>{actualizacion.nueva.version}</strong>
                    {actualizacion.nueva.fecha && ` (${actualizacion.nueva.fecha})`}.
                  </p>
                  {actualizacion.nueva.notas && <p style={{ whiteSpace: 'pre-line' }}>{actualizacion.nueva.notas}</p>}
                </div>
              )}
              {actualizacion.paso === 'instalando' && (
                <p className="caja__nota">Descargando e instalando la {actualizacion.nueva.version}… escribe la contraseña cuando el sistema la pida.</p>
              )}
              {actualizacion.paso === 'instalada' && (
                <p className="caja__nota">Quedó instalada la {actualizacion.version}. Reinicia la caja para usarla.</p>
              )}
              {actualizacion.paso === 'error' && <p className="caja__aviso caja__aviso--warning" role="alert">{actualizacion.texto}</p>}

              <h3>Arranque</h3>
              <p className="caja__nota">De esta PC (todas las cuentas). Se aplica la próxima vez que se abra la caja.</p>
              {arranque ? (
                <>
                  <NexCheckbox
                    label="Abrir la caja al iniciar sesión"
                    description="Cualquier usuario de esta PC: al entrar a su sesión se abre la caja sola."
                    checked={arranque.abrir_al_iniciar_sesion}
                    onChange={(e) => guardarArranque({ ...arranque, abrir_al_iniciar_sesion: e.currentTarget.checked })}
                  />
                  <NexCheckbox
                    label="Empezar en pantalla completa"
                    description="Como F11 (F11 sigue saliendo y entrando)."
                    checked={arranque.pantalla_completa}
                    onChange={(e) => guardarArranque({ ...arranque, pantalla_completa: e.currentTarget.checked })}
                  />
                </>
              ) : (
                <p className="caja__nota">Leyendo…</p>
              )}

              <h3>Aspecto</h3>
              <NexCheckbox
                label="Sombra de membranas sin filtro (evita los cuadros negros)"
                description="Sombra CSS en botones, avisos y paneles en vez del drop-shadow sobre SVG, que en WebKitGTK deja rectángulos negros. Desmárcala sólo para comparar. Se guarda en este equipo."
                checked={sombraMembranas === 'box'}
                onChange={(e) => setSombraMembranas(e.currentTarget.checked ? 'box' : 'filter')}
              />
              <p className="caja__nota">Tema, movimiento, redondez y esquinas están en Configuración.</p>
              <NexCheckbox
                label="Depurar gota"
                description="Rastro verde del borde derecho de la gota, un punto por cuadro"
                checked={depurarGota}
                onChange={(e) => setDepurarGota(e.target.checked)}
              />
              <NexCheckbox
                label="Gota simétrica"
                description='liquid="symmetric": igual al salir que al llegar (fluid completa, subtle a un tercio, elastic sin cambio)'
                checked={gotaSimetrica}
                onChange={(e) => setGotaSimetrica(e.target.checked)}
              />
              <NexCheckbox
                label="Hover sigue la membrana"
                description='hitArea="membrane": la parte abombada de los botones también responde al puntero'
                checked={hoverMembrana}
                onChange={(e) => setHoverMembrana(e.target.checked)}
              />
              <Deslizador titulo="Ancho a mitad del viaje" valor={gotaAncho} min={0.3} max={1} paso={0.05} cambiar={setGotaAncho} />
              <Deslizador
                titulo="Estiramiento"
                valor={gotaEstiramiento}
                min={0}
                max={1}
                paso={0.05}
                cambiar={setGotaEstiramiento}
                desactivado={!gotaSimetrica}
              />
              {info && (
                <p className="caja__nota">
                  Base: {info.ruta} · {info.productos} productos · {info.codigos} códigos
                </p>
              )}
            </section>
          )}
        </section>

        <aside className="caja__botones" aria-label="Botones">
          {botonesColumna.map((b) => botonDe(b))}
          {botones.length === 0 && <p className="caja__nota">Este usuario no tiene botones asignados.</p>}
          {/* Código escaneado que no estaba registrado: producto y precio (como la v2). */}
          <NexMorph open={registroCodigo !== null} onOpenChange={(abierto) => !abierto && (setRegistroCodigo(null), regresarFoco())}>
            {registroCodigo !== null && (
              <NexMorph.Target label="Registrar código" className="caja__modal" size="content" panelStyle={ESTILO_MODAL}>
                <NexProvider radius={redondez === 'tema' ? undefined : redondez} corner={esquina === 'tema' ? undefined : esquina} membraneShadow={sombraMembranas}>
                  <PanelRegistro
                    key={registroCodigo}
                    codigo={registroCodigo}
                    cancelar={() => (setRegistroCodigo(null), regresarFoco())}
                    registrado={(c) => {
                      setRegistroCodigo(null)
                      setCarrito((actual) => agregarAlCarrito(actual, c.producto, c.precio, 1, c.codigo) ?? actual)
                      setAviso({ tono: 'success', texto: `Código ${c.codigo} registrado: ${c.producto} (${dinero(c.precio)}). Se agregó al carrito.` })
                      enfocarProducto()
                    }}
                  />
                </NexProvider>
              </NexMorph.Target>
            )}
          </NexMorph>
          {/* Precio negativo de la empleada: código de caja. */}
          <NexMorph open={negativo !== null} onOpenChange={(abierto) => !abierto && (setNegativo(null), regresarFoco())}>
            {negativo !== null && (
              <NexMorph.Target label="Precio negativo" className="caja__modal" size="content" panelStyle={ESTILO_MODAL}>
                <NexProvider radius={redondez === 'tema' ? undefined : redondez} corner={esquina === 'tema' ? undefined : esquina} membraneShadow={sombraMembranas}>
                  <div className="caja__cobro">
                    <p className="caja__cobro-total">Precio negativo</p>
                    <p className="caja__nota">Un precio que resta (un descuento, dinero que sale) necesita un código de caja: pídelo a quien puede abrir la caja sin límite.</p>
                    <Campo
                      label="Código de caja"
                      description="Sirve una sola vez; se gasta al cobrar"
                      type="password"
                      autoFocus
                      value={negativo.codigo}
                      error={negativo.error ?? undefined}
                      onChange={(e) => setNegativo({ ...negativo, codigo: e.target.value, error: null })}
                      onKeyDown={(e) => {
                        if (e.key !== 'Enter') return
                        e.preventDefault()
                        void aceptarNegativo()
                      }}
                    />
                    <div className="caja__cobro-acciones">
                      <NexButton appearance="filled" onClick={() => void aceptarNegativo()}>
                        Aceptar (Intro)
                      </NexButton>
                      <NexButton appearance="ghost" onClick={() => (setNegativo(null), regresarFoco())}>
                        Cancelar
                      </NexButton>
                    </div>
                  </div>
                </NexProvider>
              </NexMorph.Target>
            )}
          </NexMorph>
          {/* Cambio de prenda: al escanear un ticket, o desde Ver ventas. */}
          <NexMorph open={cambioPrenda !== null} onOpenChange={(abierto) => !abierto && (setCambioPrenda(null), regresarFoco())}>
            {cambioPrenda !== null && (
              <NexMorph.Target label="Cambio de prenda" className="caja__modal" size="content" panelStyle={{ width: 'min(540px, calc(100vw - 32px))' }}>
                <NexProvider radius={redondez === 'tema' ? undefined : redondez} corner={esquina === 'tema' ? undefined : esquina} membraneShadow={sombraMembranas}>
                  <PanelCambio
                    key={cambioPrenda === 'buscar' ? 'buscar' : cambioPrenda.map((t) => t.venta_id).join()}
                    tickets={cambioPrenda === 'buscar' ? null : cambioPrenda}
                    carrito={carrito}
                    sinLimite={estadoCaja?.administra_codigos ?? false}
                    encontrados={setCambioPrenda}
                    cancelar={() => (setCambioPrenda(null), regresarFoco())}
                    agregar={(fila) => {
                      setCarrito((c) => [...c, fila])
                      setCambioPrenda(null)
                      setVista('carrito')
                      setAviso({ tono: 'success', texto: `${fila.producto}: resta ${dinero(-fila.subtotal)}. Agrega lo que se lleva y cobra la diferencia.` })
                      enfocarProducto()
                    }}
                  />
                </NexProvider>
              </NexMorph.Target>
            )}
          </NexMorph>
          {/* Menú del carrito: precio solo en esta venta. */}
          <NexMorph open={precioFila !== null} onOpenChange={(abierto) => !abierto && (setPrecioFila(null), controlCarrito.current?.enfocar())}>
            {precioFila !== null && carrito[precioFila.fila] && (
              <NexMorph.Target label="Precio en esta venta" className="caja__modal" size="content" panelStyle={ESTILO_MODAL}>
                <NexProvider radius={redondez === 'tema' ? undefined : redondez} corner={esquina === 'tema' ? undefined : esquina} membraneShadow={sombraMembranas}>
                  <div className="caja__cobro">
                    <p className="caja__cobro-total">Precio en esta venta</p>
                    <p className="caja__nota">
                      <strong>{carrito[precioFila.fila]!.producto}</strong>: solo cambia en este carrito (no en el código de barras ni en
                      el catálogo).
                    </p>
                    <Campo
                      label="Precio"
                      inputMode="decimal"
                      leading="$"
                      autoFocus
                      value={precioFila.texto}
                      error={precioFila.error ?? undefined}
                      onChange={(e) => setPrecioFila({ ...precioFila, texto: e.target.value, error: null })}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') {
                          e.preventDefault()
                          guardarPrecioFila()
                        }
                      }}
                    />
                    <div className="caja__cobro-acciones">
                      <NexButton appearance="filled" onClick={guardarPrecioFila}>
                        Cambiar (Intro)
                      </NexButton>
                      <NexButton appearance="ghost" onClick={() => (setPrecioFila(null), controlCarrito.current?.enfocar())}>
                        Cancelar
                      </NexButton>
                    </div>
                  </div>
                </NexProvider>
              </NexMorph.Target>
            )}
          </NexMorph>
          {/* Menú del carrito: editar el código de barras (nombre y precio), con "Editar códigos". */}
          <NexMorph open={editandoCodigo !== null} onOpenChange={(abierto) => !abierto && (setEditandoCodigo(null), controlCarrito.current?.enfocar())}>
            {editandoCodigo !== null && (
              <NexMorph.Target label="Editar código de barras" className="caja__modal" size="content" panelStyle={ESTILO_MODAL}>
                <NexProvider radius={redondez === 'tema' ? undefined : redondez} corner={esquina === 'tema' ? undefined : esquina} membraneShadow={sombraMembranas}>
                  <EditarCodigo
                    key={editandoCodigo.id}
                    codigo={editandoCodigo}
                    regresar="Cancelar"
                    listo={(nuevo) => {
                      const anterior = editandoCodigo
                      setEditandoCodigo(null)
                      if (nuevo) {
                        // Las filas que entraron con ese código toman el nombre y el precio nuevos.
                        setCarrito((c) =>
                          cambiarFilas(c, (f) => (f.codigo === anterior.codigo ? { producto: nuevo.producto, precio: nuevo.precio, codigo: nuevo.codigo } : null)),
                        )
                        setAviso({ tono: 'success', texto: `Código ${nuevo.codigo} guardado: ${nuevo.producto} (${dinero(nuevo.precio)}).` })
                      }
                      controlCarrito.current?.enfocar()
                    }}
                  />
                </NexProvider>
              </NexMorph.Target>
            )}
          </NexMorph>
          {!tieneBoton('cobrar_carrito') && (
            <NexMorph open={cobro !== null} onOpenChange={(abierto) => !abierto && cerrarCobro()}>
              {modalCobro}
            </NexMorph>
          )}
          {!tieneBoton('abrir_caja') && (
            <NexMorph open={pideCodigo !== null} onOpenChange={(abierto) => !abierto && (setPideCodigo(null), regresarFoco())}>
              {modalCodigo}
            </NexMorph>
          )}
          {estadoCaja?.administra_codigos && (
            <NexMorph open={verCodigos} onOpenChange={(abierto) => !abierto && cerrarCodigos()}>
              <NexMorph.Source>
                {/* El badge va en la esquina superior derecha del botón, encima: no le quita espacio al texto. */}
                <div className="caja__con-badge">
                  <NexButton
                    density="compact"
                    fullWidth
                    contentAlign="start"
                    iconStart={<Icono nombre="codigos_caja" />}
                    disabled={turnoPerdido}
                    onClick={abrirCodigos}
                  >
                    <span className="caja__boton-texto">CÓDIGOS DE CAJA</span>
                  </NexButton>
                  <BadgeCodigos estado={estadoCaja} />
                </div>
              </NexMorph.Source>
              <NexMorph.Target label="Códigos de caja" className="caja__modal" size="content" panelStyle={ESTILO_MODAL}>
                {/* El panel se monta en <body>, fuera del NexProvider de la caja: se repite la forma. */}
                <NexProvider radius={redondez === 'tema' ? undefined : redondez} corner={esquina === 'tema' ? undefined : esquina} membraneShadow={sombraMembranas}>
                  <div className="caja__cobro">
                    <p className="caja__cobro-total">Códigos de caja</p>
                    <p className="caja__nota">
                      La empleada escribe cualquiera de los disponibles para abrir la caja fuera de su apertura diaria;
                      cada código sirve una sola vez. Se guardan cifrados: aquí no se pueden volver a ver.
                    </p>
                    <Campo
                      ref={refCodigoNuevo}
                      autoFocus
                      label="Agregar un código"
                      description="Al menos 4 caracteres · Intro lo agrega · Escape cierra"
                      type="password"
                      autoComplete="new-password"
                      value={codigoNuevo}
                      error={errorCodigos ?? undefined}
                      onChange={(e) => {
                        setCodigoNuevo(e.target.value)
                        setErrorCodigos(null)
                      }}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') {
                          e.preventDefault()
                          void agregarCodigo()
                        }
                      }}
                    />
                    <ul className="caja__codigos">
                      {listaCodigos.length === 0 && <li className="caja__nota">Todavía no hay códigos.</li>}
                      {listaCodigos.map((c) => (
                        <li key={c.id} className="caja__codigo" data-estado={c.usado ? 'usado' : c.retirado ? 'retirado' : 'disponible'}>
                          <span>
                            <strong>Código #{c.id}</strong>{' '}
                            {c.usado
                              ? `· usado el ${c.usado.en}${c.usado.usuario ? ` por ${c.usado.usuario}` : ''}`
                              : c.retirado
                                ? `· retirado el ${c.retirado.en}${c.retirado.usuario ? ` por ${c.retirado.usuario}` : ''}`
                                : `· disponible, agregado el ${c.creado_en}${c.creado_por ? ` por ${c.creado_por}` : ''}`}
                          </span>
                          {!c.usado && !c.retirado && (
                            <NexButton appearance="ghost" tone="danger" density="compact" onClick={() => void retirarCodigo(c.id)}>
                              Retirar
                            </NexButton>
                          )}
                        </li>
                      ))}
                    </ul>
                    <div className="caja__cobro-acciones">
                      <NexButton appearance="filled" onClick={() => void agregarCodigo()}>
                        Agregar (Intro)
                      </NexButton>
                      <NexButton appearance="ghost" onClick={cerrarCodigos}>
                        Cerrar
                      </NexButton>
                    </div>
                  </div>
                </NexProvider>
              </NexMorph.Target>
            </NexMorph>
          )}
          <div className="caja__sesion">
            <EstadoDispositivos actualizacion={esDesarrollador ? { estado: actualizacion, instalar: instalarActualizacion } : undefined} />
            {info ? (
              <NexBadge tone="success" dot>
                {info.usuario ? `${info.usuario} · sesión ${info.sesion_id}` : 'sin sesión'}
              </NexBadge>
            ) : (
              <NexBadge tone="danger" dot>
                {errorBase ?? 'Abriendo la base…'}
              </NexBadge>
            )}
            <NexButton
              density="compact"
              disabled={cambiandoUsuario}
              title="Pasa a la pantalla de inicio del sistema para que otra persona entre con su usuario (esta sesión sigue abierta)"
              onClick={cambiarUsuario}
            >
              {cambiandoUsuario ? 'Cambiando…' : 'Cambiar de usuario'}
            </NexButton>
          </div>
        </aside>
      </main>
    </NexProvider>
  )
}

function Deslizador(props: {
  titulo: string
  valor: number
  min: number
  max: number
  paso: number
  cambiar: (v: number) => void
  desactivado?: boolean
}) {
  return (
    <label className="caja__deslizador">
      <span>
        {props.titulo} <strong>{props.valor.toFixed(2)}</strong>
      </span>
      <input
        type="range"
        min={props.min}
        max={props.max}
        step={props.paso}
        value={props.valor}
        disabled={props.desactivado}
        onChange={(e) => props.cambiar(Number(e.target.value))}
      />
    </label>
  )
}

function Medida({ titulo, resumen, nota }: { titulo: string; resumen: Resumen | null; nota: string }) {
  return (
    <div className="caja__medida">
      <span className="caja__medida-titulo">{titulo}</span>
      {resumen ? (
        <span>
          mediana <strong>{resumen.mediana.toFixed(1)} ms</strong> · p95 {resumen.p95.toFixed(1)} · máx{' '}
          {resumen.max.toFixed(1)} <span className="caja__nota">({resumen.n})</span>
        </span>
      ) : (
        <span className="caja__nota">sin datos</span>
      )}
      <span className="caja__nota">{nota}</span>
    </div>
  )
}

/** Badge del botón CÓDIGOS DE CAJA: cuántos quedan; ámbar si son pocos, rojo si no queda ninguno. */
function BadgeCodigos({ estado }: { estado: EstadoCaja }) {
  const n = estado.codigos.disponibles
  const tono = n === 0 ? 'danger' : n <= estado.pocos_codigos ? 'warning' : 'neutral'
  return (
    <NexBadge className="caja__badge-esquina" appearance="filled" tone={tono} title={n === 0 ? 'No quedan códigos para la empleada' : `Quedan ${n}`}>
      {n === 0 ? 'Sin códigos' : n}
    </NexBadge>
  )
}
