// IMPRIMIR CÓDIGOS: varias piezas en las mismas etiquetas (4 por etiqueta) en la NIIMBOT, y los
// códigos nuevos se registran en el mismo paso con su producto y precio (como imprimir_varios_codigos
// de la v2). Las reglas, el registro y la impresión están en Rust (`imprimir_codigos`).

import { useEffect, useMemo, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { NexButton, NexCombobox, NexIcon, NexIconButton, NexInput, NEX_CURSORS } from '@nexfluid/react'
import { dinero } from './carrito.ts'
import { BuscadorProducto } from './codigos.tsx'
import { formatearNombre } from './catalogo.tsx'
import { NexSheets, cellKey, createSheet, createWorkbook, selectionRange, useNexSheets, useSheetsInteraction, type NexSheetsController, type Selection, type Sheet, type Workbook } from '@nexfluid/react/sheets'
import { ALTO_FILA_HOJA, FORMATO_MONEDA, IDIOMA_HOJAS, anchosAjustados, medidorDeTexto } from './hojas.ts'
import { useMarcoHoja } from './marcoHoja.ts'

const ENCABEZADOS = ['Código', 'Producto', 'Precio', 'Piezas', 'Nuevo']
const moneda = new Intl.NumberFormat(IDIOMA_HOJAS, FORMATO_MONEDA)

// Igual que en nucleo/src/etiqueta.rs.
const PIEZAS_POR_ETIQUETA = 4

interface Renglon {
  codigo: string
  producto: string
  productoId: number | null
  precio: string
  piezas: number
  /** Ya estaba registrado (si no, se registra al imprimir). */
  registrado: boolean
}

const sinAcentos = (t: string) => t.normalize('NFD').replace(/\p{Diacritic}/gu, '').toLowerCase()

/** Una opción de la lista completa (la lupa): lo que se elige y lo que se muestra. */
interface Opcion {
  valor: string
  id?: number
  texto: string
  detalle?: string
}

/** La lista completa para elegir sin teclear (las lupas de Código y Producto, como "Elegir…" de la
    v2): un filtro opcional, clic elige, Intro elige el primero, Escape cierra. */
function ListaParaElegir(props: { titulo: string; opciones: Opcion[]; elegir: (o: Opcion) => void; cerrar: () => void }) {
  const [filtro, setFiltro] = useState('')
  const f = sinAcentos(filtro.trim())
  const visibles = f ? props.opciones.filter((o) => sinAcentos(`${o.texto} ${o.detalle ?? ''}`).includes(f)) : props.opciones
  return (
    <div className="caja__elegir">
      <div className="caja__imprimir-estado">
        <strong>{props.titulo}</strong>
        <NexButton appearance="ghost" density="compact" onClick={props.cerrar}>
          Cerrar lista
        </NexButton>
      </div>
      <NexInput
        label="Filtrar"
        hideLabel
        placeholder="Filtrar (opcional)"
        density="compact"
        autoFocus
        autoComplete="off"
        value={filtro}
        onChange={(e) => setFiltro(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter' && visibles[0]) {
            e.preventDefault()
            props.elegir(visibles[0])
          } else if (e.key === 'Escape') {
            e.preventDefault()
            e.stopPropagation()
            props.cerrar()
          }
        }}
      />
      <ul className="caja__catalogo-lista">
        {visibles.map((o) => (
          <li key={o.valor + (o.id ?? '')} role="option" aria-selected={false} className="caja__catalogo-item" onClick={() => props.elegir(o)}>
            <span>{o.texto}</span>
            {o.detalle && <span className="caja__nota">{o.detalle}</span>}
          </li>
        ))}
        {visibles.length === 0 && <li className="caja__nota">Nada coincide.</li>}
      </ul>
    </div>
  )
}

interface LoteImpreso {
  fecha: string
  hora: string
  codigos: { codigo: string; piezas: number; producto: string | null; precio: number | null }[]
}

/** Dentro de la hoja: deja a la mano su controlador (para seleccionar desde un botón) y avisa
    cuando cambia la selección. */
function PuenteHoja(props: { api: { current: NexSheetsController | null }; alCambiarSeleccion: (s: Selection) => void }) {
  const c = useNexSheets()
  props.api.current = c
  // La guardada en el estado (la misma referencia mientras no cambie; `selection()` arma una nueva
  // cuando aún no hay ninguna, y eso hacía que React volviera a pintar sin fin).
  const seleccion = useSheetsInteraction(useCallbackEstable((st, ctl: NexSheetsController) => st.selections[ctl.sheet.id]))
  const avisar = useRef(props.alCambiarSeleccion)
  avisar.current = props.alCambiarSeleccion
  useEffect(() => {
    if (seleccion) avisar.current(seleccion)
  }, [seleccion])
  return null
}

/** Una función que no cambia entre renders (useSheetsInteraction se vuelve a suscribir si cambia). */
function useCallbackEstable<A extends unknown[], R>(f: (...a: A) => R): (...a: A) => R {
  const ref = useRef(f)
  ref.current = f
  return useMemo(() => (...a: A) => ref.current(...a), [])
}

/** El borrador: sobrevive a cerrar la pantalla mientras la caja siga abierta (como la v2). */
let borrador: Renglon[] = []

/** Si la pantalla está abierta, los escaneos van a su campo de código (no al carrito). */
export const destinoEscaneo: { actual: ((codigo: string) => void) | null } = { actual: null }

const plural = (n: number, uno: string, varios: string) => `${n} ${n === 1 ? uno : varios}`

export function PanelImprimirCodigos(props: { cerrar: () => void; listo: (texto: string) => void }) {
  const [renglones, setRenglones] = useState<Renglon[]>(borrador)
  const refRenglones = useRef(renglones)
  refRenglones.current = renglones
  const [codigo, setCodigo] = useState('')
  // El código buscado: registrado (con su producto y precio) o nuevo.
  const [buscado, setBuscado] = useState<{ codigo: string; producto: string; precio: number } | { codigo: string; nuevo: true } | null>(null)
  const [producto, setProducto] = useState<{ nombre: string; id: number | null }>({ nombre: '', id: null })
  const [precio, setPrecio] = useState('')
  const [piezas, setPiezas] = useState('1')
  // "Elegir…" del código: los registrados que coinciden con lo escrito (por código o producto).
  const [sugeridos, setSugeridos] = useState<{ codigo: string; producto: string; precio: number }[]>([])
  useEffect(() => {
    const texto = codigo.trim()
    if (!texto || buscado) {
      setSugeridos([])
      return
    }
    let vigente = true
    // Primero los que coinciden por el código (los que empiezan así antes), después por el producto.
    const t = sinAcentos(texto)
    const rango = (c: { codigo: string }) => {
      const k = sinAcentos(c.codigo)
      return k === t ? 0 : k.startsWith(t) ? 1 : k.includes(t) ? 2 : 3
    }
    invoke<{ codigos: { codigo: string; producto: string; precio: number }[] }>('codigos_barras', { filtro: texto }).then(
      (r) => vigente && setSugeridos(r.codigos.map((c, i) => ({ c, i })).sort((a, b) => rango(a.c) - rango(b.c) || a.i - b.i).slice(0, 8).map((x) => x.c)),
      () => {},
    )
    return () => {
      vigente = false
    }
  }, [codigo, buscado])
  // Con un producto escrito (y el código vacío o nuevo): los códigos que YA tiene ese producto, para
  // usar uno de ellos en lugar de registrar otro (los del mismo precio primero).
  const [existentes, setExistentes] = useState<{ codigo: string; producto: string; precio: number }[]>([])
  const sinCodigoRegistrado = buscado === null || 'nuevo' in buscado
  useEffect(() => {
    const nombre = producto.nombre.trim()
    if (!sinCodigoRegistrado || !nombre) {
      setExistentes([])
      return
    }
    let vigente = true
    const p = Number(precio.replace(',', '.'))
    invoke<{ codigos: { codigo: string; producto: string; precio: number }[] }>('codigos_barras', { filtro: nombre }).then(
      (r) => {
        if (!vigente) return
        const mismos = r.codigos.filter((c) => sinAcentos(c.producto) === sinAcentos(nombre))
        const igualPrecio = (c: { precio: number }) => (precio.trim() && c.precio === p ? 0 : 1)
        setExistentes(mismos.sort((a, b) => igualPrecio(a) - igualPrecio(b)).slice(0, 6))
      },
      () => {},
    )
    return () => {
      vigente = false
    }
  }, [sinCodigoRegistrado, producto.nombre, precio])
  // CÓDIGO SUGERIDO: con producto y precio, y el código vacío, se deja escrito uno nuevo. Solo se
  // cambia solo mientras siga siendo el sugerido: lo que escriba la persona no se toca (y si lo
  // borra, no reaparece hasta que cambie el producto o el precio).
  const sugerido = useRef<string | null>(null)
  const refEscrito = useRef(codigo)
  refEscrito.current = codigo
  useEffect(() => {
    const libre = () => !refEscrito.current.trim() || refEscrito.current === sugerido.current
    if (!libre()) return
    const nombre = producto.nombre.trim()
    if (!nombre || !precio.trim()) {
      if (sugerido.current !== null && refEscrito.current === sugerido.current) {
        setCodigo('')
        setBuscado(null)
      }
      sugerido.current = null
      return
    }
    let vigente = true
    invoke<string | null>('sugerir_codigo', { producto: nombre, ocupados: refRenglones.current.map((r) => r.codigo) }).then(
      (c) => {
        if (!vigente || !c || !libre()) return
        sugerido.current = c
        setCodigo(c)
        setBuscado({ codigo: c, nuevo: true })
      },
      () => {},
    )
    return () => {
      vigente = false
    }
  }, [producto.nombre, precio])
  const [error, setError] = useState<string | null>(null)
  const [imprimiendo, setImprimiendo] = useState(false)
  // HISTORIAL: las impresiones pasadas, para volver a llenar la lista.
  const [historial, setHistorial] = useState<LoteImpreso[] | null>(null)
  const abrirHistorial = () => {
    if (historial) return setHistorial(null)
    invoke<LoteImpreso[]>('historial_impresiones').then(setHistorial, (e) => setError(String(e)))
  }
  const rellenar = (lote: LoteImpreso) => {
    // Se agregan a la lista (si ya había algo, no se pierde): mismo código, se suman las piezas.
    setRenglones((rs) => {
      let lista = [...rs]
      for (const c of lote.codigos) {
        const i = lista.findIndex((r) => r.codigo.toLowerCase() === c.codigo.toLowerCase())
        if (i >= 0) lista = lista.map((r, j) => (j === i ? { ...r, piezas: Math.min(99, r.piezas + c.piezas) } : r))
        else
          lista.push({
            codigo: c.codigo,
            producto: c.producto ?? '',
            productoId: null,
            precio: c.precio !== null ? String(c.precio) : '',
            piezas: Math.min(99, Math.max(1, c.piezas)),
            registrado: c.producto !== null,
          })
      }
      return lista
    })
    setHistorial(null)
    setError(lote.codigos.some((c) => c.producto === null) ? 'Algún código ya no está registrado: escriba su producto y precio en la lista.' : null)
  }
  const [estado, setEstado] = useState<{ real: boolean; conectada: boolean } | null>(null)
  const refCodigo = useRef<HTMLInputElement>(null)
  const refPiezas = useRef<HTMLInputElement>(null)
  const refPrecio = useRef<HTMLInputElement>(null)
  // La lista completa abierta (lupa de Código o de Producto).
  const [eligiendo, setEligiendo] = useState<{ que: 'codigo' | 'producto'; opciones: Opcion[] } | null>(null)
  const abrirLista = async (que: 'codigo' | 'producto') => {
    if (eligiendo?.que === que) return setEligiendo(null)
    try {
      const opciones: Opcion[] =
        que === 'codigo'
          ? (await invoke<{ codigos: { codigo: string; producto: string; precio: number }[] }>('codigos_barras', { filtro: '' })).codigos.map((c) => ({
              valor: c.codigo,
              texto: c.codigo,
              detalle: `${formatearNombre(c.producto)} · ${dinero(c.precio)}`,
            }))
          : (await invoke<{ id: number; nombre: string }[]>('catalogo')).map((p) => ({ valor: p.nombre, id: p.id, texto: formatearNombre(p.nombre) }))
      setEligiendo({ que, opciones })
    } catch (e) {
      setError(String(e))
    }
  }
  const lupa = (que: 'codigo' | 'producto', etiqueta: string) => (
    <NexIconButton label={etiqueta} density="compact" icon={<NexIcon name="search" />} onClick={() => void abrirLista(que)} />
  )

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
      // El producto y el precio ya escritos se quedan (el código puede escribirse al final).
      setBuscado({ codigo: c, nuevo: true })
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

  // Agregar busca el código por su cuenta si hace falta (no exige Intro antes, como la v2).
  const agregar = async () => {
    const c = codigo.trim()
    if (!c) return setError('Escriba o escanee el código.')
    let encontrado = buscado && buscado.codigo === c ? buscado : null
    if (!encontrado) {
      const r = await invoke<{ producto: string; precio: number } | null>('buscar_codigo', { codigo: c }).catch(() => null)
      encontrado = r ? { codigo: c, producto: r.producto, precio: r.precio } : { codigo: c, nuevo: true as const }
      setBuscado(encontrado)
    }
    if ('nuevo' in encontrado && c.length > 6) return setError('El código debe tener como máximo 6 caracteres.')
    const n = Number.parseInt(piezas, 10)
    if (!(n >= 1 && n <= 99)) return setError('Las piezas deben ser un número entero entre 1 y 99.')
    let nuevo: Renglon
    if ('nuevo' in encontrado) {
      if (!producto.nombre.trim()) return setError('Código nuevo: elija o escriba el producto.')
      if (!precio.trim()) return setError('Código nuevo: escriba el precio de venta.')
      nuevo = { codigo: c, producto: producto.nombre, productoId: producto.id, precio, piezas: n, registrado: false }
    } else {
      nuevo = { codigo: c, producto: encontrado.producto, productoId: null, precio: String(encontrado.precio), piezas: n, registrado: true }
    }
    // Un código que ya está en la lista no se repite: se le suman las piezas (sin distinguir mayúsculas).
    setRenglones((rs) =>
      rs.some((r) => r.codigo.toLowerCase() === nuevo.codigo.toLowerCase())
        ? rs.map((r) => (r.codigo.toLowerCase() === nuevo.codigo.toLowerCase() ? { ...r, piezas: r.piezas + n } : r))
        : [...rs, nuevo],
    )
    sugerido.current = null
    setCodigo('')
    setBuscado(null)
    setProducto({ nombre: '', id: null })
    setPrecio('')
    setPiezas('1')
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
      // Lo impreso queda en el historial (la base lo anota): la lista se vacía.
      setRenglones([])
      setHistorial(null)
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

  // ---- La lista como hoja (como el carrito): anchos al contenido, Producto ocupa lo que sobra.
  // Piezas se edita en la hoja; Producto y Precio también, pero solo en los códigos nuevos.
  // "Quitar seleccionado" (o Supr): la primera vez marca en rojo el renglón entero; la segunda (o si
  // ya estaba seleccionado entero, p. ej. desde su encabezado) lo quita.
  const refHoja = useRef<HTMLDivElement>(null)
  const marco = useMarcoHoja(refHoja, [])
  const hoja = useRef<NexSheetsController | null>(null)
  const [porQuitar, setPorQuitar] = useState(false)
  const editable = ({ row, column }: { row: number; column: number }) => {
    const r = refRenglones.current[row]
    if (!r) return false
    return column === 3 || (!r.registrado && (column === 1 || column === 2))
  }
  const alEditar = (wb: Workbook) => {
    const sh = wb.sheets[0]
    if (!sh) return
    const celda = (fila: number, col: number) => (sh.cells[cellKey(fila, col)]?.input ?? '').trim()
    setRenglones((rs) =>
      rs.map((r, i) => {
        const n = Number.parseInt(celda(i, 3), 10)
        const piezas = n >= 1 && n <= 99 && String(n) === celda(i, 3) ? n : r.piezas
        if (r.registrado) return piezas === r.piezas ? r : { ...r, piezas }
        const nombre = celda(i, 1)
        const cambioNombre = nombre && sinAcentos(nombre) !== sinAcentos(formatearNombre(r.producto))
        const precio = celda(i, 2)
        const precioValido = precio !== '' && Number.isFinite(Number(precio.replace(',', '.'))) && Number(precio.replace(',', '.')) >= 0
        return {
          ...r,
          piezas,
          ...(cambioNombre ? { producto: nombre.toLowerCase(), productoId: null } : {}),
          ...(precioValido && Number(precio.replace(',', '.')) !== Number(r.precio) ? { precio: precio.replace(',', '.') } : {}),
        }
      }),
    )
  }
  const libro = useMemo<Workbook>(() => {
    const celdas: Sheet['cells'] = {}
    const valores: string[][] = [[], [], [], [], []]
    renglones.forEach((r, fila) => {
      const fila_ = [r.codigo, formatearNombre(r.producto), String(Number(r.precio)), String(r.piezas), r.registrado ? '' : 'nuevo']
      fila_.forEach((v, c) => {
        if (v !== '') celdas[cellKey(fila, c)] = { input: v }
      })
      ;[r.codigo, formatearNombre(r.producto), moneda.format(Number(r.precio)), String(r.piezas), r.registrado ? '' : 'nuevo'].forEach((v, c) => valores[c]!.push(v))
    })
    const nodo = refHoja.current
    const anchos = nodo && marco.anchoUtil ? anchosAjustados(ENCABEZADOS, valores, 1, marco.anchoUtil, medidorDeTexto(nodo)) : undefined
    const hoja: Sheet = {
      ...createSheet('Códigos', { rows: Math.max(renglones.length, 1), columns: 5, cells: celdas, headers: ENCABEZADOS }, 'imprimir'),
      ...(anchos ? { columnWidths: anchos } : {}),
    }
    return createWorkbook([hoja])
  }, [renglones, marco.anchoUtil, marco.fuentes])
  const filasEnteras = (s: Selection) => {
    const r = selectionRange(s)
    return r.from.column === 0 && r.to.column === ENCABEZADOS.length - 1 ? { desde: r.from.row, hasta: r.to.row } : null
  }
  const quitarSeleccionado = () => {
    const api = hoja.current
    if (!api || !renglones.length) return
    const s = api.selection()
    const enteras = filasEnteras(s)
    if (enteras) {
      setRenglones((rs) => rs.filter((_, j) => j < enteras.desde || j > enteras.hasta))
      setPorQuitar(false)
      api.select({ anchor: { row: 0, column: 0 }, extent: { row: 0, column: 0 }, active: { row: 0, column: 0 } })
      return
    }
    const fila = Math.min(s.active.row, renglones.length - 1)
    api.select({ anchor: { row: fila, column: 0 }, extent: { row: fila, column: ENCABEZADOS.length - 1 }, active: { row: fila, column: 0 } })
    setPorQuitar(true)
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

  const nuevo = buscado !== null && 'nuevo' in buscado
  const registrado = buscado !== null && !('nuevo' in buscado) ? buscado : null
  const estadoCodigo = !buscado
    ? 'Escriba o escanee el código y pulse Intro.'
    : nuevo && codigo === sugerido.current
      ? 'Código nuevo sugerido: puede dejarlo o escribir otro; se registrará al imprimir.'
      : nuevo
      ? 'Código nuevo: elija el producto y el precio; se registrará al imprimir.'
      : 'Código registrado: se imprime con su producto y su precio.'

  return (
    <div className="caja__cobro">
      <div className="caja__catalogo-cabecera">
        <p className="caja__cobro-total">Imprimir varios códigos</p>
        <span className="caja__nota">
          Etiquetadora:{' '}
          {estado === null ? '…' : !estado.real ? 'simulada' : estado.conectada ? 'conectada' : <strong>apagada o desconectada</strong>}
        </span>
      </div>
      <p className="caja__nota">
        Agregue cada código con su producto, su precio y cuántas piezas imprimir. Caben {PIEZAS_POR_ETIQUETA} piezas por etiqueta, aunque sean de códigos
        distintos.
      </p>
      <div className="caja__imprimir-campos">
        <NexCombobox
          ref={refCodigo}
          label="Código (máx. 6)"
          value={codigo}
          options={sugeridos.map((c) => ({ value: c.codigo, label: c.codigo, description: `${formatearNombre(c.producto)} · ${dinero(c.precio)}` }))}
          filter={false}
          tabSelects
          onValueChange={(v) => {
            setCodigo(v)
            setBuscado(null)
          }}
          onOptionSelect={(o) => {
            setCodigo(o.label)
            void buscar(o.label)
          }}
          onFocus={(e) => {
            // El sugerido queda seleccionado: escribir encima lo reemplaza.
            if (codigo && codigo === sugerido.current) e.currentTarget.select()
          }}
          onKeyDown={intro(() => void buscar(codigo))}
          trailing={lupa('codigo', 'Elegir de todos los códigos registrados')}
        />
        <NexInput ref={refPiezas} label="Piezas" inputMode="numeric" autoComplete="off" value={piezas} onChange={(e) => setPiezas(e.target.value)} onKeyDown={intro(() => void agregar())} />
        <div>
          {registrado ? (
            <NexInput label="Producto" value={formatearNombre(registrado.producto)} disabled readOnly />
          ) : (
            <BuscadorProducto
              nombre={producto.nombre}
              trailing={lupa('producto', 'Elegir de todo el catálogo')}
              cambiar={(nombre, id) => setProducto({ nombre, id })}
              alElegir={() => requestAnimationFrame(() => refPrecio.current?.focus())}
            />
          )}
        </div>
        <NexInput
          ref={refPrecio}
          label="Precio"
          inputMode="decimal"
          leading="$"
          autoComplete="off"
          value={registrado ? registrado.precio.toFixed(2) : precio}
          disabled={!!registrado}
          onChange={(e) => setPrecio(e.target.value)}
          onKeyDown={intro(() => refPiezas.current?.select())}
        />
      </div>
      {eligiendo && (
        <ListaParaElegir
          titulo={eligiendo.que === 'codigo' ? 'Códigos registrados' : 'Catálogo de productos'}
          opciones={eligiendo.opciones}
          cerrar={() => setEligiendo(null)}
          elegir={(o) => {
            setEligiendo(null)
            if (eligiendo.que === 'codigo') {
              setCodigo(o.valor)
              void buscar(o.valor)
            } else {
              setProducto({ nombre: o.valor, id: o.id ?? null })
              requestAnimationFrame(() => refPrecio.current?.focus())
            }
          }}
        />
      )}
      {existentes.length > 0 && (
        <div className="caja__existentes">
          <span className="caja__nota">Este producto ya tiene {existentes.length === 1 ? 'un código' : 'códigos'}; puede usar uno en lugar de crear otro:</span>
          {existentes.map((c) => (
            <NexButton
              key={c.codigo}
              appearance="outlined"
              density="compact"
              onClick={() => {
                setCodigo(c.codigo)
                void buscar(c.codigo)
              }}
            >
              {c.codigo} · {dinero(c.precio)}
            </NexButton>
          ))}
        </div>
      )}
      <div className="caja__imprimir-estado">
        <span className="caja__nota">{estadoCodigo}</span>
        <span className="caja__botones-lista">
          <NexButton appearance="ghost" density="compact" onClick={abrirHistorial}>
            {historial ? 'Cerrar historial' : 'Historial'}
          </NexButton>
          <NexButton appearance="outlined" density="compact" onClick={() => void agregar()}>
            Agregar a la lista
          </NexButton>
        </span>
      </div>
      {historial && (
        <div className="caja__elegir">
          <strong>Impresiones anteriores</strong>
          <ul className="caja__catalogo-lista">
            {historial.map((l) => (
              <li key={l.fecha + l.hora + l.codigos[0]?.codigo} className="caja__catalogo-item caja__historial-item" onClick={() => rellenar(l)}>
                <span>
                  {l.fecha.split('-').reverse().join('/')} {l.hora.slice(0, 5)} · {plural(l.codigos.reduce((s, c) => s + c.piezas, 0), 'pieza', 'piezas')}
                </span>
                <span className="caja__nota">
                  {l.codigos.map((c) => `${c.codigo}${c.producto ? ` (${formatearNombre(c.producto)})` : ''} ×${c.piezas}`).join(', ')}
                </span>
              </li>
            ))}
            {historial.length === 0 && <li className="caja__nota">Todavía no hay impresiones.</li>}
          </ul>
          <span className="caja__nota">Clic en una para agregarla a la lista y volver a imprimirla.</span>
        </div>
      )}
      <div
        ref={refHoja}
        className={renglones.length ? 'caja__marco-hoja' : 'caja__marco-hoja caja__marco-hoja--vacio'}
        onKeyDownCapture={(e) => {
          // Supr quita renglones (no vacía la celda): se adelanta a la hoja.
          if (e.key === 'Delete' && !(e.target as HTMLElement).closest('input, textarea')) {
            e.preventDefault()
            e.stopPropagation()
            quitarSeleccionado()
          }
        }}
      >
        <NexSheets
          className="caja__hoja"
          headerCursors={NEX_CURSORS.adwaita}
          workbook={libro}
          onChange={alEditar}
          canEdit={editable}
          selectionTone={porQuitar ? 'danger' : 'accent'}
          extent={false}
          height={(Math.max(renglones.length, 1) + 1) * ALTO_FILA_HOJA + marco.extraAlto}
          label="Códigos para imprimir"
          columnLabels="name"
          columnFormats={{ 2: FORMATO_MONEDA }}
          locale={IDIOMA_HOJAS}
          tabs={false}
          statusBar={false}
          toolbar={false}
          formulaBar={false}
        >
          <PuenteHoja
            api={hoja}
            alCambiarSeleccion={(s) => {
              // El rojo dura mientras siga seleccionado el renglón entero que se marcó.
              if (!filasEnteras(s)) setPorQuitar(false)
            }}
          />
        </NexSheets>
        {renglones.length === 0 && (
          <div className="caja__carrito-vacio" style={{ height: ALTO_FILA_HOJA - 1, left: marco.anchoRotulos }}>
            La lista está vacía
          </div>
        )}
      </div>
      <div className="caja__imprimir-estado">
        <span className="caja__nota">
          {renglones.length === 0
            ? 'La lista está vacía.'
            : `Total: ${plural(total, 'pieza', 'piezas')} en ${plural(etiquetas, 'etiqueta', 'etiquetas')}.` +
              (faltan > 0 ? ` ${faltan === 1 ? 'Falta 1 pieza' : `Faltan ${faltan} piezas`} para llenar la última etiqueta.` : '')}
        </span>
        <span className="caja__botones-lista">
          <NexButton appearance="ghost" density="compact" disabled={!renglones.length} onClick={quitarSeleccionado}>
            Quitar seleccionado
          </NexButton>
          <NexButton appearance="ghost" density="compact" disabled={!renglones.length} onClick={() => (setRenglones([]), setPorQuitar(false))}>
            Vaciar lista
          </NexButton>
        </span>
      </div>
      {error && (
        <p className="caja__aviso caja__aviso--danger" role="alert">
          {error}
        </p>
      )}
      <div className="caja__cobro-acciones caja__imprimir-acciones">
        <NexButton appearance="filled" disabled={imprimiendo || !renglones.length} onClick={() => void imprimir()}>
          {imprimiendo ? 'Imprimiendo…' : 'Imprimir'}
        </NexButton>
        <NexButton appearance="ghost" onClick={props.cerrar}>
          Cancelar
        </NexButton>
      </div>
    </div>
  )
}
