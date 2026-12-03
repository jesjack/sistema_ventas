#!/usr/bin/env bash
# Copia las credenciales del DVR (DVR_HOST, DVR_USER, DVR_PASSWORD) del .env de la v2 a
# /var/lib/sistema-ventas/dvr.env, donde las lee la caja de cualquier usuario (decidido 2026-12-03).
# No muestra ningún valor. El archivo nunca va al repositorio.
set -euo pipefail
ORIGEN="${1:-$HOME/sistema_ventas/v_2/.env}"
DESTINO="${2:-/var/lib/sistema-ventas/dvr.env}"
[ -r "$ORIGEN" ] || { echo "No se puede leer $ORIGEN" >&2; exit 1; }
[ -e "$DESTINO" ] && { echo "Ya existe $DESTINO; no se reemplaza." >&2; exit 1; }
for clave in DVR_HOST DVR_USER DVR_PASSWORD; do
  grep -q "^[[:space:]]*$clave[[:space:]]*=" "$ORIGEN" || { echo "Falta $clave en $ORIGEN" >&2; exit 1; }
done
umask 022
{
  echo "# Credenciales del DVR para la caja v3 (copiadas de la v2 el $(date +%F))."
  grep -E "^[[:space:]]*(DVR_HOST|DVR_USER|DVR_PASSWORD)[[:space:]]*=" "$ORIGEN"
} > "$DESTINO.tmp"
chmod 0644 "$DESTINO.tmp"
mv "$DESTINO.tmp" "$DESTINO"
echo "Listo: $DESTINO (3 claves, legible por la caja de cualquier usuario)."
