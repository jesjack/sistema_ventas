import { NEX_CURSORS } from '@nexfluid/react'
// Permisos por usuario (D21; solo desarrollador): una fila por usuario y una columna por permiso, con
// la misma hoja de casillas que la administración de botones. Rust exige el permiso en cada cambio.

import { useEffect, useMemo, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { NexSheets, cellKey, createSheet, createWorkbook, type Sheet, type Workbook } from '@nexfluid/react/sheets'
import { ALTO_FILA_HOJA, medidorDeTexto } from './hojas.ts'
import { useMarcoHoja } from './marcoHoja.ts'

interface UsuarioPermisos {
  /** null: usuario de esta PC que todavía no abre la caja (se registra al darle un permiso). */
  id: number | null
  nombre: string
  /** DEFAULT: lo que recibe un usuario nuevo la primera vez que abre la caja. */
  plantilla: boolean
  /** false: viene del historial (otra PC o ya no está). */
  de_este_equipo: boolean
  permisos: string[]
}

const PERMISOS = [
  { clave: 'abrir_caja_sin_limite', texto: 'Encargada', nota: '("abrir caja sin límite") abre el cajón cuando quiera, administra los códigos de caja y ve las ventas de otros días.' },
  { clave: 'empleada', texto: 'Empleada', nota: 'abre el cajón sin código para contar el dinero: una vez por cada corte sin verificar, y al empezar el día antes de vender; si no, con código.' },
  { clave: 'desarrollador', texto: 'Desarrollador', nota: 'administra botones, permisos y configuración, y ve las ventas de otros días.' },
  {
    clave: 'editar_codigos',
    texto: 'Editar códigos',
    nota: 'cambia el nombre y el precio de un producto registrado con código de barras (VER CÓDIGOS y el menú del carrito). Solo a mano: no va en DEFAULT ni lo da ser desarrollador.',
  },
]

export function PanelPermisos(props: { alCambiar: () => void }) {
  const [usuarios, setUsuarios] = useState<UsuarioPermisos[]>([])
  const [error, setError] = useState<string | null>(null)
  const leer = () => invoke<UsuarioPermisos[]>('permisos_admin').then(setUsuarios, (e) => setError(String(e)))
  useEffect(() => void leer(), [])

  const refHoja = useRef<HTMLDivElement>(null)
  const marco = useMarcoHoja(refHoja, [usuarios.length > 0])
  const nombres = usuarios.map((u) => (u.plantilla ? 'DEFAULT' : u.de_este_equipo ? u.nombre : `${u.nombre} (inactivo)`))
  const medir = (texto: string, encabezado = false) => (refHoja.current ? medidorDeTexto(refHoja.current)(texto, encabezado) : texto.length * 8)
  const anchoNombre = Math.ceil(Math.min(240, Math.max(90, ...nombres.map((n) => medir(n) + 24))))
  const anchos = PERMISOS.map((p) => Math.ceil(medir(p.texto, true) + 28))
  const claveAnchos = anchos.join()
  const libro = useMemo<Workbook>(() => {
    const celdas: Sheet['cells'] = {}
    usuarios.forEach((u, r) =>
      PERMISOS.forEach((p, c) => {
        if (u.permisos.includes(p.clave)) celdas[cellKey(r, c)] = { input: '✓' }
      }),
    )
    const hoja: Sheet = {
      ...createSheet('Permisos', { rows: Math.max(usuarios.length, 1), columns: PERMISOS.length, cells: celdas, headers: PERMISOS.map((p) => p.texto) }, 'permisos'),
      columnWidths: Object.fromEntries(claveAnchos.split(',').map((a, c) => [c, Number(a)])),
    }
    return createWorkbook([hoja])
  }, [usuarios, claveAnchos])

  const alternar = async (r: number, c: number) => {
    const u = usuarios[r]
    const p = PERMISOS[c]
    if (!u || !p) return
    try {
      await invoke('poner_permiso', { usuario: u.id, nombre: u.nombre, permiso: p.clave, dar: !u.permisos.includes(p.clave) })
      setError(null)
      await leer()
      props.alCambiar()
    } catch (e) {
      setError(String(e))
    }
  }
  const alClic = (e: React.MouseEvent) => {
    const celda = (e.target as HTMLElement).closest<HTMLElement>('[role="gridcell"]')
    const fila = celda?.closest<HTMLElement>('[role="row"]')
    if (celda && fila) void alternar(Number(fila.getAttribute('aria-rowindex')) - 2, Number(celda.getAttribute('aria-colindex')) - 2)
  }
  const alTeclear = (e: React.KeyboardEvent) => {
    if (e.key !== ' ') return
    const activa = (e.target as HTMLElement).getAttribute('aria-activedescendant')?.match(/-(\d+)-(\d+)$/)
    if (!activa) return
    e.preventDefault()
    void alternar(Number(activa[1]), Number(activa[2]))
  }

  return (
    <section className="caja__admin-botones" aria-label="Permisos por usuario">
      {error && (
        <p className="caja__aviso caja__aviso--danger" role="alert">
          {error}
        </p>
      )}
      <div
        ref={refHoja}
        className="caja__marco-botones"
        style={{ width: `min(100%, ${anchoNombre + anchos.reduce((s, a) => s + a, 0)}px)` }}
        onClick={alClic}
        onKeyDown={alTeclear}
      >
        <NexSheets
          className="caja__hoja caja__hoja--permisos"
          headerCursors={NEX_CURSORS.adwaita}
          workbook={libro}
          readOnly
          extent={false}
          height={(Math.max(usuarios.length, 1) + 1) * ALTO_FILA_HOJA + marco.extraAlto}
          label="Permisos por usuario"
          columnLabels="name"
          rowLabels={nombres}
          rowHeaderWidth={anchoNombre}
          tabs={false}
          statusBar={false}
          toolbar={false}
          formulaBar={false}
        />
      </div>
      <span className="caja__nota">Clic en una casilla (o Espacio) la cambia. Sin ningún permiso, abrir el cajón pide código.</span>
      <span className="caja__nota">
        <strong>DEFAULT</strong> es la plantilla: los permisos que recibe un usuario nuevo de la PC la primera vez que abre la caja
        (nunca "Desarrollador" ni "Editar códigos").
      </span>
      {PERMISOS.map((p) => (
        <span key={p.clave} className="caja__nota">
          <strong>{p.texto}:</strong> {p.nota}
        </span>
      ))}
    </section>
  )
}
