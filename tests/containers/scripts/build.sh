#!/usr/bin/env bash
# Derleme konteynerinde çalışır: workspace derlemesi, birim testleri, .deb.
set -uo pipefail
. /scripts/common.sh
export CARGO_HOME=/onbellek/cargo CARGO_NET_RETRY=10
mkdir -p "$CARGO_HOME"; chown "$KULLANICI": /onbellek "$CARGO_HOME"
K=/home/$KULLANICI/kaynak
kaynak_ac "$K"
cd "$K" || exit 1
HARIC=()
[[ -e /etc/deneme-gtk4-yok ]] && HARIC=(--exclude sysblackbox)
kaydet rust bilgi "$(cargo --version | cut -d' ' -f2), $(cat /etc/deneme-rust)"

if [[ ${#HARIC[@]} -eq 0 ]]; then kapsam=workspace; else kapsam="penceresiz (GTK4 yok)"; fi
adim "derleme: $kapsam" derleme yetkisiz cargo build --workspace "${HARIC[@]}" --all-features --locked -j2 || exit 1
adim "birim testleri" testler yetkisiz timeout 900 cargo test --workspace "${HARIC[@]}" --all-features --locked --no-fail-fast -j2
kaydet "test sayısı" bilgi "$(awk '/^test result:/{g+=$4; k+=$6; a+=$8}
    END{printf "%d geçti, %d kaldı, %d atlandı", g, k, a}' "$CIKTI/testler.log")"

SECENEK=()
[[ ${#HARIC[@]} -eq 0 ]] || SECENEK=(--penceresiz)
adim ".deb üretimi ve check-deb.sh ${SECENEK[*]}" paket yetkisiz env CARGO_BUILD_JOBS=2 packaging/build-deb.sh "${SECENEK[@]}"
cp target/paket/*.deb target/paket/SHA256SUMS "$CIKTI/" 2>/dev/null
exit 0
