# Lo que falta para reemplazar la v2 por la v3 (2026-12-02)

Borrador para revisar con el usuario. El plan del cambio está en `CONTEXTO_SESION.md` §8b: se cambia
el `.desktop` de una vez; Nancy y la empleada no hacen pruebas.

## Botones de la v2

| Botón | v3 |
|---|---|
| COBRAR CARRITO, LIMPIAR CARRITO, ABRIR CAJA, CORTE DE CAJA | Hecho |
| AUTOCOMPLETADO (catálogo), VER CÓDIGOS, VER VENTAS | Hecho |
| IMPRIMIR CÓDIGOS | Hecho, probado en la NIIMBOT |
| IMPRIMIR CÓDIGO DE BARRAS (inactivo en la v2) | Abre la misma pantalla de IMPRIMIR CÓDIGOS |
| VER CÁMARAS | Abre el visor de la v2 hasta la fase 5 (falta probarlo) |

## Bloquea el cambio

1. **Una sola base para todos los usuarios de la PC.** Instalada, la v3 usa `app_data_dir()`
   (`lib.rs`, `ruta_base`), que es la carpeta personal de cada usuario de Linux: cada quien tendría
   SUS ventas, su catálogo y su turno. Hace falta una carpeta compartida (grupo `tpv_yaeli`, D19),
   también para `tienda.json`, y probar con dos usuarios que ambos escriben (la base y su `-journal`).
2. **Hardware real por defecto en la instalación.** Escáner, tickets y cajón, y NIIMBOT arrancan
   simulados o apagados en cada inicio; el interruptor de Desarrollador no se guarda.
3. **Instalador (fase 6):** `.deb` con dependencias, reglas udev, carpeta compartida, `tienda.json` y
   `.desktop`. Probarlo con la sesión de otro usuario, no solo la de jesjack.
4. **Importación final** con la v2 cerrada. `reimportar_v2.sh` trabaja con las rutas de desarrollo y
   DESCARTA las ventas de la v3: solo sirve antes del cambio, nunca después.
5. **Respaldo automático de la base** de la v3 y plan para volver a la v2 (qué hacer con las ventas
   hechas en la v3).

## Por decidir con el usuario

- **Botón ABRIR CAJA:** hoy solo lo ve jesjack. Los demás dependen de Intro con el carrito vacío. El
  usuario lo decidirá más adelante (2026-12-02).

## Decidido (2026-12-02)

- **Cámaras:** no se espera a la fase 5. VER CÁMARAS abre el `camera_viewer` de la v2 (comando
  `ver_camaras`), así que la carpeta `v_2` y su `.venv` deben seguir en la PC. En la instalación, su
  ruta va en `tienda.json` (`carpeta_v2`). Probar también con la sesión de otro usuario.
- **Escáner con otra ventana enfrente:** lo ideal es que la caja pase al frente; basta una
  notificación si no se puede. En prueba: ocultar y mostrar la ventana (`escaner::pasar_al_frente`;
  botón de prueba en Desarrollador). Si no funciona: una extensión pequeña de GNOME Shell.

## No bloquea

- Comparación automática v2/v3 de un día.
- PR y pláticas de NexFluid con Chris.
