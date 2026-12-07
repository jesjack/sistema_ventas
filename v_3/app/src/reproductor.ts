// Reproductor de grabaciones de los 4 canales: un reloj común y, por canal, bloques cortos (MP4
// que la caja baja del DVR por el embudo y sirve en 127.0.0.1). Cada `<video>` se corrige contra
// el reloj; si a un canal le falta su bloque, el reloj espera (como la barrera de arranque de la
// v2, `playback_control.py`), así los cuatro muestran siempre la misma hora.
//
// Cada canal tiene DOS `<video>`: mientras uno reproduce su bloque, el otro ya tiene cargado el
// siguiente; al cruzar el borde se intercambian (`data-activo`) sin el corte de "cargando" que
// había cada 30 s.
import { invoke } from '@tauri-apps/api/core'

export const CANALES = [1, 2, 3, 4] as const
/** Largo de un bloque, en una rejilla fija (así se reaprovechan al volver a pasar). */
export const BLOQUE_MS = 30_000
/**
 * Cuánto video se pide por adelantado (de video, no de reloj). Casi todos los bloques bajan en
 * 1.5–2 s, pero a veces el DVR tarda casi un minuto en uno (registro del 2026-12-07): con solo el
 * siguiente bloque pedido, eso detenía los cuatro canales.
 */
const ADELANTO_MS = 75_000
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
  delete v.dataset.activo
  v.load()
}

type Resultado = { url: string } | { error: string }

/**
 * Tapa un `<video>` con una copia de su cuadro actual hasta que vuelva a avanzar (o 1.5 s como
 * máximo). Al cambiar `playbackRate`, GStreamer vacía su búfer y WebKit pinta negro un instante.
 */
function congelar(v: HTMLVideoElement) {
  if (v.readyState < 2 || !v.videoWidth || !v.parentElement) return
  const lienzo = document.createElement('canvas')
  lienzo.width = v.videoWidth
  lienzo.height = v.videoHeight
  try {
    lienzo.getContext('2d')?.drawImage(v, 0, 0)
  } catch {
    return
  }
  lienzo.className = 'grab__congelado'
  lienzo.style.transform = v.style.transform
  v.after(lienzo)
  const desde = v.currentTime
  const quitar = () => {
    v.removeEventListener('timeupdate', alAvanzar)
    window.clearTimeout(limite)
    lienzo.remove()
  }
  const alAvanzar = () => {
    if (Math.abs(v.currentTime - desde) > 0.02) window.setTimeout(quitar, 60)
  }
  v.addEventListener('timeupdate', alAvanzar)
  const limite = window.setTimeout(quitar, 1500)
}

type Par = [HTMLVideoElement | undefined, HTMLVideoElement | undefined]

/** El `<video>` que muestra el bloque `clave`: el que ya lo tiene o, si ninguno, el que no está activo. */
function elegir(par: Par, clave: string): HTMLVideoElement | undefined {
  return par.find((v) => v?.dataset.clave === clave) ?? par.find((v) => v && !v.dataset.activo) ?? par[0]
}

export class Reproductor {
  private tramos = new Map<number, Intervalo[]>()
  private videos = new Map<number, Par>()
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
    for (const par of this.videos.values()) for (const v of par) v?.pause()
  }

  suscribir(f: (i: Instantanea) => void) {
    this.oyentes.add(f)
    return () => void this.oyentes.delete(f)
  }

  /** Los dos `<video>` de un canal (`i` = 0 o 1). */
  video(canal: number, i: 0 | 1, v: HTMLVideoElement | null) {
    const par: Par = this.videos.get(canal) ?? [undefined, undefined]
    par[i] = v ?? undefined
    this.videos.set(canal, par)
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
    if (v === this.velocidad) return
    this.velocidad = v
    // Se cambia aquí (no en el siguiente paso) y tapando el cuadro actual: sin destello negro.
    for (const par of this.videos.values()) {
      for (const video of par) {
        if (!video?.dataset.clave) continue
        if (video.dataset.activo) congelar(video)
        video.playbackRate = v
      }
    }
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
    while (this.listos.size > 32) this.listos.delete(this.listos.keys().next().value!)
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
    const activos = new Map<number, HTMLVideoElement>()
    for (const canal of CANALES) {
      const par: Par = this.videos.get(canal) ?? [undefined, undefined]
      const b = bloquePara(this.tramos.get(canal) ?? [], t)
      if (!b) {
        canales[canal] = { estado: 'sin-grabacion' }
        par.forEach(vaciar)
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
        par.forEach(vaciar)
        continue
      }
      if (!r.url) {
        canales[canal] = { estado: 'sin-grabacion' }
        par.forEach(vaciar)
        continue
      }
      // Los siguientes, por adelantado (en orden: el más cercano primero).
      const horizonte = t + ADELANTO_MS * Math.max(1, this.velocidad)
      const siguiente = bloquePara(this.tramos.get(canal) ?? [], b.fin)
      for (let s = siguiente; s && s.inicio < horizonte; s = bloquePara(this.tramos.get(canal) ?? [], s.fin)) this.pedir(canal, s, false)
      const v = elegir(par, clave)
      if (!v) continue
      if (v.dataset.clave !== clave) {
        v.dataset.clave = clave
        v.src = r.url
        v.load()
      }
      // Este se ve; el otro queda de reserva con el bloque siguiente ya cargado (pausado).
      const otro = par.find((x) => x && x !== v)
      v.dataset.activo = '1'
      activos.set(canal, v)
      if (otro) {
        delete otro.dataset.activo
        if (!otro.paused) otro.pause()
        const sig = siguiente && this.listos.get(`${canal}|${siguiente.inicio}|${siguiente.fin}`)
        const claveSig = siguiente ? `${canal}|${siguiente.inicio}|${siguiente.fin}` : ''
        if (sig && 'url' in sig && sig.url && otro.dataset.clave !== claveSig) {
          otro.dataset.clave = claveSig
          otro.src = sig.url
          otro.load()
        }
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
      const v = activos.get(canal)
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
