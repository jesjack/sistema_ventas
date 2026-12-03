// "Grabaciones": calendario con los días que guarda el DVR, los cuatro canales a la vez (ver
// `reproductor.ts`), los controles en una fila y la línea del día abajo, a todo lo ancho (como el
// visor de la v2). Atajos: Espacio pausa, ←/→ 10 s (con Mayús, 1 min), F11 pantalla completa,
// doble clic en un canal lo agranda, rueda sobre un canal acerca la imagen.
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { NexButton } from '@nexfluid/react'
import { CANALES, Reproductor, aTexto, deTexto, type CanalDia, type EstadoCanal, type Instantanea } from './reproductor.ts'
import { LineaDelDia } from './lineaDelDia.tsx'

const DIA_MS = 86_400_000
const SALTO_MS = 10_000
const SALTO_LARGO_MS = 60_000
/** Velocidades (la v2 llegaba a ×2; aquí los bloques bajan de sobra para ×4). */
const VELOCIDADES = [0.5, 1, 1.5, 2, 4]
const MESES = ['enero', 'febrero', 'marzo', 'abril', 'mayo', 'junio', 'julio', 'agosto', 'septiembre', 'octubre', 'noviembre', 'diciembre']
const SEMANA = ['L', 'M', 'M', 'J', 'V', 'S', 'D']
const ZOOM_MAX = 8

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
const IconoAtras = () => (
  <Svg>
    <path d="M11.5 7l-5 5 5 5M18 7l-5 5 5 5" />
  </Svg>
)
const IconoAdelante = () => (
  <Svg>
    <path d="M12.5 7l5 5-5 5M6 7l5 5-5 5" />
  </Svg>
)
const IconoPantalla = () => (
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
              data-grabado={mes?.dias.includes(n) || undefined}
              data-hoy={esHoy(n) || undefined}
              data-elegido={claveDia(dia) === claveDia(new Date(vista.getFullYear(), vista.getMonth(), n)) || undefined}
              disabled={!mes?.dias.includes(n)}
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

const ESTADOS: Record<EstadoCanal, string> = { cargando: 'Cargando…', 'sin-grabacion': 'Sin grabación a esta hora', error: 'No se pudo bajar', video: '' }

type Zoom = { z: number; x: number; y: number }
const SIN_ZOOM: Zoom = { z: 1, x: 0, y: 0 }

/** Un canal: su `<video>`, el estado encima, rueda = zoom en el puntero, arrastrar = moverse. */
function Canal({
  canal,
  estado,
  oculto,
  grande,
  registrar,
  alDobleClic,
}: {
  canal: number
  estado: Instantanea['canales'][number] | undefined
  oculto: boolean
  grande: boolean
  registrar: (v: HTMLVideoElement | null) => void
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
      hidden={oculto}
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
      <video
        ref={registrar}
        muted
        playsInline
        preload="auto"
        style={zoom.z > 1 ? { transform: `translate(${zoom.x}px, ${zoom.y}px) scale(${zoom.z})` } : undefined}
      />
      <figcaption>
        Canal {canal}
        {zoom.z > 1 && <span> · ×{zoom.z.toFixed(1)}</span>}
      </figcaption>
      {estado && estado.estado !== 'video' && (
        <p className="grab__estado" data-estado={estado.estado} title={estado.error}>
          {ESTADOS[estado.estado]}
          {estado.error && <small>{estado.error}</small>}
        </p>
      )}
    </figure>
  )
}

export function PanelGrabaciones() {
  const reproductor = useMemo(() => new Reproductor(), [])
  const [dia, setDia] = useState(() => {
    const d = new Date()
    return new Date(d.getFullYear(), d.getMonth(), d.getDate())
  })
  const [canales, setCanales] = useState<CanalDia[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [estado, setEstado] = useState<Instantanea>(reproductor.instantanea())
  const [grande, setGrande] = useState<number | null>(null)
  const [completa, setCompleta] = useState(false)
  const [alto, setAlto] = useState<number | undefined>(undefined)
  const [intento, setIntento] = useState(0)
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
        if (inicios.length) reproductor.ir(esHoy ? Math.max(...fines) - 60_000 : Math.min(...inicios))
        else reproductor.ir(dia.getTime())
      },
      (e) => vigente && setError(String(e)),
    )
    return () => {
      vigente = false
    }
  }, [dia, reproductor, intento])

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

  const pantallaCompleta = useCallback(() => {
    const el = raiz.current
    if (!el) return
    if (document.fullscreenElement) void document.exitFullscreen()
    else if (completa) setCompleta(false)
    // Si la vista web no deja pantalla completa, al menos ocupa toda la ventana.
    else el.requestFullscreen().then(undefined, () => setCompleta(true))
  }, [completa])

  useEffect(() => {
    const cambio = () => setCompleta(document.fullscreenElement === raiz.current)
    document.addEventListener('fullscreenchange', cambio)
    return () => document.removeEventListener('fullscreenchange', cambio)
  }, [])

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
      if (e.key === 'F11') {
        hecho()
        pantallaCompleta()
      } else if (!canales) return
      else if (e.key === ' ') {
        hecho()
        reproductor.alternar()
      } else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
        hecho()
        reproductor.mover((e.key === 'ArrowLeft' ? -1 : 1) * (e.shiftKey ? SALTO_LARGO_MS : SALTO_MS))
      } else if (e.key === 'Escape' && grande !== null) {
        hecho()
        setGrande(null)
      } else if (e.key === 'Escape' && completa && !document.fullscreenElement) {
        hecho()
        setCompleta(false)
      }
    }
    window.addEventListener('keydown', tecla)
    return () => window.removeEventListener('keydown', tecla)
  }, [canales, reproductor, pantallaCompleta, grande, completa])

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
          <dt>F11</dt>
          <dd>pantalla completa</dd>
        </dl>
      </aside>

      <div className="grab__videos" data-grande={grande ?? undefined}>
        {CANALES.map((c) => (
          <Canal
            key={c}
            canal={c}
            estado={estado.canales[c]}
            oculto={grande !== null && grande !== c}
            grande={grande === c}
            registrar={(v) => reproductor.video(c, v)}
            alDobleClic={() => setGrande((g) => (g === c ? null : c))}
          />
        ))}
      </div>

      <div className="grab__controles">
        <div className="grab__grupo">
          <NexButton density="compact" onClick={() => reproductor.mover(-SALTO_MS)} disabled={!canales} iconStart={<IconoAtras />}>
            10 s
          </NexButton>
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
          <NexButton density="compact" onClick={() => reproductor.mover(SALTO_MS)} disabled={!canales} iconEnd={<IconoAdelante />}>
            10 s
          </NexButton>
        </div>
        <div className="grab__grupo" role="group" aria-label="Velocidad">
          <NexButton density="compact" onClick={() => velocidad(-1)} disabled={estado.velocidad <= VELOCIDADES[0]!} aria-label="Más lento">
            −
          </NexButton>
          <NexButton density="compact" className="grab__velocidad" onClick={() => reproductor.ponerVelocidad(1)} title="Volver a ×1">
            ×{estado.velocidad}
          </NexButton>
          <NexButton density="compact" onClick={() => velocidad(1)} disabled={estado.velocidad >= VELOCIDADES[VELOCIDADES.length - 1]!} aria-label="Más rápido">
            +
          </NexButton>
        </div>
        <NexButton density="compact" appearance="ghost" onClick={pantallaCompleta} iconStart={<IconoPantalla />} title="Pantalla completa (F11)">
          {completa ? 'Salir' : 'Pantalla completa'}
        </NexButton>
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
        {canales && <LineaDelDia dia={dia} canales={canales} posicion={estado.posicion} alIr={(ms) => reproductor.ir(ms)} />}
      </div>
    </div>
  )
}
