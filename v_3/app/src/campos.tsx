// Los campos de texto de la caja: NexInput y NexCombobox con las mismas reglas en todas las pantallas.
// Usar SIEMPRE estos, no los de NexFluid directamente.
//
// - Al enfocar se selecciona todo y el primer clic solo enfoca. `alEnfocar="final"` deja el cursor al
//   final: para textos largos que se corrigen (un nombre del catálogo, una carpeta).
// - ← y → pasan al campo de al lado dentro de un contenedor con `data-fila-campos`.
// - El error va en el propio campo (`error`) y se anuncia. Quien lo usa lo quita al escribir.
// - `autoFocus` también vale al abrir un modal: NexMorph enfoca su panel salvo que un campo lleve
//   `data-nx-autofocus`.
// - Sin autocompletado del navegador.

import type { KeyboardEvent, ReactNode, Ref } from 'react'
import { NexCombobox, NexInput, type NexComboboxProps, type NexInputProps } from '@nexfluid/react'
import { cursorAlFinal, enfocarSinCursor, flechaEntreCampos, seleccionarAlEnfocar } from './foco.ts'

type Extra = { ref?: Ref<HTMLInputElement>; alEnfocar?: 'todo' | 'final' }

const reglas = (alEnfocar: 'todo' | 'final', alTeclear?: (e: KeyboardEvent<HTMLInputElement>) => void) => ({
  onFocus: alEnfocar === 'todo' ? seleccionarAlEnfocar : cursorAlFinal,
  onMouseDown: alEnfocar === 'todo' ? enfocarSinCursor : undefined,
  onKeyDown: (e: KeyboardEvent<HTMLInputElement>) => {
    if (!flechaEntreCampos(e)) alTeclear?.(e)
  },
})
const anunciado = (error: ReactNode) => (error ? <span role="alert">{error}</span> : undefined)

export function Campo({ alEnfocar = 'todo', error, onKeyDown, ...resto }: Omit<NexInputProps, 'onFocus' | 'onMouseDown'> & Extra) {
  return <NexInput autoComplete="off" data-nx-autofocus={resto.autoFocus ? '' : undefined} {...resto} error={anunciado(error)} {...reglas(alEnfocar, onKeyDown)} />
}

export function CampoConSugerencias({ alEnfocar = 'todo', error, onKeyDown, ...resto }: Omit<NexComboboxProps, 'onFocus' | 'onMouseDown'> & Extra) {
  return <NexCombobox autoComplete="off" data-nx-autofocus={resto.autoFocus ? '' : undefined} {...resto} error={anunciado(error)} {...reglas(alEnfocar, onKeyDown)} />
}
