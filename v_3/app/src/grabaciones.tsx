// "Grabaciones": calendario con los días que guarda el DVR, los cuatro canales a la vez (ver
// `reproductor.ts`), los controles en una fila y la línea del día abajo, a todo lo ancho (como el
// visor de la v2). Atajos: Espacio pausa, ←/→ 10 s (con Mayús, 1 min), F pantalla completa del
// reproductor (F11 es la de toda la caja, en App.tsx), doble clic en un canal lo agranda, rueda
// sobre un canal acerca la imagen.
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { NexButton, NexButtonGroup, NexIcon } from '@nexfluid/react'
import type { IconName } from '@nexfluid/foundation'
import { CANALES, Reproductor, aTexto, deTexto, type CanalDia, type EstadoCanal, type Instantanea } from './reproductor.ts'
import { LineaDelDia } from './lineaDelDia.tsx'
import { listen } from '@tauri-apps/api/event'
import { PanelExportar, fraccion, type Exportacion } from './exportar.tsx'

const DIA_MS = 86_400_000
const SALTO_MS = 10_000
const SALTO_LARGO_MS = 60_000
/**
 * Velocidades. No dependen del DVR (los bloques se bajan y se reproducen aquí): el límite es
 * decodificar 4 videos a la vez en el procesador (sin aceleración de la tarjeta, ver
 * CONTEXTO_SESION §12). Hasta ×2, como la v2; ×0.5 para ver despacio.
 */
const VELOCIDADES = [0.5, 1, 1.25, 1.5, 1.75, 2]
const ICONO_VELOCIDAD: Record<number, IconName> = { 0.5: 'speed-0-5', 1: 'speed-1', 1.25: 'speed-1-25', 1.5: 'speed-1-5', 1.75: 'speed-1-75', 2: 'speed-2' }
/** La pantalla de carga sale si los canales tardan más que esto en sincronizarse (sin parpadeos). */
const ESPERA_CARGA_MS = 350
const MESES = ['enero', 'febrero', 'marzo', 'abril', 'mayo', 'junio', 'julio', 'agosto', 'septiembre', 'octubre', 'noviembre', 'diciembre']
const SEMANA = ['L', 'M', 'M', 'J', 'V', 'S', 'D']
const ZOOM_MAX = 8
/** "Guardar últimos 30 s" (`LAST_SECONDS` de la v2). */
const ULTIMOS_MS = 30_000

type Mes = { dias: number[]; fallaron: number[] }

const dos = (n: number) => String(n).padStart(2, '0')
const claveDia = (d: Date) => `${d.getFullYear()}-${dos(d.getMonth() + 1)}-${dos(d.getDate())}`

// Iconos con las reglas de NexFluid (24 px, trazo 1.5, extremos redondos, currentColor).
function Svg({ children }: { children: ReactNode }) {
  return (
    <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {children}
    </svg>
  )
}
const IconoReproducir = () => (
  <Svg>
    <path d="M8 5.5v13l10.5-6.5z" fill="currentColor" />
  </Svg>
)
const IconoPausa = () => (
  <Svg>
    <path d="M8.5 5.5v13M15.5 5.5v13" strokeWidth="3" />
  </Svg>
)
const IconoGuardar = () => (
  <Svg>
    <path d="M12 4v11M7.5 10.5L12 15l4.5-4.5M5 19h14" />
  </Svg>
)
export const IconoPantalla = () => (
  <Svg>
    <path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />
  </Svg>
)

function Calendario({ dia, alElegir }: { dia: Date; alElegir: (d: Date) => void }) {
  const [vista, setVista] = useState(() => new Date(dia.getFullYear(), dia.getMonth(), 1))
  const [mes, setMes] = useState<Mes | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [intento, setIntento] = useState(0)

  useEffect(() => {
    let vigente = true
    setMes(null)
    setError(null)
    invoke<Mes>('camaras_dias', { anio: vista.getFullYear(), mes: vista.getMonth() + 1 }).then(
      (m) => vigente && setMes(m),
      (e) => vigente && setError(String(e)),
    )
    return () => {
      vigente = false
    }
  }, [vista, intento])

  const casillas = useMemo(() => {
    const huecos = (new Date(vista.getFullYear(), vista.getMonth(), 1).getDay() + 6) % 7
    const total = new Date(vista.getFullYear(), vista.getMonth() + 1, 0).getDate()
    return [...Array<null>(huecos).fill(null), ...Array.from({ length: total }, (_, i) => i + 1)]
  }, [vista])
  const hoy = new Date()
  const cambiar = (n: number) => setVista(new Date(vista.getFullYear(), vista.getMonth() + n, 1))
  const esHoy = (n: number) => claveDia(hoy) === claveDia(new Date(vista.getFullYear(), vista.getMonth(), n))
  // Los días grabados seguidos forman una banda (como el calendario de la v2): solo se redondea
  // donde empieza o acaba, o donde cambia de semana.
  const grabado = (n: number) => mes?.dias.includes(n) ?? false

  return (
    <div className="grab__calendario">
      <div className="grab__mes">
        <button type="button" onClick={() => cambiar(-1)} aria-label="Mes anterior">
          ‹
        </button>
        <span>
          {MESES[vista.getMonth()]} {vista.getFullYear()}
        </span>
        <button type="button" onClick={() => cambiar(1)} aria-label="Mes siguiente" disabled={vista > hoy}>
          ›
        </button>
      </div>
      <div className="grab__dias" aria-busy={!mes && !error}>
        {SEMANA.map((s, i) => (
          <span key={`s${i}`} className="grab__semana">
            {s}
          </span>
        ))}
        {casillas.map((n, i) =>
          n === null ? (
            <span key={`h${i}`} />
          ) : (
            <button
              key={n}
              type="button"
              className="grab__dia"
              data-grabado={grabado(n) || undefined}
              data-ini={(grabado(n) && (!grabado(n - 1) || i % 7 === 0)) || undefined}
              data-fin={(grabado(n) && (!grabado(n + 1) || i % 7 === 6)) || undefined}
              data-hoy={esHoy(n) || undefined}
              data-elegido={claveDia(dia) === claveDia(new Date(vista.getFullYear(), vista.getMonth(), n)) || undefined}
              disabled={!grabado(n)}
              onClick={() => alElegir(new Date(vista.getFullYear(), vista.getMonth(), n))}
            >
              {n}
            </button>
          ),
        )}
      </div>
      {!mes && !error && <p className="caja__nota">Buscando los días grabados…</p>}
      {mes && mes.fallaron.length > 0 && <p className="caja__nota">No respondió el canal {mes.fallaron.join(', ')}.</p>}
      {error && <Aviso texto={error} alReintentar={() => setIntento((n) => n + 1)} />}
    </div>
  )
}

function Aviso({ texto, alReintentar }: { texto: string; alReintentar: () => void }) {
  return (
    <div className="caja__aviso caja__aviso--warning grab__aviso" role="alert">
      <span>{texto}</span>
      <NexButton density="compact" onClick={alReintentar}>
        Reintentar
      </NexButton>
    </div>
  )
}

/**
 * Pantalla completa del reproductor: la VENTANA (Tauri) y, dentro, la vista ocupa todo (CSS). No
 * se usa `requestFullscreen` de la vista web: con video, WebKitGTK cerraba la app de golpe. Al
 * salir, la ventana vuelve a como estaba (si ya estaba en pantalla completa con F11, se queda).
 */
export function usePantallaCompleta(completa: boolean) {
  useEffect(() => {
    if (!completa) return
    const ventana = getCurrentWindow()
    let antes = false
    let vigente = true
    ventana.isFullscreen().then(
      (f) => {
        antes = f
        if (vigente && !f) void ventana.setFullscreen(true).catch(() => {})
      },
      () => {},
    )
    return () => {
      vigente = false
      if (!antes) void ventana.setFullscreen(false).catch(() => {})
    }
  }, [completa])
}

export const ESTADOS: Record<EstadoCanal, string> = { cargando: 'Cargando…', conectando: 'Conectando…', 'sin-grabacion': 'Sin grabación a esta hora', error: 'No se pudo bajar', video: '' }

type Zoom = { z: number; x: number; y: number }
const SIN_ZOOM: Zoom = { z: 1, x: 0, y: 0 }

/**
 * Un canal: su `<video>` (o dos, `dobles`, para cambiar de bloque sin cortes), el estado encima,
 * rueda = zoom en el puntero, arrastrar = moverse. Sin etiqueta: el DVR ya pinta "CAM n".
 */
export function Canal({
  canal,
  estado,
  oculto,
  grande,
  dobles = false,
  registrar,
  alDobleClic,
}: {
  canal: number
  estado: Instantanea['canales'][number] | undefined
  oculto: boolean
  grande: boolean
  dobles?: boolean
  registrar: (v: HTMLVideoElement | null, i: 0 | 1) => void
  alDobleClic: () => void
}) {
  const marco = useRef<HTMLElement>(null)
  const [zoom, setZoom] = useState<Zoom>(SIN_ZOOM)
  const arrastre = useRef<{ x: number; y: number; zoom: Zoom } | null>(null)

  const limitar = (z: Zoom): Zoom => {
    const el = marco.current
    if (!el || z.z <= 1) return SIN_ZOOM
    const { clientWidth: w, clientHeight: h } = el
    return { z: z.z, x: Math.min(0, Math.max(w - w * z.z, z.x)), y: Math.min(0, Math.max(h - h * z.z, z.y)) }
  }

  useEffect(() => {
    const el = marco.current
    if (!el) return
    const rueda = (e: WheelEvent) => {
      e.preventDefault()
      const r = el.getBoundingClientRect()
      const px = e.clientX - r.left
      const py = e.clientY - r.top
      setZoom((a) => {
        const z = Math.min(ZOOM_MAX, Math.max(1, a.z * (e.deltaY < 0 ? 1.2 : 1 / 1.2)))
        // El punto bajo el puntero se queda donde está.
        return limitar({ z, x: px - (px - a.x) * (z / a.z), y: py - (py - a.y) * (z / a.z) })
      })
    }
    el.addEventListener('wheel', rueda, { passive: false })
    return () => el.removeEventListener('wheel', rueda)
  }, [])

  // Al cambiar de tamaño (agrandar o volver a los cuatro), la imagen vuelve a verse entera.
  useEffect(() => setZoom(SIN_ZOOM), [grande])

  return (
    <figure
      ref={marco}
      className="grab__canal"
      aria-label={`Canal ${canal}`}
      hidden={oculto}
      data-dobles={dobles || undefined}
      data-zoom={zoom.z > 1 || undefined}
      onDoubleClick={alDobleClic}
      onPointerDown={(e) => {
        if (zoom.z <= 1 || e.button !== 0) return
        e.currentTarget.setPointerCapture(e.pointerId)
        arrastre.current = { x: e.clientX, y: e.clientY, zoom }
      }}
      onPointerMove={(e) => {
        const a = arrastre.current
        if (a) setZoom(limitar({ z: a.zoom.z, x: a.zoom.x + e.clientX - a.x, y: a.zoom.y + e.clientY - a.y }))
      }}
      onPointerUp={() => (arrastre.current = null)}
      onPointerCancel={() => (arrastre.current = null)}
    >
      {(dobles ? ([0, 1] as const) : ([0] as const)).map((i) => (
        <video
          key={i}
          ref={(v) => registrar(v, i)}
          muted
          playsInline
          preload="auto"
          style={zoom.z > 1 ? { transform: `translate(${zoom.x}px, ${zoom.y}px) scale(${zoom.z})` } : undefined}
        />
      ))}
      {zoom.z > 1 && <figcaption>×{zoom.z.toFixed(1)}</figcaption>}
      {/* "Cargando" lo cubre la pantalla de carga de los cuatro (ver PanelGrabaciones). */}
      {estado && estado.estado !== 'video' && estado.estado !== 'cargando' && (
        <p className="grab__estado" data-estado={estado.estado} title={estado.error}>
          {ESTADOS[estado.estado]}
          {estado.error && <small>{estado.error}</small>}
        </p>
      )}
    </figure>
  )
}

/** `ir`: abrir en el día de ese momento (ms) y reproducir desde ahí; si no, como siempre. */
export function PanelGrabaciones({ ir = null }: { ir?: number | null } = {}) {
  const reproductor = useMemo(() => new Reproductor(), [])
  const [dia, setDia] = useState(() => {
    const d = new Date(ir ?? Date.now())
    return new Date(d.getFullYear(), d.getMonth(), d.getDate())
  })
  // El salto pedido se hace una sola vez, al cargar su día; luego el día se elige como siempre.
  const pendiente = useRef(ir)
  const [canales, setCanales] = useState<CanalDia[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [estado, setEstado] = useState<Instantanea>(reproductor.instantanea())
  const [grande, setGrande] = useState<number | null>(null)
  const [completa, setCompleta] = useState(false)
  const [alto, setAlto] = useState<number | undefined>(undefined)
  const [intento, setIntento] = useState(0)
  const [marcas, setMarcas] = useState<{ inicio: number | null; fin: number | null }>({ inicio: null, fin: null })
  const [exportar, setExportar] = useState<{ inicio: number; fin: number } | null | 'avance'>(null)
  const [exportacion, setExportacion] = useState<Exportacion | null>(null)
  const raiz = useRef<HTMLDivElement>(null)

  useEffect(() => {
    reproductor.iniciar()
    const quitar = reproductor.suscribir(setEstado)
    return () => {
      quitar()
      reproductor.detener()
    }
  }, [reproductor])

  useEffect(() => {
    let vigente = true
    setCanales(null)
    setError(null)
    reproductor.pausar()
    invoke<CanalDia[]>('camaras_dia', { fecha: claveDia(dia) }).then(
      (c) => {
        if (!vigente) return
        const esHoy = claveDia(dia) === claveDia(new Date())
        reproductor.dia(c, esHoy ? Date.now() - 5000 : dia.getTime() + DIA_MS - 1000)
        setCanales(c)
        // Hoy: un minuto antes de lo último grabado; otro día: desde su primera grabación.
        const inicios = c.flatMap((x) => x.tramos.map((t) => deTexto(t.inicio)))
        const fines = c.flatMap((x) => x.tramos.map((t) => deTexto(t.fin)))
        const salto = pendiente.current
        pendiente.current = null
        if (salto !== null && salto >= dia.getTime() && salto < dia.getTime() + DIA_MS) {
          reproductor.ir(salto)
          reproductor.alternar() // estaba en pausa (se pausó arriba): a reproducir
        } else if (inicios.length) reproductor.ir(esHoy ? Math.max(...fines) - 60_000 : Math.min(...inicios))
        else reproductor.ir(dia.getTime())
      },
      (e) => vigente && setError(String(e)),
    )
    return () => {
      vigente = false
    }
  }, [dia, reproductor, intento])

  // La exportación sigue aunque se deje la vista: al volver, se recupera su estado.
  const leerExportacion = useCallback(() => void invoke<Exportacion | null>('exportar_estado').then(setExportacion), [])
  useEffect(() => {
    leerExportacion()
    const quitar = listen<Exportacion>('exportar-avance', (e) => setExportacion(e.payload))
    return () => void quitar.then((f) => f())
  }, [leerExportacion])

  // Otro día: las marcas ya no aplican.
  useEffect(() => setMarcas({ inicio: null, fin: null }), [dia])

  const marcarInicio = useCallback(() => {
    const t = Math.round(reproductor.instantanea().posicion / 1000) * 1000
    setMarcas((m) => ({ inicio: t, fin: m.fin !== null && m.fin > t ? m.fin : null }))
  }, [reproductor])
  const marcarFin = useCallback(() => {
    const t = Math.round(reproductor.instantanea().posicion / 1000) * 1000
    setMarcas((m) => (m.inicio !== null && t > m.inicio ? { inicio: m.inicio, fin: t } : { inicio: Math.max(dia.getTime(), t - ULTIMOS_MS), fin: t }))
  }, [reproductor, dia])
  const guardarClip = useCallback(() => {
    if (marcas.inicio === null) return
    const fin = marcas.fin ?? Math.round(reproductor.instantanea().posicion / 1000) * 1000
    const [a, b] = marcas.inicio < fin ? [marcas.inicio, fin] : [fin, marcas.inicio]
    if (b - a < 1000) return
    reproductor.pausar()
    setExportar({ inicio: a, fin: b })
  }, [marcas, reproductor])
  const guardarUltimos = useCallback(() => {
    const t = Math.round(reproductor.instantanea().posicion / 1000) * 1000
    reproductor.pausar()
    setMarcas({ inicio: t - ULTIMOS_MS, fin: t })
    setExportar({ inicio: t - ULTIMOS_MS, fin: t })
  }, [reproductor])

  // Ocupa el alto que queda en la ventana (o toda la pantalla, en pantalla completa).
  useLayoutEffect(() => {
    const medir = () => {
      const el = raiz.current
      if (!el) return
      setAlto(completa ? window.innerHeight : Math.max(420, window.innerHeight - el.getBoundingClientRect().top - 14))
    }
    medir()
    window.addEventListener('resize', medir)
    return () => window.removeEventListener('resize', medir)
  }, [completa])

  const pantallaCompleta = useCallback(() => setCompleta((c) => !c), [])
  usePantallaCompleta(completa)

  // Pantalla de carga sobre los cuatro canales mientras se sincronizan (con un poco de espera,
  // para que un cambio de bloque rápido no la haga parpadear).
  const cargando = !canales || estado.esperando
  const [cubrir, setCubrir] = useState(true)
  // Si tarda mucho, se dice por qué: tras un bloque lento la caja deja respirar al DVR un minuto.
  const [tardando, setTardando] = useState(false)
  useEffect(() => {
    setTardando(false)
    if (!cargando) {
      setCubrir(false)
      return
    }
    const t = window.setTimeout(() => setCubrir(true), ESPERA_CARGA_MS)
    const largo = window.setTimeout(() => setTardando(true), 10_000)
    return () => {
      window.clearTimeout(t)
      window.clearTimeout(largo)
    }
  }, [cargando])

  const velocidad = (paso: number) => {
    const i = VELOCIDADES.indexOf(estado.velocidad)
    const j = Math.min(VELOCIDADES.length - 1, Math.max(0, (i < 0 ? 1 : i) + paso))
    reproductor.ponerVelocidad(VELOCIDADES[j]!)
  }

  // Atajos de teclado (como la v2), salvo cuando se escribe en un campo.
  useEffect(() => {
    const tecla = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.ctrlKey || e.altKey || e.metaKey) return
      const t = e.target as HTMLElement | null
      if (t && (t.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(t.tagName))) return
      const hecho = () => {
        e.preventDefault()
        e.stopPropagation()
      }
      if (exportar !== null) return // con la ventana de guardar abierta, el teclado es suyo
      if (e.key === 'f' || e.key === 'F') {
        hecho()
        pantallaCompleta()
      } else if (!canales) return
      else if (e.key === ' ') {
        hecho()
        reproductor.alternar()
      } else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
        hecho()
        reproductor.mover((e.key === 'ArrowLeft' ? -1 : 1) * (e.shiftKey ? SALTO_LARGO_MS : SALTO_MS))
      } else if (e.key === '[') {
        hecho()
        marcarInicio()
      } else if (e.key === ']') {
        hecho()
        marcarFin()
      } else if (e.key === 'Escape' && grande !== null) {
        hecho()
        setGrande(null)
      } else if (e.key === 'Escape' && completa) {
        hecho()
        setCompleta(false)
      }
    }
    window.addEventListener('keydown', tecla)
    return () => window.removeEventListener('keydown', tecla)
  }, [canales, reproductor, pantallaCompleta, grande, completa, exportar, marcarInicio, marcarFin])

  const fecha = aTexto(estado.posicion)
  return (
    <div ref={raiz} className="grab" data-completa={completa || undefined} style={{ height: alto }}>
      <aside className="grab__lado">
        <Calendario dia={dia} alElegir={setDia} />
        <dl className="grab__atajos">
          <dt>Espacio</dt>
          <dd>reproducir o pausar</dd>
          <dt>← →</dt>
          <dd>10 s (con Mayús, 1 min)</dd>
          <dt>Doble clic</dt>
          <dd>agrandar un canal</dd>
          <dt>Rueda</dt>
          <dd>acercar la imagen o la línea</dd>
          <dt>[ ]</dt>
          <dd>inicio y fin del clip</dd>
          <dt>F</dt>
          <dd>pantalla completa</dd>
          <dt>Esc</dt>
          <dd>volver a los cuatro / salir</dd>
        </dl>
      </aside>

      <div className="grab__videos">
        <div className="grab__mosaico" data-grande={grande ?? undefined}>
          {CANALES.map((c) => (
            <Canal
              key={c}
              canal={c}
              estado={estado.canales[c]}
              oculto={grande !== null && grande !== c}
              grande={grande === c}
              dobles
              registrar={(v, i) => reproductor.video(c, i, v)}
              alDobleClic={() => setGrande((g) => (g === c ? null : c))}
            />
          ))}
          {cubrir && cargando && !error && (
            <div className="grab__cargando" role="status">
              <span className="grab__girando" aria-hidden="true" />
              {canales ? 'Sincronizando los canales…' : 'Buscando lo grabado…'}
              {tardando && <small>El DVR está respondiendo lento: la caja le da un momento para que no se trabe.</small>}
            </div>
          )}
        </div>
      </div>

      <div className="grab__controles">
        <NexButtonGroup className="grab__grupo" label="Reproducción">
          <NexButton
            density="compact"
            onClick={() => reproductor.mover(-SALTO_MS)}
            disabled={!canales}
            iconStart={<NexIcon name="minus-10s" size={24} />}
            aria-label="Atrás 10 segundos"
            title="Atrás 10 s (←)"
          />
          <NexButton
            density="compact"
            appearance="filled"
            className="grab__reproducir"
            onClick={() => reproductor.alternar()}
            disabled={!canales}
            aria-label={estado.reproduciendo ? 'Pausar' : 'Reproducir'}
            title={estado.reproduciendo ? 'Pausar (Espacio)' : 'Reproducir (Espacio)'}
          >
            {estado.reproduciendo ? <IconoPausa /> : <IconoReproducir />}
          </NexButton>
          <NexButton
            density="compact"
            onClick={() => reproductor.mover(SALTO_MS)}
            disabled={!canales}
            iconStart={<NexIcon name="plus-10s" size={24} />}
            aria-label="Adelante 10 segundos"
            title="Adelante 10 s (→)"
          />
        </NexButtonGroup>
        <NexButtonGroup className="grab__grupo" label="Velocidad">
          <NexButton
            density="compact"
            onClick={() => velocidad(-1)}
            disabled={estado.velocidad <= VELOCIDADES[0]!}
            iconStart={<NexIcon name="minus" size={18} />}
            aria-label="Más lento"
            title="Más lento"
          />
          <NexButton
            density="compact"
            className="grab__velocidad"
            onClick={() => reproductor.ponerVelocidad(1)}
            iconStart={<NexIcon name={ICONO_VELOCIDAD[estado.velocidad] ?? 'speed-1'} size={24} />}
            aria-label={`Velocidad ×${estado.velocidad}; volver a ×1`}
            title="Volver a ×1"
          />
          <NexButton
            density="compact"
            onClick={() => velocidad(1)}
            disabled={estado.velocidad >= VELOCIDADES[VELOCIDADES.length - 1]!}
            iconStart={<NexIcon name="plus" size={18} />}
            aria-label="Más rápido"
            title="Más rápido"
          />
        </NexButtonGroup>
        <NexButtonGroup className="grab__grupo" label="Guardar clip">
          <NexButton
            density="compact"
            onClick={marcarInicio}
            disabled={!canales}
            iconStart={<NexIcon name="bracket-left" size={22} />}
            aria-label="Marcar el inicio del clip"
            title="Marcar el inicio del clip aquí ([)"
          />
          <NexButton
            density="compact"
            onClick={marcarFin}
            disabled={!canales}
            iconStart={<NexIcon name="bracket-right" size={22} />}
            aria-label="Marcar el fin del clip"
            title="Marcar el fin del clip aquí (])"
          />
          <NexButton
            density="compact"
            onClick={guardarClip}
            disabled={!canales || marcas.inicio === null}
            iconStart={<IconoGuardar />}
            aria-label="Guardar el clip"
            title="Guardar el clip entre las marcas [ ]"
          />
          <NexButton
            density="compact"
            onClick={guardarUltimos}
            disabled={!canales}
            iconStart={<NexIcon name="last-30s" size={24} />}
            aria-label="Guardar los últimos 30 segundos"
            title="Guardar los 30 s anteriores a la hora que se ve"
          />
          {marcas.inicio !== null && (
            <NexButton
              density="compact"
              onClick={() => setMarcas({ inicio: null, fin: null })}
              iconStart={<NexIcon name="close" size={16} />}
              aria-label="Quitar las marcas"
              title="Quitar las marcas"
            />
          )}
        </NexButtonGroup>
        {exportacion && !exportacion.terminada && exportar === null && (
          <NexButton density="compact" appearance="ghost" onClick={() => setExportar('avance')} title="Ver el avance">
            Guardando… {Math.round(fraccion(exportacion) * 100)} %
          </NexButton>
        )}
        <NexButton
          density="compact"
          appearance="ghost"
          onClick={pantallaCompleta}
          iconStart={<IconoPantalla />}
          aria-label={completa ? 'Salir de pantalla completa' : 'Pantalla completa'}
          title={completa ? 'Salir de pantalla completa (F o Esc)' : 'Pantalla completa (F)'}
        />
        <span className="grab__reloj" aria-live="off">
          {canales ? (
            <>
              <small>{`${fecha.slice(8, 10)}/${fecha.slice(5, 7)}/${fecha.slice(0, 4)}`}</small> {fecha.slice(11)}
            </>
          ) : (
            '—'
          )}
          {estado.esperando && estado.reproduciendo && <em> cargando…</em>}
        </span>
      </div>

      <div className="grab__abajo">
        {error && <Aviso texto={error} alReintentar={() => setIntento((n) => n + 1)} />}
        {!canales && !error && <p className="caja__nota">Buscando lo grabado ese día…</p>}
        {canales && <LineaDelDia dia={dia} canales={canales} posicion={estado.posicion} rango={marcas} alIr={(ms) => reproductor.ir(ms)} />}
      </div>

      {exportar !== null && canales && (
        <PanelExportar
          rango={exportar === 'avance' ? null : exportar}
          canales={canales}
          exportacion={exportacion}
          alIniciar={leerExportacion}
          alCerrar={() => setExportar(null)}
        />
      )}
    </div>
  )
}
