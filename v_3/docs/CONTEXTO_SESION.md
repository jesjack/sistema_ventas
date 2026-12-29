# Contexto para continuar la V3 (Rust + Tauri + NexFluid)

Documento de traspaso entre sesiones de trabajo (con o sin Claude). **Léelo antes de seguir.**
Última actualización: 2026-12-28 (fase 1 completa; **fase 2 casi completa**: falta la prueba en paralelo; ver §9).

## 1. La decisión de fondo

El diseño V3 original (`docs/mapa_v2.md`, `docs/diagrama_*`, decisiones D1–D23) seguía usando
LibreOffice Calc como interfaz, con dos intérpretes (UNO y venv) y un socket. **El 2026-11-23 se
decidió dejar Calc** y rehacer la caja con:

- **Rust + Tauri 2**: la lógica (SQLite, impresoras, cajón, permisos) en Rust; la interfaz en un
  webview (WebKitGTK en Linux, WebView2 en Windows).
- **React 19 + NexFluid** (la librería de interfaz de Chris, `gibran564/nexfluid`, MIT) para la
  interfaz.
- **Las cámaras se integran a la app, en Rust** (decisión del 2026-11-24, P3/P4): un solo programa
  y una sola interfaz. Mientras tanto `camera_viewer` (Python) sigue en la v2. Ver
  `camaras_v3.md`. YOLO no se usa (solo `cameras/test_ia.py`, un experimento).
- **Solo Linux por ahora** (P5) y se quedan las impresoras actuales (ticket ESC/POS, NIIMBOT).

Consecuencia (detalle en `repaso_decisiones_sin_calc.md`): muchas decisiones D1–D23 eran sobre Calc/UNO/Basic y **ya no aplican** (dos
intérpretes, socket, botones en Basic, `consumir_tab`, foco de Calc, hook global de teclado con
root, prehorneado). Las reglas de negocio **sí siguen**: roles y permisos (D21), reglas del cajón
y del código de un solo uso (D21/D23), App de larga vida con camera_viewer como hijo (D22), log
único por día.

La v2 (`~/sistema_ventas`, rama `v2`) **sigue en producción** en la PC de la caja hasta que la v3
haga todo lo que hace la v2.

## 2. Plan por fases

| Fase | Qué | Estado |
|---|---|---|
| 0 | Prototipo: Tauri + NexFluid en la PC de la caja, medir | **Hecha** (2026-11-24, también en release) |
| 1 | Núcleo en Rust: reglas de la v2 probadas contra ella, base propia de la v3 con importación, turno y permisos | **Hecha** (2026-11-24, §8) |
| 2 | Pantalla de venta completa (captura, carrito, cobro, VENTAS REALIZADAS), en paralelo con la v2 sobre una copia | **Bloque 1 hecho** (§9); faltan corte, catálogo, códigos de barras, admin. de botones, prueba en paralelo |
| 3 | Hardware: ticket, cajón (reglas D21/D23), etiquetas | **Hecha** (§10): ticket, cajón y etiquetas probados en el hardware real (2026-11-28) |
| 4 | Administración: usuarios, roles, turnos, botones | **Empezada** (2026-12-02): botones (`adminBotones.tsx`) y permisos por usuario (`adminPermisos.tsx`, revisada por el usuario) |
| 5 | Cámaras en Rust dentro de la app: embudo al DVR, vivo, grabaciones, "VER EN CÁMARAS" (ver `camaras_v3.md`) | Video probado (2026-11-24) |
| 6 | Instaladores de Tauri (.deb) con sus dependencias (`gstreamer1.0-plugins-bad`, VA-API) | `.deb` probado |

## 3. Resultados de la fase 0 (PC de la caja: 4 núcleos, 7.6 GB, Intel HD 630, Zorin OS 17, Wayland)

- Tecla → pantalla: mediana **19 ms**, p95 27 ms (modo desarrollo, sin optimizar).
- Consulta a Rust (autocompletado): mediana **2 ms**.
- Escáner: **16 ms/tecla** contra 80–150 ms de una persona: se distingue sin hook global.
- WebKitGTK 2.50.4 funciona; tuvo varias diferencias con Chromium que se corrigieron en NexFluid.
- **Release** (2026-11-24): compila en 5 min 22 s (2 núcleos, prioridad mínima); `.deb` de
  **3.95 MB**; ejecutable de 13 MB; memoria ~406 MB (app 154 + motor web 205 + red 47) contra
  ~337 MB de la v2 (LibreOffice 290 + Python 45, que además corre con `sudo`). Consulta a Rust 2 ms;
  escáner 16 ms/tecla. La medición "tecla → pantalla" **no es válida**: compara la hora del evento
  con `performance.now()`, que en WebKitGTK vienen de relojes distintos (dio −3 ms); corregirla
  midiendo con un solo reloj si se necesita el número. El ejecutable lleva la ruta de la base de
  esta PC (viola D9, se corrige en la fase 1).
- **Video de las cámaras** (2026-11-24): las 4 cámaras en vivo se ven en la vista web con ~18 % de
  un núcleo (la v2 gasta 15.5 %). Detalle y pendientes en `camaras_v3.md`.

## 4. El prototipo: `v_3/app/`

```
v_3/app/
  src/App.tsx          pantalla de venta + panel de mediciones y de pruebas de NexFluid
  src/carrito.ts       reglas del carrito (iguales a v_2/table_modules/carrito.py)
  src/escaner.ts       detector de escáner por ritmo (ignora Shift: hay códigos con mayúsculas y espacios)
  src/medicion.ts      mediciones tecla→pantalla y consultas
  src/depurarGota.ts   depurador: rastro verde del borde de la gota de NexFluid (solo desarrollo)
  src-tauri/src/lib.rs comandos Rust: buscar_productos, buscar_codigo, info_base (SQLite SOLO LECTURA)
  scripts/             crear_base_demo.py · copiar_base_real.py
  vendor/              NexFluid empaquetado (.tgz) desde la rama jesjack/feat/caja-v3
  datos/               ventas_copia.db (en .gitignore: el repo es PÚBLICO y tiene ventas reales)
```

Flujo de teclado (como la v2): Enter en Producto pasa a Precio (o elige la sugerencia); Enter en
Precio/Cantidad agrega (suma cantidades si producto y precio coinciden); Enter con Producto vacío
cobra; el escáner funciona en cualquier campo. El cobro es **simulado**: nada se guarda.

### Arrancar en otra PC

1. Requisitos (Linux): Node ≥ 22, Rust (`rustup`), y para Tauri:
   `sudo apt install libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev pkg-config`.
   En Windows: Rust con MSVC (Build Tools de Visual Studio) y WebView2 (ya viene en Windows 10/11).
2. Base de datos: en la caja `python3 -I scripts/copiar_base_real.py`; fuera de la caja
   `python3 scripts/crear_base_demo.py` (productos inventados). Otra ruta: variable `CAJA_DB`.
   Sin base, la app no arranca (`panic` en `lib.rs`).
3. `cd v_3/app && npm install && npm run tauri dev`.
4. En la PC de la caja, compilar con prioridad baja para no frenar la v2:
   `CARGO_BUILD_JOBS=2 nice -n 10 npm run tauri dev`. La primera compilación tarda varios
   minutos; evitarla en horario de venta (el detector de escáner de la v2 se basa en el ritmo y
   la CPU saturada lo puede confundir).

## 5. NexFluid: ramas y cómo llega a la caja

Clon en `~/nexfluid` (en la PC de la caja). El usuario tiene permiso de escritura en
`gibran564/nexfluid`. Convención de ramas del usuario: `jesjack/<tipo>/<nombre>`.

```
main (Chris)
 └─ jesjack/fix/nexinput-nexselect-webkit   solo errores (aceptables sin lo demás)
     └─ jesjack/feat/sugerencias-caja-v3    reporte, NexCombobox, propuestas opcionales
         └─ jesjack/feat/caja-v3            la que usa la caja (hoy = sugerencias)
```

Las tres están en GitHub. **El diseño es de Chris**: lo que cambia su diseño va como propuesta
OPCIONAL (atributo apagado por defecto) en la rama de sugerencias, nunca como corrección.

- **Reporte para Chris:** `docs/HALLAZGOS-CAJA-V3.md` en la rama de sugerencias (11 hallazgos,
  con causa, archivo y corrección). Todavía **no se ha hablado con Chris** ni abierto PR.
- **Errores corregidos (rama fix):** gota de NexSelect que no se animaba al reabrir; clic arriba
  del texto de NexInput dejaba el cursor al principio (WebKit ignora `line-height` en `<input>`:
  se resolvió con un clic en la membrana que enfoca al final); lista de NexSelect estirada en
  WebKit (`display: grid` en la capa superior → ahora flex); hendidura de la gota en listas
  anchas (cuello sin tramo recto, `liquidCapsule`); brillo de NexSurface que no seguía a la
  membrana (clipPath); NexButton con distinta redondez que los campos (`capsule` con
  `smoothing: 1` → 0; los campos leen `--nx-control-radius`); NexCheckbox rápido al marcar y
  lento al desmarcar (`9999px` → `20px 0 20px 0`, ¡no `10px 7px`, que pierde la hoja!).
- **Propuestas (rama sugerencias):** `NexCombobox` (texto libre con sugerencias; NexSelect no
  sirve porque mueve el foco); `NexProvider liquid="symmetric"` (gota simétrica; completa en
  fluid, a 1/3 en subtle, elastic sin cambio) con `--nx-liquid-thin` y `--nx-liquid-stretch`;
  `hitArea="membrane"` (el abombamiento responde al puntero); `radius` (none·sm·md·lg·pill) y
  `corner` (round·squircle). `squircle` en CSS solo lo pinta Chromium.
- **Para hablar con Chris (no tocado):** la discrepancia entre `cornerShape` y `smoothing` en las
  demás familias (membrane, fluid); el efecto *attract* se lee como error; NexDocs usa `<select>`
  nativos; NexSegmented y las pestañas no leen el token de radio (llevan la gota dentro).

### Llevar un cambio de NexFluid a la caja (paquetes `.tgz`)

**Usa `v_3/app/empaquetar_nexfluid.sh`** (hace todo lo de abajo, incluido borrar la caché de Vite;
luego reinicia `npm run tauri dev`). El 2026-11-26 se olvidó borrar `node_modules/.vite` y la app
siguió sirviendo la versión anterior de NexFluid: parecía que un cambio no funcionaba.

No se instala desde GitHub (es un monorepo que hay que compilar). El script compila la rama
`jesjack/feat/caja-v3`, empaqueta los CINCO paquetes (foundation, core, components, sheets, react)
desde una copia temporal con la versión `<base de NexFluid>-caja.N` y los pone en
`v_3/app/vendor/` (`file:` en `dependencies` + `overrides`, porque se piden entre sí con versión
exacta). Hoy: **`0.11.1-caja.32`**.

- **Empaquetar SIEMPRE desde una copia temporal.** `npm version` dentro del repo de NexFluid
  (que usa *npm workspaces*) rompió su instalación local una vez; se arregló con `npm ci`.
- **2026-12-03: `main` de Chris (0.11.1) mezclado** en sugerencias y caja-v3. Conflicto real
  solo en el cuello de `liquidCapsule`: quedan los dos arreglos (el suyo, sin NaN con grosor 0;
  el nuestro, sin hendidura). Lo nuevo de Chris (editor de imágenes, NexFrame inmersivo) la caja
  no lo usa.
- Nuevo en la rama de sugerencias (2026-12-03): **`NexToaster` + `nexToast()`** (avisos
  apilados en una esquina, membrana interactiva, entrada de gota, `icon` libre) y
  **`NexProvider membraneShadow="box"`** (sombra CSS en vez de `drop-shadow` sobre SVG: ver §11).

## 6. Cosas aprendidas (para no repetirlas)

- **Al reiniciar `npm run tauri dev`, cerrar también Vite** (`node_modules/.bin/vite`): matar solo
  `tauri` deja un Vite huérfano en el puerto 5173 sirviendo desde memoria el código de cuando
  arrancó, y la app nueva se conecta a él (el 2026-11-26 parecía que los cambios de NexFluid no
  llegaban). `vite.config.ts` ya tiene `strictPort`: un Vite viejo en 5173 ahora da error visible.

- WebKitGTK ≠ Chromium: probar en los dos. Para medir en WebKit sin ventana:
  `WEBKIT_DISABLE_COMPOSITING_MODE=1` + `Gtk.OffscreenWindow` + `WebKit2.WebView` desde Python
  (`gi`, WebKit2 4.1); `get_snapshot` permite sacar una captura PNG.
- La sesión es Wayland: `xdotool` no sirve para simular clics.
- `border-radius: 9999px` en una transición da animaciones asimétricas; usar el valor efectivo.
- En el prototipo, `hitArea`, `liquid`, `radius`, `corner` y los deslizadores de la gota se
  controlan desde el panel derecho para comparar en vivo.

## 7. Pendientes (en orden sugerido)

1. ~~Cerrar la fase 0~~ **Hecho (2026-11-24):** release medido (§3).
2. ~~Repasar D1–D23~~ **Hecho (2026-11-24):** `docs/repaso_decisiones_sin_calc.md`. Dejó cinco
   preguntas nuevas (P1–P5: botones configurables, NexSheets, canal con `camera_viewer`, Python
   para las cámaras, impresoras desde Rust) y recuerda que el código de caja de la V2
   sigue público en GitHub.
3. Hablar con Chris: PR de la rama `jesjack/fix/nexinput-nexselect-webkit`; platicar las
   propuestas y los puntos de diseño del reporte.
4. Valores de la gota simétrica (`--nx-liquid-thin`, `--nx-liquid-stretch`): el usuario los iba
   a elegir con el depurador; anotarlos en el reporte.
5. Script `empaquetar.sh` (§5).
6. ~~Probar NexSheets~~ **Hecho y decidido (2026-11-24): NexSheets** para el carrito (detalle en
   `repaso_decisiones_sin_calc.md`, P2). En el prototipo: selector "Tabla propia | NexSheets" sobre
   el carrito y VENTAS REALIZADAS debajo (`src/hojas.ts`; Rust: `fechas_con_ventas`,
   `ventas_del_dia`). Errores de NexFluid encontrados, **por corregir en la rama de errores**:
   barras de scroll nativas visibles en WebKit pese a los carriles de NexScroll; el arrastre de su
   barra avanza una casilla y se traba; el borde de foco de la hoja va dentro de la zona con
   scroll (lo tapan los encabezados y lo recortan las esquinas); el borde de foco de la barra de
   fórmulas (1.5 px) sale desigual arriba y abajo. Propuestas: paleta de gráficas de solo 3
   colores (en editorial-light dos son naranjas casi iguales) y opción para que el encabezado de
   columna muestre solo el nombre, sin la letra. Trampas de la caja: medir la hoja POR FUERA de la
   zona con scroll (si no, las barras se retroalimentan) y resolver la fuente a px antes de medir
   con `<canvas>` (los tokens vienen en `rem`).
7. Fase 1 (núcleo en Rust con el esquema de la v2).
8. Más adelante (fase 2): corrector ortográfico del catálogo (ver `CLAUDE.md` de la raíz).
9. **DVR:** ninguna prueba contra el DVR fuera del embudo; leer `camaras_v3.md` §1 antes de tocarlo.
   La contraseña del DVR quedó visible en una sesión de trabajo (2026-11-24); el usuario no puede
   cambiarla fácil (hay que conectarle monitor y ratón al DVR).

## 8. Fase 1: el núcleo en Rust (`v_3/nucleo/`), estado al 2026-11-24

Crate sin interfaz (D18), probado con `cargo test` (16 pruebas; 2 de ellas solo a petición, ver
abajo). La app de Tauri (`v_3/app/src-tauri/src/lib.rs`) ya solo tiene comandos sobre el núcleo.

| Módulo | Qué hace | Equivale en la v2 |
|---|---|---|
| `base` | Abre la base (espera 15 s si está bloqueada, claves foráneas); `verificar_esquema` sin migrar; `abrir_solo_lectura` | `base_datos.py` |
| `carrito` | Agregar (suma si producto y precio coinciden), quitar, total | `table_modules/carrito.py` |
| `cobro` | `leer_monto` ("1,234.50", "1.234,50"…) y `Cobro` (alcanza / faltan $X, textos de la v2). Vacío = pago exacto (la v2 no lo permitía) | `dialogs/parseo.py`, `cobro_uno.py` |
| `ventas` | Registrar venta, evento y corte; `ventas_del_dia` (hoy desde el último corte, con el cambio dejado en caja) | `services/ventas_service.py` |
| `corte` | Denominaciones, `resumen_del_cambio` ("Sin cambio ($0.00)"…) | `services/corte_caja.py` |
| `catalogo` | Productos en minúsculas y únicos; `formatear_nombre`; búsqueda "contiene o iniciales" sin acentos ("bb" → blusa básica; las iniciales saltan "de", "y"…); códigos de barras | `catalogo_service.py`, `codigos_barras_service.py`, `filtrar_productos` |
| `sesiones` | Identidad del usuario y equipo IGUAL que la v2 (la versión del kernel termina en espacio: no recortar); `asegurar_usuario`, sesión, latido, cierre | `usuarios_service.py`, `identidad.py`, `seguimiento_sesion.py` |

**Pruebas contra la v2:** `nucleo/pruebas_v2/generar_casos.py` ejecuta el código REAL de la v2 (con
`~/sistema_ventas/v_2/.venv/bin/python3 -I`) sobre bases temporales y guarda `casos_v2.json` y
`esquema_v2.sql` (el esquema como lo crea la v2, con el usuario semilla `__default__` = id 1). Las
pruebas de `src/contra_v2.rs` repiten todo y comparan resultados y el contenido de las tablas.
Volver a correr el generador si cambia la v2. `serde_json` necesita `float_roundtrip` (si no, falla
por el último decimal al leer el JSON). Pruebas a petición:
`CAJA_DB=../app/datos/ventas_copia.db IDENTIDAD_V2="$(python3 … obtener_datos_usuario_sistema)" cargo test -- --include-ignored`.

**La app:** busca con el núcleo (iniciales), cobra con el comando `cobrar` (registra la venta
firmada con la sesión), VENTAS REALIZADAS en NexSheets de solo lectura (`useMarcoHoja` en
`src/marcoHoja.ts`), abre sesión al iniciar, latido cada 60 s, la cierra como normal al cerrar la
ventana (comprobado: sesión 200). Ruta de la base (D9): `CAJA_DB`, si no la carpeta de datos de la
app; en desarrollo, `datos/ventas_copia.db`. **Se niega a abrir `v_2/share/ventas.db`** (prueba).
Escribe SOLO en la copia; `copiar_base_real.py` la reemplaza (borra lo de prueba).

**DECIDIDO (2026-11-24, propuesta del usuario): la v3 tiene su PROPIA base.** `nucleo/src/esquema.rs`
con migraciones versionadas en `PRAGMA user_version` (`esquema/v1.sql`: la estructura de producción
de la v2 sin `autorizaciones_codigos`, más el usuario plantilla; `esquema/v2.sql`: `turno_caja`,
`permisos_usuario`, `codigo_caja`, `aperturas_caja`). Una migración publicada no se edita: los
cambios van en una nueva. `Base::abrir_v3` se NIEGA a migrar una base con tablas y versión 0 (la de
la v2): esa se importa. `nucleo/src/importar.rs` + `cargo run --bin importar_v2 -- <v2> <v3 nueva>`
copia todas las tablas conservando los ids, con la v2 en solo lectura; probado fila por fila (y que
el archivo de la v2 no cambia ni un byte) y con la copia real (236 ventas, 200 sesiones… idénticas).
La app abre `datos/ventas_v3.db` en desarrollo (ver `app/README.md`).

**Turno y permisos (`nucleo/src/caja.rs`):** `tomar_turno` / `turno_vigente` (D8); permisos por
usuario `desarrollador`, `abrir_caja_sin_limite`, `empleada` (D21); `como_abrir` → `Permiso`,
`VentanaDiaria` (empleada, una vez al día antes de la primera venta, y otra vez tras cada corte antes de la siguiente venta; y una vez por cada corte sin verificar aunque ya se haya vendido: desde 2026-12-03) o `Codigo` (también sin
permisos, D23); `registrar_apertura` deja el evento "APERTURA DE CAJA" y su fila en
`aperturas_caja` (llamarla SOLO cuando el cajón ya se abrió, como la v2); código de un solo uso
como SHA-256 con sal (`poner_codigo` solo con "sin límite"; `usar_codigo` lo bloquea).
28 pruebas en total.

**Turno y permisos en la app (hecho y probado con el usuario, 2026-11-24):** al abrir toma el turno
y lo comprueba cada 3 s; si otra caja lo toma, cierra la sesión como "desplazada", avisa
(evento `turno-perdido`) y sale (probado subiendo el número a mano). Cobrar y abrir caja exigen el
turno vigente. Botón "Abrir caja" e Intro con carrito vacío siguen `como_abrir`; si toca código y
no hay uno disponible, avisa sin pedirlo; si lo hay, lo pide (uno incorrecto no lo gasta). Cada
cobro registra su apertura ("venta"). Con "sin límite" y sin código (o usado), la caja pide uno
nuevo. El cajón es SIMULADO hasta la fase 3. Comandos: `estado_caja`, `abrir_caja`, `poner_codigo`.

**Permisos:** herramienta `cargo run --bin permisos -- <base v3> [<usuario> <permiso> [quitar]]`
(sin nombres en el código, D21; registra de antemano a un usuario de este equipo). Asignados en
`datos/ventas_v3.db`: nancy y miriamyaelicastanedaaparicio (id 194, registrada de antemano)
"sin límite"; emilymaya "empleada"; jesjack "desarrollador" + "sin límite" (**provisional**: el
usuario aún no decide; quiere poder hacer lo que hace hoy). **Al volver a importar desde la v2 se
pierden: asignarlos otra vez.** Pendiente: pantalla de administración (D21).

**Siguiente: fase 2** (pantalla de venta definitiva): afinar textos e interfaz (el usuario lo dejó
para aquí), botones configurables (P1, modelo de la v2), corte de caja desde la pantalla, prueba
en paralelo con la v2 sobre una importación reciente.

## 8b. Plan de cambio de la v2 a la v3 (decidido 2026-11-28)

No habrá prueba en paralelo por parte de Nancy ni de la empleada (no son testers). Cuando la v3 esté
COMPLETA, el usuario reemplaza el `.desktop` de la v2 por el de la v3 y ellas la usan como usuarias;
su visto bueno es usarla día a día. Por eso, antes del cambio:
- **Paridad completa** con lo que ellas usan de la v2 (lista: `lista_cambio_v2_v3.md`, a revisar con el usuario).
- **Importación final** de la base real justo en el cambio (`reimportar_v2.sh`), con la v2 cerrada.
- **Hardware REAL por defecto** en la instalación (escáner, ticket, cajón, NIIMBOT): lo simulado es
  solo para desarrollo mientras la v2 sea la oficial.
- **Si algo falla: libreta** (decidido 2026-12-03), no regreso a la v2. La carpeta de la v2 se queda
  solo por el visor de cámaras (hasta la fase 5).

## 9. Fase 2, bloque 1: la pantalla de venta (2026-11-24, revisada con el usuario)

**Distribución (elegida por el usuario):** venta a la izquierda, columna fija de botones a la
derecha. Arriba, un `NexSegmented` compacto: **Carrito · Ver ventas · Desarrollador** (este solo con
el permiso). Ya no hay panel de ventas debajo del carrito ni botón VER VENTAS.

**Lo que quedó (y por qué):**
- **Botones configurables (P1):** de `botones` / `boton_visibilidad` (importados de la v2), los
  activos que ve el usuario, en orden; cada `archivo_accion` está programada en la app; las que aún
  no existen salen deshabilitadas con el motivo. Iconos propios (`src/iconos.tsx`, reglas de los de
  NexFluid). Texto largo se corta con "…".
- **CÓDIGOS DE CAJA** (pedido del usuario): esquema **v4** = una **reserva** de códigos (`codigos_caja`)
  en lugar de uno solo; la empleada escribe cualquiera disponible y solo se gasta ese. Botón para
  quien tiene "abrir caja sin límite" (ligado al PERMISO, no a la tabla de botones: una
  reimportación no lo pierde), con badge filled en su esquina: número; ámbar con ≤ 2
  (`POCOS_CODIGOS`), rojo "Sin códigos" con 0. Modal: agregar, retirar (si se filtró), historial.
  Ya NO se pide un código nuevo con un modal al abrir.
- **Cobro:** modal (NexMorph, crece desde COBRAR). Intro = cobro normal; **F4 = sin ticket** (D15;
  esquema **v3**: `ventas.sin_ticket`; recibido = total, cambio 0, el cajón se abre igual). **Solo si
  no se escribió lo recibido** se pide confirmar (la misma tecla otra vez), para Intro y para F4.
- **Abrir caja con código:** modal desde ABRIR CAJA. Si no queda ningún código, avisa sin pedirlo.
- **Tab en Producto** elige la sugerencia marcada o la primera y pasa a Precio (como la v2).
- **Ver ventas:** la empleada solo ve las de hoy; "sin límite" y "desarrollador" eligen el día con
  `NexDatePicker` (días con ventas marcados). Rust también lo exige.
- **Hojas:** carrito y ventas en NexSheets, esquinas de 12 px; el carrito vacío se ve como una sola
  celda gris "El carrito está vacío" (NexSheets no fusiona celdas: se cubre la fila). Sin carril
  horizontal (las columnas siempre caben) y sin vertical en el carrito: los carriles se sostenían
  entre sí (hallazgo 21). Se mide `.nx-sheet` (incluye los carriles), no el área con scroll, y se
  reserva el carril vertical de ventas de antemano: antes había un ciclo infinito de barras.
- **Forma:** controles con radio **md** (10 px), no cápsula; movimiento por defecto **fluid**.
- **Escáner directo** (`src-tauri/src/escaner.rs`): lee el escáner por evdev aunque otra app tenga el
  foco, lo toma EN EXCLUSIVA y pide pasar la ventana al frente. **Apagado por defecto mientras la
  v2 sea la oficial** (si no, la v2 se queda sin escáner): se enciende en Desarrollador o con
  `CAJA_ESCANER_DIRECTO=1`. Permiso: regla de udev **portable, sin grupos** (ya puesta en la PC de
  la caja; el instalador de la fase 6 la pondrá):
  `SUBSYSTEM=="input", ATTRS{idVendor}=="0c2e", ATTRS{idProduct}=="0200", TAG+="uaccess"` en
  `/etc/udev/rules.d/70-escaner-caja.rules` (el 70 importa: antes de la regla que aplica uaccess).
  Falta probar si Wayland deja pasar la ventana al frente (si no: extensión de GNOME o notificación).

**Ajustes que solo viven en `datos/ventas_v3.db`** (se pierden si se reimporta; rehacer a mano o en
la futura pantalla de botones): IMPRIMIR CÓDIGO DE BARRAS y VER VENTAS desactivados; IMPRIMIR VARIOS
CÓDIGOS → "IMPRIMIR CÓDIGOS"; VER CÓDIGOS DE BARRAS → "VER CÓDIGOS"; los permisos de §8.

**NexFluid** (`caja.18`; ramas en §5): fix de la celda de la esquina de NexSheets (curva solo en la
esquina visible); `NexDatePicker`, `NexCombobox tabSelects`, `NexMorph.Target size="content"`
(el modal mide su contenido; sin barra sobrante). Hallazgos 18–21 en `docs/HALLAZGOS-CAJA-V3.md`;
**el 19 sigue abierto** (el modal en `<body>` pierde `radius`/`corner` del NexProvider: la caja pone
otro NexProvider dentro).

**Corte de caja (hecho, con cambios respecto a la v2 pedidos por el usuario):**
- Denominaciones: billetes de $500 a $20 y UN campo "Monedas (pesos)" (piezas de $1); las monedas
  no se cuentan por denominación. Modal 3 × 2. Abre el cajón (apertura "corte", esquema v5);
  confirmación con Intro = Regresar (como la v2). Ticket del corte: fase 3.
- Un corte hecho al cerrar, sin ventas después ese día, **pasa al día siguiente** como el cambio
  con el que empieza (`Base::ventas_de_hoy`; `ventas_del_dia` sigue como la v2 por las pruebas
  doradas). Un corte del mismo día (Nancy en la mañana) sigue siendo el punto de partida de ese
  día aunque luego se venda; las ventas solo impiden que pase al día siguiente.
- Badge de CORTE DE CAJA: "Listo $X" mientras nadie venda después del último corte; "Sin corte".
- **Verificar corte** (esquema v6, `verificaciones_corte`): aviso arriba de la venta con el cambio
  esperado mientras nadie lo verifique; Cuadra / No cuadra (cuánto hay) / abrir caja para contar;
  queda como evento en VENTAS REALIZADAS ("CORTE VERIFICADO: FALTAN $30.00").
- `$` en las columnas de dinero de las hojas (NexSheets `columnFormats`, caja.18).

**Códigos de barras (hecho):** escanear uno no registrado abre "Código nuevo" (producto con
autocompletado, Tab elige; si no está en el catálogo se agrega con `formatear_nombre`; precio de
venta) y lo registra; **a diferencia de la v2, además lo agrega al carrito** (el usuario puede pedir
que no). VER CÓDIGOS: buscar por código o producto, conteo, tabla (código, producto, precio,
registro) y Editar con las reglas de la v2 (precio >= 0; código escrito a mano hasta 6 caracteres,
uno viejo más largo se puede dejar; sin duplicados; aviso de etiquetas impresas). Vista en
`src/codigos.tsx`; comandos `codigos_barras`, `registrar_codigo`, `actualizar_codigo`.

**Pendiente del escáner directo:** lee bien y no escribe en la app de enfrente (probado), pero la
ventana NO pasaba al frente en Wayland. **Resuelto (2026-12-03):** si pedir el foco no basta, se
oculta y se vuelve a mostrar (GNOME enfoca una ventana recién aparecida); probado escaneando.

**Catálogo (AUTOCOMPLETADO, 2026-11-26, hecho):** como la v2 (agregar, renombrar, eliminar si no
tiene códigos; nombres en minúsculas en la base, con formato al mostrar) + **corrector**
(`nucleo::corrector`, esquema **v7** `correcciones_catalogo`): SOLO sugiere ("¿Quisiste decir…?");
correcciones recordadas al corregir a mano (no aprende género/número), diccionario de palabras con
acento, y las formas con acento del propio catálogo. "Revisar ortografía" lista todo (en el catálogo
real: 8 sugerencias, sin falsos positivos) y puede **unir** productos (los códigos pasan al correcto).

**Administración de botones (2026-11-26, hecho):** vista "Botones" (solo desarrollador, lo exige
Rust). Es una **hoja de NexSheets**: filas = Activo, DEFAULT (plantilla) y usuarios como nombres de
fila (`rowLabels`); columnas = botones de 30 × 30 con el nombre en vertical (`headerHeight`,
`headerOrientation`); ✓ que cambia con clic o Espacio; clic en el nombre del botón abre el editor
(etiqueta, acción de una lista, mover). Usuarios: todos los de **esta PC** (`/etc/passwd`, uid ≥ 1000),
hayan abierto la caja o no (se registran al darles un botón), más los del historial de la v2 con
botones, marcados "(inactivo)"; sin root. **Un usuario nuevo recibe los botones de la plantilla**
(una vez, como la v2).

**NexFluid hoy (caja.22):** `NexMorph size="content"` cambia de alto con resorte; fix de la sombra
de NexMorph en WebKitGTK (dejaba rastro al achicarse); NexSheets `headerHeight`,
`headerOrientation`, `rowLabels`, `rowHeaderWidth`. Llevarlo a la caja: `v_3/app/empaquetar_nexfluid.sh`.

**Siguiente:**
- **Prueba en paralelo:** solo la hace el usuario (jesjack) cuando quiere; ya hubo una (2026-11-26).
  Nancy y la empleada NO hacen pruebas: no son testers.
  Antes: `v_3/app/scripts/reimportar_v2.sh` (con la caja v3 cerrada): copia la v2 en solo lectura,
  importa a una base nueva y CONSERVA de la v3 anterior permisos, botones, códigos de caja y
  correcciones (`importar::conservar_de_v3`; ensayado: todo igual, Miriam se crea). Guarda la
  anterior como `ventas_v3.anterior-<fecha>.db`. Correrlo en la mañana, antes de la primera venta,
  para no duplicar las ventas del día al repetirlas.
- Pendientes menores: pasar la ventana al frente al escanear (Wayland); ticket del corte (fase 3).

## 10. Fase 3: hardware (2026-11-26/28)

**Ticket y cajón (probados en la impresora real):** `nucleo::ticket` arma los bytes ESC/POS IDÉNTICOS
a la v2 (comprobado byte por byte con `pruebas_v2/generar_tickets.py`, que corre el código real de la
v2 con un encabezado INVENTADO: el RFC real no entra al repo). La app (`src-tauri/src/impresora.rs`)
busca la impresora como la v2 descartando la NIIMBOT (aquí `lp0` es la NIIMBOT y `lp1` la de tickets),
escribe con límite de 5 s y fuera del candado de la base. Venta: ticket (abre el cajón); F4: solo
cajón; tarjeta: ticket sin cajón; corte: cajón + ticket del corte. La apertura solo se registra si
el cajón se abrió (si no, evento FALLO AL ABRIR CAJA).

**Datos de la tienda:** `datos/tienda.json` (FUERA de git), extraído de la v2 con
`python3 -I scripts/configurar_tienda.py` (Python del SISTEMA: tiene `qrcode`; los tickets reales
llevan QR). En otra PC hay que correrlo.

**Etiquetas NIIMBOT:** `nucleo::etiqueta` — Code 128 (transcrito de python-barcode, tablas
generadas), la etiqueta vertical de 3 piezas con la leyenda "precio en centavos + código" y el
protocolo de niimprint. IDÉNTICO a la v2 pixel por pixel y byte por byte
(`pruebas_v2/generar_etiquetas.py`): el texto usa la misma fuente (DejaVu Sans Mono de
python-barcode, en `nucleo/fuentes/` con su licencia) con FreeType compilado dentro como PIL (hinting
mono, avances 26.6 sin hinting, ancho del bbox por avances, x truncada). Solo Code 128 vertical (las
106 impresiones reales son así). La app: `etiquetadora.rs` (puerto serie crudo por termios, una
impresión a la vez, en otro hilo); pantalla IMPRIMIR CÓDIGOS (`src/imprimirCodigos.tsx`): código
(escrito o escaneado: con la pantalla abierta el escáner va ahí), producto y precio si es nuevo,
piezas; lista con resumen de etiquetas; registra los nuevos y luego imprime (si la NIIMBOT real está
APAGADA —casi siempre lo está— avisa sin registrar nada; la lista se conserva). Falta probarla en la
NIIMBOT real.

**NIIMBOT real: probada el 2026-11-28, imprime completo.** Lecciones (los bytes eran idénticos a la
v2 y aun así fallaba; la prueba con impresora falsa no ve TIEMPOS):
- Leer el puerto como pyserial `read(1024, timeout=0.5)`: esperar el medio segundo COMPLETO; esa
  pausa tras cada orden le da tiempo a la B1. Regresar en cuanto llega algo hacía que arrancara y se
  detuviera.
- Esperar el fin como la v2: `struct.unpack(">HBB")` solo acepta 4 bytes; con la respuesta más larga
  de la B1 la v2 sigue esperando (hasta 15 s). Aceptar ≥ 4 cerraba al empezar: imprimía un tercio.
- Cada paquete se manda solo (`tcdrain`).
- Cortar impresiones a medias dejó a la B1 TRABADA (ni la v2 imprimía; tampoco respondía a
  `get_info`): se arregló desconectando y reconectando el USB. Con el puerto presente la B1 puede
  estar apagada o dormida (el puerto existe por el cable). Diagnóstico: `datos/niimbot.log` guarda la
  conversación de la última impresión real. (ModemManager la marca `ID_MM_CANDIDATE=1`; no fue la
  causa, pero si da guerra: `ENV{ID_MM_DEVICE_IGNORE}="1"` en la regla de udev.)

**Todo el hardware va SIMULADO por defecto** mientras la v2 sea la oficial (interruptores en
Desarrollador; o `CAJA_HARDWARE=1`, `CAJA_ETIQUETADORA=1`): el último ticket en `ultimo_ticket.bin`,
las etiquetas en `ultima_etiqueta_N.pbm`, junto a la base.

**Permisos (portables, sin grupos)**, ya puestos en la PC de la caja (el instalador de la fase 6
los pondrá): `/etc/udev/rules.d/70-impresoras-caja.rules` con `TAG+="uaccess"` para 1a86:7584
(tickets) y 3513:0002 (NIIMBOT, `usbmisc` y `tty`). La v2 imprime porque corre con sudo.

## 11. Instalada, actualizaciones y detalles (2026-12-03)

- **CAMBIO HECHO (2026-12-03, 15:07): la v3 es la caja oficial.** `cambio_v2_a_v3.sh`: 261
  ventas importadas (la última de la v2, 2026-11-28; no hubo ventas importantes después), permisos
  conservados de la caja instalada, accesos directos de la v2 quitados (8, incluido `/etc/skel`) y
  reglas udev viejas borradas. La base de prueba quedó en `v_3/app/datos/prueba-instalada-2026-12-03-1507/`.
  **`/var/lib/sistema-ventas/ventas.db` tiene ventas REALES: nunca reimportar encima.** Si algo
  falla: libreta. La v2 sigue instalada solo por el visor de cámaras.
- **La 0.1.2 está instalada en la PC de la caja** (Releases `caja-v0.1.1` y `caja-v0.1.2` en GitHub).
- **Publicar una versión:** `v_3/app/scripts/publicar_version.sh X.Y.Z "notas"` (sube versión,
  compila, revisa que el .deb no lleve datos, commit + etiqueta `caja-vX.Y.Z` + push + Release con
  `.deb` y `.sha256`). El `gh` de esta PC es viejo: no tiene `--verify-tag`.
- **Instalar una versión:** Desarrollador → Actualización → Buscar / Instalar: baja de la Release,
  comprueba la suma y corre `pkexec apt-get install` (diálogo de contraseña del sistema; solo el
  usuario la sabe, es la seguridad buscada). La PC casi nunca tiene internet: se comparte el del
  celular. `src-tauri/src/actualizador.rs`.
- **Cuadros negros** al mover el foco entre campos y botones (WebKitGTK, Intel, Wayland): los
  causa el `filter: drop-shadow` de las membranas SVG. `WEBKIT_DISABLE_DMABUF_RENDERER=1` NO lo
  arregla. Con `membraneShadow="box"` (por defecto en la caja; casilla en Desarrollador → Aspecto
  para comparar) no se volvieron a ver. Confirmar con unos días de uso.
- **Avisos:** `NexToaster` abajo a la izquierda (éxito se va solo, advertencia dura más, error se
  queda). Los avisos dentro de ventanas (Catálogo, Códigos, formularios) siguen en línea.
- **Cajón:** la NIIMBOT y la impresora de tickets suelen estar APAGADAS; la NIIMBOT aparece en
  `/dev/usb/lp*` aunque esté apagada (la alimenta el cable) y se apaga sola cada cierto tiempo.
  La v2 usaba la NIIMBOT como último recurso para el ticket: la v3 ya no (sin impresora de
  tickets → error y FALLO AL ABRIR CAJA).
- **Acceso directo en el escritorio de cada usuario** (también los nuevos):
  `/etc/xdg/autostart/sistema-de-ventas-escritorio.desktop` corre `caja --preparar-escritorio` al
  iniciar sesión; lo copia una vez, ejecutable y con `metadata::trusted` (lo exige la extensión de
  iconos de Zorin y solo la sesión del usuario puede ponerlo). Marca en
  `~/.local/state/sistema-de-ventas/escritorio-listo`.
- **Probado (2026-12-03):** de la 0.1.1 a la 0.1.2 con el botón y la contraseña; todo bien.
  Ramas de NexFluid subidas (al día con `main`). Pendiente: hablar con Chris.


## 12. Fase 5: cámaras dentro de la caja (2026-12-03)

Hechos y probados con el DVR real: **Información del DVR, Grabaciones, Exportar clips y En vivo**,
en la pestaña Cámaras (solo Desarrollador por ahora; VER CÁMARAS sigue abriendo la v2). Detalle,
decisiones y trampas en [`camaras_v3.md`](camaras_v3.md) §5. Crate `v_3/camaras` (embudo,
transporte, informe, grabaciones, exportar, vivo, servidor local); en la caja
`src-tauri/src/camaras_caja.rs`. El .deb ahora depende de `ffmpeg` y GStreamer (bad, libav).
Pendiente: reversa, abrirla al personal y que VER CÁMARAS use la v3, y luego retirar la v2.

**Verificar el corte con ventas de por medio (2026-12-03).** Si se vende en efectivo antes de que la
empleada verifique el corte, lo esperado es el cambio del corte + ese efectivo (las de tarjeta no
cuentan); el detalle del evento lo desglosa ("…+ $350.00 de 2 ventas en efectivo hechas antes de
verificar"). Verificar no mueve dinero ni oculta ventas: solo deja constancia. Un corte nuevo reemplaza
a uno sin verificar y su evento dice "El corte de las HH:MM quedó sin verificar.".

**Reproductor de grabaciones, ronda de ajustes (2026-12-07).** Dos `<video>` por canal (el de reserva
precarga el bloque siguiente: sin corte cada 30 s); pantalla de carga sobre los cuatro mientras se
sincronizan; mosaico siempre 16:9 (sin franjas negras; `container-type: size`); sin la etiqueta
"Canal n" (el DVR ya pinta CAM n); la línea del día ya no sigue sola al cabezal (flecha en la orilla
para ir a él); calendario con bandas por racha de días grabados (como la v2); velocidades ×1–×2 en
pasos de 0.25 (el límite es decodificar 4 videos en el procesador: se quitó `gstreamer1.0-vaapi`, que
dibujaba mal en Intel/Wayland); F = pantalla completa del reproductor, F11 = toda la caja.
NexFluid `caja.28`: `NexButtonGroup` (propuesta, rama sugerencias; radio por esquina en membranas,
`--nx-r-tl/tr/br/bl`) e iconos solo de la caja (`plus-10s`, `minus-10s`, `speed-1`…`speed-2`,
`bracket-left/right`, `last-30s`) en `jesjack/feat/caja-v3`. Ramas de NexFluid sin subir todavía.

**DVR trabado el 2026-12-07 (~14:34–14:47 hora local).** Primero descargas de 57–65 s (dos canales a
la vez), luego una que falló tras 139 s, y tras reiniciar la app de desarrollo (cortando descargas)
el DVR dejó de contestar (conexiones TCP abiertas, sin respuesta HTTP ni RTSP). No fueron dos cajas:
el candado `/var/lib/sistema-ventas/dvr.lock` es de toda la PC. Hipótesis sin confirmar: (1) sesiones
de reproducción que el DVR no libera al cortar descargas a medias (cada salto las cortaba); (2) disco
del DVR; (3) otro cliente (celular, monitor del DVR, visor v2). Desde entonces, cancelar ya no corta
una descarga de bloque empezada (solo quita de la cola y evita reintentos). Pendiente: con el DVR de
vuelta y el usuario presente, leer su registro interno y el estado del disco. Evitar reiniciar la app
de desarrollo (cambios en Rust) con la vista de Cámaras abierta.

**Registro interno del DVR (leído el 2026-12-07 con `camaras/examples/registro_dvr.rs`).** Disco sano
(SMART todo "Aceptar"), ningún otro equipo conectado (~1000 inicios de sesión, todos de esta PC, y
solo 14 cierres), silencio de 14:41 a 14:52 y "Reinicio anómalo" al desconectarlo. Conclusión: se
trabó por la carga de la caja. Cambios: (1) `http::Sesion` reusa conexiones (keep-alive) y el reto
digest (autentica desde la primera petición, `nc` creciente; un 401 renueva el reto); (2) respiro en
el embudo: una descarga de más de `lento` (15 s; ×3 para exportar) o un intento que falla tras
tardar eso no se reintenta, y descargas y consultas esperan `respiro` (60 s); el vivo no. Pendiente:
repetir la lectura del registro tras un rato de uso para ver si bajan los inicios de sesión.
**Ojo:** `publicar_version.sh` cambia `tauri.conf.json` y eso REINICIA la app de desarrollo si está
abierta (cortó descargas el 2026-12-07): cerrarla antes de publicar.

**Ticket de venta nuevo (2026-12-08, elegido por la tienda con muestras impresas).** Ya no es
idéntico al de la v2 (la prueba contra la v2 cubre solo corte y cajón): encabezado como imagen
(DejaVu Sans normal 19 px, `nucleo/fuentes/`), × en vez de x, columnas alineadas, rótulos de los
totales a la derecha junto al $, centavos en superíndice subrayados de 7×9 (imagen en el renglón,
`ESC * 33`; la impresora NO tiene letra B) y, al pie, una tarjeta con el QR a 4 puntos por
cuadrito + "¡Visítanos en nuestra página de Facebook!". Muestras: `nucleo/examples/ticket_muestra.rs`
(`--tamanos`, `--tarjetas`) y `muestra_alineado.rs`; la impresora de tickets es la USB 1a86 (la
3513 es la NIIMBOT). El ticket del corte sigue como en la v2.

**Versiones (2026-12-10).** "v3" es la generación; la caja pasa de 0.1.x a `3.Y.Z`, con
pre-lanzamientos `3.Y.Z-alpha.N` / `-beta.N` / `-rc.N` (van ANTES de la estable). El actualizador
(`actualizador.rs`, `GENERACION = 3`) los entiende y NUNCA ofrece una 4.x; `publicar_version.sh` solo
acepta 3.x. apt se llama con `--allow-downgrades` porque dpkg ordena "3.0.0-beta.1" después de
"3.0.0" (el orden lo decide la caja). La 0.1.11 NO ve versiones con guion: por eso la 0.1.12 (última
X.Y.Z, idea del usuario) lleva el actualizador nuevo, y desde ella las 3.x llegan solas.

**Etiquetadora "sorda" (2026-12-11).** Tras un rato sin usarse, la B1 a veces sigue conectada pero no
contesta ni un byte (registros `niimbot_fallo_*.log`: ENVÍA 0x54 y 0x21, ningún RECIBE). No es
suspensión USB (`power/control` = on). A las 17:27 bastó reintentar; a las 18:28 fallaron dos intentos y
hubo que reconectarla. Causa dentro de la B1: sin confirmar. `etiquetadora::conectar` saluda (0x54, no
imprime) hasta 3 veces, y si sigue muda reinicia su USB (USBDEVFS_RESET; permiso en
`70-caja-v3.rules`) y saluda otras 3. El reinicio NO se ha probado con la B1 real: revisar `niimbot.log`
(línea "--- no contesta") la próxima vez que pase.

**La etiquetadora rechazaba la orden: firmware (2026-12-11).** Respuesta 0xDB, código 0x14 (20,
WriteRfidFail), a la orden 0x01. Según la otra sesión (la que cambió el firmware), el 5.26 exige escribir la
cuenta en el chip del rollo y falla si está agotado (277 de 276) o si no hay chip. El usuario la pasó al 5.22
oficial y encima le puso un parche que da más calor (papel genérico). Comprobado desde aquí: reporta
5.22 e imprime sin chip y también con el chip agotado. **NO usar la app oficial de NIIMBOT con ella**: puede
actualizarle el firmware y volver el bloqueo. La caja le habla directo (no hace falta niimblue). Las
densidades cambian de calor con el firmware: si se cambia, repetir las muestras. El parche terminó a las 20:02 y
las muestras de densidad se imprimieron a las 20:08: la 3 se eligió CON el parche. El 5.22 oficial y el
parchado reportan la misma versión. Copias de ambos y cómo volver a ponerlos: `~/niimbot-firmware/`. Prueba sin registrar nada:
`nucleo/examples/etiqueta_prueba.rs`.

**Etiquetas: densidad y acomodo (2026-12-11).** Elegidos por el usuario con muestras impresas (firmware
parchado): densidad 5 (la v2: 1, con manchas blancas) y 4 piezas por etiqueta a 2 mm (la v2: 3 a 3 mm), con
los códigos a 1 mm del borde de abajo, porque el corte de los rollos genéricos se lo comía (2 mm fue
demasiado). `ACOMODO` en `nucleo/src/etiqueta.rs`; `ACOMODO_V2` queda para comparar con la v2 (desde 2026-12-16 el milímetro es solo de la última etiqueta y los márgenes se editan: ver abajo).

**Varias etiquetas (2026-12-16).** La primera etiqueta podía imprimir y la siguiente quedaba sin salir
porque el bucle empezaba otra página sin esperar a que terminara la anterior. Ahora
`Niimbot::imprimir` espera el cierre de progreso y la confirmación `0xF3` de cada etiqueta; la
etiquetadora solo recibe la siguiente página después de que termina la anterior.

**Fin de cada etiqueta y márgenes (2026-12-16).** Con el 5.22 la B1 contesta al avance (`0xA3`) con
10 bytes: página (2), impreso %, avance del papel %, y seis más (dos parecen un contador; dos valen 1
mientras imprime). Fin = página 1, impreso 100 y avance 100 (`etiqueta::termino`; la de 4 bytes de la
v2 sigue valiendo). Antes solo se aceptaba la de 4, así que CADA etiqueta esperaba los 15 s completos:
~19.5 s por etiqueta → **~9.5 s** (medido en la B1 real). De esos 9.5: ~5 s de preparación (el medio
segundo tras cada orden, como la v2: no recortar sin probar, ver 2026-11-28) y ~4.3 s de quemado. El
quemado tarda lo mismo con densidad 5 que con 3: la lentitud de cada etiqueta NO es el calor (es el
5.22 o el parche; no hay registro del firmware original para comparar). Se queda la densidad 5.
**Márgenes editables:** Imprimir códigos → Márgenes. Los cuatro lados en mm de la etiqueta COMO SALE
(leyendo los códigos, izquierda/derecha = arriba/abajo), porque el rollo a veces entra torcido y sale
cargado a un lado; vista previa e "Imprimir 2 de prueba" (sin guardar). Se guardan en
`etiquetadora.json` junto a la base (de la impresora, no de cada cuenta). El milímetro "hacia
arriba" para el corte del rollo ahora es SOLO de la última etiqueta de cada impresión
(`etiquetas_de_una_impresion`, `SUBIR_AL_CORTE_TIENDA`, también editable): las intermedias salen con
los márgenes de la v2. Candado "Tamaño fijo" (empieza cerrado): lo que sube un margen lo baja el
opuesto, la impresión solo se corre. **Los de la tienda** (elegidos con etiquetas reales impresas,
salieron centradas): arriba 3, derecha 5, abajo 0, izquierda 0, 1 al corte; copiados a
`/var/lib/sistema-ventas/etiquetadora.json` (los lee la caja desde la 3.0.0-beta.5).

**Carrito por filas, cantidad editable y menú del producto (2026-12-16, sin probar aún en la app real).**
`src/carritoHoja.tsx` (`FilasDelCarrito`, hijo de `<NexSheets>`, usa `useNexSheets`; sin cambios a NexFluid):
clic en cualquier celda elige la FILA; clic en la cantidad deja solo esa celda, la única editable
(`canEdit`). Tab alterna fila ↔ cantidad (Mayús+Tab igual). Con la fila elegida: un número empieza a
escribir la cantidad, Intro la edita, + / − suman o restan uno, Supr quita, Escape vuelve a Producto.
Cantidad **0 quita** el producto; vacía o no entera no cambia nada (aviso). Deshacer de la hoja
(Ctrl+Z) bloqueado: la hoja se rehace desde el carrito. Un escaneo cancela lo que se esté escribiendo
en la hoja (el escáner teclea en el elemento con foco). Clic derecho, tecla Menú o Mayús+F10: menú
(NexMenu con disparador invisible en el punto, `MenuCarrito`): cambiar cantidad, sumar/restar uno,
**precio solo en esta venta** (no toca código ni catálogo; junta filas si quedan iguales), **editar
nombre y precio del código** (solo filas que entraron escaneadas: `FilaCarrito.codigo`; actualiza las
filas del carrito con ese código) y quitar. Probado con eventos sintéticos en WebKitGTK sin ventana
(24 comprobaciones), no a mano.
**Permiso nuevo `editar_codigos` ("Editar códigos")**: lo exige `actualizar_codigo` (antes cualquiera
con VER CÓDIGOS podía editar; ahora el botón Editar sale deshabilitado sin él). Solo a mano
(`Permiso::SOLO_A_MANO`): DEFAULT no lo puede llevar, un usuario nuevo no lo hereda y ser
desarrollador NO lo incluye. **Nadie lo tiene todavía**: darlo en Desarrollador → Permisos
(p. ej. jesjack, nancy) o `cargo run --bin permisos -- <base> <usuario> editar_codigos`.
**Corregido en la 3.0.0-beta.7:** en la beta.6 el permiso NO se guardaba (sin ✓ y sin error): el
`CHECK` de `permisos_usuario` (esquema 2) solo aceptaba los tres permisos viejos, y `INSERT OR
IGNORE` en SQLite también calla un CHECK que falla. Esquema **v9** rehace la tabla con
`editar_codigos`; los INSERT de permisos usan `ON CONFLICT DO NOTHING` (solo ignora el duplicado).
Prueba `cada_permiso_se_guarda_y_se_lee` (falla sin la v9). Migración probada sobre una copia de
`/var/lib/sistema-ventas/ventas.db`: 8 → 9, los 7 permisos intactos, `integrity_check` ok. **Ojo con
`OR IGNORE`** al agregar valores a una columna con CHECK.
**Hallazgo NexFluid (documentado, sin enviar):** `docs/hallazgo_nexmenu_webkit.md` con evidencia en
`docs/evidencia/nexmenu_webkit/`. WebKitGTK 2.50.4 calcula `height: fit-content` de un grid
posicionado como todo el alto disponible (WebKit 260461/270334) y el popover lo trae del navegador:
NexMenu (y NexCommandMenu, misma clase) se estira hasta el borde. Corrección propuesta: `height: auto`
en `.nx-menu__popup[data-layer='top']`; precisa la causa del hallazgo #7. La caja lo corrige en
`caja.css`. Comparado en Brave 157 y Edge 158: solo falla WebKit. **En NexFluid (2026-12-16, subido):**
corrección `5908ce1` en la rama de errores, mezclada en sugerencias y caja-v3; hallazgo **#22** en
`HALLAZGOS-CAJA-V3.md` (sugerencias `7cadc31`, caja-v3 `145d132`). Con ese push subieron también los
commits locales que esperaban (sugerencias +3, caja-v3 +5: NexSheets `canEdit`, cursores,
NexButtonGroup, iconos). La caja sigue en `0.11.1-caja.29`: la corrección llega al volver a
empaquetar (`empaquetar_nexfluid.sh`); entonces sobra el `height: auto` de `caja.css`.

**Ajustes de la pantalla de venta (2026-12-17, sin probar aún en la app real).**
- **Intro libre:** si Intro llega a la ventana sin que nada lo use (foco en el fondo, tras un clic fuera
  de los campos), hace lo mismo que en Producto: con texto pasa a Precio; con carrito, cobra; vacío,
  abrir caja (D23). Solo en la vista Carrito, sin modal ni menú abierto; no actúa si el foco está en un
  campo, botón, hoja o algo con rol interactivo (`USAN_INTRO` en `App.tsx`).
- **Actualización en el pie (solo desarrollador):** busca en segundo plano al abrir y cada 20 min
  (`BUSCAR_ACTUALIZACION_MS`; sin internet no avisa nada) y, si hay versión nueva, la muestra junto a
  los dispositivos con un botón **Actualizar** (y luego **Reiniciar la caja**).
- **Cambiar de usuario (todo el sistema):** botón en el pie; comando `cambiar_usuario_sistema`:
  `gdmflexiserver` (pantalla de inicio de GDM, la sesión actual sigue abierta) y, si falla,
  `gnome-session-quit --logout --no-prompt`. No toca la sesión de la caja: si el otro usuario abre la
  caja, toma el turno y esta se cierra como "desplazada". **No probado** (sacaría de la sesión).
- **Tab salta la lupa** de Imprimir códigos (`tabIndex={-1}`; sigue con el ratón).
- **LIMPIAR y COBRAR bajo el carrito:** ya no están en la columna; cuelgan de la esquina inferior
  izquierda de la hoja (que pierde esa esquina), fundidos, con curva invertida en la esquina superior
  derecha de COBRAR (`::after` con `var(--nx-fill)`). Siguen siendo botones configurables: solo
  salen si el usuario los tiene. El Total queda a la derecha en el mismo renglón. Fuera de la vista
  Carrito ya no se ven (antes COBRAR seguía en la columna).
  LIMPIAR va solo con el icono del bote (la etiqueta queda como nombre accesible y tooltip).
  **Membrana y curva que se infla:** con esquinas a 0, el trazo de `membraneOutline` se pasa ~2 px
  (seis puntos iguales en la esquina y la curva suave se pasa de largo): era "la línea que se
  escapa". **Corregido de raíz en NexFluid** (hallazgo **23**, rama de errores `45b29a9`, mezclado
  en sugerencias y caja-v3; **sin subir**; la caja usa `0.11.1-caja.32`): un tramo de largo cero se
  dibuja recto y los puntos de una esquina viva comparten la normal diagonal. Además
  `.caja__acciones-hoja` recorta solo hacia ARRIBA (`overflow: hidden` con 48 px de holgura a los
  lados y abajo), para que al inflarse no se monte en la hoja. NO con `clip-path: inset()` negativo en el botón: en la app real (composición por GPU,
  `will-change: transform`) recortaba en la caja; sin composición (capturas) sí funcionaba. (Con `live: false`
  se quitaba la línea pero la zona de brillo salía como un rectángulo.) La curva invertida es
  `src/curvaHoja.tsx`: un SVG dentro de COBRAR que lee en cada cuadro el `d` de
  `.nx-surface__fill` (puntos 9–14 = lado derecho) y crece con lo que se infla; hereda
  `--nx-fill`. Depende del orden de puntos de `membraneOutline` (6 y 6): si NexFluid lo cambia,
  revisar `LADO_DERECHO`.
- **La hoja del carrito ya no se queda con Intro:** con una fila elegida (o el carrito vacío), Intro
  cobra o abre la caja como en Producto (`alIntro`). La cantidad se edita escribiendo un número, con
  + / −, desde el menú, o con Intro en la celda de cantidad (Tab o clic). Antes Intro en la fila la editaba.
- **Ver ventas: ventas y aperturas en tablas separadas (2026-12-17, sin probar aún en la app real).**
  Un `NexSegmented` en la cabecera: **Ventas realizadas · Aperturas de caja (N)**. La hoja de ventas ya
  no lleva las filas "APERTURA DE CAJA" (se quitan en el comando `ventas_del_dia` de la app; el
  `ventas_del_dia` del núcleo queda igual por la prueba contra la v2). Aperturas
  (`src/aperturas.tsx`, tabla HTML porque NexSheets no lleva botones): hora, causa (de
  `aperturas_caja.autorizacion`; si fue al cobrar, con el total de la venta; las importadas de la v2
  solo tienen el evento y muestran su detalle con "(v2)") y quién (usuario de la sesión; las de la v2
  casi nunca lo tienen: "Sin registro"). Día completo, no desde el último corte. Sin cambio de esquema:
  `Base::aperturas_del_dia` (núcleo, con prueba) une `eventos_especiales` con `aperturas_caja`.
  **Ver en cámaras** (solo quien ve grabaciones: dueños y desarrollo) abre Cámaras → Grabaciones en
  ese día, reproduciendo desde 10 s antes (`ANTES_DE_LA_APERTURA_MS`; props `ir` de `PanelCamaras` y
  `PanelGrabaciones`). Los "FALLO AL ABRIR CAJA" siguen en la hoja de ventas. **Las aperturas solo las
  ven "sin límite" y "desarrollador"** (pedido del usuario): la empleada ve "Ventas de hoy" sin el
  selector, y el comando `aperturas_del_dia` también lo exige.
- **Arranque (2026-12-17):** el `.deb` instala `/etc/xdg/autostart/sistema-de-ventas.desktop`
  (`caja --al-iniciar-sesion`): la caja se abre sola al iniciar sesión cualquier usuario. Y al abrir
  se pone en pantalla completa (F11 sigue alternando). Ambos se apagan en Desarrollador → Arranque;
  el ajuste es de la PC (`arranque.json` junto a la base, como `etiquetadora.json`; sin archivo, los
  dos encendidos). Con "abrir al iniciar sesión" apagado, ese arranque termina sin abrir nada
  (`src-tauri/src/arranque.rs`). Llega con la próxima versión publicada; no probado en la caja aún.
- **Campos pegados a la hoja e Intro en más sitios (2026-12-22, sin probar aún en la app real).**
  Producto, Precio y Cantidad forman una sola pieza encima del carrito (`.caja__entrada--hoja` en
  `caja.css`): sin espacio entre ellos ni con la hoja, bordes encimados 1 px, esquina redonda solo
  arriba a la izquierda (Producto) y arriba a la derecha (Cantidad); la hoja pierde las dos de arriba.
  Las etiquetas siguen encima. Las celdas fijas de la cabecera de NexSheets (sticky, z 2–4) tapaban
  el borde de abajo de los campos y el propio borde de la hoja (box-shadow inset, queda bajo los hijos):
  el marco aísla sus capas y el borde se repinta con `.nx-sheets::before` (z 5). NO con `::after`: es
  el anillo de foco de NexSheets (`opacity: 0` sin foco, z 6). Las divisiones de los campos caen sobre
  las de las columnas (`columnasEntrada` en `App.tsx`, con los anchos de `anchosCarrito`): Producto =
  rótulos + Producto, Precio = Precio, Cantidad = C. + Subtotal. Para que Precio sirva como campo, la
  columna tiene mínimo 130 px y Subtotal 90 (`MINIMOS_CARRITO` en `hojas.ts`); Producto cede el resto.
  LIMPIAR y COBRAR también se enciman 1 px (antes solo tocaban la hoja: línea doble, "más gruesa") y la
  hoja va encima de ellos (z 1; los campos z 2, por la lista de sugerencias): se ve el borde de la hoja.
  LIMPIAR lleva una **escoba con destellos** en vez del bote de basura (`iconos.tsx`; a 22 px, los
  demás a 18) y mide lo que la columna de rótulos (`--caja-ancho-rotulos`, de `useMarcoHoja`): la unión
  con COBRAR cae sobre la línea de esa columna. **Intro:** en Precio o Cantidad sin producto ni precio escritos, cobra
  o abre la caja (antes avisaba "Falta el producto"). El Intro libre ya no se detiene en botones
  enfocados con el ratón (`:focus-visible` falso, p. ej. tras un clic en LIMPIAR) ni en casillas,
  segmentados, pestañas, interruptores o deslizadores (no usan Intro); con Tab a un botón, Intro lo
  sigue activando (`USAN_INTRO` y `BOTONES` en `App.tsx`). Probado en WebKitGTK sin ventana con un
  `__TAURI_INTERNALS__` simulado (medidas de los bordes, Intro en Precio/Cantidad/botón/segmentado).
- **Imprimir códigos: palabra completa + Tab (2026-12-22).** Producto (`BuscadorProducto` en
  `codigos.tsx`, también lo usan Códigos) y Código ahora llevan la posición en el valor de cada
  sugerencia, como el Producto del carrito (`${i}:${id}`): al completar una palabra entra arriba el
  producto exacto ("blusa" sobre "blusa de licra") y la marca vuelve a la primera, así que Tab elige lo
  escrito. Con solo el id la marca se quedaba en la de antes. Probado con sugerencias simuladas.
- **Bordes del carrito y atajos (2026-12-23, 3.0.0-beta.11).** El borde de la hoja del carrito ahora es
  un `border` real (`caja.css`): el `::before` repintado de la beta.10 tapaba la línea de abajo de la
  selección y el circulito. Sin línea de retícula junto al borde (derecha de Subtotal, columna 5; abajo
  de la última fila, con un `<style>` por su `aria-rowindex` en `App.tsx`): antes se veía doble. Con el
  borde, las columnas empiezan 1 px más adentro (`BORDE_HOJA`, sumado a campos y a LIMPIAR). El
  circulito de rellenar se oculta en el carrito (no sirve ahí y quedaba cortado). LIMPIAR: borde con
  `outline` CSS (el de la membrana SVG cae a medio píxel y se veía más grueso) y siempre encima de
  COBRAR (`z-index: 2`): la unión es gris. **Atajos Alt + letra** (`ATAJOS` en `App.tsx`; elegidos por
  el usuario en vez de teclas F, F1 es Ayuda por convención): C cobrar, L limpiar, A abrir caja,
  V ventas, T corte, P catálogo, B códigos de barras, I imprimir, M cámaras. Hacen clic en el botón
  (`data-atajo`): solo si está a la vista y habilitado, nunca con un modal o menú abierto; AltGr no
  cuenta. El atajo se ve en la esquina inferior derecha de cada botón (`.caja__atajo`).
- **Teclado en la captura y la hoja (2026-12-23, 3.0.0-beta.12).** Producto, Precio y Cantidad
  seleccionan su texto al enfocarse (`seleccionarAlEnfocar`; WebKit devuelve el cursor a donde estaba
  unos ms después del foco, por eso vigila `selectionchange` hasta la primera tecla o clic, ≤ 250 ms;
  el primer clic solo enfoca: `enfocarSinCursor`). ← / → pasan al campo de al lado si el cursor está
  en ese borde o el campo está vacío (`flechaEntreCampos`). En la hoja del carrito, Tab recorre fila,
  cantidad, siguiente fila… y tras la última cantidad (o Mayús+Tab antes de la primera fila) sale al
  siguiente elemento enfocable de la página (`salir` en `carritoHoja.tsx`): ya no atrapa el foco.
  **Alt + Inicio** vuelve al Carrito desde cualquier pantalla (foco en Producto); se ve en la pestaña.
- **Las mismas reglas en todos los campos (2026-12-24, 3.0.0-beta.13).** Todas las pantallas
  usan `Campo` y `CampoConSugerencias` (`src/campos.tsx`), no `NexInput`/`NexCombobox`; la lógica está en
  `src/foco.ts`: seleccionar todo al enfocar (también Recibido; Carpeta y el nombre del catálogo dejan el
  cursor al final con `alEnfocar="final"`), el primer clic solo enfoca, ← / → entre campos del mismo
  renglón dentro de `data-fila-campos` (captura, corte, imprimir códigos) y el error en el propio campo,
  que se quita al escribir. El usuario **descartó** dos reglas: Intro siempre avanza y llevar el foco al
  campo con error (queda lo que ya había). **Modales:** `autoFocus` pone también `data-nx-autofocus` (sin él
  NexMorph se quedaba el foco: pasaba en Abrir caja con código); al cancelar, el foco vuelve a donde se
  estaba en la venta (`regresarFoco`), y al terminar, a Producto. Un código de caja incorrecto ya no cierra
  su modal. **Hojas:** Tab sale de todas (`soltarTabDeLasHojas`); la del carrito tiene su recorrido
  (`data-tab-propio`). **Mayús+Tab (2026-12-28, después de la beta.14):** WebKitGTK lo manda con
  `key: 'Unidentified'` (y `code: 'Tab'`), así que las hojas no lo reconocían y atrapaban el foco hacia
  atrás; `reconocerMayusTab` (`foco.ts`, llamado en `main.tsx`) corrige la tecla antes que nadie, también
  para los modales y menús de NexFluid. Probar el teclado con teclas reales (xdotool en Xvfb): un
  `KeyboardEvent` simulado no muestra este fallo. **Montos:** `1,500` es mil quinientos y se acepta `$`, igual en `leerNumero`
  (`carrito.ts`) y `leer_monto` (núcleo): cambiar los dos a la vez. Difiere de la v2, que lee 1.5.
  **Cantidades:** solo enteros (`2.5` o `2x` avisan). Probado en WebKitGTK sin ventana con el backend
  simulado y teclas reales (xdotool); falta la app real, y Exportar clip no se probó.
- **Cambio de prenda (2026-12-28, sin probar aún en la app real).** Reglas en
  `nucleo/src/cambios.rs`, pantalla en `src/cambioPrenda.tsx`, esquema **v10** (`ventas.codigo_ticket`,
  `cambios_prenda`). Cada ticket lleva un código de barras (`TK` + 8 dígitos al azar, Code 128 de 3 puntos).
  Al escanearlo se elige la prenda que regresa y entra al carrito restando ("Regresa: …", NO "Cambio:": la
  vista suma las filas "CAMBIO:" del corte); se agrega lo nuevo y se cobra la diferencia. La venta original
  no se toca; cada pieza se cambia una vez. **Decidido por el usuario:** nunca se regresa dinero; no hay
  fecha límite; la prenda trae ticket y etiquetas y está en perfectas condiciones (casilla). La empleada
  cambia sin código solo lo que diga "pantalón de mezclilla" (con o sin acento; no "pantalon" ni
  "pantalon mezclilla" ni shorts); lo demás gasta un código de caja, al cobrar. "Sin límite" cambia todo, también
  ventas sin ticket (F4). Tickets sin código: Ver ventas → Cambio de prenda, por fecha y hora con segundos.
  Parejo ($0): sin cobro ni cajón, con ticket. Queda el evento "CAMBIO DE PRENDA por … (…)". Bajo el
  carrito de "sin límite", un recordatorio de instruir a la empleada sobre el nombre completo.
  Probado: núcleo, flujo en WebKitGTK con backend simulado, migración sobre una copia de la base real y
  el código leído con `zbar` desde los bytes del ticket. El escáner de la tienda leyó bien uno impreso (2026-12-28).
  **Precios negativos a mano** (descuentos, dinero que sale): "sin límite", libres; a los demás les piden un
  código de caja al agregarlos, que se gasta al cobrar (`autorizar_negativos`; uno vale para toda la venta).
