// Reglas de foco y teclado comunes a todos los campos de la caja (los componentes están en
// `campos.tsx`): seleccionar al enfocar, flechas entre campos de la misma fila y Tab que nunca se
// queda en una hoja ni sale de un modal.

import type { FocusEvent, KeyboardEvent as ReactKeyboardEvent, MouseEvent as ReactMouseEvent } from 'react'

const ENFOCABLES =
  'a[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex], [contenteditable="true"]'

/** Los elementos a los que se llega con Tab dentro de `ambito`, en el orden de la página. */
export function enfocablesEn(ambito: ParentNode): HTMLElement[] {
  return Array.from(ambito.querySelectorAll<HTMLElement>(ENFOCABLES)).filter(
    (el) => el.tabIndex >= 0 && !el.closest('[inert], [aria-hidden="true"]') && el.getClientRects().length > 0,
  )
}

/**
 * Pasa el foco al primer elemento enfocable antes o después de `raiz` (lo que haría el navegador si
 * `raiz` no usara Tab). Dentro de un modal no sale de él: del último pasa al primero.
 */
export function saltarFuera(raiz: HTMLElement, atras: boolean) {
  const modal = raiz.closest<HTMLElement>('[aria-modal="true"], [role="dialog"]')
  const candidatos = enfocablesEn(modal ?? document).filter((el) => !raiz.contains(el) && !el.contains(raiz))
  const despues = (el: HTMLElement) => Boolean(raiz.compareDocumentPosition(el) & Node.DOCUMENT_POSITION_FOLLOWING)
  const antes = candidatos.filter((el) => !despues(el))
  const destino = atras
    ? (antes[antes.length - 1] ?? (modal ? candidatos[candidatos.length - 1] : undefined))
    : (candidatos.find(despues) ?? (modal ? candidatos[0] : undefined))
  destino?.focus()
}

/**
 * En WebKitGTK (la caja en Linux), Mayús+Tab llega con `key: 'Unidentified'` (GTK lo manda como
 * `ISO_Left_Tab`), así que nadie que busque `'Tab'` lo reconoce: ni las hojas, ni los modales, ni los
 * menús de NexFluid. Aquí se corrige la tecla del evento antes de que la vea nadie más: por eso se
 * llama en `main.tsx`, antes de dibujar la caja.
 */
export function reconocerMayusTab() {
  window.addEventListener(
    'keydown',
    (e) => {
      if (e.code === 'Tab' && e.key === 'Unidentified') Object.defineProperty(e, 'key', { value: 'Tab' })
    },
    true,
  )
}

/**
 * NexSheets usa Tab para pasar de celda y no lo suelta: en todas las hojas, Tab sale (las flechas
 * recorren las celdas). Al escribir en una celda, Tab sigue guardándola. Una hoja con su propio
 * recorrido (el carrito) lo indica con `data-tab-propio`. Devuelve cómo quitarlo.
 */
export function soltarTabDeLasHojas(): () => void {
  const alTeclear = (e: KeyboardEvent) => {
    if (e.key !== 'Tab' || e.ctrlKey || e.altKey || e.metaKey) return
    const rejilla = e.target instanceof HTMLElement && e.target.matches('.nx-sheet__viewport') ? e.target : null
    if (!rejilla || rejilla.closest('[data-tab-propio]')) return
    e.preventDefault()
    e.stopPropagation()
    saltarFuera(rejilla.closest<HTMLElement>('.nx-sheets') ?? rejilla, e.shiftKey)
  }
  window.addEventListener('keydown', alTeclear, true)
  return () => window.removeEventListener('keydown', alTeclear, true)
}

/**
 * Para textos largos que se corrigen: al enfocar con la etiqueta (o por código) el navegador deja el
 * cursor al principio; se lleva al final. Un clic sobre el texto coloca el cursor después del foco, así
 * que lo respeta; y si el navegador seleccionó todo (Tab), tampoco se toca.
 */
export function cursorAlFinal(e: FocusEvent<HTMLInputElement>) {
  const campo = e.currentTarget
  if (campo.value && campo.selectionStart === 0 && campo.selectionEnd === 0) {
    campo.setSelectionRange(campo.value.length, campo.value.length)
  }
}

/**
 * Al enfocar se selecciona lo escrito y teclear lo reemplaza. Con un clic, el navegador pondría el
 * cursor donde se hizo clic (al bajar o al soltar el botón) y quitaría la selección: el primer clic
 * solo enfoca (`enfocarSinCursor`). WebKit además devuelve el cursor a donde estaba unos milisegundos
 * después del foco (y el borde del campo de NexFluid lo pone al final): mientras no se toque una tecla
 * ni el ratón (y a lo más 250 ms), se vuelve a seleccionar.
 */
export function seleccionarAlEnfocar(e: FocusEvent<HTMLInputElement>) {
  const campo = e.currentTarget
  const valor = campo.value
  campo.select()
  // Un `type="number"` no dice qué tiene seleccionado: no hay nada que vigilar.
  if (!valor || campo.selectionStart === null) return
  const vigilar = () => {
    if (document.activeElement !== campo || campo.value !== valor) return soltar()
    if (campo.selectionStart === campo.selectionEnd) campo.select()
  }
  const soltar = () => {
    clearTimeout(plazo)
    document.removeEventListener('selectionchange', vigilar)
    campo.removeEventListener('keydown', soltar)
    campo.removeEventListener('mousedown', soltar)
    campo.removeEventListener('blur', soltar)
  }
  const plazo = setTimeout(soltar, 250)
  document.addEventListener('selectionchange', vigilar)
  campo.addEventListener('keydown', soltar)
  campo.addEventListener('mousedown', soltar)
  campo.addEventListener('blur', soltar)
}

export function enfocarSinCursor(e: ReactMouseEvent<HTMLInputElement>) {
  const campo = e.currentTarget
  if (e.button !== 0 || document.activeElement === campo) return
  e.preventDefault()
  campo.focus()
}

/**
 * ← y → pasan al campo de al lado (en el mismo `[data-fila-campos]` y a la misma altura) si el cursor
 * ya está en ese borde o el campo está vacío. Con texto seleccionado, la flecha primero quita la
 * selección (como siempre). Devuelve si se movió.
 */
export function flechaEntreCampos(e: ReactKeyboardEvent<HTMLInputElement>): boolean {
  if ((e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') || e.shiftKey || e.altKey || e.ctrlKey || e.metaKey) return false
  const campo = e.currentTarget
  const campos = Array.from(campo.closest('[data-fila-campos]')?.querySelectorAll<HTMLInputElement>('input:not([disabled])') ?? [])
  const i = campos.indexOf(campo)
  const adelante = e.key === 'ArrowRight'
  const otro = campos[adelante ? i + 1 : i - 1]
  if (i < 0 || !otro) return false
  const caja = campo.getBoundingClientRect()
  if (Math.abs(otro.getBoundingClientRect().top - caja.top) >= caja.height) return false
  const largo = campo.value.length
  const { selectionStart: desde, selectionEnd: hasta } = campo
  const enBorde = largo === 0 || (desde === hasta && desde === (adelante ? largo : 0))
  if (!enBorde) return false
  e.preventDefault()
  otro.focus()
  return true
}
