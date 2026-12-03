# Lo que falta para reemplazar la v2 por la v3 (2026-12-02)

**HECHO el 2026-12-03 a las 15:07: la v3 es la caja oficial** (`cambio_v2_a_v3.sh`, ver
`CONTEXTO_SESION.md` §11). Esta lista queda como registro.

Borrador para revisar con el usuario. El plan del cambio está en `CONTEXTO_SESION.md` §8b: se cambia
el `.desktop` de una vez; Nancy y la empleada no hacen pruebas.

## Botones de la v2

| Botón | v3 |
|---|---|
| COBRAR CARRITO, LIMPIAR CARRITO, ABRIR CAJA, CORTE DE CAJA | Hecho |
| AUTOCOMPLETADO (catálogo), VER CÓDIGOS, VER VENTAS | Hecho |
| IMPRIMIR CÓDIGOS | Hecho, probado en la NIIMBOT |
| IMPRIMIR CÓDIGO DE BARRAS (inactivo en la v2) | Abre la misma pantalla de IMPRIMIR CÓDIGOS |
| VER CÁMARAS | Abre el visor de la v2 hasta la fase 5 (probado 2026-12-03) |

## El día del cambio

`v_3/app/scripts/cambio_v2_a_v3.sh`, como tu usuario y con la v2 y la caja cerradas en todos los
usuarios: aparta la base de prueba de `/var/lib/sistema-ventas` (a `datos/prueba-instalada-*`),
importa desde la v2 conservando la configuración de la caja INSTALADA (permisos, botones, códigos
de caja), quita el acceso directo de la v2 de todos los escritorios y de `/etc/skel`, y las reglas
udev viejas. Ensayado el 2026-12-03 en otra carpeta (`CAJA_ENSAYO=1`): 261 ventas, permisos
idénticos, archivos 666.

## Bloquea el cambio

1. **Una sola base para todos los usuarios de la PC.** Hecho en código (2026-12-03): instalada, la
   caja usa `/var/lib/sistema-ventas/` (`ruta_base`), **abierta a todos y sin grupo** (el usuario
   borró `tpv_yaeli` el 2026-12-03: la app no debe depender de un grupo). `umask 000` y aviso si no
   puede escribir. La prepara `scripts/preparar_carpeta_compartida.sh` (sudo). Un usuario nuevo
   recibe los permisos de la fila DEFAULT (nunca "Desarrollador"). **Falta:** probarlo con la
   sesión de otro usuario, con la versión instalada.
2. **Hardware real por defecto en la instalación.** Hecho (2026-12-03, `hardware_real`): la versión
   instalada arranca con escáner directo, tickets y cajón, y NIIMBOT reales; en desarrollo, todo
   simulado. `CAJA_HARDWARE`, `CAJA_ETIQUETADORA` y `CAJA_ESCANER_DIRECTO` (1/0) mandan sobre eso.
3. **Instalador (fase 6):** `.deb` hecho (2026-12-03, `npm run tauri build` →
   `src-tauri/target/release/bundle/deb/`): programa, acceso directo "Caja V3", reglas udev
   (`/usr/lib/udev/rules.d/70-caja-v3.rules`) y `postinst` que crea `/var/lib/sistema-ventas`
   abierta a todos (nunca borra datos). Sin base, la caja no toca el hardware. **Falta:** instalarlo
   y probarlo con la sesión de otro usuario; luego quitar las reglas viejas de `/etc/udev/rules.d/`
   (`70-escaner-caja.rules`, `70-impresoras-caja.rules`, duplicadas).
4. **Importación final:** `scripts/importacion_final.sh` (2026-12-03), con la v2 y la v3 cerradas;
   se niega si la base de producción ya existe. Ensayada en otra carpeta (`CAJA_ENSAYO=1`): 261
   ventas, permisos, botones y códigos de caja conservados, y la versión instalable la abrió.
   (`reimportar_v2.sh` es solo de desarrollo y descarta las ventas de la v3: nunca después del cambio.)
   SQLite crea la base con permiso 644 (ignora el umask abierto de la caja): después de importar,
   correr `preparar_carpeta_compartida.sh`, que la abre a todos; si no, solo quien importó escribe.
5. **Respaldo automático de la base:** hecho (2026-12-03, `nucleo::respaldo`): uno por día en
   `respaldos/` junto a la base (al abrir la caja y tras cada corte), se conservan 30. Queda en la
   MISMA PC: si el disco falla, se pierde todo. Copia fuera de la PC: el usuario no tiene USB ni
   nube a la mano (2026-12-03); pendiente para cuando la tenga.
6. **Si algo falla tras el cambio: LIBRETA** (decidido 2026-12-03). No se regresa a la v2, así que no
   hace falta pasar ventas de la v3 a la v2. La v2 se queda instalada solo por el visor de cámaras.

## Por decidir con el usuario

- **Botón ABRIR CAJA:** hoy solo lo ve jesjack. Los demás dependen de Intro con el carrito vacío. El
  usuario lo decidirá más adelante (2026-12-02).

## Decidido (2026-12-02)

- **Cámaras:** no se espera a la fase 5. VER CÁMARAS abre el `camera_viewer` de la v2 (comando
  `ver_camaras`), así que la carpeta `v_2` y su `.venv` deben seguir en la PC. En la instalación, su
  ruta va en `tienda.json` (`carpeta_v2`). Probar también con la sesión de otro usuario.
- **Escáner con otra ventana enfrente:** lo ideal es que la caja pase al frente; basta una
  notificación si no se puede. **Funciona (probado 2026-12-03, también escaneando):** ocultar y
  mostrar la ventana (`escaner::pasar_al_frente`; botón de prueba en Desarrollador).

## No bloquea

- Comparación automática v2/v3 de un día.
- PR y pláticas de NexFluid con Chris.
