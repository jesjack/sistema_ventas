// La curva invertida que une COBRAR con la hoja del carrito, inflándose con el botón.
//
// Va DENTRO del NexButton (hereda `--nx-fill`: el mismo color en reposo y al pasar el puntero) y lee
// en cada cuadro el contorno que NexSurface dibuja en `.nx-surface__fill`. Ese trazo sale de
// `membraneOutline` (@nexfluid/core): 48 puntos en sentido horario desde el centro del lado superior
// (6 por lado y 6 por esquina, el lado superior partido en dos). Los puntos 9 a 14 son el lado
// derecho, de arriba abajo; cuando el puntero lo atrae se separan hacia fuera, y la curva crece
// con ellos. Sin cambios a NexFluid: si la membrana no está dibujada, la curva toma la caja.

import { useEffect, useRef } from 'react'

/** Primer y último punto del lado derecho en el contorno de la membrana (ver arriba). */
const LADO_DERECHO = [9, 14] as const
/** Cuánto crece la curva por cada px que se infla el lado derecho. */
const CRECIMIENTO = 1.6

/** Los puntos del contorno a partir del trazo `M x y C … x y C … x y … Z` de `toSmoothPath`. */
function puntosDelTrazo(d: string): [number, number][] {
  const n = d.match(/-?\d*\.?\d+(?:e-?\d+)?/gi)?.map(Number) ?? []
  if (n.length < 8) return []
  // M p0, luego cada C termina en el punto siguiente (el último vuelve a p0).
  const puntos: [number, number][] = [[n[0], n[1]]]
  for (let i = 2 + 4; i + 1 < n.length; i += 6) puntos.push([n[i], n[i + 1]])
  return puntos.slice(0, -1)
}

/** x del lado derecho a la altura y (interpolando entre sus puntos). */
function xEnLado(lado: [number, number][], y: number) {
  if (y <= lado[0][1]) return lado[0][0]
  for (let i = 1; i < lado.length; i++) {
    const [x0, y0] = lado[i - 1]
    const [x1, y1] = lado[i]
    if (y <= y1) return y1 === y0 ? x1 : x0 + ((x1 - x0) * (y - y0)) / (y1 - y0)
  }
  return lado[lado.length - 1][0]
}

/** El trazo de la curva en coordenadas del botón (arriba a la izquierda = 0, 0). */
function trazoCurva(ancho: number, alto: number, radio: number, contorno: [number, number][]) {
  const lado =
    contorno.length >= LADO_DERECHO[1] + 1
      ? contorno.slice(LADO_DERECHO[0], LADO_DERECHO[1] + 1)
      : [
          [ancho, 0] as [number, number],
          [ancho, alto] as [number, number],
        ]
  const arriba = xEnLado(lado, 0)
  const inflado = Math.max(0, arriba - ancho)
  const r = Math.min(radio + inflado * CRECIMIENTO, alto)
  const abajo = xEnLado(lado, r)
  const k = 0.5523 * r
  // 2 px dentro del botón: tapa el brillo del borde de la membrana (si no, queda un hilo claro entre
  // los dos). Es del mismo color, así que no se nota.
  const x0 = Math.min(arriba, abajo) - 2
  const f = (v: number) => v.toFixed(2)
  return `M${f(x0)} 0L${f(arriba + r)} 0C${f(arriba + r - k)} 0 ${f(abajo)} ${f(r - k)} ${f(abajo)} ${f(r)}L${f(x0)} ${f(r)}Z`
}

/** El radio sale de `--caja-curva-hoja` (el mismo de las esquinas de abajo de los botones). */
export function CurvaHoja() {
  const svg = useRef<SVGSVGElement>(null)
  const camino = useRef<SVGPathElement>(null)
  useEffect(() => {
    const boton = svg.current?.closest<HTMLElement>('.nx-button')
    if (!boton) return
    const radio = parseFloat(getComputedStyle(boton).getPropertyValue('--caja-curva-hoja')) || 10
    const dibujar = () => {
      const relleno = boton.querySelector(':scope > .nx-surface__shape > .nx-surface__fill')
      const contorno = puntosDelTrazo(relleno?.getAttribute('d') ?? '')
      camino.current?.setAttribute('d', trazoCurva(boton.offsetWidth, boton.offsetHeight, radio, contorno))
    }
    dibujar()
    // NexSurface cambia `d` en cada cuadro del resorte; también cuando la membrana aparece.
    // Sin contar los cambios del trazo propio (si no, se llamaría a sí mismo sin fin).
    const vigia = new MutationObserver((cambios) => cambios.some((c) => c.target !== camino.current) && dibujar())
    vigia.observe(boton, { subtree: true, childList: true, attributes: true, attributeFilter: ['d'] })
    const tamano = new ResizeObserver(dibujar)
    tamano.observe(boton)
    return () => {
      vigia.disconnect()
      tamano.disconnect()
    }
  }, [])
  return (
    <svg ref={svg} className="caja__curva-hoja" aria-hidden="true" focusable="false">
      <path ref={camino} />
    </svg>
  )
}
