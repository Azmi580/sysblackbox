#!/usr/bin/env bash
# Ana paketi (sysblackbox) ve iki isteğe bağlı paketi (sysblackbox-ros, sysblackbox-watt) üretir.
# Root gerekmez, hiçbir şey kurmaz. Ağa yalnız cargo çıkar (eksik bağımlılıkları indirmek için;
# --ikililer ile cargo hiç çalışmaz).
#
#   paketleme/deb-olustur.sh                      release derler ve paketler
#   paketleme/deb-olustur.sh --ikililer KLASÖR    hazır ikilileri paketler (yalnız deneme için)
#   paketleme/deb-olustur.sh --cikti KLASÖR       paketin yazılacağı yer (varsayılan: target/paket)
#   paketleme/deb-olustur.sh --penceresiz         Ubuntu 20.04 paketi: yalnız ajan. 20.04'te çalıştırılır.
#
# Bütün paketlerin özetleri aynı klasördeki SHA256SUMS dosyasına yazılır. sysblackbox-ros her Ubuntu'da aynıdır;
# 20.04 için ayrıca üretilmez.
set -euo pipefail
umask 022
export LC_ALL=C.UTF-8

IKILILER=(sysblackbox sysblackbox-agent)

BAKIMCI='Azmi580 <247123023+Azmi580@users.noreply.github.com>'
SITE=https://github.com/Azmi580/sysblackbox
MIMARI=amd64

hata() { echo "HATA: $*" >&2; exit 1; }

BURASI=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
KOK=$(dirname "$BURASI")
SABLON=$BURASI/sablon
CIKTI=$KOK/target/paket
HAZIR=
PENCERESIZ=

while (($#)); do
    case $1 in
        --ikililer | --cikti)
            [[ -n ${2:-} ]] || hata "$1 bir klasör ister"
            if [[ $1 == --ikililer ]]; then HAZIR=$2; else CIKTI=$2; fi
            shift 2 ;;
        --penceresiz) PENCERESIZ=1; shift ;;
        -h | --help) sed -n '2,13s/^# \{0,1\}//p' "${BASH_SOURCE[0]}"; exit 0 ;;
        *) hata "bilinmeyen seçenek: $1" ;;
    esac
done

for a in dpkg-deb dpkg-shlibdeps strip gzip; do
    command -v "$a" >/dev/null || hata "$a yok (sudo apt install dpkg-dev binutils)"
done
[[ $(dpkg --print-architecture) == "$MIMARI" ]] || hata "yalnız $MIMARI destekleniyor"

SURUM=$(awk -F'"' '/^\[/{b=$0} b=="[workspace.package]" && /^version[ =]/{print $2; exit}' "$KOK/Cargo.toml")
[[ $SURUM =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || hata "Cargo.toml içinde sürüm okunamadı: '$SURUM'"

DEB_SURUM=$SURUM DAGITIM=jammy DOSYA_EKI= CARGO_PAKET=()
if [[ -n $PENCERESIZ ]]; then
    # Bağımlılıklar derlenen sistemden hesaplanır; başka Ubuntu'da üretilen paket 20.04'e kurulmaz.
    [[ $(. /etc/os-release && echo "$ID $VERSION_ID") == "ubuntu 20.04" ]] ||
        hata "--penceresiz yalnız Ubuntu 20.04'te çalışır (konteyner/dene.sh 20.04)"
    # "~" sürümü küçültür: sistem 22.04'e yükseltilince aynı sürümün pencereli paketi bunun yerine geçer.
    DEB_SURUM=$SURUM~focal DAGITIM=focal DOSYA_EKI=ubuntu20.04_
    IKILILER=(sysblackbox-agent) CARGO_PAKET=(-p sysblackbox-agent)
fi

# Masaüstü dosyasının adı uygulama kimliğiyle aynı olmalı; yoksa GNOME pencereyi simgeyle eşleştirmez.
KIMLIK=$(sed -nE 's/^(pub\(crate\) )?const UYGULAMA_KIMLIGI: &str = "([A-Za-z0-9._-]*)";$/\2/p' "$KOK/crates/pencere/src/main.rs")
[[ -n $KIMLIK ]] || hata "uygulama kimliği crates/pencere/src/main.rs içinde bulunamadı"

# Aynı commit aynı paketi üretsin: zaman bilgisi son commit'ten gelir.
if [[ -z ${SOURCE_DATE_EPOCH:-} ]]; then
    SOURCE_DATE_EPOCH=$(git -C "$KOK" log -1 --format=%ct 2>/dev/null || date +%s)
fi
export SOURCE_DATE_EPOCH

if [[ -n $HAZIR ]]; then
    [[ -d $HAZIR ]] || hata "klasör yok: $HAZIR"
    IKILI_KLASORU=$(cd "$HAZIR" && pwd)
else
    # Ubuntu 22.04'te cargo-1.91 buraya kurulur; rustc de aynı yerden bulunmalı.
    [[ -d /usr/lib/rust-1.91/bin ]] && PATH=/usr/lib/rust-1.91/bin:$PATH
    command -v cargo >/dev/null || hata "cargo yok (sudo apt install cargo-1.91)"
    # Derleyenin klasör adları ikiliye gömülmesin. Ayraç 0x1f: yollarda boşluk olabilir.
    export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"$'\x1f'"--remap-path-prefix=$KOK=/sysblackbox"
    # Ayrı klasör: farklı bayraklar gündelik derlemenin önbelleğini bozmasın.
    export CARGO_TARGET_DIR=$KOK/target/paket/derleme
    (cd "$KOK" && cargo build --release --locked "${CARGO_PAKET[@]}")
    IKILI_KLASORU=$CARGO_TARGET_DIR/release
fi

GECICI=$(mktemp -d)
trap 'rm -rf "$GECICI"' EXIT

doldur() { # şablon hedef
    mkdir -p "$(dirname "$2")"
    sed -e "s|@PAKET@|$PAKET|g" -e "s|@SURUM@|$SURUM|g" -e "s|@DEB_SURUM@|$DEB_SURUM|g" \
        -e "s|@DAGITIM@|$DAGITIM|g" -e "s|@KIMLIK@|$KIMLIK|g" -e "s|@SITE@|$SITE|g" \
        -e "s|@BAKIMCI@|$BAKIMCI|g" -e "s|@TARIH@|$(date -u -d "@$SOURCE_DATE_EPOCH" +%F)|g" \
        -e "s|@TARIH_RFC@|$(date -u -R -d "@$SOURCE_DATE_EPOCH")|g" "$SABLON/$1" >"$2"
    chmod 644 "$2"
}

paket_ac() { # ad: PAKET, AGAC ve BELGE bundan sonra bu paketi gösterir
    PAKET=$1 AGAC=$GECICI/$1/agac
    BELGE=$AGAC/usr/share/doc/$PAKET
    mkdir -p "$AGAC/DEBIAN" "$BELGE"
    doldur copyright "$BELGE/copyright"
    doldur changelog "$BELGE/changelog"
    gzip -9n "$BELGE/changelog"
    if [[ -f $SABLON/lintian-$PAKET ]]; then
        install -D -m 644 "$SABLON/lintian-$PAKET" "$AGAC/usr/share/lintian/overrides/$PAKET"
    fi
}

ikili_koy() { # ad kurulacağı-klasör
    local kaynak=$IKILI_KLASORU/$1
    [[ -f $kaynak ]] || hata "ikili yok: $kaynak"
    install -D -m 755 "$kaynak" "$AGAC$2/$1"
    strip --strip-unneeded --remove-section=.comment "$AGAC$2/$1"
}

bagimliliklar() { # ikililer (paket ağacına göre yol)
    # dpkg-shlibdeps çalıştığı yerde bir debian/control dosyası görmek ister.
    mkdir -p "$GECICI/$PAKET/debian"
    printf 'Source: %s\n\nPackage: %s\nArchitecture: %s\n' "$PAKET" "$PAKET" "$MIMARI" >"$GECICI/$PAKET/debian/control"
    local b
    b=$(cd "$GECICI/$PAKET" && dpkg-shlibdeps -O "${@/#/-eagac}" | sed -n 's/^shlibs:Depends=//p')
    [[ -n $b ]] || hata "$PAKET bağımlılıkları hesaplanamadı"
    echo "$b"
}

DEBLER=()
paket_kapat() { # mimari çıktı-klasörü açıklama-şablonu ek-alan...
    local mimari=$1 yer=$2 aciklama=$3 deb
    shift 3
    (cd "$AGAC" && find . -path ./DEBIAN -prune -o -type f -printf '%P\0' | sort -z | xargs -0 md5sum) >"$AGAC/DEBIAN/md5sums"
    {
        printf '%s\n' "Package: $PAKET" "Version: $DEB_SURUM" "Architecture: $mimari" "Maintainer: $BAKIMCI" \
            "Installed-Size: $(du -k -s --apparent-size --exclude=DEBIAN "$AGAC" | cut -f1)" "$@" \
            "Section: utils" "Priority: optional" "Homepage: $SITE"
        cat "$SABLON/$aciklama"
    } >"$AGAC/DEBIAN/control"
    chmod 644 "$AGAC/DEBIAN/control" "$AGAC/DEBIAN/md5sums"
    mkdir -p "$yer"
    deb=$(cd "$yer" && pwd)/${PAKET}_${SURUM}_$DOSYA_EKI$mimari.deb
    dpkg-deb --root-owner-group -Zxz --build "$AGAC" "$deb"
    # Klasörde öbür Ubuntu'nun paketi de olabilir; bu sürümün bütün paketleri birlikte özetlenir.
    (cd "$yer" && sha256sum sysblackbox*_"$SURUM"_*.deb >SHA256SUMS)
    DEBLER+=("$deb")
}

# --- sysblackbox. Kurulum betiği bilerek yok: simge, menü ve man önbelleklerini sistemin tetikleyicileri yeniler.
paket_ac sysblackbox
for ad in "${IKILILER[@]}"; do
    ikili_koy "$ad" /usr/bin
    doldur "$ad.1" "$AGAC/usr/share/man/man1/$ad.1"
    gzip -9n "$AGAC/usr/share/man/man1/$ad.1"
done
SIMGELER=$AGAC/usr/share/icons/hicolor
install -D -m 644 "$BURASI/simge/sysblackbox.svg" "$SIMGELER/scalable/apps/sysblackbox.svg"
install -D -m 644 "$BURASI/simge/sysblackbox-symbolic.svg" "$SIMGELER/symbolic/apps/sysblackbox-symbolic.svg"
install -D -m 644 "$KOK/config/varsayilan.yaml" "$BELGE/examples/varsayilan.yaml"
BAGIMLILIK=$(bagimliliklar "${IKILILER[@]/#//usr/bin/}")

if [[ -n $PENCERESIZ ]]; then
    doldur sysblackbox-agent.desktop "$AGAC/usr/share/applications/$KIMLIK.desktop"
    paket_kapat "$MIMARI" "$CIKTI" aciklama-penceresiz "Depends: $BAGIMLILIK" \
        "Suggests: gnome-shell-extension-appindicator, sysblackbox-ros"
    "$BURASI/denetle.sh" "${DEBLER[@]}"
    printf 'Paket: %s\n' "${DEBLER[@]}"
    exit
fi

grep -qaF "$KIMLIK" "$AGAC/usr/bin/sysblackbox" || hata "ikilinin uygulama kimliği kaynaktakinden farklı ($KIMLIK)"
doldur sysblackbox.desktop "$AGAC/usr/share/applications/$KIMLIK.desktop"
doldur metainfo.xml "$AGAC/usr/share/metainfo/$KIMLIK.metainfo.xml"
install -m 644 "$KOK/README.md" "$KOK/README.tr.md" "$BELGE/"
paket_kapat "$MIMARI" "$CIKTI" aciklama "Depends: $BAGIMLILIK" \
    "Suggests: gnome-shell-extension-appindicator, sysblackbox-ros, sysblackbox-watt"

# --- sysblackbox-ros. ros1, ortak parçaları yanındaki ros klasöründen alır; ikisi yan yana durmalı.
paket_ac sysblackbox-ros
for k in ros ros1; do
    fazla=$(find "$KOK/$k" -mindepth 1 -maxdepth 1 ! -name testler ! -name __pycache__ \
        ! \( -type f \( -name '*.py' -o -name '*.md' -o -name varsayilan.yaml -o -name baslat.sh \) \))
    [[ -z $fazla ]] || hata "pakete girip girmeyeceği belli olmayan dosya: $fazla"
    hedef=$AGAC/usr/lib/sysblackbox/$k
    mkdir -p "$hedef"
    install -m 644 "$KOK/$k"/*.py "$KOK/$k/varsayilan.yaml" "$hedef/"
    install -m 755 "$KOK/$k/baslat.sh" "$hedef/"
    install -m 644 "$KOK/$k"/*.md "$BELGE/"
done
paket_kapat all "$CIKTI" aciklama-ros "Depends: python3 (>= 3.8), python3-yaml, sysblackbox" \
    "Suggests: ros-humble-ros-base | ros-jazzy-ros-base | ros-kilted-ros-base | ros-lyrical-ros-base | ros-foxy-ros-base | ros-noetic-ros-base"

# --- sysblackbox-watt. Yetkili servis ana programdan sonra makinede kalmasın diye ona bağlıdır.
paket_ac sysblackbox-watt
ikili_koy sysblackbox-watt /usr/libexec
for b in service socket; do
    install -D -m 644 "$KOK/crates/watt-servisi/kurulum/sysblackbox-watt.$b" "$AGAC/lib/systemd/system/sysblackbox-watt.$b"
done
for b in postinst prerm postrm; do
    install -m 755 "$BURASI/watt/$b" "$AGAC/DEBIAN/$b"
done
BAGIMLILIK=$(bagimliliklar /usr/libexec/sysblackbox-watt)
# 247: birimdeki ProtectProc= ve ProcSubset= kısıtları daha eskisinde sessizce yok sayılır.
paket_kapat "$MIMARI" "$CIKTI" aciklama-watt "Depends: $BAGIMLILIK, sysblackbox, systemd (>= 247)"

"$BURASI/denetle.sh" "${DEBLER[@]}"
printf 'Paket: %s\n' "${DEBLER[@]}"
