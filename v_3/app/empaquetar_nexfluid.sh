#!/usr/bin/env bash
# Lleva a la caja lo que haya en la rama de NexFluid de la caja (ver CONTEXTO_SESION.md §5):
# compila, empaqueta foundation/core/components/react como 0.9.0-caja.N desde una copia temporal
# (nunca `npm version` dentro del repo de NexFluid), reemplaza los .tgz de vendor/, instala y
# BORRA LA CACHÉ DE VITE: sin eso, la app sigue sirviendo la versión anterior (pasó el 2026-11-26).
#
# Uso: ./empaquetar_nexfluid.sh            (usa ~/nexfluid, rama jesjack/feat/caja-v3)
#      NEXFLUID=/otra/ruta ./empaquetar_nexfluid.sh
# Después: reiniciar `npm run tauri dev`.
set -euo pipefail

APP="$(cd "$(dirname "$0")" && pwd)"
NEXFLUID="${NEXFLUID:-$HOME/nexfluid}"
RAMA="jesjack/feat/caja-v3"
VENDOR="$APP/vendor"

# Versión empaquetada hoy (p. ej. 0.9.0-caja.26) y la siguiente: la base es la de NexFluid
# (packages/react/package.json) y el número caja.N sigue subiendo aunque cambie la base.
actual="$(grep -o 'nexfluid-react-[^"]*\.tgz' "$APP/package.json" | head -1 | sed 's/^nexfluid-react-//; s/\.tgz$//')"
[ -n "$actual" ] || { echo "No encontré la versión de @nexfluid/react en package.json" >&2; exit 1; }
n="${actual##*caja.}"
base="$(node -p "require('$NEXFLUID/packages/react/package.json').version")"
siguiente="$base-caja.$((n + 1))"
echo "NexFluid: $actual -> $siguiente (rama $RAMA)"

cd "$NEXFLUID"
[ "$(git branch --show-current)" = "$RAMA" ] || { echo "NexFluid no está en $RAMA" >&2; exit 1; }
[ -z "$(git status --porcelain -- packages)" ] || { echo "NexFluid tiene cambios sin guardar en packages/" >&2; exit 1; }
nice -n 10 npm run build:lib >/dev/null

PAQUETES="foundation core components sheets react"
temporal="$(mktemp -d)"
trap 'rm -rf "$temporal"' EXIT
for p in $PAQUETES; do
  mkdir -p "$temporal/$p"
  cp -r "packages/$p/package.json" "packages/$p/dist" "$temporal/$p/"
  for extra in README.md LICENSE; do [ -f "packages/$p/$extra" ] && cp "packages/$p/$extra" "$temporal/$p/"; done
  (cd "$temporal/$p" && node -e "const fs=require('fs');const p=JSON.parse(fs.readFileSync('package.json'));p.version='$siguiente';fs.writeFileSync('package.json',JSON.stringify(p,null,2)+'\n')" \
    && npm pack -q --pack-destination "$VENDOR" >/dev/null)
done

cd "$APP"
rm -f "$VENDOR"/nexfluid-*-"$actual".tgz
# Cada paquete: dependencia file:vendor/... y override (se piden entre sí con versión exacta).
node -e "
const fs=require('fs');const p=JSON.parse(fs.readFileSync('package.json'));
for (const n of '$PAQUETES'.split(' ')) {
  p.dependencies['@nexfluid/'+n]='file:vendor/nexfluid-'+n+'-$siguiente.tgz';
  if (n!=='react') p.overrides['@nexfluid/'+n]='\$@nexfluid/'+n;
}
fs.writeFileSync('package.json',JSON.stringify(p,null,2)+'\n');"
nice -n 10 npm install >/dev/null
rm -rf node_modules/.vite
echo "Listo: $siguiente instalado y caché de Vite borrada. Reinicia la app (npm run tauri dev)."
