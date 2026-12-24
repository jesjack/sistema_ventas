// Exportar un tramo de las grabaciones: elegir canales y carpeta, ver lo que ocupará y el avance
// de cada canal (la caja baja por trozos, uno a la vez; ver `camaras/src/exportar.rs`).
import { useEffect, useMemo, useState, useRef, type KeyboardEvent, type ReactNode } from 'react'
import { enfocablesEn } from './foco.ts'
import { invoke } from '@tauri-apps/api/core'
import { NexButton, NexCheckbox } from '@nexfluid/react'
import { Campo } from './campos.tsx'
import { aTexto, deTexto, type CanalDia } from './reproductor.ts'

export type Fase = 'en-cola' | 'buscando' | 'bajando' | 'uniendo' | 'listo' | 'sin-grabacion' | 'error' | 'cancelado'
export type CanalExportado = {
  canal: number
  fase: Fase
  hechos: number
  trozos: number
  bytes: number
  segundos: number
  archivo: string | null
  aviso: string | null
  error: string | null
}
export type Exportacion = { inicio: string; fin: string; carpeta: string; canales: CanalExportado[]; terminada: boolean }
type Previa = { carpeta: string; libre: number | null; mbps_por_canal: number }

const FASES: Record<Fase, string> = {
  'en-cola': 'En espera',
  buscando: 'Buscando lo grabado…',
  bajando: 'Bajando del DVR…',
  uniendo: 'Uniendo…',
  listo: 'Guardado',
  'sin-grabacion': 'Sin grabación en ese tramo',
  error: 'No se pudo guardar',
  cancelado: 'Cancelado',
}

export const tamano = (b: number) => {
  for (const u of ['B', 'KB', 'MB', 'GB', 'TB']) {
    if (b < 1024 || u === 'TB') return u === 'B' ? `${b.toFixed(0)} B` : `${b.toFixed(1)} ${u}`
    b /= 1024
  }
  return ''
}

export const duracion = (s: number) =>
  s < 60 ? `${Math.round(s)} s` : s < 3600 ? `${Math.floor(s / 60)} min ${Math.round(s % 60)} s` : `${Math.floor(s / 3600)} h ${Math.floor((s % 3600) / 60)} min`

const fechaHora = (ms: number) => {
  const t = aTexto(ms)
  return `${t.slice(8, 10)}/${t.slice(5, 7)}/${t.slice(0, 4)} ${t.slice(11)}`
}

/** Fracción hecha de toda la exportación (0–1). */
export function fraccion(e: Exportacion) {
  const total = e.canales.length || 1
  return (
    e.canales.reduce((s, c) => {
      if (['listo', 'sin-grabacion', 'error', 'cancelado'].includes(c.fase)) return s + 1
      return s + (c.trozos ? (c.hechos / c.trozos) * 0.95 : 0)
    }, 0) / total
  )
}

/** Segundos con grabación de un canal dentro de `[inicio, fin)`. */
function grabado(c: CanalDia, inicio: number, fin: number) {
  return c.tramos.reduce((s, t) => s + Math.max(0, Math.min(fin, deTexto(t.fin)) - Math.max(inicio, deTexto(t.inicio))), 0) / 1000
}

export function PanelExportar({
  rango,
  canales,
  exportacion,
  alIniciar,
  alCerrar,
}: {
  rango: { inicio: number; fin: number } | null
  canales: CanalDia[]
  exportacion: Exportacion | null
  alIniciar: () => void
  alCerrar: () => void
}) {
  // Mientras haya una exportación en curso, el panel muestra su avance; si no, el formulario.
  const enCurso = exportacion && !exportacion.terminada
  const [verResultado, setVerResultado] = useState(Boolean(enCurso))
  const [previa, setPrevia] = useState<Previa | null>(null)
  const [carpeta, setCarpeta] = useState('')
  const [elegidos, setElegidos] = useState<number[]>([])
  const [error, setError] = useState<string | null>(null)

  const segundos = useMemo(
    () => (rango ? new Map(canales.map((c) => [c.canal, grabado(c, rango.inicio, rango.fin)])) : new Map<number, number>()),
    [canales, rango],
  )

  useEffect(() => {
    void invoke<Previa>('exportar_previa', {}).then((p) => {
      setPrevia(p)
      setCarpeta((c) => c || p.carpeta)
    })
  }, [])
  useEffect(() => setElegidos(canales.filter((c) => (segundos.get(c.canal) ?? 0) >= 1).map((c) => c.canal)), [canales, segundos])

  const estimado = elegidos.reduce((s, c) => s + (segundos.get(c) ?? 0), 0) * ((previa?.mbps_por_canal ?? 2.1) * 1e6) / 8
  const falta = previa?.libre != null && estimado > previa.libre * 0.95

  const guardar = () => {
    if (!rango) return
    setError(null)
    invoke('exportar_clip', { canales: elegidos, inicio: aTexto(rango.inicio), fin: aTexto(rango.fin), carpeta }).then(
      () => {
        alIniciar()
        setVerResultado(true)
      },
      (e) => setError(String(e)),
    )
  }

  if (verResultado && exportacion) return <Avance exportacion={exportacion} alCerrar={alCerrar} />

  return (
    <Dialogo titulo="Guardar clip">
      <div className="grab__ventana">
        <h3>Guardar clip</h3>
        {rango ? (
          <p className="grab__rango">
            {fechaHora(rango.inicio)} → {aTexto(rango.fin).slice(11)} <small>({duracion((rango.fin - rango.inicio) / 1000)})</small>
          </p>
        ) : (
          <p className="caja__nota">Marca primero el inicio del clip.</p>
        )}
        <fieldset className="grab__elegir">
          <legend>Canales (un archivo MP4 por canal)</legend>
          {canales.map((c) => {
            const s = segundos.get(c.canal) ?? 0
            return (
              <NexCheckbox
                key={c.canal}
                density="compact"
                label={`Canal ${c.canal}`}
                description={s < 1 ? 'Sin grabación en ese tramo' : rango && s * 1000 < rango.fin - rango.inicio - 2000 ? `Grabado: ${duracion(s)} (lo demás se omite)` : undefined}
                disabled={s < 1}
                checked={elegidos.includes(c.canal)}
                onChange={(e) => setElegidos((l) => (e.target.checked ? [...l, c.canal].sort() : l.filter((x) => x !== c.canal)))}
              />
            )
          })}
        </fieldset>
        <Campo label="Carpeta" alEnfocar="final" error={previa && !carpeta.trim() ? 'Escribe la carpeta donde guardarlo.' : undefined} density="compact" value={carpeta} onChange={(e) => setCarpeta(e.target.value)} spellCheck={false} />
        <p className="caja__nota">
          Ocupará unos {tamano(estimado)}
          {previa?.libre != null && <> · libres en el disco: {tamano(previa.libre)}</>}
        </p>
        {falta && <p className="caja__aviso caja__aviso--warning">No hay espacio suficiente en ese disco.</p>}
        {error && <p className="caja__aviso caja__aviso--warning">{error}</p>}
        <div className="grab__botones">
          <NexButton density="compact" onClick={alCerrar}>
            Cancelar
          </NexButton>
          <NexButton density="compact" appearance="filled" onClick={guardar} disabled={!rango || elegidos.length === 0 || !carpeta.trim() || falta || Boolean(enCurso)}>
            Guardar
          </NexButton>
        </div>
      </div>
    </Dialogo>
  )
}

/** El modal: al abrir enfoca su primer control, Tab no sale de él y al cerrar el foco vuelve a donde estaba. */
function Dialogo({ titulo, children }: { titulo: string; children: ReactNode }) {
  const raiz = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const antes = document.activeElement
    const primero = raiz.current && enfocablesEn(raiz.current)[0]
    ;(primero ?? raiz.current)?.focus()
    return () => {
      if (antes instanceof HTMLElement && antes.isConnected) antes.focus()
    }
  }, [])
  const alTeclear = (e: KeyboardEvent) => {
    if (e.key !== 'Tab' || !raiz.current) return
    const lista = enfocablesEn(raiz.current)
    const i = lista.indexOf(document.activeElement as HTMLElement)
    if (i > 0 && i < lista.length - 1) return
    if (i >= 0 && i === (e.shiftKey ? lista.length - 1 : 0) && lista.length > 1) return
    e.preventDefault()
    lista[e.shiftKey ? lista.length - 1 : 0]?.focus()
  }
  return (
    <div ref={raiz} className="grab__modal" role="dialog" aria-modal="true" aria-label={titulo} tabIndex={-1} onKeyDown={alTeclear}>
      {children}
    </div>
  )
}

function Avance({ exportacion: e, alCerrar }: { exportacion: Exportacion; alCerrar: () => void }) {
  const [error, setError] = useState<string | null>(null)
  const bien = e.canales.filter((c) => c.fase === 'listo').length
  return (
    <Dialogo titulo="Guardando clip">
      <div className="grab__ventana">
        <h3>{e.terminada ? (bien ? 'Clip guardado' : 'No se guardó el clip') : 'Guardando clip…'}</h3>
        <p className="grab__rango">
          {fechaHora(deTexto(e.inicio))} → {e.fin.slice(11)}
        </p>
        {!e.terminada && <progress className="grab__total" max={1} value={fraccion(e)} />}
        <ul className="grab__lista">
          {e.canales.map((c) => (
            <li key={c.canal} data-fase={c.fase}>
              <div className="grab__lista-fila">
                <b>Canal {c.canal}</b>
                <span>
                  {FASES[c.fase]}
                  {c.fase === 'bajando' && c.trozos > 1 && ` ${c.hechos} de ${c.trozos}`}
                  {c.bytes > 0 && ` · ${tamano(c.bytes)}`}
                </span>
              </div>
              {(c.fase === 'bajando' || c.fase === 'en-cola') && c.trozos > 0 && <progress max={c.trozos} value={c.hechos} />}
              {c.archivo && <small className="grab__archivo">{c.archivo.split('/').pop()}</small>}
              {c.aviso && <small className="grab__aviso-canal">Ojo: {c.aviso}</small>}
              {c.error && <small className="grab__error-canal">{c.error}</small>}
            </li>
          ))}
        </ul>
        {!e.terminada && <p className="caja__nota">Puedes seguir viendo grabaciones: lo que ves tiene prioridad y el guardado sigue después.</p>}
        {error && <p className="caja__aviso caja__aviso--warning">{error}</p>}
        <div className="grab__botones">
          {e.terminada ? (
            <>
              {bien > 0 && (
                <NexButton density="compact" onClick={() => invoke('abrir_carpeta', { ruta: e.carpeta }).catch((x) => setError(String(x)))}>
                  Abrir carpeta
                </NexButton>
              )}
              <NexButton density="compact" appearance="filled" onClick={alCerrar}>
                Cerrar
              </NexButton>
            </>
          ) : (
            <>
              <NexButton density="compact" tone="danger" onClick={() => void invoke('exportar_cancelar')}>
                Cancelar el guardado
              </NexButton>
              <NexButton density="compact" appearance="filled" onClick={alCerrar}>
                Seguir en segundo plano
              </NexButton>
            </>
          )}
        </div>
      </div>
    </Dialogo>
  )
}
