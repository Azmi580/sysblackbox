#!/usr/bin/env bash
# Desteklenen sistemleri rootless podman konteynerlerinde dener. Ana makineye bir şey kurmaz.
#
#   konteyner/dene.sh                    hepsi, sırayla
#   konteyner/dene.sh 24.04 jazzy        yalnız seçilenler
#   konteyner/dene.sh tek-paket          22.04'te üretilmiş .deb'i dört Ubuntu'da da dener (önce 22.04 koşmalı)
#   konteyner/dene.sh --temizle          bu betiğin imaj ve önbelleklerini siler
#
# COMMIT=HEAD verilirse çalışma klasörü yerine o commit denenir (yarım kalmış değişiklik karışmaz).
# Ortam: CIKTI=klasör (varsayılan ~/.cache/sysblackbox-konteyner), CEKIRDEK=0,1 (kullanılacak çekirdekler)
set -uo pipefail
BURASI=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
KOK=$(dirname "$BURASI")
CIKTI=${CIKTI:-${XDG_CACHE_HOME:-$HOME/.cache}/sysblackbox-konteyner}
CEKIRDEK=${CEKIRDEK:-0,1}
ON=sysblackbox-deneme

case ${1:-} in
    -h | --help) sed -n '2,10s/^# \{0,1\}//p' "${BASH_SOURCE[0]}"; exit 0 ;;
    --temizle)
        podman ps -aq --filter "name=^$ON-" | xargs -r podman rm -f
        podman images -q "localhost/$ON" | sort -u | xargs -r podman rmi -f
        podman volume rm -f "$ON-cargo"
        echo "Resmi ubuntu ve ros imajları duruyor; başka işte kullanılmıyorsa podman rmi ile silinir."
        exit 0 ;;
esac
command -v podman >/dev/null || { echo "HATA: podman yok" >&2; exit 2; }
(($#)) || set -- 22.04 24.04 26.04 20.04 tek-paket humble jazzy lyrical noetic
mkdir -p "$CIKTI"
SINIR=()
# Rootless podman'da cpu denetimi çoğu kurulumda kullanıcıya açık değildir; yoksa yalnız çekirdek bağlama kalır.
grep -qw cpu "/sys/fs/cgroup/user.slice/user-$UID.slice/user@$UID.service/cgroup.controllers" 2>/dev/null &&
    SINIR=(--cpus=2)

GECICI=$(mktemp -d)
AD=
trap '[[ -n $AD ]] && podman rm -f "$AD" >/dev/null 2>&1; rm -rf "$GECICI"' EXIT
if [[ -n ${COMMIT:-} ]]; then
    COMMIT=$(git -C "$KOK" rev-parse --short "$COMMIT") || exit 2
    git -C "$KOK" -c tar.umask=0022 archive --prefix=./ -o "$GECICI/kaynak.tar" "$COMMIT" || exit 2
    echo "Kaynak: commit $COMMIT"
else
    tar -C "$KOK" --mode=go-w --owner=0 --group=0 --exclude=./target --exclude=./.git --exclude=./konteyner \
        --exclude=./.serena --exclude=__pycache__ -cf "$GECICI/kaynak.tar" .
    echo "Kaynak: çalışma klasörünün şu anki hali"
fi
chmod 644 "$GECICI/kaynak.tar"
OZETLER=()

calistir() { # sistem aşama imaj betik [podman seçeneği...]
    local hedef=$CIKTI/$1/$2 imaj=$3 betik=$4 kod=0
    AD=$ON-$1-$2-$$
    shift 4
    rm -rf "$hedef"; mkdir -p "$hedef"
    podman run --name "$AD" "${SINIR[@]}" -e CEKIRDEK="$CEKIRDEK" -v "$GECICI/kaynak.tar:/kaynak.tar:ro" \
        -v "$BURASI/ic:/ic:ro" "$@" "$imaj" bash "/ic/$betik" || kod=$?
    podman cp "$AD:/cikti/." "$hedef/" || kod=1
    podman rm -f "$AD" >/dev/null; AD=
    ((kod == 0)) || printf '%s\tKALDI\tçıkış %s\n' "$betik" "$kod" >>"$hedef/ozet.tsv"
    OZETLER+=("$hedef/ozet.tsv")
}
cek() { # imaj: ağ kesilirse yeniden dener; varsa indirmez
    local i
    podman image exists "$1" && return
    for i in 1 2 3 4 5 6; do podman pull -q "$1" >/dev/null && return; sleep 10; done
    echo "HATA: indirilemedi: $1" >&2; return 1
}
kur() { # etiket dosya değişken
    case $2 in ros*) cek "docker.io/library/ros:$1" ;; *) cek "docker.io/library/ubuntu:$1" ;; esac || return 1
    podman build -t "localhost/$ON:$1" --build-arg "$3" -f "$BURASI/$2" "$BURASI" >"$CIKTI/$1-imaj.log" 2>&1 && return
    echo "HATA: $1 imajı kurulamadı: $CIKTI/$1-imaj.log" >&2
    printf 'imaj\tKALDI\t%s-imaj.log\n' "$1" >"$CIKTI/$1-imaj.tsv"; OZETLER+=("$CIKTI/$1-imaj.tsv")
    return 1
}
paket_dene() { # ubuntu aşama paketi-üreten-ubuntu
    local deb; deb=$(find "$CIKTI/$3/derleme" -name '*.deb' 2>/dev/null | head -1)
    [[ -n $deb ]] || { echo "paket yok: önce konteyner/dene.sh $3" >&2; return 1; }
    cp "$deb" "$GECICI/paket.deb"; chmod 644 "$GECICI/paket.deb"
    cek "docker.io/library/ubuntu:$1" || return 1
    calistir "$1" "$2" "docker.io/library/ubuntu:$1" paket-dene.sh -v "$GECICI/paket.deb:/paket.deb:ro"
}

for s in "$@"; do
    echo "== $s"
    case $s in
        [0-9]*.04)
            kur "$s" ubuntu.Containerfile "SURUM=$s" || continue
            calistir "$s" derleme "localhost/$ON:$s" derle.sh -v "$ON-cargo:/onbellek"
            [[ $s == 20.04 ]] || paket_dene "$s" paket "$s" ;;
        tek-paket)
            for u in 22.04 24.04 26.04 20.04; do echo "-- $u"; paket_dene "$u" tek-paket 22.04 || break; done ;;
        humble | jazzy | lyrical | noetic)
            kur "$s" ros.Containerfile "DAGITIM=$s" || continue
            calistir "$s" ros "localhost/$ON:$s" ros-dene.sh --network=none ;;
        *) echo "bilinmeyen sistem: $s" >&2 ;;
    esac
done
echo; echo "Özet ($CIKTI):"
for o in "${OZETLER[@]}"; do ad=${o#"$CIKTI/"}; sed "s|^|${ad%/ozet.tsv}\t|" "$o"; done
((${#OZETLER[@]})) && ! grep -qs $'\tKALDI\t' "${OZETLER[@]}"
