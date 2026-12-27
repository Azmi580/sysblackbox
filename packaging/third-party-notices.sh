#!/usr/bin/env bash
# Programa gömülen (statik bağlanan) Rust paketlerinin lisans bildirimlerini stdout'a yazar.
#
#   packaging/third-party-notices.sh CARGO_PAKETİ...
#
# Ağa çıkmaz: liste Cargo.lock'tan, metinler cargo'nun indirdiği kaynaklardan alınır. Lisans dosyası bulunamayan
# paket hatadır; eksik bildirimle paket üretilmesin.
set -euo pipefail
export LC_ALL=C.UTF-8
hata() { echo "HATA: $*" >&2; exit 1; }
(($#)) || hata "cargo paketi verilmedi"

KOK=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
GECICI=$(mktemp -d)
trap 'rm -rf "$GECICI"' EXIT

# no-proc-macro: yalnız derleme sırasında çalışan makrolar programa girmez.
(cd "$KOK" && cargo tree --offline --locked -e normal,no-proc-macro --prefix none \
    --format '{p}|{l}|{r}' "${@/#/--package=}") | sed -e 's/ (\*)$//' -e '/ (\//d' -e '/^$/d' | sort -u >"$GECICI/liste"

# Aynı metin bir kez yazılır, hangi paketlere ait olduğu başına eklenir.
mkdir "$GECICI/metin"
ekle() { # paket-adı dosya
    local ozet
    ozet=$(tr -d '\r' <"$2" | sha256sum | cut -d' ' -f1)
    [[ -f $GECICI/metin/$ozet ]] || tr -d '\r' <"$2" >"$GECICI/metin/$ozet"
    printf '%s\n' "$1" >>"$GECICI/metin/$ozet.adlar"
}
while IFS='|' read -r ad _; do
    bulundu=
    for d in "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/"${ad/ v/-}"; do
        while IFS= read -r -d '' f; do
            ekle "$ad" "$f"
            bulundu=1
        done < <(find "$d" -maxdepth 1 -type f \( -iname 'licen[sc]e*' -o -iname 'unlicense*' -o -iname 'copying*' \
            -o -iname 'copyright*' -o -iname 'notice*' \) -print0 2>/dev/null | sort -z)
        [[ -z $bulundu ]] || break
    done
    [[ -n $bulundu ]] || hata "$ad için lisans dosyası yok"
done <"$GECICI/liste"

# Rust'ın standart kitaplığı da programa gömülür. Yeri kurulum biçimine göre değişir: rustup veya Ubuntu paketi.
kok=$(rustc --print sysroot)
surum=$(rustc --version | cut -d' ' -f2)
rust="Rust standard library $surum"
bulundu=
for f in "$kok"/share/doc/rust*/COPYRIGHT-library.html; do
    [[ -f $f ]] || continue
    # Etiketler atılır, geriye lisans metinleri kalır.
    sed -e 's/<[^>]*>//g' -e 's/&lt;/</g; s/&gt;/>/g; s/&quot;/"/g; s/&#\(39\|x27\);/'"'"'/g; s/&amp;/\&/g' "$f" |
        cat -s >"$GECICI/rust.txt"
    ekle "$rust" "$GECICI/rust.txt"
    bulundu=1
done
for f in "$kok"/share/doc/rust*/{COPYRIGHT,LICENSE-MIT,LICENSE-APACHE} \
    "/usr/share/doc/libstd-rust-${surum%.*}-dev/copyright" /usr/share/doc/libstd-rust-dev/copyright; do
    [[ -f $f ]] || continue
    ekle "$rust" "$f"
    bulundu=1
done
[[ -n $bulundu ]] || hata "Rust standart kitaplığının lisans dosyası bulunamadı"

cat <<S
THIRD-PARTY NOTICES

sysblackbox is licensed under GPL-3.0-or-later. The programs in this package are
statically linked with the Rust crates listed below, which keep their own licenses.

S
awk -F'|' '{printf "- %s: %s%s\n", $1, $2, ($3 == "" ? "" : ", " $3)}' "$GECICI/liste"
echo "- $rust: MIT OR Apache-2.0, https://github.com/rust-lang/rust"
cd "$GECICI/metin"
for m in $(for a in *.adlar; do printf '%s\t%s\n' "$(head -1 "$a")" "${a%.adlar}"; done | sort | cut -f2); do
    printf '\n%s\n' "================================================================================"
    sort -u "$m.adlar"
    printf '%s\n\n' "--------------------------------------------------------------------------------"
    cat "$m"
done
