// Reproductor de grabaciones de los 4 canales: un reloj común y, por canal, bloques cortos (MP4
// que la caja baja del DVR por el embudo y sirve en 127.0.0.1). Cada `<video>` se corrige contra
// el reloj; si a un canal le falta su bloque, el reloj espera (como la barrera de arranque de la
// v2, `playback_control.py`), así los cuatro muestran siempre la misma hora.
import { invoke } from '@tauri-apps/api/core'

export const CANALES = [1, 2, 3, 4] as const
/** Largo de un bloque, en una rejilla fija (así se reaprovechan al volver a pasar). */
export const BLOQUE_MS = 30_000
/** Se pide el siguiente bloque cuando al actual le queda menos que esto (de video, no de reloj). */
const ADELANTO_MS = 20_000
/** Más desfase que esto entre un `<video>` y el reloj, y se corrige. */
const TOLERANCIA_S = 0.35

export type Tramo = { inicio: string; fin: string }
export type CanalDia = { canal: number; tramos: Tramo[]; error: string | null }
type BloqueListo = { archivo: string; canal: number; inicio: string; fin: string; hay_video: boolean; url: string }

export type EstadoCanal = 'video' | 'cargando' | 'conectando' | 'sin-grabacion' | 'error'
export type Instantanea = {
  posicion: number
  reproduciendo: boolean
  velocidad: number
  esperando: boolean
  canales: Record<number, { estado: EstadoCanal; error?: string }>
}

const dos = (n: number) => String(n).padStart(2, '0')
/** Hora local ↔ el formato del DVR (`AAAA-MM-DD HH:MM:SS`). */
export const aTexto = (ms: number) => {
  const d = new Date(ms)
  return `${d.getFullYear()}-${dos(d.getMonth() + 1)}-${dos(d.getDate())} ${dos(d.getHours())}:${dos(d.getMinutes())}:${dos(d.getSeconds())}`
}
export const deTexto = (t: string) => {
  const [f, h] = t.split(' ')
  const [a, m, d] = f!.split('-').map(Number)
  const [hh, mm, ss] = h!.split(':').map(Number)
  return new Date(a!, m! - 1, d!, hh!, mm!, ss!).getTime()
}

type Intervalo = { inicio: number; fin: number }

/** El bloque de un canal que contiene `t`: la casilla de la rejilla recortada a su tramo. */
export function bloquePara(tramos: Intervalo[], t: number): Intervalo | null {
  const tramo = tramos.find((x) => x.inicio <= t && t < x.fin)
  if (!tramo) return null
  const casilla = Math.floor(t / BLOQUE_MS) * BLOQUE_MS
  const inicio = Math.max(casilla, tramo.inicio)
  const fin = Math.min(casilla + BLOQUE_MS, tramo.fin)
  return fin - inicio >= 1000 ? { inicio, fin } : null
}

/** Quita el video de un `<video>` (que no se quede el último cuadro de otra hora). */
function vaciar(v: HTMLVideoElement | undefined) {
  if (!v || !v.dataset.clave) return
  v.pause()
  v.removeAttribute('src')
  v.dataset.clave = ''
  v.load()
}

type Resultado = { url: string } | { error: string }

export class Reproductor {
  private tramos = new Map<number, Intervalo[]>()
  private videos = new Map<number, HTMLVideoElement>()
  private listos = new Map<string, Resultado>()
  private pedidos = new Set<string>()
  private sesion = Date.now()
  private posicion = 0
  private ultimo = performance.now()
  private reproduciendo = false
  private velocidad = 1
  private esperando = false
  private limite = Infinity
  private canales: Instantanea['canales'] = {}
  private temporizador: number | undefined
  private oyentes = new Set<(i: Instantanea) => void>()

  iniciar() {
    this.ultimo = performance.now()
    this.temporizador = window.setInterval(() => this.paso(), 100)
  }

  detener() {
    window.clearInterval(this.temporizador)
    void invoke('camaras_cancelar', { sesion: this.sesion })
    for (const v of this.videos.values()) v.pause()
  }

  suscribir(f: (i: Instantanea) => void) {
    this.oyentes.add(f)
    return () => void this.oyentes.delete(f)
  }

  video(canal: number, v: HTMLVideoElement | null) {
    if (v) this.videos.set(canal, v)
    else this.videos.delete(canal)
  }

  /** Los tramos del día elegido. `limite`: hasta dónde puede avanzar el reloj (ahora, si es hoy). */
  dia(canales: CanalDia[], limite: number) {
    this.tramos = new Map(canales.map((c) => [c.canal, c.tramos.map((t) => ({ inicio: deTexto(t.inicio), fin: deTexto(t.fin) }))]))
    this.limite = limite
  }

  ir(ms: number) {
    void invoke('camaras_cancelar', { sesion: this.sesion })
    this.sesion += 1
    // Lo que no terminó de bajar se olvida (se canceló); lo ya bajado se conserva.
    this.pedidos.clear()
    for (const [k, r] of this.listos) if ('error' in r) this.listos.delete(k)
    this.posicion = Math.min(ms, this.limite)
    this.ultimo = performance.now()
    this.avisar()
  }

  mover(ms: number) {
    this.ir(this.posicion + ms)
  }

  alternar() {
    this.reproduciendo = !this.reproduciendo
    this.ultimo = performance.now()
    this.avisar()
  }

  pausar() {
    this.reproduciendo = false
    this.avisar()
  }

  ponerVelocidad(v: number) {
    this.velocidad = v
    this.avisar()
  }

  private pedir(canal: number, b: Intervalo, urgente: boolean) {
    const clave = `${canal}|${b.inicio}|${b.fin}`
    if (this.listos.has(clave) || this.pedidos.has(clave)) return
    this.pedidos.add(clave)
    const sesion = this.sesion
    invoke<BloqueListo>('camaras_bloque', { sesion, canal, inicio: aTexto(b.inicio), fin: aTexto(b.fin), urgente }).then(
      (r) => {
        // Aunque llegue después de un salto, el bloque sirve: se guarda.
        this.pedidos.delete(clave)
        this.listos.set(clave, { url: r.url })
        this.recortarListos()
      },
      (e) => {
        // Uno cancelado por un salto no cuenta como error.
        if (sesion === this.sesion && this.pedidos.delete(clave)) this.listos.set(clave, { error: String(e) })
      },
    )
  }

  /** Recordar solo los bloques recientes (los archivos viejos los borra la caja). */
  private recortarListos() {
    while (this.listos.size > 12) this.listos.delete(this.listos.keys().next().value!)
  }

  private paso() {
    const ahora = performance.now()
    if (this.reproduciendo && !this.esperando) {
      this.posicion += (ahora - this.ultimo) * this.velocidad
      if (this.posicion >= this.limite) {
        this.posicion = this.limite
        this.reproduciendo = false
      }
    }
    this.ultimo = ahora
    const t = this.posicion
    let faltan = false
    const canales: Instantanea['canales'] = {}
    for (const canal of CANALES) {
      const v = this.videos.get(canal)
      const b = bloquePara(this.tramos.get(canal) ?? [], t)
      if (!b) {
        canales[canal] = { estado: 'sin-grabacion' }
        vaciar(v)
        continue
      }
      const clave = `${canal}|${b.inicio}|${b.fin}`
      const r = this.listos.get(clave)
      if (!r) {
        this.pedir(canal, b, true)
        canales[canal] = { estado: 'cargando' }
        faltan = true
        continue
      }
      if ('error' in r) {
        canales[canal] = { estado: 'error', error: r.error }
        vaciar(v)
        continue
      }
      if (!r.url) {
        canales[canal] = { estado: 'sin-grabacion' }
        vaciar(v)
        continue
      }
      // El siguiente, por adelantado.
      if (b.fin - t < ADELANTO_MS * Math.max(1, this.velocidad)) {
        const siguiente = bloquePara(this.tramos.get(canal) ?? [], b.fin)
        if (siguiente) this.pedir(canal, siguiente, false)
      }
      if (!v) continue
      if (v.dataset.clave !== clave) {
        v.dataset.clave = clave
        v.src = r.url
        v.load()
      }
      if (v.readyState < 2) {
        canales[canal] = { estado: 'cargando' }
        // Un canal escondido (otro está agrandado) no detiene a los demás; al volver se corrige.
        if (!v.closest('[hidden]')) faltan = true
        continue
      }
      canales[canal] = { estado: 'video' }
      const esperado = (t - b.inicio) / 1000
      if (Math.abs(v.currentTime - esperado) > TOLERANCIA_S * Math.max(1, this.velocidad)) v.currentTime = Math.min(esperado, Math.max(0, v.duration - 0.05))
      if (v.playbackRate !== this.velocidad) v.playbackRate = this.velocidad
    }
    this.esperando = faltan
    const mover = this.reproduciendo && !faltan
    for (const canal of CANALES) {
      const v = this.videos.get(canal)
      if (!v || !v.dataset.clave) continue
      if (mover && v.paused && canales[canal]?.estado === 'video') void v.play().catch(() => {})
      if (!mover && !v.paused) v.pause()
    }
    this.canales = canales
    this.avisar()
  }

  instantanea(): Instantanea {
    return { posicion: this.posicion, reproduciendo: this.reproduciendo, velocidad: this.velocidad, esperando: this.esperando, canales: this.canales }
  }

  private avisar() {
    const i = this.instantanea()
    for (const f of this.oyentes) f(i)
  }
}
