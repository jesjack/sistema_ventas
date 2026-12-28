// Cambio de prenda: se escanea el código del ticket (o se busca por su fecha y hora, en los tickets
// anteriores al código), se elige qué regresa y entra restando al carrito. Las reglas las exige Rust
// (`nucleo::cambios`); aquí solo se muestran.
import { useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { NexButton, NexCheckbox, NexDatePicker, toIsoDate } from '@nexfluid/react'
import { Campo } from './campos.tsx'
import { codigoDelCarrito, dinero, leerCantidad, type FilaCarrito } from './carrito.ts'

/** `nucleo::cambios::PrendaDeTicket` y `TicketVenta`. */
interface Prenda {
  item_id: number
  producto: string
  precio: number
  cantidad: number
  disponible: number
  mezclilla: boolean
}
export interface TicketVenta {
  venta_id: number
  fecha: string
  hora: string
  sin_ticket: boolean
  prendas: Prenda[]
}

/** El código de barras de un ticket (`PREFIJO_TICKET` en Rust). */
export const esCodigoDeTicket = (codigo: string) => /^TK\d{8}$/i.test(codigo.trim())

export function PanelCambio(props: {
  /** Los tickets encontrados; `null`: hay que buscarlo. */
  tickets: TicketVenta[] | null
  carrito: readonly FilaCarrito[]
  /** Tiene "abrir caja sin límite": cambia cualquier prenda sin código. */
  sinLimite: boolean
  encontrados: (tickets: TicketVenta[]) => void
  agregar: (fila: FilaCarrito) => void
  cancelar: () => void
}) {
  return props.tickets ? <ElegirPrenda {...props} tickets={props.tickets} /> : <BuscarTicket {...props} />
}

function BuscarTicket({ sinLimite, encontrados, cancelar }: Parameters<typeof PanelCambio>[0]) {
  const hoy = toIsoDate(new Date())
  const [codigo, setCodigo] = useState('')
  const [fecha, setFecha] = useState<string | null>(hoy)
  const [hora, setHora] = useState('')
  const [error, setError] = useState<{ campo: 'codigo' | 'hora'; texto: string } | null>(null)
  const buscar = async () => {
    const campo = codigo.trim() ? 'codigo' : 'hora'
    try {
      const lista = await invoke<TicketVenta[]>('buscar_ticket', campo === 'codigo' ? { codigo } : { fecha, hora })
      if (lista.length) encontrados(lista)
      else
        setError({
          campo,
          texto:
            campo === 'codigo'
              ? 'No hay ningún ticket con ese código.'
              : sinLimite
                ? 'No hay ninguna venta a esa hora.'
                : 'No hay ningún ticket a esa hora. Si el ticket trae código de barras, escanéalo o escríbelo arriba.',
        })
    } catch (e) {
      setError({ campo, texto: String(e) })
    }
  }
  return (
    <div
      className="caja__cobro"
      onKeyDown={(e) => {
        if (e.key !== 'Enter' || !(e.target instanceof HTMLInputElement)) return
        e.preventDefault()
        void buscar()
      }}
    >
      <p className="caja__cobro-total">Cambio de prenda</p>
      <p className="caja__nota">Escanea el código de barras del ticket, o escríbelo.</p>
      <Campo
        label="Código del ticket"
        autoFocus
        value={codigo}
        error={error?.campo === 'codigo' ? error.texto : undefined}
        onChange={(e) => (setCodigo(e.target.value), setError(null))}
      />
      <p className="caja__nota">Si el ticket es de los anteriores y no trae código, busca la compra con su fecha y hora:</p>
      <NexDatePicker label="Fecha del ticket" locale="es-MX" value={fecha} onValueChange={(f) => (setFecha(f), setError(null))} max={hoy} />
      <Campo
        label="Hora del ticket"
        description={sinLimite ? 'Como en el ticket (17:44:03) o solo hora y minuto (17:44)' : 'Con segundos, como en el ticket: 17:44:03'}
        value={hora}
        error={error?.campo === 'hora' ? error.texto : undefined}
        onChange={(e) => (setHora(e.target.value), setError(null))}
      />
      <div className="caja__cobro-acciones">
        <NexButton appearance="filled" onClick={() => void buscar()}>
          Buscar (Intro)
        </NexButton>
        <NexButton appearance="ghost" onClick={cancelar}>
          Cancelar
        </NexButton>
      </div>
    </div>
  )
}

function ElegirPrenda({ tickets, carrito, sinLimite, agregar, cancelar }: Parameters<typeof PanelCambio>[0] & { tickets: TicketVenta[] }) {
  /** Las piezas que quedan, sin contar las que ya están en el carrito. */
  const quedan = (p: Prenda) => p.disponible + carrito.reduce((n, f) => (f.regresa?.itemId === p.item_id ? n + f.cantidad : n), 0)
  const todas = tickets.flatMap((t) => t.prendas)
  const libres = todas.filter((p) => quedan(p) > 0)
  const [elegida, setElegida] = useState<number | null>(libres.length === 1 ? libres[0]!.item_id : null)
  const [cantidad, setCantidad] = useState('1')
  const [revisada, setRevisada] = useState(false)
  const [codigo, setCodigo] = useState('')
  const [error, setError] = useState<{ campo: 'prenda' | 'cantidad' | 'revisada' | 'codigo'; texto: string } | null>(null)
  const prenda = todas.find((p) => p.item_id === elegida)
  // Un código de caja vale para todo el cambio: si otra prenda del carrito ya lo trae, no se pide otra vez.
  const codigoPrevio = codigoDelCarrito(carrito)
  const pideCodigo = prenda !== undefined && !sinLimite && !prenda.mezclilla && !codigoPrevio

  const aceptar = async () => {
    if (!prenda) return setError({ campo: 'prenda', texto: 'Elige la prenda que regresa.' })
    const n = leerCantidad(cantidad)
    if (!(n >= 1 && n <= quedan(prenda))) return setError({ campo: 'cantidad', texto: `Escribe un número entero, de 1 a ${quedan(prenda)}.` })
    if (!revisada) return setError({ campo: 'revisada', texto: 'Revisa la prenda y marca la casilla.' })
    if (pideCodigo) {
      if (!codigo.trim()) return setError({ campo: 'codigo', texto: 'Falta el código de caja.' })
      try {
        await invoke('comprobar_codigo_caja', { codigo })
      } catch (e) {
        return setError({ campo: 'codigo', texto: String(e) })
      }
    }
    agregar({
      producto: `Regresa: ${prenda.producto}`,
      precio: prenda.precio,
      cantidad: -n,
      subtotal: -prenda.precio * n,
      regresa: { itemId: prenda.item_id },
      ...(pideCodigo ? { codigoCaja: codigo.trim() } : !sinLimite && !prenda.mezclilla && codigoPrevio ? { codigoCaja: codigoPrevio } : {}),
    })
  }

  return (
    <div
      className="caja__cobro"
      onKeyDown={(e) => {
        // Intro en un botón lo activa a él; en lo demás, acepta el cambio.
        if (e.key !== 'Enter' || (e.target instanceof HTMLElement && e.target.closest('button'))) return
        e.preventDefault()
        void aceptar()
      }}
    >
      <p className="caja__cobro-total">¿Qué prenda regresa?</p>
      {tickets.map((t) => (
        <fieldset key={t.venta_id} className="caja__cambio-ticket">
          <legend className="caja__nota">
            Compra del {new Date(`${t.fecha}T12:00:00`).toLocaleDateString('es-MX', { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' })} a
            las {t.hora.slice(0, 5)}
            {t.sin_ticket ? ' · se cobró sin ticket' : ''}
          </legend>
          {t.prendas.map((p) => (
            <label key={p.item_id} className="caja__cambio-prenda" data-agotada={quedan(p) > 0 ? undefined : ''}>
              <input
                type="radio"
                name="prenda-que-regresa"
                checked={elegida === p.item_id}
                disabled={quedan(p) <= 0}
                onChange={() => (setElegida(p.item_id), setCantidad('1'), setError(null))}
              />
              <span>
                {p.cantidad > 1 ? `${p.cantidad} × ` : ''}
                {p.producto}
              </span>
              <span className="caja__nota">{quedan(p) <= 0 ? 'ya se cambió' : quedan(p) < p.cantidad ? `quedan ${quedan(p)}` : ''}</span>
              <strong>{dinero(p.precio)}</strong>
            </label>
          ))}
          {t.prendas.length === 0 && <p className="caja__nota">En esa venta no hay prendas que cambiar.</p>}
        </fieldset>
      ))}
      {error?.campo === 'prenda' && (
        <p className="caja__aviso caja__aviso--danger" role="alert">
          {error.texto}
        </p>
      )}
      {prenda && (
        <>
          {quedan(prenda) > 1 && (
            <Campo
              label="¿Cuántas piezas regresan?"
              inputMode="numeric"
              value={cantidad}
              error={error?.campo === 'cantidad' ? error.texto : undefined}
              onChange={(e) => (setCantidad(e.target.value), setError(null))}
            />
          )}
          {!prenda.mezclilla && (
            <p className="caja__aviso caja__aviso--warning">
              La venta no dice «pantalón de mezclilla», que es lo que normalmente se cambia.
              {pideCodigo ? ' Hace falta un código de caja: pídelo a quien puede abrir la caja sin límite.' : ''}
            </p>
          )}
          <NexCheckbox
            label="Trae su ticket y todas sus etiquetas, y está en perfectas condiciones"
            checked={revisada}
            onChange={(e) => (setRevisada(e.currentTarget.checked), setError(null))}
          />
          {error?.campo === 'revisada' && (
            <p className="caja__aviso caja__aviso--danger" role="alert">
              {error.texto}
            </p>
          )}
          {pideCodigo && (
            <Campo
              label="Código de caja"
              description="Sirve una sola vez; se gasta al cobrar el cambio"
              type="password"
              value={codigo}
              error={error?.campo === 'codigo' ? error.texto : undefined}
              onChange={(e) => (setCodigo(e.target.value), setError(null))}
            />
          )}
        </>
      )}
      <p className="caja__nota">No se regresa dinero: lo que se lleve debe costar lo mismo o más.</p>
      <div className="caja__cobro-acciones">
        <NexButton appearance="filled" disabled={libres.length === 0} onClick={() => void aceptar()}>
          Aceptar el cambio (Intro)
        </NexButton>
        <NexButton appearance="ghost" onClick={cancelar}>
          Cancelar
        </NexButton>
      </div>
    </div>
  )
}
