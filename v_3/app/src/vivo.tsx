// "En vivo": los cuatro canales por RTSP (substream), como la vista en vivo de la v2. La caja abre
// una sesión por canal por el embudo (de una en una, 1.5 s entre conexiones) y la entrega como MP4
// fragmentado por el servidor local. Mientras el vivo está abierto, las descargas esperan (con
// las dos cosas a la vez el DVR fallaba); al salir de esta vista se cierra todo.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { NexButton } from '@nexfluid/react'
import { Canal, IconoPantalla, usePantallaCompleta } from './grabaciones.tsx'
import { CANALES, type EstadoCanal } from './reproductor.ts'

/** Más retraso que esto respecto a lo último recibido, y se salta al borde. */
const RETRASO_MAX_S = 1.5
const REINTENTO_MS = 3000

type Estado = { estado: EstadoCanal; error?: string }

function useVideoEnVivo(canal: number, activo: boolean, alEstado: (e: Estado) => void) {
  const video = useRef<HTMLVideoElement | null>(null)
  const [url, setUrl] = useState<string | null>(null)
  const [intento, setIntento] = useState(0)
  const avisar = useRef(alEstado)
  avisar.current = alEstado

  useEffect(() => {
    if (!activo) return
    let vigente = true
    alEstado({ estado: 'conectando' })
    invoke<string>('vivo_abrir', { canal }).then(
      (u) => vigente && setUrl(`${u}?${intento}`),
      (e) => {
        if (!vigente) return
        alEstado({ estado: 'error', error: String(e) })
        // Un canal que falló se reintenta solo (si sigue en esta vista).
        window.setTimeout(() => vigente && setIntento((n) => n + 1), REINTENTO_MS * 2)
      },
    )
    return () => {
      vigente = false
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [canal, activo, intento])

  // Cada segundo: ¿avanzó el video? (los eventos `playing`/`waiting` de WebKit no son fiables con
  // un flujo en vivo). Y mantenerse en el borde: el `<video>` acumula retraso si se le deja.
  useEffect(() => {
    let anterior = -1
    let quieto = 0
    let mostrando = false
    const t = window.setInterval(() => {
      const v = video.current
      if (!v) return
      // Con un flujo sin fin WebKit puede no informar lo cargado: el borde solo se usa si lo hay.
      if (v.buffered.length) {
        const borde = v.buffered.end(v.buffered.length - 1)
        if (borde - v.currentTime > RETRASO_MAX_S) v.currentTime = Math.max(0, borde - 0.3)
      }
      if (v.paused && v.readyState >= 2) void v.play().catch(() => {})
      if (v.readyState >= 2 && v.currentTime !== anterior) {
        anterior = v.currentTime
        quieto = 0
        if (!mostrando) {
          mostrando = true
          avisar.current({ estado: 'video' })
        }
      } else if (++quieto >= 3 && mostrando) {
        mostrando = false
        avisar.current({ estado: 'conectando' })
      }
    }, 1000)
    return () => window.clearInterval(t)
  }, [])

  const registrar = useCallback(
    (v: HTMLVideoElement | null) => {
      video.current = v
      if (!v) return
      v.autoplay = true
      // Se cortó (la sesión cayó o el DVR cerró): se vuelve a pedir.
      const caida = () => {
        alEstado({ estado: 'conectando' })
        window.setTimeout(() => setIntento((n) => n + 1), REINTENTO_MS)
      }
      v.onended = caida
      v.onerror = caida
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [],
  )

  useEffect(() => {
    const v = video.current
    if (!v || !url) return
    v.src = url
    v.load()
  }, [url])

  useEffect(
    () => () => {
      const v = video.current
      if (v) {
        v.pause()
        v.removeAttribute('src')
        v.load()
      }
    },
    [],
  )

  return registrar
}

function CanalEnVivo({ canal, oculto, grande, alDobleClic }: { canal: number; oculto: boolean; grande: boolean; alDobleClic: () => void }) {
  const [estado, setEstado] = useState<Estado>({ estado: 'conectando' })
  const registrar = useVideoEnVivo(canal, true, setEstado)
  return <Canal canal={canal} estado={estado} oculto={oculto} grande={grande} registrar={registrar} alDobleClic={alDobleClic} />
}

export function PanelVivo() {
  const [grande, setGrande] = useState<number | null>(null)
  const [completa, setCompleta] = useState(false)
  const [alto, setAlto] = useState<number | undefined>(undefined)
  const raiz = useRef<HTMLDivElement>(null)

  // Al salir del vivo se cierran las sesiones (y las descargas pueden seguir).
  useEffect(() => () => void invoke('vivo_cerrar'), [])

  useLayoutEffect(() => {
    const medir = () => {
      const el = raiz.current
      if (!el) return
      setAlto(completa ? window.innerHeight : Math.max(360, window.innerHeight - el.getBoundingClientRect().top - 14))
    }
    medir()
    window.addEventListener('resize', medir)
    return () => window.removeEventListener('resize', medir)
  }, [completa])

  usePantallaCompleta(completa)

  useEffect(() => {
    const tecla = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null
      if (e.defaultPrevented || (t && ['INPUT', 'TEXTAREA', 'SELECT'].includes(t.tagName))) return
      if (e.ctrlKey || e.altKey || e.metaKey) return
      if (e.key === 'f' || e.key === 'F') {
        e.preventDefault()
        setCompleta((c) => !c)
      } else if (e.key === 'Escape' && grande !== null) {
        e.preventDefault()
        setGrande(null)
      } else if (e.key === 'Escape' && completa) {
        e.preventDefault()
        setCompleta(false)
      }
    }
    window.addEventListener('keydown', tecla)
    return () => window.removeEventListener('keydown', tecla)
  }, [grande, completa])

  return (
    <div ref={raiz} className="vivo" data-completa={completa || undefined} style={{ height: alto }}>
      <div className="grab__videos">
        <div className="grab__mosaico" data-grande={grande ?? undefined}>
          {CANALES.map((c) => (
            <CanalEnVivo
              key={c}
              canal={c}
              oculto={grande !== null && grande !== c}
              grande={grande === c}
              alDobleClic={() => setGrande((g) => (g === c ? null : c))}
            />
          ))}
        </div>
      </div>
      <div className="grab__controles">
        <span className="caja__nota">
          Doble clic agranda un canal · rueda acerca la imagen · F pantalla completa · Esc vuelve.
        </span>
        <NexButton
          density="compact"
          appearance="ghost"
          onClick={() => setCompleta((c) => !c)}
          iconStart={<IconoPantalla />}
          aria-label={completa ? 'Salir de pantalla completa' : 'Pantalla completa'}
          title={completa ? 'Salir de pantalla completa (F o Esc)' : 'Pantalla completa (F)'}
        />
      </div>
    </div>
  )
}
