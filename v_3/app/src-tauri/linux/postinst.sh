#!/bin/sh
# Después de instalar (o actualizar) el paquete de la caja v3.
# - La carpeta de datos COMPARTIDA, abierta a todos los usuarios de la PC y sin grupo. NUNCA borra
#   ni reemplaza datos: solo la crea si falta y deja escribible lo que ya tenga (la base importada).
# - Recarga udev para que las reglas del escáner y las impresoras valgan sin reiniciar.
set -e
CARPETA=/var/lib/sistema-ventas
case "$1" in
  configure)
    install -d -m 0777 "$CARPETA"
    chmod 0777 "$CARPETA"
    find "$CARPETA" -mindepth 1 -type d -exec chmod 0777 {} +
    find "$CARPETA" -mindepth 1 -type f -exec chmod a+rw {} +
    if command -v udevadm >/dev/null 2>&1; then
      udevadm control --reload || true
      udevadm trigger --subsystem-match=input --subsystem-match=usbmisc --subsystem-match=tty || true
      udevadm trigger --subsystem-match=usb --attr-match=idVendor=3513 || true
    fi
    ;;
esac
exit 0
