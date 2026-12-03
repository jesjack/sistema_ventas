#!/usr/bin/env bash
# EL DÍA DEL CAMBIO: deja la v3 instalada como la caja oficial (plan en docs/CONTEXTO_SESION.md §8b).
#
#   v_3/app/scripts/cambio_v2_a_v3.sh
#
# Se corre como tu usuario (no con sudo): pide la contraseña solo para lo que la necesita.
# 1. Aparta la base de PRUEBA de /var/lib/sistema-ventas (no la borra: va a datos/prueba-instalada-*).
# 2. Importación final desde la v2 (importacion_final.sh), conservando los permisos, botones, códigos
#    de caja y correcciones de esa base de prueba: lo que se configuró en la caja instalada.
# 3. Quita el acceso directo de la v2 ("Abrir sistema ventas") de los escritorios de todos los
#    usuarios y de /etc/skel (los nuevos). La carpeta v_2 se queda: VER CÁMARAS usa su visor.
# 4. Quita las reglas udev viejas de /etc/udev/rules.d (las del paquete las reemplazan).
#
# Si algo falla después del cambio: LIBRETA, no la v2.
#
# Ensayo (no toca la carpeta de producción, los escritorios ni udev):
#   CAJA_ENSAYO=1 CAJA_CARPETA=/otra/carpeta scripts/cambio_v2_a_v3.sh
set -euo pipefail

APP="$(cd "$(dirname "$0")/.." && pwd)"
CARPETA="${CAJA_CARPETA:-/var/lib/sistema-ventas}"
ENSAYO="${CAJA_ENSAYO:-0}"
V2_LANZADOR='v_2/open_system.sh'
falla() { echo "ALTO: $*" >&2; exit 1; }

[ "$(id -u)" != 0 ] || falla "Córrelo como tu usuario, sin sudo (la importación usa tu instalación de Rust)."
if [ "$ENSAYO" = 1 ]; then
  [ "$CARPETA" != /var/lib/sistema-ventas ] || falla "El ensayo es solo en otra carpeta (CAJA_CARPETA)."
  echo "ENSAYO en $CARPETA: no se tocan los escritorios ni udev."
else
  [ "$CARPETA" = /var/lib/sistema-ventas ] || falla "CAJA_CARPETA solo vale con CAJA_ENSAYO=1."
  command -v caja >/dev/null || falla "La caja v3 no está instalada (paquete .deb)."
  if pgrep -x soffice.bin >/dev/null; then falla "LibreOffice está abierto (la v2): ciérrala en todos los usuarios."; fi
  if pgrep -x caja >/dev/null; then falla "Hay una caja v3 abierta: ciérrala en todos los usuarios."; fi
fi

echo "Esto deja la v3 como la caja oficial:"
echo "  - aparta la base de prueba de $CARPETA (a $APP/datos/prueba-instalada-*),"
echo "  - importa las ventas de la v2 conservando la configuración de la caja instalada,"
echo "  - quita el acceso directo de la v2 de todos los escritorios y las reglas udev viejas."
read -r -p "Escribe CAMBIAR para seguir: " respuesta
[ "$respuesta" = CAMBIAR ] || falla "Cancelado; no se tocó nada."

echo "== 1/4 Base de prueba aparte"
CONSERVAR="$APP/datos/ventas_v3.db"
if [ -e "$CARPETA/ventas.db" ]; then
  APARTE="${CAJA_APARTE:-$APP/datos/prueba-instalada-$(date +%Y-%m-%d-%H%M)}"
  mkdir -p "$APARTE"
  for f in "$CARPETA"/ventas.db "$CARPETA"/ventas.db-* "$CARPETA"/tienda.json "$CARPETA"/respaldos; do
    if [ -e "$f" ]; then mv "$f" "$APARTE/"; fi
  done
  CONSERVAR="$APARTE/ventas.db"
  echo "   En $APARTE; la configuración se conserva de ahí."
else
  echo "   No había base en $CARPETA; la configuración se conserva de la de desarrollo."
fi

echo "== 2/4 Importación final"
CAJA_CONSERVAR="$CONSERVAR" CAJA_CARPETA="$CARPETA" CAJA_ENSAYO="$ENSAYO" "$APP/scripts/importacion_final.sh"

if [ "$ENSAYO" = 1 ]; then
  echo "ENSAYO terminado: no se quitaron accesos directos ni reglas udev."
  exit 0
fi

echo "== 3/4 y 4/4 Acceso directo de la v2 y reglas udev viejas (pide tu contraseña)"
sudo bash -s "$V2_LANZADOR" <<'ROOT'
set -euo pipefail
lanzador="$1"
quitados=0
for carpeta in /etc/skel/Escritorio /etc/skel/Desktop /home/*/Escritorio /home/*/Desktop; do
  [ -d "$carpeta" ] || continue
  for f in "$carpeta"/*.desktop; do
    [ -f "$f" ] || continue
    if grep -q "^Exec=.*$lanzador" "$f"; then rm -f "$f"; echo "   quitado: $f"; quitados=$((quitados + 1)); fi
  done
done
echo "   Accesos directos de la v2 quitados: $quitados"
for r in /etc/udev/rules.d/70-escaner-caja.rules /etc/udev/rules.d/70-impresoras-caja.rules; do
  if [ -e "$r" ]; then rm -f "$r"; echo "   quitada: $r"; fi
done
udevadm control --reload && udevadm trigger
ROOT

echo
echo "Listo. La caja oficial es \"Sistema de ventas\". Ábrela y comprueba una venta."
echo "La v2 sigue instalada solo por el visor de cámaras: no se usa para vender."
