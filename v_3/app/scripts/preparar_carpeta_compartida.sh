#!/usr/bin/env bash
# Prepara la carpeta de datos COMPARTIDA de la caja v3: una sola base para todos los usuarios de la
# PC. Abierta a todos y SIN GRUPO (decidido 2026-12-03): cualquier usuario nuevo puede usar la caja
# sin configurar nada; lo que puede hacer dentro lo deciden los permisos de la caja (fila DEFAULT).
# Lo hará el instalador (fase 6); mientras, a mano:
#
#   sudo ./scripts/preparar_carpeta_compartida.sh
#
# No crea ni copia la base: eso es la importación final, con la v2 cerrada. Se puede repetir.
# Sin bit "sticky" a propósito: SQLite borra su diario aunque lo haya creado otro usuario.
set -euo pipefail

CARPETA=/var/lib/sistema-ventas

[ "$(id -u)" -eq 0 ] || { echo "Hace falta sudo." >&2; exit 1; }

install -d -m 0777 -o root -g root "$CARPETA"
chmod 0777 "$CARPETA"
# Lo que ya hubiera adentro (p. ej. la base copiada a mano): que todos puedan leer y escribir.
find "$CARPETA" -mindepth 1 -type d -exec chmod 0777 {} +
find "$CARPETA" -mindepth 1 -type f -exec chmod a+rw {} +

echo "Listo: $CARPETA ($(stat -c '%A %U:%G' "$CARPETA"))."
