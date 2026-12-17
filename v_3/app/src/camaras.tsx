// Vista "Cámaras" (fase 5): grabaciones e información del DVR. Aquí irán también el vivo y
// exportar clips; mientras, VER CÁMARAS sigue abriendo el visor de la v2.
import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { NexButton, NexSegmented } from '@nexfluid/react'
import { PanelGrabaciones } from './grabaciones.tsx'
import { PanelVivo } from './vivo.tsx'

type Origen = 'Dvr' | 'Medido' | 'Calculado' | 'Inferido' | 'Ninguno'
type Fila = { etiqueta: string; valor: string; origen: Origen }
type Seccion = { titulo: string; filas: Fila[] }
type Avance = { hecho: number; total: number; paso: string }

const ORIGEN: Record<Origen, string> = { Dvr: 'DVR', Medido: 'Medido', Calculado: 'Calculado', Inferido: 'Inferido', Ninguno: '' }

/** `grabaciones`: si el usuario puede ver grabaciones, exportar y la información del DVR (los
 * dueños); si no (las empleadas), solo el vivo. La caja lo comprueba también en cada comando.
 * `ir`: un momento (ms) para abrir directo en Grabaciones, reproduciendo desde ahí (desde una
 * apertura de caja en "Ver ventas"). */
export function PanelCamaras({ grabaciones, ir = null }: { grabaciones: boolean; ir?: number | null }) {
  const [parte, setParte] = useState<'vivo' | 'grabaciones' | 'info'>(grabaciones && ir !== null ? 'grabaciones' : 'vivo')
  // Al salir de la vista se suelta el DVR: otra caja (otro usuario) ya puede usarlo.
  useEffect(() => () => void invoke('camaras_soltar'), [])
  return (
    <section className="caja__camaras" aria-label="Cámaras">
      {grabaciones && (
        <NexSegmented
          density="compact"
          value={parte}
          onValueChange={(v) => setParte(v as typeof parte)}
          options={[
            { value: 'vivo', label: 'En vivo' },
            { value: 'grabaciones', label: 'Grabaciones' },
            { value: 'info', label: 'Información del DVR' },
          ]}
        />
      )}
      {(parte === 'vivo' || !grabaciones) && <PanelVivo />}
      {grabaciones && parte === 'grabaciones' && <PanelGrabaciones ir={ir} />}
      {grabaciones && parte === 'info' && <InfoDvr />}
    </section>
  )
}

function InfoDvr() {
  const [informe, setInforme] = useState<Seccion[] | null>(null)
  const [avance, setAvance] = useState<Avance | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [hora, setHora] = useState<string | null>(null)

  useEffect(() => {
    const quitar = listen<Avance>('info-dvr-avance', (e) => setAvance(e.payload))
    return () => void quitar.then((f) => f())
  }, [])

  const consultar = () => {
    setError(null)
    setAvance({ hecho: 0, total: 1, paso: 'Conectando…' })
    invoke<Seccion[]>('info_dvr').then(
      (s) => {
        setInforme(s)
        setHora(new Date().toLocaleTimeString('es-MX', { hour: '2-digit', minute: '2-digit' }))
        setAvance(null)
      },
      (e) => {
        setError(String(e))
        setAvance(null)
      },
    )
  }

  const [resumen, ...resto] = informe ?? []
  return (
    <div className="caja__camaras-info">
      <div className="caja__camaras-barra">
        <h2>Información del DVR</h2>
        {avance ? (
          <NexButton onClick={() => void invoke('cancelar_info_dvr')}>Cancelar</NexButton>
        ) : (
          <NexButton appearance="filled" onClick={consultar}>
            {informe ? 'Volver a consultar' : 'Consultar el DVR'}
          </NexButton>
        )}
        {hora && !avance && <span className="caja__nota">Consultado a las {hora}</span>}
      </div>
      {avance && (
        <div className="caja__camaras-avance" role="status">
          <progress max={avance.total} value={avance.hecho} />
          <span>{avance.paso}</span>
        </div>
      )}
      {error && (
        <p className="caja__aviso caja__aviso--warning" role="alert">
          {error}
        </p>
      )}
      {!informe && !avance && !error && (
        <p className="caja__nota">
          Consulta el equipo, el disco, la hora y cada canal, una consulta a la vez. Tarda unos segundos. Mientras tanto, VER
          CÁMARAS sigue abriendo el visor de la v2 (no deben estar abiertos los dos).
        </p>
      )}
      {resumen && (
        <ul className="caja__camaras-resumen">
          {resumen.filas.map((f) => (
            <li key={f.valor} data-estado={f.etiqueta === '✔' ? 'bien' : f.etiqueta === '✖' ? 'mal' : 'aviso'}>
              <span aria-hidden="true">{f.etiqueta}</span> {f.valor}
            </li>
          ))}
        </ul>
      )}
      {resto.length > 0 && (
        <div className="caja__camaras-secciones">
          {resto.map((s) => (
            <div key={s.titulo} className="caja__camaras-celda">
              <section className="caja__camaras-seccion">
                <h3>{s.titulo}</h3>
                <dl>
                  {s.filas.map((f, i) => (
                    <div key={`${f.etiqueta}-${i}`}>
                      <dt>{f.etiqueta}</dt>
                      <dd>
                        {f.valor}
                        {ORIGEN[f.origen] && <small title="De dónde sale el dato">{ORIGEN[f.origen]}</small>}
                      </dd>
                    </div>
                  ))}
                </dl>
              </section>
            </div>
          ))}
        </div>
      )}
    </div>
  )
}
