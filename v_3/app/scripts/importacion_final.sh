#!/usr/bin/env bash
# IMPORTACIÓN FINAL: el día del cambio, pasa la base REAL de la v2 a la carpeta compartida de la caja
# instalada (/var/lib/sistema-ventas/ventas.db). Desde ahí la v3 es la oficial.
#
# - Con la v2 y la v3 CERRADAS (en todos los usuarios).
# - NUNCA reemplaza una base que ya exista: si ya hubo ventas en la v3, se perderían. Se niega.
# - Conserva de la base de desarrollo (datos/ventas_v3.db) lo que solo vive en la v3: permisos (con
#   DEFAULT), botones, códigos de caja y correcciones del catálogo.
# - Pone tienda.json (encabezado, logo y QR del ticket; carpeta de la v2 para las cámaras).
# - Deja todo escribible por todos los usuarios (SQLite crea la base con 644).
#
# Antes: instalar el .deb (crea la carpeta). Uso, desde v_3/app y SIN sudo:
#   ./scripts/importacion_final.sh
# Ensayo: CAJA_CARPETA=<otra carpeta> CAJA_ENSAYO=1 (con otra carpeta, permite la v2 abierta: solo la
# lee, en una copia de solo lectura).
set -euo pipefail

APP="$(cd "$(dirname "$0")/.." && pwd)"
CARPETA="${CAJA_CARPETA:-/var/lib/sistema-ventas}"
BASE="$CARPETA/ventas.db"
# De dónde se conservan permisos, botones, códigos de caja y correcciones: la base de la v3 que se
# venía usando. `cambio_v2_a_v3.sh` pasa la que estaba instalada en la carpeta compartida.
CONSERVAR="${CAJA_CONSERVAR:-$APP/datos/ventas_v3.db}"
COPIA="$APP/datos/ventas_copia.db"

falla() { echo "ALTO: $*" >&2; exit 1; }

ENSAYO=0
if [ "${CAJA_ENSAYO:-0}" = 1 ]; then
  [ "$CARPETA" != /var/lib/sistema-ventas ] || falla "El ensayo es solo en otra carpeta (CAJA_CARPETA)."
  ENSAYO=1
  echo "ENSAYO en $CARPETA (no es la carpeta de producción)."
fi
if [ "$ENSAYO" = 0 ]; then
  pgrep -x soffice.bin >/dev/null && falla "LibreOffice está abierto (la v2): ciérrala en todos los usuarios."
  pgrep -x caja >/dev/null && falla "Hay una caja v3 abierta: ciérrala en todos los usuarios."
fi
[ -d "$CARPETA" ] || falla "No existe $CARPETA: instala primero el paquete .deb."
[ -w "$CARPETA" ] || falla "No se puede escribir en $CARPETA."
[ -e "$BASE" ] && falla "Ya existe $BASE. Si la v3 ya se usó, tiene ventas: NO se reemplaza."
[ -f "$CONSERVAR" ] || falla "Falta $CONSERVAR (de ahí salen permisos, botones y códigos de caja)."

echo "1/4 Copia de la base real de la v2 (solo lectura)…"
python3 -I "$APP/scripts/copiar_base_real.py"

echo "2/4 Importación a $BASE (conservando permisos, botones, códigos de caja y correcciones)…"
(cd "$APP/../nucleo" && CARGO_BUILD_JOBS=2 nice -n 10 cargo run -q --release --bin importar_v2 -- "$COPIA" "$BASE.nueva" --conservar "$CONSERVAR")
mv "$BASE.nueva" "$BASE"

echo "3/4 tienda.json…"
python3 -I "$APP/scripts/configurar_tienda.py" "$HOME/sistema_ventas/v_2" "$CARPETA/tienda.json"

echo "4/4 Permisos para todos los usuarios…"
chmod a+rw "$BASE" "$CARPETA/tienda.json"

python3 -I - "$BASE" <<'PY'
import sqlite3, sys
c = sqlite3.connect(f"file:{sys.argv[1]}?mode=ro", uri=True)
print("Revisión:", c.execute("pragma integrity_check").fetchone()[0],
      "| ventas:", c.execute("select count(*) from ventas").fetchone()[0],
      "| usuarios con permisos:", c.execute("select count(distinct usuario_id) from permisos_usuario").fetchone()[0])
PY
echo "Listo. Abre la caja instalada para comprobar; la v2 ya no debe usarse para vender."
