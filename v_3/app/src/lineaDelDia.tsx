// La línea del día de las grabaciones: lo grabado por canal sobre una regla de horas. Rueda =
// zoom alrededor del puntero (de 24 h hasta 2 min), arrastrar = moverse, clic = ir a esa hora.
// Las marcas se adaptan al zoom (como `timeline_widget.py` de la v2). La vista NO sigue a la hora
// que se reproduce (no estorba al acercar otra parte): si queda fuera, una flecha en la orilla
// lleva a ella.
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { aTexto, deTexto, type CanalDia } from './reproductor.ts'

const DIA_MS = 86_400_000
const MIN_MS = 120_000
const PASO_ZOOM = 1.15
/** Separación mínima entre etiquetas, en px. */
const ENTRE_ETIQUETAS = 70
const MIN = 60_000
const PASOS = [10_000, 30_000, MIN, 2 * MIN, 5 * MIN, 10 * MIN, 15 * MIN, 30 * MIN, 60 * MIN, 120 * MIN, 180 * MIN, 360 * MIN]

type Ventana = { inicio: number; fin: number }

const hora = (ms: number, segundos: boolean) => aTexto(ms).slice(11, segundos ? 19 : 16)

export function LineaDelDia({
  dia,
  canales,
  posicion,
  rango,
  alIr,
}: {
  dia: Date
  canales: CanalDia[]
  posicion: number
  /** Las marcas de exportar (sin fin: hasta la hora que se ve). */
  rango?: { inicio: number | null; fin: number | null }
  alIr: (ms: number) => void
}) {
  const inicioDia = dia.getTime()
  const [ventana, setVentana] = useState<Ventana>({ inicio: inicioDia, fin: inicioDia + DIA_MS })
  const [ancho, setAncho] = useState(800)
  const [sobre, setSobre] = useState<number | null>(null)
  const pista = useRef<HTMLDivElement>(null)
  const arrastre = useRef<{ x: number; ventana: Ventana; movido: boolean } | null>(null)

  useEffect(() => setVentana({ inicio: inicioDia, fin: inicioDia + DIA_MS }), [inicioDia])

  useLayoutEffect(() => {
    const el = pista.current
    if (!el) return
    const o = new ResizeObserver(() => setAncho(el.clientWidth || 800))
    o.observe(el)
    return () => o.disconnect()
  }, [])

  const encajar = (inicio: number, largo: number): Ventana => {
    const l = Math.min(DIA_MS, Math.max(MIN_MS, largo))
    const i = Math.min(inicioDia + DIA_MS - l, Math.max(inicioDia, inicio))
    return { inicio: i, fin: i + l }
  }

  const largo = ventana.fin - ventana.inicio
  const msDe = (clientX: number) => {
    const r = pista.current!.getBoundingClientRect()
    return ventana.inicio + ((clientX - r.left) / r.width) * largo
  }

  // Rueda sin `passive` (React la registra pasiva y no deja evitar el desplazamiento de la página).
  useEffect(() => {
    const el = pista.current
    if (!el) return
    const rueda = (e: WheelEvent) => {
      e.preventDefault()
      const r = el.getBoundingClientRect()
      const f = (e.clientX - r.left) / r.width
      setVentana((v) => {
        const l = v.fin - v.inicio
        // Desplazamiento horizontal del panel táctil = moverse; vertical = zoom.
        if (Math.abs(e.deltaX) > Math.abs(e.deltaY)) return encajar(v.inicio + (e.deltaX / r.width) * l, l)
        const nuevo = e.deltaY < 0 ? l / PASO_ZOOM : l * PASO_ZOOM
        const punto = v.inicio + f * l
        return encajar(punto - f * nuevo, nuevo)
      })
    }
    el.addEventListener('wheel', rueda, { passive: false })
    return () => el.removeEventListener('wheel', rueda)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [inicioDia])

  const paso = PASOS.find((p) => (p / largo) * ancho >= ENTRE_ETIQUETAS) ?? PASOS[PASOS.length - 1]!
  const menor = paso >= 60 * MIN ? paso / 4 : paso >= 10 * MIN ? paso / 5 : paso / 2
  // La rejilla cuenta desde la medianoche local del día, no desde 1970 (la zona horaria no es
  // múltiplo de cada paso).
  const marcas: { t: number; mayor: boolean }[] = []
  for (let t = inicioDia + Math.ceil((ventana.inicio - inicioDia) / menor) * menor; t <= ventana.fin + 1; t += menor) {
    marcas.push({ t, mayor: Math.round(t - inicioDia) % paso === 0 })
  }
  const x = (ms: number) => `${(((ms - ventana.inicio) / largo) * 100).toFixed(4)}%`
  const conSegundos = paso < MIN
  const zoom = largo < DIA_MS
  // La hora que se reproduce, si quedó fuera de la vista: de qué lado.
  const fuera = posicion < inicioDia || posicion >= inicioDia + DIA_MS ? null : posicion < ventana.inicio ? 'antes' : posicion > ventana.fin ? 'despues' : null

  return (
    <div className="grab__linea">
      <div className="grab__canales" aria-hidden="true">
        {canales.map((c) => (
          <b key={c.canal}>{c.canal}</b>
        ))}
      </div>
      <div className="grab__regla" aria-hidden="true">
        {marcas
          .filter((m) => m.mayor)
          .map((m) => (
            <span key={m.t} style={{ left: x(m.t) }}>
              {hora(m.t, conSegundos)}
            </span>
          ))}
        {zoom && (
          <button type="button" className="grab__dia-completo" onClick={() => setVentana({ inicio: inicioDia, fin: inicioDia + DIA_MS })}>
            Día completo
          </button>
        )}
      </div>
      <div
        ref={pista}
        className="grab__pista"
        role="slider"
        aria-label="Hora del día (rueda: acercar o alejar; arrastrar: moverse)"
        aria-valuemin={0}
        aria-valuemax={86_399}
        aria-valuenow={Math.round((posicion - inicioDia) / 1000)}
        aria-valuetext={hora(posicion, true)}
        tabIndex={-1}
        data-arrastrando={arrastre.current?.movido || undefined}
        onPointerDown={(e) => {
          if (e.button !== 0) return
          e.currentTarget.setPointerCapture(e.pointerId)
          arrastre.current = { x: e.clientX, ventana, movido: false }
        }}
        onPointerMove={(e) => {
          setSobre(msDe(e.clientX))
          const a = arrastre.current
          if (!a) return
          const dx = e.clientX - a.x
          if (!a.movido && Math.abs(dx) < 4) return
          a.movido = true
          const l = a.ventana.fin - a.ventana.inicio
          setVentana(encajar(a.ventana.inicio - (dx / ancho) * l, l))
        }}
        onPointerUp={(e) => {
          const a = arrastre.current
          arrastre.current = null
          if (a && !a.movido) alIr(Math.round(msDe(e.clientX) / 1000) * 1000)
        }}
        onPointerCancel={() => (arrastre.current = null)}
        onPointerLeave={() => setSobre(null)}
      >
        {marcas.map((m) => (
          <i key={m.t} className="grab__marca" data-mayor={m.mayor || undefined} style={{ left: x(m.t) }} />
        ))}
        {canales.map((c) => (
          <div key={c.canal} className="grab__fila" title={c.error ?? undefined} data-error={c.error ? true : undefined}>
            {c.tramos.map((t) => {
              const i = Math.max(deTexto(t.inicio), ventana.inicio)
              const f = Math.min(deTexto(t.fin), ventana.fin)
              return f > i ? <span key={t.inicio} style={{ left: x(i), width: `${(((f - i) / largo) * 100).toFixed(4)}%` }} /> : null
            })}
          </div>
        ))}
        {rango?.inicio != null &&
          (() => {
            const a = Math.max(Math.min(rango.inicio, rango.fin ?? posicion), ventana.inicio)
            const b = Math.min(Math.max(rango.inicio, rango.fin ?? posicion), ventana.fin)
            return b > a ? <i className="grab__rango-linea" style={{ left: x(a), width: `${(((b - a) / largo) * 100).toFixed(4)}%` }} /> : null
          })()}
        {[rango?.inicio, rango?.fin].map((m, i) =>
          m != null && m >= ventana.inicio && m <= ventana.fin ? <i key={i} className="grab__marca-clip" data-cual={i ? 'fin' : 'inicio'} style={{ left: x(m) }} /> : null,
        )}
        {posicion >= ventana.inicio && posicion <= ventana.fin && <i className="grab__cabezal" style={{ left: x(posicion) }} />}
        {fuera && (
          <button
            type="button"
            className="grab__ir-cabezal"
            data-lado={fuera}
            onPointerDown={(e) => e.stopPropagation()}
            onPointerUp={(e) => e.stopPropagation()}
            onClick={() => setVentana(encajar(posicion - largo / 2, largo))}
            title="Ver la hora que se reproduce"
          >
            {fuera === 'antes' ? `◀ ${hora(posicion, true)}` : `${hora(posicion, true)} ▶`}
          </button>
        )}
        {sobre !== null && (
          <b className="grab__sobre" style={{ left: x(sobre) }}>
            {hora(sobre, largo < 3 * 60 * MIN)}
          </b>
        )}
      </div>
    </div>
  )
}
