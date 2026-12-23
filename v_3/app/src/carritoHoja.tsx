// El carrito como hoja (NexSheets): se elige por FILA, salvo la columna de cantidad, que se edita.
//
// - Clic en una celda selecciona toda la fila; clic en la cantidad deja solo esa celda (editable).
// - Tab recorre cada fila y su cantidad; tras la última (o antes de la primera, con Mayús) sale de
//   la hoja. Con la fila elegida, un número empieza a
//   escribir la cantidad (0 quita el producto), Intro cobra (o abre la caja, como en Producto), + y − suman o restan uno, Supr quita
//   el producto y Escape vuelve al campo Producto.
// - Clic derecho (o la tecla Menú / Mayús+F10) abre el menú del producto (ver `MenuCarrito`).
//
// `FilasDelCarrito` va DENTRO de <NexSheets> (usa su controlador); lo demás de la caja le habla por
// `control` (editar la cantidad desde el menú, cancelar una edición cuando llega un escaneo…).

import { useEffect, useRef, type RefObject } from 'react'
import { NexMenu, type NexMenuItem } from '@nexfluid/react'
import { selectionAt, selectionRange, useNexSheets, type Selection } from '@nexfluid/react/sheets'

/** Columnas del carrito: Producto, Precio, C. (cantidad) y Subtotal. */
const COLUMNAS = 4
export const COLUMNA_CANTIDAD = 2
const ENFOCABLES =
  'a[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex], [contenteditable="true"]'

export interface ControlCarrito {
  /** Elige la cantidad de la fila y empieza a escribirla. */
  editarCantidad(fila: number): void
  seleccionarFila(fila: number): void
  /** Descarta lo que se esté escribiendo en la hoja (p. ej. si lo tecleó el escáner). */
  cancelarEdicion(): void
  enfocar(): void
}

const filaCompleta = (fila: number): Selection => ({
  anchor: { row: fila, column: 0 },
  extent: { row: fila, column: COLUMNAS - 1 },
  active: { row: fila, column: 0 },
})

const esCantidad = (s: Selection) => {
  const r = selectionRange(s)
  return r.from.row === r.to.row && r.from.column === COLUMNA_CANTIDAD && r.to.column === COLUMNA_CANTIDAD
}

const igual = (a: Selection, b: Selection) =>
  a.anchor.row === b.anchor.row &&
  a.anchor.column === b.anchor.column &&
  a.extent.row === b.extent.row &&
  a.extent.column === b.extent.column &&
  a.active.row === b.active.row &&
  a.active.column === b.active.column

export function FilasDelCarrito(props: {
  filas: number
  raiz: RefObject<HTMLDivElement | null>
  control: RefObject<ControlCarrito | null>
  alMenu: (fila: number, punto: { x: number; y: number }) => void
  alSalir: () => void
  alQuitar: (filas: number[]) => void
  alSumar: (fila: number, cuanto: number) => void
  /** Intro con una fila elegida: lo mismo que Intro en Producto (cobrar o abrir la caja). */
  alIntro: () => void
}) {
  const sheets = useNexSheets()
  const ref = useRef({ sheets, props })
  ref.current = { sheets, props }

  // Toda selección que no sea la celda de cantidad se extiende a filas completas.
  useEffect(() => {
    const normalizar = () => {
      const { sheets: s, props: p } = ref.current
      if (p.filas === 0 || s.store.get().editing) return
      // Si se quitó la última fila, la selección pasa a la que ahora es la última.
      if (s.selection().active.row >= p.filas) return s.select(filaCompleta(p.filas - 1))
      const sel = s.selection()
      const raiz = p.raiz.current
      if (raiz) raiz.dataset.seleccion = esCantidad(sel) ? 'cantidad' : 'fila'
      if (esCantidad(sel)) return
      const deseada: Selection = {
        anchor: { row: sel.anchor.row, column: 0 },
        extent: { row: sel.extent.row, column: COLUMNAS - 1 },
        active: { row: sel.active.row, column: 0 },
      }
      if (!igual(sel, deseada)) s.select(deseada)
    }
    normalizar()
    const quitar = sheets.store.subscribe(normalizar)
    return () => void quitar()
  }, [sheets.store, props.filas])

  useEffect(() => {
    const raiz = props.raiz.current
    if (!raiz) return
    const rejilla = () => raiz.querySelector<HTMLElement>('.nx-sheet__viewport')
    const elegirFila = (fila: number) => {
      ref.current.sheets.select(filaCompleta(fila))
      rejilla()?.focus({ preventScroll: true })
    }
    const editarCantidad = (fila: number, inicial?: string) => {
      const s = ref.current.sheets
      s.select(selectionAt(fila, COLUMNA_CANTIDAD))
      rejilla()?.focus({ preventScroll: true })
      s.startEdit('cell', inicial)
    }
    const filasElegidas = (sel: Selection) => {
      const r = selectionRange(sel)
      return Array.from({ length: r.to.row - r.from.row + 1 }, (_, i) => r.from.row + i)
    }
    const puntoDeFila = (fila: number) => {
      const celda = raiz.querySelector<HTMLElement>(`[role="row"][aria-rowindex="${fila + 2}"] [role="gridcell"]`)
      const caja = (celda ?? raiz).getBoundingClientRect()
      return { x: caja.left + 16, y: caja.bottom }
    }

    ref.current.props.control.current = {
      editarCantidad: (fila) => editarCantidad(fila),
      seleccionarFila: elegirFila,
      cancelarEdicion: () => ref.current.sheets.cancelEdit(),
      enfocar: () => rejilla()?.focus({ preventScroll: true }),
    }

    const alTeclear = (e: KeyboardEvent) => {
      const { sheets: s, props: p } = ref.current
      if (p.filas === 0) {
        if (e.key === 'Tab' && e.target === rejilla() && !e.ctrlKey && !e.altKey && !e.metaKey) {
          e.preventDefault()
          e.stopPropagation()
          salir(e.shiftKey)
          return
        }
        // Carrito vacío con la hoja enfocada: Intro abre la caja, como en Producto.
        if (e.key === 'Enter' && e.target === rejilla()) {
          e.preventDefault()
          e.stopPropagation()
          p.alIntro()
        }
        return
      }
      const sel = s.selection()
      const fila = sel.active.row
      const editando = s.store.get().editing
      const parar = () => (e.preventDefault(), e.stopPropagation())
      if (editando) {
        // Al terminar de escribir la cantidad, se queda en ella (Intro) o vuelve a la fila (Tab).
        if ((e.key === 'Enter' && !e.shiftKey) || e.key === 'Tab') {
          parar()
          s.commitEdit('stay')
          rejilla()?.focus({ preventScroll: true })
          // La cantidad pudo quitar la fila (0): Tab sigue desde la que quedó en su lugar.
          if (e.key === 'Tab') tabDesde(Math.min(fila, ref.current.props.filas - 1), true, e.shiftKey)
        }
        return
      }
      if (e.target !== rejilla()) return
      const mod = e.ctrlKey || e.metaKey || e.altKey
      if (e.key === 'Tab' && !mod) {
        parar()
        tabDesde(fila, esCantidad(sel), e.shiftKey)
        return
      }
      if (e.key === 'Escape') {
        parar()
        p.alSalir()
        return
      }
      if (e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) {
        parar()
        p.alMenu(fila, puntoDeFila(fila))
        return
      }
      // Deshacer de la hoja no aplica: el carrito no es la hoja (la hoja se rehace con él).
      if (mod && ['z', 'y'].includes(e.key.toLowerCase())) {
        parar()
        return
      }
      if (esCantidad(sel)) {
        // Borrar la cantidad no quita el producto: empieza a escribir una nueva (0 sí lo quita).
        if (e.key === 'Delete' || e.key === 'Backspace') {
          parar()
          s.startEdit('cell', '')
        }
        return
      }
      if (mod) return
      if (/^\d$/.test(e.key) && filasElegidas(sel).length === 1) {
        parar()
        editarCantidad(fila, e.key)
      } else if (e.key === 'Enter' && !e.shiftKey) {
        // La hoja no se queda con Intro: cobra como en Producto (la cantidad se edita escribiendo).
        parar()
        p.alIntro()
      } else if (e.key === '+' || e.key === '-') {
        parar()
        p.alSumar(fila, e.key === '+' ? 1 : -1)
      } else if (e.key === 'Delete' || e.key === 'Backspace') {
        parar()
        p.alQuitar(filasElegidas(sel))
      }
    }
    // Tab recorre fila 1, su cantidad, fila 2, su cantidad… (Mayús+Tab al revés). Pasada la última
    // cantidad, o antes de la primera fila, sale de la hoja al campo o botón de al lado: la hoja no
    // atrapa el foco.
    const tabDesde = (fila: number, enCantidad: boolean, atras: boolean) => {
      const filas = ref.current.props.filas
      if (filas === 0) return salir(atras)
      if (atras) {
        if (enCantidad) elegirFila(fila)
        else if (fila > 0) editarCantidadSinEscribir(fila - 1)
        else salir(true)
      } else if (!enCantidad) editarCantidadSinEscribir(fila)
      else if (fila < filas - 1) elegirFila(fila + 1)
      else salir(false)
    }
    // El foco pasa al primer elemento enfocable con Tab antes o después de la hoja, en el orden de la
    // página (lo que haría el navegador si la hoja no usara Tab).
    const salir = (atras: boolean) => {
      const candidatos = Array.from(document.querySelectorAll<HTMLElement>(ENFOCABLES)).filter(
        (el) => el.tabIndex >= 0 && !raiz.contains(el) && !el.closest('[inert], [aria-hidden="true"]') && el.getClientRects().length > 0,
      )
      const despues = (el: HTMLElement) => Boolean(raiz.compareDocumentPosition(el) & Node.DOCUMENT_POSITION_FOLLOWING)
      const antes = candidatos.filter((el) => !despues(el))
      const destino = atras ? antes[antes.length - 1] : candidatos.find(despues)
      destino?.focus()
    }
    // Tab a la cantidad: la elige sin abrir el editor (escribir o Intro la edita).
    const editarCantidadSinEscribir = (fila: number) => {
      ref.current.sheets.select(selectionAt(fila, COLUMNA_CANTIDAD))
      rejilla()?.focus({ preventScroll: true })
    }
    const alMenuContextual = (e: MouseEvent) => {
      e.preventDefault()
      const filaDom = (e.target as HTMLElement).closest<HTMLElement>('[role="row"]')
      const fila = Number(filaDom?.getAttribute('aria-rowindex')) - 2
      if (!(fila >= 0 && fila < ref.current.props.filas)) return
      elegirFila(fila)
      ref.current.props.alMenu(fila, { x: e.clientX, y: e.clientY })
    }
    raiz.addEventListener('keydown', alTeclear, true)
    raiz.addEventListener('contextmenu', alMenuContextual)
    return () => {
      raiz.removeEventListener('keydown', alTeclear, true)
      raiz.removeEventListener('contextmenu', alMenuContextual)
    }
  }, [props.raiz])

  return null
}

/**
 * Menú de un producto del carrito, donde se pidió (clic derecho) o bajo la fila (teclado). Es un
 * NexMenu cuyo disparador, invisible, se pone en ese punto: así la lista, el teclado y el cierre
 * son los de NexFluid.
 */
export function MenuCarrito(props: {
  abierto: { x: number; y: number; titulo: string } | null
  items: readonly NexMenuItem[]
  cerrar: () => void
}) {
  if (!props.abierto) return null
  return (
    <div className="caja__menu-carrito" style={{ left: props.abierto.x, top: props.abierto.y }}>
      <NexMenu
        label={`Opciones de ${props.abierto.titulo}`}
        items={props.items}
        open
        onOpenChange={(abierto) => !abierto && props.cerrar()}
        density="compact"
        triggerClassName="caja__menu-carrito-disparador"
      />
    </div>
  )
}
