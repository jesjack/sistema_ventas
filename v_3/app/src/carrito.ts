// Reglas del carrito, iguales a las de v_2/table_modules/carrito.py:
// si el producto y el precio ya están, se suman las cantidades; si no, se agrega una fila.

export interface FilaCarrito {
  producto: string
  precio: number
  cantidad: number
  subtotal: number
  /** El código de barras con el que entró (escaneado), si entró así: permite editarlo desde el menú. */
  codigo?: string
}

export function agregarAlCarrito(
  carrito: readonly FilaCarrito[],
  producto: string,
  precio: number,
  cantidad: number,
  codigo?: string,
): FilaCarrito[] | null {
  if (!producto || !precio || !cantidad) return null
  const indice = carrito.findIndex((f) => f.producto === producto && f.precio === precio)
  if (indice === -1) {
    return [...carrito, { producto, precio, cantidad, subtotal: precio * cantidad, ...(codigo ? { codigo } : {}) }]
  }
  return carrito.map((f, i) => {
    if (i !== indice) return f
    const total = f.cantidad + cantidad
    return { ...f, cantidad: total, subtotal: f.precio * total, ...(codigo ? { codigo } : {}) }
  })
}

/** Cambia la cantidad de una fila; con 0 (o menos) la quita del carrito. */
export function cambiarCantidad(carrito: readonly FilaCarrito[], indice: number, cantidad: number): FilaCarrito[] {
  if (cantidad <= 0) return carrito.filter((_, i) => i !== indice)
  return carrito.map((f, i) => (i === indice ? { ...f, cantidad, subtotal: f.precio * cantidad } : f))
}

/**
 * Cambia producto y precio de las filas indicadas y vuelve a aplicar la regla de la v2: si quedan
 * dos filas con el mismo producto y precio, se juntan (en el lugar de la primera).
 */
export function cambiarFilas(
  carrito: readonly FilaCarrito[],
  cambiar: (fila: FilaCarrito, indice: number) => Pick<FilaCarrito, 'producto' | 'precio'> & { codigo?: string } | null,
): FilaCarrito[] {
  const resultado: FilaCarrito[] = []
  carrito.forEach((f, i) => {
    const cambio = cambiar(f, i)
    const fila = cambio ? { ...f, ...cambio, subtotal: cambio.precio * f.cantidad } : f
    const igual = resultado.findIndex((r) => r.producto === fila.producto && r.precio === fila.precio)
    if (igual === -1) {
      resultado.push(fila)
      return
    }
    const r = resultado[igual]!
    const total = r.cantidad + fila.cantidad
    resultado[igual] = { ...r, cantidad: total, subtotal: r.precio * total, codigo: r.codigo ?? fila.codigo }
  })
  return resultado
}

/** Lee una cantidad escrita en el carrito: entero >= 0 ("" = 0). NaN si no es válida. */
export function leerCantidad(texto: string): number {
  const limpio = texto.trim()
  if (limpio === '') return 0
  return /^\d+$/.test(limpio) ? Number(limpio) : NaN
}

export function totalDelCarrito(carrito: readonly FilaCarrito[]): number {
  return carrito.reduce((suma, f) => suma + f.subtotal, 0)
}

const formato = new Intl.NumberFormat('es-MX', { style: 'currency', currency: 'MXN' })
export const dinero = (n: number) => formato.format(n)

/** Lee "12", "12.5" o "12,50" como número; devuelve NaN si no es un número. */
export function leerNumero(texto: string): number {
  const limpio = texto.trim().replace(',', '.').replace(/^\$/, '')
  return limpio === '' ? NaN : Number(limpio)
}
