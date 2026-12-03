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
| VER CÁMARAS | **Falta** (fase 5) |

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

- **Cámaras:** ¿esperar a la fase 5 o que VER CÁMARAS abra mientras tanto el `camera_viewer` de la v2?
- **Botón ABRIR CAJA:** hoy solo lo ve jesjack. Los demás dependen de Intro con el carrito vacío.
- **Escáner:** al escanear con otra ventana enfrente, la caja lee el código pero no pasa al frente
  (Wayland). ¿Basta una notificación?

## No bloquea

- Comparación automática v2/v3 de un día.
- PR y pláticas de NexFluid con Chris.
