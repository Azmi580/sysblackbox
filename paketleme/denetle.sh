#!/usr/bin/env bash
# Hazır paketleri kurmadan denetler: paketleme/denetle.sh PAKET.deb...
# İsteğe bağlı paketler ana pakete bağlıdır; bağımlılık sınaması için ana paketle birlikte verilir.
# Kurulu olmayan araç atlanır ve atlandığı yazılır.
set -uo pipefail
export LC_ALL=C.UTF-8

(($#)) || { echo "Kullanım: denetle.sh PAKET.deb..." >&2; exit 2; }
for d in "$@"; do [[ -f $d ]] || { echo "dosya yok: $d" >&2; exit 2; }; done
GECICI=$(mktemp -d) || exit 1
trap 'rm -rf "$GECICI"' EXIT
SORUN=0

sorun() { echo "SORUN: $*"; SORUN=1; }
baslik() { printf '\n== %s\n' "$*"; }
var() { command -v "$1" >/dev/null || { echo "atlandı: $1 kurulu değil"; return 1; }; }

paket_denetle() { # deb
    local deb=$1 ad kok liste izinli betikler b m cikti
    ad=$(dpkg-deb -f "$deb" Package) || { sorun "paket okunamıyor: $deb"; return; }
    kok=$GECICI/$ad liste=$GECICI/$ad.liste
    mkdir "$kok" 2>/dev/null || { sorun "$ad iki kez verildi"; return; }

    baslik "$ad: paket bilgisi"
    dpkg-deb -I "$deb"
    baslik "$ad: içerik"
    dpkg-deb -c "$deb" | tee "$liste"

    # Pakette bulunabilecek dosyalar. Bağlantı, setuid ve herkese yazma izni hiçbirinde yok.
    izinli='-rw-r--r-- .* \./usr/share/.*' betikler=
    case $ad in
        sysblackbox) izinli+='|-rwxr-xr-x .* \./usr/bin/sysblackbox(-agent)?' ;;
        sysblackbox-ros)
            izinli+='|-rwxr-xr-x .* \./usr/lib/sysblackbox/ros1?/baslat\.sh'
            izinli+='|-rw-r--r-- .* \./usr/lib/sysblackbox/ros1?/[a-z0-9_]+\.(py|yaml)' ;;
        sysblackbox-watt)
            izinli+='|-rwxr-xr-x .* \./usr/libexec/sysblackbox-watt'
            izinli+='|-rw-r--r-- .* \./lib/systemd/system/sysblackbox-watt\.(service|socket)'
            betikler="postinst postrm prerm" ;;
        *) sorun "bilinmeyen paket: $ad" ;;
    esac

    baslik "$ad: izin, sahiplik, betikler"
    grep -vE '^[^ ]+ root/root ' "$liste" && sorun "root'a ait olmayan dosya var"
    grep -vE "^(drwxr-xr-x .*/|$izinli)\$" "$liste" && sorun "beklenmeyen izin, tür veya yer"
    dpkg-deb -x "$deb" "$kok" && dpkg-deb -e "$deb" "$kok/DEBIAN" || { sorun "paket açılamadı"; return; }
    b=$(cd "$kok/DEBIAN" && find . -type f ! -name control ! -name md5sums -printf '%P\n' | sort | xargs)
    [[ $b == "$betikler" ]] || sorun "kurulum betikleri beklenenden farklı: '$b'"
    for b in $betikler; do
        [[ $(stat -c %a "$kok/DEBIAN/$b") == 755 ]] || sorun "$b izni 755 değil"
        sh -n "$kok/DEBIAN/$b" || sorun "$b bozuk"
        grep -nE 'curl|wget|apt|pip|/home|kill' "$kok/DEBIAN/$b" && sorun "$b içinde yasak iş"
    done
    find "$kok" \( -path '*autostart*' -o -name testler -o -name __pycache__ -o -name '*.pyc' \) | grep . &&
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
            # Lisans seçilene kadar metadata_license eksiği beklenir; bu yüzden paketi başarısız saymaz.
            appstreamcli validate --no-net --pedantic --explain "$kok"/usr/share/metainfo/*.xml ||
                echo "UYARI: appstreamcli geçmedi (lisans seçilmediyse beklenen durum)"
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
    if [[ -d $kok/usr/lib/sysblackbox ]]; then
        baslik "$ad: Python ve kabuk sözdizimi"
        for m in "$kok"/usr/lib/sysblackbox/*/baslat.sh; do sh -n "$m" || sorun "${m#"$kok"} bozuk"; done
        [[ -f $kok/usr/lib/sysblackbox/ros/cekirdek.py && -f $kok/usr/lib/sysblackbox/ros1/ortak.py ]] ||
            sorun "ros ve ros1 yan yana değil"
        if var python3; then
            python3 -I -c 'import ast, sys
for y in sys.argv[1:]: ast.parse(open(y, encoding="utf-8").read(), y, feature_version=(3, 8))' \
                "$kok"/usr/lib/sysblackbox/*/*.py && echo "temiz" || sorun "Python 3.8 sözdizimine uymuyor"
        fi
    fi
    if [[ -d $kok/lib/systemd/system ]]; then
        baslik "$ad: systemd-analyze verify"
        if var systemd-analyze; then
            # Program kurulu olmadığından yerine her makinede bulunan bir dosya konur.
            mkdir "$GECICI/birim"
            cp "$kok"/lib/systemd/system/* "$GECICI/birim/"
            grep -qx 'ExecStart=/usr/libexec/sysblackbox-watt' "$GECICI"/birim/*.service || sorun "ExecStart paketteki yolla uyuşmuyor"
            sed -i 's|^ExecStart=.*|ExecStart=/bin/true|' "$GECICI"/birim/*.service
            cikti=$(SYSTEMD_UNIT_PATH="$GECICI/birim:" systemd-analyze verify --man=no "$GECICI"/birim/* 2>&1 | grep -F sysblackbox-watt)
            [[ -z $cikti ]] && echo "temiz" || sorun "$cikti"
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
