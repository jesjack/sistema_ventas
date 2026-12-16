# Hallazgo: la lista de NexMenu se estira hasta el borde de la ventana en WebKitGTK

Borrador para `docs/HALLAZGOS-CAJA-V3.md` de NexFluid (rama `jesjack/feat/sugerencias-caja-v3`),
como continuación del hallazgo **#7** (el mismo fallo en NexSelect). Todavía **no** se ha pasado
al reporte ni corregido en NexFluid.

- **Fecha:** 2026-12-16
- **Motor:** WebKitGTK **2.50.4** (`libwebkit2gtk-4.1-0 2.50.4-0ubuntu0.22.04.1`, el de Tauri en
  Linux). User agent: `AppleWebKit/605.1.15 … Version/60.5 Safari/605.1.15`.
- **NexFluid:** `0.11.1-caja.29` (rama `jesjack/feat/caja-v3`, `19fefba`). El CSS de NexMenu es
  el mismo que en `main`.
- **Comparado con Chromium:** Brave (HeadlessChrome 157) y Microsoft Edge 158 (flatpak), en modo
  sin ventana, con las mismas páginas. **Solo falla WebKit.** Firefox no se probó (no está
  instalado).

## Qué pasa

Al abrir un `NexMenu` en WebKitGTK, la lista tiene sus opciones arriba y un hueco vacío hasta el
borde inferior de la ventana (3 opciones, la lista mide 502 px en vez de 120).

| WebKitGTK 2.50.4 | Brave (Chromium 157) |
|---|---|
| ![NexMenu en WebKit](evidencia/nexmenu_webkit/nexmenu_webkit.png) | ![NexMenu en Brave](evidencia/nexmenu_webkit/nexmenu_brave.png) |
| 502 px | 120 px (Edge 158: 120 px) |

**Cómo reproducirlo:** una página con solo `<NexProvider><NexMenu label="Acciones" items={…3
opciones…}>Acciones</NexMenu></NexProvider>`, abrir el menú en WebKitGTK.

## Causa (aislada con una propiedad a la vez)

1. La hoja de estilos del navegador da `height: fit-content` a todo `[popover]` (spec de HTML).
   `useAnchoredLayer` sube la lista a la capa superior (`popover="manual"`, `data-layer="top"`), y
   `.nx-menu__popup` es `display: grid`.
2. **WebKit calcula `height: fit-content` de un contenedor grid posicionado (fixed o absolute) como
   todo el alto disponible**, no como el de su contenido. No hace falta el popover: un `<div>` fijo
   con `display: grid; height: fit-content` mide 600 px en una ventana de 600 (caso 1 abajo).
3. Además `useAnchoredLayer` quita el `max-height`, mide el alto "natural" (ya estirado), concluye
   que no cabe y pone `max-height` = el espacio que queda hasta el borde: por eso llega justo al
   borde menos el margen.

Reproducción sin NexFluid (`evidencia/nexmenu_webkit/reproduccion_css.html`), contenido de 114 px,
ventana de 600:

| Caso | WebKitGTK 2.50.4 | Brave 157 | Edge 158 |
|---|---|---|---|
| 1. grid, `position: fixed`, `height: fit-content`, sin popover | **600** | 114 | 114 |
| 2. grid, popover abierto (el `fit-content` del navegador) | **600** | 114 | 114 |
| 3. grid, popover abierto, `height: auto` | 114 | 114 | 114 |
| 4. flex en columna, `position: fixed`, `height: fit-content` | 114 | 114 | 114 |
| 5. grid, `position: absolute`, `height: fit-content` | **600** | 114 | 114 |

| WebKitGTK 2.50.4 | Brave (Chromium 157) |
|---|---|
| ![CSS puro en WebKit](evidencia/nexmenu_webkit/css_puro_webkit.png) | ![CSS puro en Brave](evidencia/nexmenu_webkit/css_puro_brave.png) |

Mediciones: en WebKitGTK con `WebKit2.WebView` sin ventana (Python `gi`, Xvfb); en Brave y Edge con
`--headless=new --dump-dom` (la página escribe sus medidas en el DOM). Capturas de 900 × 600.

Sobre NexMenu, en la capa superior (alto con 3 opciones; contenido 108 + 12 de relleno):

| Cambio sobre `.nx-menu__popup` | Alto |
|---|---|
| ninguno (`display: grid`) | 502 |
| `height: auto` (sigue siendo grid) | 120 |
| `display: block` | 120 |
| `display: flex; flex-direction: column` | 120 |
| `align-content: start` (sigue siendo grid) | 120 |

En Brave y Edge, NexMenu mide 120 px sin ningún cambio, y 120 px con `height: auto`: la corrección
no altera nada donde no hay error.

`align-content: start` también lo "arregla" porque deja de repartir el alto sobrante entre las
filas, pero el contenedor sigue estirado (la sombra y el fondo llegarían igual al borde en otro
contenido): no es la corrección.

## Errores de WebKit que coinciden

- [WebKit 260461](https://bugs.webkit.org/show_bug.cgi?id=260461): elemento fuera de flujo con
  `display: grid` y `height: fit-content` que ocupa toda la ventana.
- [WebKit 270334](https://bugs.webkit.org/show_bug.cgi?id=270334): popover con `display: grid` cuyo
  alto llena la ventana en Safari; la solución que dan es `height: auto`.

No se revisó si ya están corregidos en una versión más nueva de WebKit; la caja usa la 2.50.4 de
Ubuntu 22.04 / Zorin 17 y no la va a cambiar.

## Corrección propuesta (para la rama de errores)

```css
.nx-menu__popup[data-layer='top'] { position: fixed; inset: auto; margin: 0; border: 0; height: auto; }
```

Una línea, conserva el `grid` de Chris (no cambia el diseño). Medido: 120 px. Solo toca la capa
superior (`data-layer='top'`), que es donde el navegador pone el `fit-content`.

**Hallazgo #7 (NexSelect), precisión:** el reporte dice que "WebKit estira un contenedor
`display: grid`"; la causa exacta es la combinación grid + `height: fit-content` del popover. Su
corrección (pasar a flex) sigue siendo válida; `height: auto` también la habría resuelto.

## Las demás capas de NexFluid (revisado)

Las que suben a la capa superior con `useAnchoredLayer`: NexSelect, NexCombobox y NexDatePicker
usan `.nx-select__popup` (flex, corregido en #7); NexTooltip y NexAnchoredLayer son `block`.
**NexMenu es la única que queda con `display: grid`**, y NexCommandMenu usa la misma clase
(`.nx-menu__popup`), así que la corrección la cubre también (NexCommandMenu no se midió).

## En la caja

El menú del carrito usa NexMenu; mientras tanto `caja.css` pone `height: auto` a
`.caja__menu-carrito .nx-menu__popup`.
