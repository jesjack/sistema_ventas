#!/usr/bin/env bash
# Publica una versión de la caja como Release de GitHub, para el botón "Buscar actualización"
# del panel de Desarrollador (ver src-tauri/src/actualizador.rs).
#
#   scripts/publicar_version.sh 0.1.1 "Qué cambió (se ve en la caja antes de instalar)"
#
# 1. Pone la versión en tauri.conf.json y Cargo.toml y compila el .deb.
# 2. Revisa que el paquete no lleve datos de la tienda.
# 3. Commit "Caja X.Y.Z", etiqueta caja-vX.Y.Z, push de la rama v3 y la etiqueta.
# 4. Crea la Release con el .deb y su suma SHA-256 (la caja la comprueba antes de instalar).
#
# El repositorio es PÚBLICO: el .deb queda a la vista de cualquiera. No lleva datos (base,
# tienda.json, respaldos): esos viven en /var/lib/sistema-ventas, fuera del paquete.
set -euo pipefail

VERSION="${1:-}"
NOTAS="${2:-}"
# X.Y.Z o X.Y.Z-alpha.N / -beta.N / -rc.N (pre-lanzamiento: va antes que la X.Y.Z estable). Solo de
# la generación 3 (la caja no instala sola una 4.x, ver actualizador.rs). La 0.x quedó para la de
# transición (0.1.12: la que enseña al actualizador las versiones con guion, visible para la 0.1.11);
# publicada una 3.x, "debe ser mayor que la actual" impide volver a 0.x.
[[ "$VERSION" =~ ^(0|3)\.[0-9]+\.[0-9]+(-(alpha|beta|rc)\.[0-9]+)?$ ]] || { echo "Uso: $0 3.Y.Z[-beta.N] \"notas\"" >&2; exit 1; }
[ -n "$NOTAS" ] || { echo "Escribe qué cambió (segundo argumento): se muestra en la caja antes de instalar." >&2; exit 1; }

APP="$(cd "$(dirname "$0")/.." && pwd)"
cd "$APP"
[ "$(git branch --show-current)" = "v3" ] || { echo "Publica desde la rama v3." >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "Hay cambios sin guardar: haz commit primero." >&2; git status --short >&2; exit 1; }
ETIQUETA="caja-v$VERSION"
git rev-parse -q --verify "refs/tags/$ETIQUETA" >/dev/null && { echo "Ya existe la etiqueta $ETIQUETA." >&2; exit 1; }
ACTUAL="$(node -p "require('./src-tauri/tauri.conf.json').version")"
node -e "
// Versionado semántico: números, y la pre-lanzamiento antes que la estable (como actualizador.rs).
const leer=v=>{const [b,p]=v.split('-');return {n:b.split('.').map(Number),p:p?p.split('.'):[]}};
const id=(x,y)=>{const nx=/^[0-9]+$/.test(x),ny=/^[0-9]+$/.test(y);if(nx&&ny)return Number(x)-Number(y);if(nx)return -1;if(ny)return 1;return x<y?-1:x>y?1:0};
const cmp=(a,b)=>{for(let i=0;i<3;i++){if(a.n[i]!==b.n[i])return a.n[i]-b.n[i]}
 if(!a.p.length||!b.p.length)return (a.p.length?-1:0)-(b.p.length?-1:0);
 for(let i=0;i<Math.min(a.p.length,b.p.length);i++){const c=id(a.p[i],b.p[i]);if(c)return c}return a.p.length-b.p.length};
if(cmp(leer(process.argv[1]),leer(process.argv[2]))>0)process.exit(0);
console.error('La versión '+process.argv[1]+' debe ser mayor que la actual ('+process.argv[2]+').'); process.exit(1);
" "$VERSION" "$ACTUAL"

echo "== Versión $ACTUAL -> $VERSION"
node -e "const fs=require('fs');const f='src-tauri/tauri.conf.json';const c=JSON.parse(fs.readFileSync(f));c.version='$VERSION';fs.writeFileSync(f,JSON.stringify(c,null,2)+'\n')"
sed -i "0,/^version = \".*\"/s//version = \"$VERSION\"/" src-tauri/Cargo.toml

echo "== Compilando el .deb (tarda)"
source "$HOME/.cargo/env" 2>/dev/null || true
CARGO_BUILD_JOBS=2 nice -n 10 npm run tauri build >/dev/null
DEB="src-tauri/target/release/bundle/deb/Sistema de ventas_${VERSION}_amd64.deb"
[ -f "$DEB" ] || { echo "No apareció $DEB" >&2; exit 1; }

echo "== Revisando el contenido del paquete"
if dpkg-deb -c "$DEB" | grep -Ei 'datos/|\.db$|tienda\.json|respaldos|\.env'; then
  echo "El paquete lleva archivos que no debe. No se publica." >&2; exit 1
fi

SALIDA="$(mktemp -d)"
trap 'rm -rf "$SALIDA"' EXIT
NOMBRE="sistema-de-ventas_${VERSION}_amd64.deb"
cp "$DEB" "$SALIDA/$NOMBRE"
(cd "$SALIDA" && sha256sum "$NOMBRE" > "$NOMBRE.sha256")

echo "== Commit, etiqueta y push"
git add src-tauri/tauri.conf.json src-tauri/Cargo.toml src-tauri/Cargo.lock
git commit -q -m "Caja $VERSION"
git tag -a "$ETIQUETA" -m "Caja $VERSION"
git push -q origin v3 "$ETIQUETA"

echo "== Release en GitHub"
REPO="$(git remote get-url origin | sed -E 's#.*github\.com[:/]##; s#\.git$##')"
gh release create "$ETIQUETA" -R "$REPO" --title "Caja $VERSION" --notes "$NOTAS" \
  "$SALIDA/$NOMBRE" "$SALIDA/$NOMBRE.sha256"
echo "Listo: $ETIQUETA publicada. En la tienda: Desarrollador → Buscar actualización."
echo "(El .deb también quedó en $APP/$DEB para instalarlo aquí mismo.)"
