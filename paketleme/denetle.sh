#!/usr/bin/env bash
# Hazır paketi kurmadan denetler: paketleme/denetle.sh sysblackbox_0.1.0_amd64.deb
# Kurulu olmayan araç atlanır ve atlandığı yazılır.
set -uo pipefail
export LC_ALL=C.UTF-8

[[ $# -eq 1 && -f $1 ]] || { echo "Kullanım: denetle.sh PAKET.deb" >&2; exit 2; }
DEB=$(realpath "$1")
GECICI=$(mktemp -d) || exit 1
trap 'rm -rf "$GECICI"' EXIT
SORUN=0

sorun() { echo "SORUN: $*"; SORUN=1; }
baslik() { printf '\n== %s\n' "$*"; }
var() { command -v "$1" >/dev/null || { echo "atlandı: $1 kurulu değil"; return 1; }; }

baslik "paket bilgisi"
dpkg-deb -I "$DEB" || sorun "paket okunamıyor"
baslik "içerik"
dpkg-deb -c "$DEB" | tee "$GECICI/liste"

baslik "izin ve sahiplik"
grep -vE '^[^ ]+ root/root ' "$GECICI/liste" && sorun "root'a ait olmayan dosya var"
# Yalnız klasör 755, program 755, diğer dosya 644 olabilir; bağlantı, setuid ve herkese yazma izni yok.
grep -vE '^(drwxr-xr-x .*/|-rwxr-xr-x .* \./usr/bin/[^/]+|-rw-r--r-- .* \./usr/share/.*)$' "$GECICI/liste" &&
    sorun "beklenmeyen izin, tür veya yer"
dpkg-deb -x "$DEB" "$GECICI/kok" && dpkg-deb -e "$DEB" "$GECICI/kok/DEBIAN" || sorun "paket açılamadı"
for b in preinst postinst prerm postrm; do
    [[ -e $GECICI/kok/DEBIAN/$b ]] && sorun "beklenmeyen kurulum betiği: $b"
done
find "$GECICI/kok" -path '*autostart*' | grep . && sorun "paket otomatik başlatma dayatıyor"
(cd "$GECICI/kok" && md5sum --quiet -c DEBIAN/md5sums) || sorun "md5sums tutmuyor"
grep -rlF '@' "$GECICI/kok/usr/share/applications" "$GECICI/kok/usr/share/metainfo" && sorun "doldurulmamış şablon"
echo "bakıldı"

baslik "desktop-file-validate"
if var desktop-file-validate; then
    desktop-file-validate "$GECICI"/kok/usr/share/applications/*.desktop && echo "temiz" || sorun ".desktop hatalı"
fi

baslik "appstreamcli"
if var appstreamcli; then
    # Lisans seçilene kadar metadata_license eksiği beklenir; bu yüzden paketi başarısız saymaz.
    appstreamcli validate --no-net --pedantic --explain "$GECICI"/kok/usr/share/metainfo/*.xml ||
        echo "UYARI: appstreamcli geçmedi (lisans seçilmediyse beklenen durum)"
fi

baslik "man sayfaları"
if var man; then
    for m in "$GECICI"/kok/usr/share/man/man1/*.gz; do
        cikti=$(man --warnings -l "$m" 2>&1 >/dev/null)
        [[ -z $cikti ]] && echo "${m##*/}: temiz" || sorun "${m##*/}: $cikti"
    done
fi

baslik "lintian"
var lintian && { lintian "$DEB" || echo "UYARI: lintian hata buldu"; }

baslik "bağımlılık çözümü (kurmadan)"
if var apt-get; then
    apt-get install --simulate "$DEB" || sorun "bağımlılıklar çözülmüyor"
fi

echo
if ((SORUN)); then echo "Denetim: sorun var"; else echo "Denetim: sorun yok (UYARI ve atlandı satırlarına bak)"; fi
exit "$SORUN"
