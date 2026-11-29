// IMPRIMIR CÓDIGOS: varias piezas en las mismas etiquetas (3 por etiqueta) en la NIIMBOT, y los
// códigos nuevos se registran en el mismo paso con su producto y precio (como imprimir_varios_codigos
// de la v2). Las reglas, el registro y la impresión están en Rust (`imprimir_codigos`).

import { useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { NexButton, NexInput } from '@nexfluid/react'
import { dinero } from './carrito.ts'
import { BuscadorProducto } from './codigos.tsx'
import { formatearNombre } from './catalogo.tsx'

const PIEZAS_POR_ETIQUETA = 3

interface Renglon {
  codigo: string
  producto: string
  productoId: number | null
  precio: string
  piezas: number
  /** Ya estaba registrado (si no, se registra al imprimir). */
  registrado: boolean
}

/** El borrador: sobrevive a cerrar la pantalla mientras la caja siga abierta (como la v2). */
let borrador: Renglon[] = []

/** Si la pantalla está abierta, los escaneos van a su campo de código (no al carrito). */
export const destinoEscaneo: { actual: ((codigo: string) => void) | null } = { actual: null }

const plural = (n: number, uno: string, varios: string) => `${n} ${n === 1 ? uno : varios}`

export function PanelImprimirCodigos(props: { cerrar: () => void; listo: (texto: string) => void }) {
  const [renglones, setRenglones] = useState<Renglon[]>(borrador)
  const [codigo, setCodigo] = useState('')
  // El código buscado: registrado (con su producto y precio) o nuevo.
  const [buscado, setBuscado] = useState<{ codigo: string; producto: string; precio: number } | { codigo: string; nuevo: true } | null>(null)
  const [producto, setProducto] = useState<{ nombre: string; id: number | null }>({ nombre: '', id: null })
  const [precio, setPrecio] = useState('')
  const [piezas, setPiezas] = useState('3')
  const [error, setError] = useState<string | null>(null)
  const [imprimiendo, setImprimiendo] = useState(false)
  const [estado, setEstado] = useState<{ real: boolean; conectada: boolean } | null>(null)
  const refCodigo = useRef<HTMLInputElement>(null)
  const refPiezas = useRef<HTMLInputElement>(null)
  const refPrecio = useRef<HTMLInputElement>(null)

  useEffect(() => {
    borrador = renglones
  }, [renglones])
  useEffect(() => {
    const leer = () => invoke<{ real: boolean; conectada: boolean }>('estado_etiquetadora').then(setEstado, () => {})
    leer()
    const id = setInterval(leer, 2000)
    return () => clearInterval(id)
  }, [])

  const buscar = async (texto: string) => {
    const c = texto.trim()
    setError(null)
    if (!c) return
    const r = await invoke<{ producto: string; precio: number } | null>('buscar_codigo', { codigo: c }).catch(() => null)
    if (r) {
      setBuscado({ codigo: c, producto: r.producto, precio: r.precio })
      requestAnimationFrame(() => refPiezas.current?.select())
    } else {
      setBuscado({ codigo: c, nuevo: true })
      setProducto({ nombre: '', id: null })
      setPrecio('')
    }
  }
  // El escáner, con la pantalla abierta, escribe aquí.
  useEffect(() => {
    destinoEscaneo.actual = (c) => {
      setCodigo(c)
      void buscar(c)
    }
    requestAnimationFrame(() => refCodigo.current?.focus())
    return () => {
      destinoEscaneo.actual = null
    }
  }, [])

  const agregar = () => {
    if (!buscado) return setError('Escribe o escanea el código y pulsa Intro.')
    const n = Number.parseInt(piezas, 10)
    if (!(n >= 1 && n <= 99)) return setError('Las piezas deben ser un número entero entre 1 y 99.')
    let nuevo: Renglon
    if ('nuevo' in buscado) {
      if (!producto.nombre.trim()) return setError('Elige o escribe el producto del código nuevo.')
      if (!precio.trim()) return setError('Escribe el precio de venta del código nuevo.')
      nuevo = { codigo: buscado.codigo, producto: producto.nombre, productoId: producto.id, precio, piezas: n, registrado: false }
    } else {
      nuevo = { codigo: buscado.codigo, producto: buscado.producto, productoId: null, precio: String(buscado.precio), piezas: n, registrado: true }
    }
    // Un código que ya está en la lista no se repite: se le suman las piezas (sin distinguir mayúsculas).
    setRenglones((rs) =>
      rs.some((r) => r.codigo.toLowerCase() === nuevo.codigo.toLowerCase())
        ? rs.map((r) => (r.codigo.toLowerCase() === nuevo.codigo.toLowerCase() ? { ...r, piezas: r.piezas + n } : r))
        : [...rs, nuevo],
    )
    setCodigo('')
    setBuscado(null)
    setPiezas('3')
    setError(null)
    requestAnimationFrame(() => refCodigo.current?.focus())
  }

  const imprimir = async () => {
    if (!renglones.length) return setError('La lista está vacía.')
    setImprimiendo(true)
    setError(null)
    try {
      const r = await invoke<{ etiquetas: number; piezas: number; nuevos: number; simulada: boolean }>('imprimir_codigos', {
        renglones: renglones.map((x) => ({ codigo: x.codigo, productoId: x.productoId, producto: x.producto, precio: x.precio, piezas: x.piezas })),
      })
      setRenglones([])
      props.listo(
        `${plural(r.etiquetas, 'etiqueta', 'etiquetas')} con ${plural(r.piezas, 'pieza', 'piezas')}${r.simulada ? ' (simulada)' : ''}` +
          (r.nuevos ? `; ${plural(r.nuevos, 'código nuevo registrado', 'códigos nuevos registrados')}.` : '.'),
      )
    } catch (e) {
      setError(String(e))
    } finally {
      setImprimiendo(false)
    }
  }

  const total = renglones.reduce((s, r) => s + r.piezas, 0)
  const etiquetas = Math.ceil(total / PIEZAS_POR_ETIQUETA)
  const faltan = (PIEZAS_POR_ETIQUETA - (total % PIEZAS_POR_ETIQUETA)) % PIEZAS_POR_ETIQUETA
  const intro = (f: () => void) => (e: React.KeyboardEvent) => {
    if (e.key === 'Enter') {
      e.preventDefault()
      f()
    }
  }

  return (
    <div className="caja__cobro">
      <div className="caja__catalogo-cabecera">
        <p className="caja__cobro-total">Imprimir códigos</p>
        <span className="caja__nota">
          Etiquetadora:{' '}
          {estado === null ? '…' : !estado.real ? 'simulada' : estado.conectada ? 'conectada' : <strong>apagada o desconectada</strong>}
        </span>
      </div>
      <div className="caja__imprimir-entrada">
        <NexInput
          ref={refCodigo}
          label="Código"
          description="Escríbelo o escanéalo · Intro"
          autoComplete="off"
          value={codigo}
          onChange={(e) => {
            setCodigo(e.target.value)
            setBuscado(null)
          }}
          onKeyDown={intro(() => void buscar(codigo))}
        />
        <NexInput ref={refPiezas} label="Piezas" inputMode="numeric" autoComplete="off" value={piezas} onChange={(e) => setPiezas(e.target.value)} onKeyDown={intro(agregar)} />
      </div>
      {buscado && !('nuevo' in buscado) && (
        <p className="caja__nota">
          {formatearNombre(buscado.producto)} · {dinero(buscado.precio)} · Intro en Piezas lo agrega
        </p>
      )}
      {buscado && 'nuevo' in buscado && (
        <div className="caja__imprimir-nuevo">
          <p className="caja__nota">
            <strong>{buscado.codigo}</strong> no está registrado: se registra al imprimir con este producto y precio.
          </p>
          <BuscadorProducto
            nombre={producto.nombre}
            autoFocus
            cambiar={(nombre, id) => setProducto({ nombre, id })}
            alElegir={() => requestAnimationFrame(() => refPrecio.current?.focus())}
          />
          <NexInput ref={refPrecio} label="Precio de venta" inputMode="decimal" leading="$" autoComplete="off" value={precio} onChange={(e) => setPrecio(e.target.value)} onKeyDown={intro(() => refPiezas.current?.select())} />
        </div>
      )}
      <div className="caja__cobro-acciones">
        <NexButton appearance="outlined" density="compact" onClick={agregar}>
          Agregar a la lista
        </NexButton>
      </div>
      <ul className="caja__catalogo-lista">
        {renglones.map((r, i) => (
          <li key={r.codigo} className="caja__catalogo-item">
            <span>
              <span className="caja__mono">{r.codigo}</span> · {formatearNombre(r.producto)} · {dinero(Number(r.precio))} · {plural(r.piezas, 'pieza', 'piezas')}
              {!r.registrado && <strong> (nuevo)</strong>}
            </span>
            <NexButton appearance="ghost" tone="danger" density="compact" onClick={() => setRenglones((rs) => rs.filter((_, j) => j !== i))}>
              Quitar
            </NexButton>
          </li>
        ))}
        {renglones.length === 0 && <li className="caja__nota">La lista está vacía.</li>}
      </ul>
      {renglones.length > 0 && (
        <p className="caja__nota">
          Total: {plural(total, 'pieza', 'piezas')} en {plural(etiquetas, 'etiqueta', 'etiquetas')}.
          {faltan > 0 && ` ${faltan === 1 ? 'Falta 1 pieza' : `Faltan ${faltan} piezas`} para llenar la última etiqueta.`}
        </p>
      )}
      {error && (
        <p className="caja__aviso caja__aviso--danger" role="alert">
          {error}
        </p>
      )}
      <div className="caja__cobro-acciones">
        <NexButton appearance="filled" disabled={imprimiendo || !renglones.length} onClick={() => void imprimir()}>
          {imprimiendo ? 'Imprimiendo…' : 'Imprimir'}
        </NexButton>
        <NexButton appearance="ghost" onClick={props.cerrar}>
          Cerrar (la lista se conserva)
        </NexButton>
      </div>
    </div>
  )
}
