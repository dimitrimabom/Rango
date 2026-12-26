#!/bin/sh
# Compile Rango et fabrique son installateur : sh setup/construire.sh
set -e
cd "$(dirname "$0")/.."
moi=$(cygpath -w "$HOME")
# sans ces chemins remplacés, le programme contiendrait le nom du dossier personnel
export CARGO_ENCODED_RUSTFLAGS="$(printf -- '-C\037target-feature=+crt-static\037--remap-path-prefix\037%s=home\037--remap-path-prefix\037%s\\.cargo\\registry\\src=crates\037--remap-path-prefix\037%s=rango' "$moi" "$moi" "$(cygpath -w "$PWD")")"
cargo build --release --locked -j 5
cargo build --release --locked -j 5 --target i686-pc-windows-msvc # 32 bits (rustup target add i686-pc-windows-msvc)
if grep -qaiE "Users.{1,2}$(basename "$moi")" target/release/rango.exe target/i686-pc-windows-msvc/release/rango.exe; then echo "Le programme contient le nom du dossier personnel" >&2; exit 1; fi
iscc="$LOCALAPPDATA/Programs/Inno Setup 6/ISCC.exe"
[ -f "$iscc" ] || iscc="/c/Program Files (x86)/Inno Setup 6/ISCC.exe"
for bits in "" 64 32; do "$iscc" //Q "//DBits=$bits" "$(cygpath -w setup/rango.iss)"; done
cd setup/Output && sha256sum Rango-Setup*.exe
