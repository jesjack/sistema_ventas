// "Ver ventas" → Aperturas de caja: cada vez que se abrió el cajón ese día, por qué y quién, con un
// acceso directo a las grabaciones de las cámaras un poco antes de ese momento.
import { NexButton } from '@nexfluid/react'
import { dinero } from './carrito.ts'
import { Icono } from './iconos.tsx'

/** Una fila de `aperturas_del_dia` (Rust: `nucleo::caja::AperturaDelDia`). */
export type Apertura = {
  fecha: string
  hora: string
  /** `null`: importada de la v2 (solo dejó el evento; su `detalle` dice cómo fue). */
  causa: 'permiso' | 'ventana_diaria' | 'codigo' | 'venta' | 'corte' | null
  detalle: string | null
  usuario: string | null
  total_venta: number | null
}

/** Las grabaciones empiezan este tiempo antes de la apertura, para ver qué pasó justo antes. */
export const ANTES_DE_LA_APERTURA_MS = 10_000

/** El momento de la apertura en hora local (ms), como lo entiende el reproductor. */
export const momentoDe = (a: Apertura) => {
  const [y, m, d] = a.fecha.split('-').map(Number)
  const [hh, mm, ss] = a.hora.split(':').map(Number)
  return new Date(y!, m! - 1, d!, hh!, mm!, ss ?? 0).getTime()
}

const CAUSAS: Record<NonNullable<Apertura['causa']>, string> = {
  permiso: 'Abrir caja (permiso sin límite)',
  ventana_diaria: 'Contar el cambio (al empezar el día o tras un corte)',
  codigo: 'Abrir caja con código',
  venta: 'Cobro de una venta',
  corte: 'Corte de caja',
}

const causa = (a: Apertura) => {
  if (a.causa === 'venta' && a.total_venta !== null) return `Cobro de una venta de ${dinero(a.total_venta)}`
  if (a.causa) return CAUSAS[a.causa]
  // De la v2: "Se abrió la caja desde el botón de la hoja." y parecidas.
  return a.detalle ? `${a.detalle.replace(/\.$/, '')} (v2)` : 'Sin detalle (v2)'
}

/** `verCamaras`: `null` si el usuario no puede ver grabaciones (la empleada): no sale el botón. */
export function TablaAperturas({ aperturas, verCamaras }: { aperturas: Apertura[]; verCamaras: ((a: Apertura) => void) | null }) {
  if (!aperturas.length) return <p className="caja__nota">No se abrió la caja ese día.</p>
  return (
    <div className="caja__aperturas">
      <table>
        <thead>
          <tr>
            <th scope="col">Hora</th>
            <th scope="col">Causa</th>
            <th scope="col">Quién</th>
            {verCamaras && <th scope="col" aria-label="Cámaras" />}
          </tr>
        </thead>
        <tbody>
          {aperturas.map((a, i) => (
            <tr key={`${a.hora}-${i}`} data-causa={a.causa ?? 'v2'}>
              <td className="caja__aperturas-hora">{a.hora}</td>
              <td>{causa(a)}</td>
              <td>{a.usuario ?? <span className="caja__nota">Sin registro</span>}</td>
              {verCamaras && (
                <td className="caja__aperturas-accion">
                  <NexButton
                    appearance="ghost"
                    density="compact"
                    iconStart={<Icono nombre="ver_camaras" />}
                    title={`Grabaciones desde ${ANTES_DE_LA_APERTURA_MS / 1000} s antes de las ${a.hora}`}
                    onClick={() => verCamaras(a)}
                  >
                    Ver en cámaras
                  </NexButton>
                </td>
              )}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}
