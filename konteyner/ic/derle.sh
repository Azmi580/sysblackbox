#!/usr/bin/env bash
# Derleme konteynerinde çalışır: workspace derlemesi, birim testleri, .deb.
set -uo pipefail
. /ic/ortak.sh
export CARGO_HOME=/onbellek/cargo CARGO_NET_RETRY=10
mkdir -p "$CARGO_HOME"; chown "$KULLANICI": /onbellek "$CARGO_HOME"
K=/home/$KULLANICI/kaynak
kaynak_ac "$K"
cd "$K" || exit 1
HARIC=()
[[ -e /etc/deneme-gtk4-yok ]] && HARIC=(--exclude sistem-paneli)
kaydet rust bilgi "$(cargo --version | cut -d' ' -f2), $(cat /etc/deneme-rust)"

if [[ ${#HARIC[@]} -eq 0 ]]; then kapsam=workspace; else kapsam="penceresiz (GTK4 yok)"; fi
adim "derleme: $kapsam" derleme yetkisiz cargo build --workspace "${HARIC[@]}" --all-features --locked -j2 || exit 1
adim "birim testleri" testler yetkisiz timeout 900 cargo test --workspace "${HARIC[@]}" --all-features --locked --no-fail-fast -j2
kaydet "test sayısı" bilgi "$(awk '/^test result:/{g+=$4; k+=$6; a+=$8}
    END{printf "%d geçti, %d kaldı, %d atlandı", g, k, a}' "$CIKTI/testler.log")"

if [[ ${#HARIC[@]} -eq 0 ]]; then
    adim ".deb üretimi ve denetle.sh" paket yetkisiz env CARGO_BUILD_JOBS=2 paketleme/deb-olustur.sh
    cp target/paket/*.deb "$CIKTI/" 2>/dev/null
else
    kaydet ".deb üretimi ve denetle.sh" yapılmadı "pencere derlenemiyor"
    adim "ajan --bir-kez (derleme konteynerinde)" bir-kez yetkisiz target/debug/sistem-paneli-ajan --bir-kez
fi
exit 0
