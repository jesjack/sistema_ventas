// "Grabaciones": calendario con los días que guarda el DVR, la línea del día con lo grabado por
// canal y los cuatro canales a la vez (ver `reproductor.ts`).
import { useEffect, useMemo, useState, type MouseEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { NexButton, NexSegmented } from '@nexfluid/react'
import { CANALES, Reproductor, aTexto, deTexto, type CanalDia, type Instantanea } from './reproductor.ts'

const DIA_MS = 86_400_000
const MESES = ['enero', 'febrero', 'marzo', 'abril', 'mayo', 'junio', 'julio', 'agosto', 'septiembre', 'octubre', 'noviembre', 'diciembre']
const SEMANA = ['L', 'M', 'M', 'J', 'V', 'S', 'D']

type Mes = { dias: number[]; fallaron: number[] }

const dos = (n: number) => String(n).padStart(2, '0')
const claveDia = (d: Date) => `${d.getFullYear()}-${dos(d.getMonth() + 1)}-${dos(d.getDate())}`
const hora = (ms: number) => aTexto(ms).slice(11)

function Calendario({ dia, alElegir }: { dia: Date; alElegir: (d: Date) => void }) {
  const [vista, setVista] = useState(() => new Date(dia.getFullYear(), dia.getMonth(), 1))
  const [mes, setMes] = useState<Mes | null>(null)
  const [error, setError] = useState<string | null>(null)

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
  }, [vista])

  const casillas = useMemo(() => {
    const huecos = (new Date(vista.getFullYear(), vista.getMonth(), 1).getDay() + 6) % 7
    const total = new Date(vista.getFullYear(), vista.getMonth() + 1, 0).getDate()
    return [...Array<null>(huecos).fill(null), ...Array.from({ length: total }, (_, i) => i + 1)]
  }, [vista])
  const hoy = new Date()
  const cambiar = (n: number) => setVista(new Date(vista.getFullYear(), vista.getMonth() + n, 1))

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
      <div className="grab__dias" role="grid" aria-busy={!mes && !error}>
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
      {error && <p className="caja__aviso caja__aviso--warning">{error}</p>}
    </div>
  )
}

/** La línea de 24 h: lo grabado por canal y la hora que se está viendo. Clic = ir a esa hora. */
function LineaDelDia({ dia, canales, posicion, alIr }: { dia: Date; canales: CanalDia[]; posicion: number; alIr: (ms: number) => void }) {
  const inicio = dia.getTime()
  const [sobre, setSobre] = useState<number | null>(null)
  const aMs = (e: MouseEvent<HTMLDivElement>) => {
    const r = e.currentTarget.getBoundingClientRect()
    return inicio + Math.round(((e.clientX - r.left) / r.width) * DIA_MS / 1000) * 1000
  }
  const pct = (ms: number) => `${(((ms - inicio) / DIA_MS) * 100).toFixed(3)}%`
  return (
    <div className="grab__linea">
      <div
        className="grab__pista"
        role="slider"
        aria-label="Hora del día"
        aria-valuemin={0}
        aria-valuemax={86_399}
        aria-valuenow={Math.round((posicion - inicio) / 1000)}
        aria-valuetext={hora(posicion)}
        tabIndex={-1}
        onClick={(e) => alIr(aMs(e))}
        onMouseMove={(e) => setSobre(aMs(e))}
        onMouseLeave={() => setSobre(null)}
      >
        {canales.map((c) => (
          <div key={c.canal} className="grab__fila" title={c.error ?? `Canal ${c.canal}`} data-error={c.error ? true : undefined}>
            {c.tramos.map((t) => (
              <span key={t.inicio} style={{ left: pct(deTexto(t.inicio)), width: pct(inicio + deTexto(t.fin) - deTexto(t.inicio)) }} />
            ))}
          </div>
        ))}
        {posicion >= inicio && posicion < inicio + DIA_MS && <i className="grab__cabezal" style={{ left: pct(posicion) }} />}
        {sobre !== null && (
          <b className="grab__sobre" style={{ left: pct(sobre) }}>
            {hora(sobre).slice(0, 5)}
          </b>
        )}
      </div>
      <div className="grab__horas" aria-hidden="true">
        {[0, 3, 6, 9, 12, 15, 18, 21, 24].map((h) => (
          <span key={h} style={{ left: `${(h / 24) * 100}%` }}>
            {h}
          </span>
        ))}
      </div>
    </div>
  )
}

const ESTADOS = { cargando: 'Cargando…', 'sin-grabacion': 'Sin grabación a esta hora', error: 'No se pudo bajar', video: '' }

export function PanelGrabaciones() {
  const reproductor = useMemo(() => new Reproductor(), [])
  const [dia, setDia] = useState(() => {
    const d = new Date()
    return new Date(d.getFullYear(), d.getMonth(), d.getDate())
  })
  const [canales, setCanales] = useState<CanalDia[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [estado, setEstado] = useState<Instantanea>(reproductor.instantanea())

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
  }, [dia, reproductor])

  const saltos: [string, number][] = [
    ['−10 min', -600_000],
    ['−1 min', -60_000],
    ['−10 s', -10_000],
    ['+10 s', 10_000],
    ['+1 min', 60_000],
    ['+10 min', 600_000],
  ]

  return (
    <div className="grab">
      <Calendario dia={dia} alElegir={setDia} />
      <div className="grab__principal">
        <div className="grab__videos">
          {CANALES.map((c) => {
            const e = estado.canales[c]
            return (
              <figure key={c} className="grab__canal">
                <video ref={(v) => reproductor.video(c, v)} muted playsInline preload="auto" />
                <figcaption>Canal {c}</figcaption>
                {e && e.estado !== 'video' && (
                  <p className="grab__estado" title={e.error}>
                    {ESTADOS[e.estado]}
                  </p>
                )}
              </figure>
            )
          })}
        </div>
        <div className="grab__controles">
          <NexButton appearance="filled" onClick={() => reproductor.alternar()} disabled={!canales}>
            {estado.reproduciendo ? 'Pausa' : 'Reproducir'}
          </NexButton>
          {saltos.map(([t, ms]) => (
            <NexButton key={t} onClick={() => reproductor.mover(ms)} disabled={!canales}>
              {t}
            </NexButton>
          ))}
          <NexSegmented
            density="compact"
            value={String(estado.velocidad)}
            onValueChange={(v) => reproductor.ponerVelocidad(Number(v))}
            options={[1, 2, 4].map((v) => ({ value: String(v), label: `×${v}` }))}
          />
          <span className="grab__reloj">
            {canales ? aTexto(estado.posicion).replace(/^(\d+)-(\d+)-(\d+)/, '$3/$2/$1') : '—'}
            {estado.esperando && estado.reproduciendo && <small> cargando…</small>}
          </span>
        </div>
        {error && <p className="caja__aviso caja__aviso--warning">{error}</p>}
        {!canales && !error && <p className="caja__nota">Buscando lo grabado ese día…</p>}
        {canales && <LineaDelDia dia={dia} canales={canales} posicion={estado.posicion} alIr={(ms) => reproductor.ir(ms)} />}
      </div>
    </div>
  )
}
