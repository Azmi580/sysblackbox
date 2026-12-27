#!/usr/bin/env bash
# Hazır paketleri kurmadan denetler: packaging/check-deb.sh PAKET.deb...
# İsteğe bağlı paketler ana pakete bağlıdır; bağımlılık sınaması için ana paketle birlikte verilir.
# Kurulu olmayan araç atlanır ve atlandığı yazılır.
set -uo pipefail
export LC_ALL=C.UTF-8

(($#)) || { echo "Kullanım: check-deb.sh PAKET.deb..." >&2; exit 2; }
for d in "$@"; do [[ -f $d ]] || { echo "dosya yok: $d" >&2; exit 2; }; done
GECICI=$(mktemp -d) || exit 1
trap 'rm -rf "$GECICI"' EXIT
SORUN=0

sorun() { echo "SORUN: $*"; SORUN=1; }
baslik() { printf '\n== %s\n' "$*"; }
var() { command -v "$1" >/dev/null || { echo "atlandı: $1 kurulu değil"; return 1; }; }

paket_denetle() { # deb
    local deb=$1 ad kok liste izinli b k m cikti
    ad=$(dpkg-deb -f "$deb" Package) || { sorun "paket okunamıyor: $deb"; return; }
    kok=$GECICI/$ad liste=$GECICI/$ad.liste
    mkdir "$kok" 2>/dev/null || { sorun "$ad iki kez verildi"; return; }

    baslik "$ad: paket bilgisi"
    dpkg-deb -I "$deb"
    baslik "$ad: içerik"
    dpkg-deb -c "$deb" | tee "$liste"

    # Pakette bulunabilecek dosyalar. Bağlantı, setuid ve herkese yazma izni hiçbirinde yok.
    izinli='-rw-r--r-- .* \./usr/share/.*'
    case $ad in
        sysblackbox) izinli+='|-rwxr-xr-x .* \./usr/bin/sysblackbox(-agent)?' ;;
        sysblackbox-ros)
            izinli+='|-rwxr-xr-x .* \./usr/lib/sysblackbox/ros/start\.sh'
            izinli+='|-rw-r--r-- .* \./usr/lib/sysblackbox/ros/(common|ros1|ros2)/[a-z0-9_]+\.(py|yaml)' ;;
        *) sorun "bilinmeyen paket: $ad" ;;
    esac

    baslik "$ad: izin, sahiplik, betikler"
    grep -vE '^[^ ]+ root/root ' "$liste" && sorun "root'a ait olmayan dosya var"
    grep -vE "^(drwxr-xr-x .*/|$izinli)\$" "$liste" && sorun "beklenmeyen izin, tür veya yer"
    dpkg-deb -x "$deb" "$kok" && dpkg-deb -e "$deb" "$kok/DEBIAN" || { sorun "paket açılamadı"; return; }
    b=$(cd "$kok/DEBIAN" && find . -type f ! -name control ! -name md5sums -printf '%P\n' | sort | xargs)
    [[ -z $b ]] || sorun "kurulum betiği olmamalı: '$b'"
    find "$kok" \( -path '*autostart*' -o -name tests -o -name __pycache__ -o -name '*.pyc' \) | grep . &&
        sorun "pakete girmemesi gereken dosya"
    (cd "$kok" && md5sum --quiet -c DEBIAN/md5sums) || sorun "md5sums tutmuyor"
    grep -rlIE '@[A-Z_]+@' "$kok" && sorun "doldurulmamış şablon"
    # /home/ ile başlayan her yol değil, yalnız derleme klasörü izleri aranır.
    grep -rlaE "${HOME%/}/|/home/[^/ ]+/[^ ]*(\.cargo|crates|registry|target)/" "$kok" && sorun "gömülü ev yolu; bu paket yayınlanmaz"
    echo "bakıldı"

    if compgen -G "$kok/usr/share/applications/*.desktop" >/dev/null; then
        baslik "$ad: desktop-file-validate"
        if var desktop-file-validate; then
            desktop-file-validate "$kok"/usr/share/applications/*.desktop && echo "temiz" || sorun ".desktop hatalı"
        fi
    fi
    if [[ -d $kok/usr/share/metainfo ]]; then
        baslik "$ad: appstreamcli"
        if var appstreamcli; then
            appstreamcli validate --no-net --pedantic --explain "$kok"/usr/share/metainfo/*.xml ||
                echo "UYARI: appstreamcli geçmedi"
        fi
    fi
    if [[ -d $kok/usr/share/man ]]; then
        baslik "$ad: man sayfaları"
        if var man; then
            for m in "$kok"/usr/share/man/man1/*.gz; do
                cikti=$(man --warnings -l "$m" 2>&1 >/dev/null)
                [[ -z $cikti ]] && echo "${m##*/}: temiz" || sorun "${m##*/}: $cikti"
            done
        fi
    fi
    if [[ $ad != sysblackbox-ros ]]; then # ROS köprüsüne üçüncü taraf kod gömülmez.
        baslik "$ad: üçüncü taraf lisans bildirimleri"
        b=$kok/usr/share/doc/$ad/THIRD-PARTY-NOTICES.gz
        if ! gzip -t "$b" 2>/dev/null; then sorun "THIRD-PARTY-NOTICES.gz yok ya da bozuk"
        elif ! zcat "$b" | grep -c '^Rust standard library' >/dev/null; then sorun "bildirimler eksik"
        elif zcat "$b" | grep -nE '/(home|root)/'; then sorun "bildirimlerde derleyenin klasörü var"
        else echo "$(zcat "$b" | grep -cE '^- ') bileşen"; fi
    fi
    if [[ -d $kok/usr/lib/sysblackbox ]]; then
        baslik "$ad: Python ve kabuk sözdizimi"
        k=$kok/usr/lib/sysblackbox/ros
        sh -n "$k/start.sh" || sorun "start.sh bozuk"
        for m in common/__init__.py common/defaults.yaml ros1/bridge.py ros2/bridge.py; do
            [[ -f $k/$m ]] || sorun "$m pakette yok"
        done
        if var python3; then
            python3 -I -c 'import ast, sys
for y in sys.argv[1:]: ast.parse(open(y, encoding="utf-8").read(), y, feature_version=(3, 8))' \
                "$k"/*/*.py && echo "temiz" || sorun "Python 3.8 sözdizimine uymuyor"
        fi
    fi
    baslik "$ad: lintian"
    var lintian && { lintian "$deb" || echo "UYARI: lintian hata buldu"; }
}

DEBLER=()
for d in "$@"; do
    paket_denetle "$d"
    DEBLER+=("$(realpath "$d")")
done

baslik "paketler arasında çakışan dosya"
awk '$1 !~ /^d/ {print $6}' "$GECICI"/*.liste | sort | uniq -d | grep . && sorun "aynı dosya birden çok pakette" || echo "yok"

baslik "bağımlılık çözümü (kurmadan)"
if ! compgen -G "/var/lib/apt/lists/*_Packages*" >/dev/null; then
    echo "atlandı: apt paket listesi yok (sudo apt update)"
elif var apt-get; then
    apt-get install --simulate "${DEBLER[@]}" || sorun "bağımlılıklar çözülmüyor"
fi

echo
if ((SORUN)); then echo "Denetim: sorun var"; else echo "Denetim: sorun yok (UYARI ve atlandı satırlarına bak)"; fi
exit "$SORUN"
