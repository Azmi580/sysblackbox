# Konteyner içindeki betiklerin ortak parçası.
export LC_ALL=C.UTF-8
CIKTI=/cikti
mkdir -p "$CIKTI"
KULLANICI=$(id -nu 1000)

# Eski podman/crun (Ubuntu 22.04) yeni fchmodat2 çağrısını "yok" yerine "izin yok" diye reddeder; yeni Ubuntu'ların
# tar'ı ve onu kullanan dpkg-deb -x klasör iznini veremeyip hata döner. Yalnız böyle bir ortamda, yalnız bu
# konteynerde tar sarmalanır: bu tek hata yok sayılır, başka her hata olduğu gibi kalır.
tar_duzelt() {
    local d; d=$(mktemp -d)
    mkdir -p "$d/a/x" "$d/b"; chmod 775 "$d/a/x"
    if /usr/bin/tar -C "$d" -cf "$d/t" a && ! /usr/bin/tar -xpf "$d/t" -C "$d/b" 2>/dev/null; then
        cat >/usr/local/bin/tar <<'S'
#!/bin/bash
hata=$(mktemp)
LC_ALL=C /usr/bin/tar "$@" 2>"$hata"; kod=$?
kalan=$(grep -vE 'Cannot change mode to .*: Operation not permitted$|Exiting with failure status due to previous errors$' "$hata")
[[ -z $kalan ]] || printf '%s\n' "$kalan" >&2
[[ $kod == 2 && -z $kalan && -s $hata ]] && kod=0
rm -f "$hata"
exit $kod
S
        chmod 755 /usr/local/bin/tar
        hash -r
    fi
    rm -rf "$d"
}
tar_duzelt

kaydet() { # madde sonuç ayrıntı
    printf '%s\t%s\t%s\n' "$1" "$2" "${3:-}" | tee -a "$CIKTI/ozet.tsv"
}
adim() { # madde günlük komut...: çıkış koduna göre sonucu yazar
    local madde=$1 gunluk=$CIKTI/$2.log bas=$SECONDS kod=0
    shift 2
    "$@" >"$gunluk" 2>&1 || kod=$?
    if ((kod == 0)); then kaydet "$madde" geçti "$((SECONDS - bas)) sn"
    else kaydet "$madde" KALDI "çıkış $kod, $(basename "$gunluk")"; fi
    return "$kod"
}
# Yetkisiz kullanıcıyla. İşlemci sınırı: rootless cgroup izin vermese de çekirdek bağlama çalışır.
yetkisiz() {
    runuser -u "$KULLANICI" -- env HOME="/home/$KULLANICI" ${CARGO_HOME:+CARGO_HOME="$CARGO_HOME"} \
        nice -n 10 taskset -c "${CEKIRDEK:-0,1}" "$@"
}
kaynak_ac() { # hedef klasör
    mkdir -p "$1"
    tar -xf /kaynak.tar -C "$1" --no-same-owner --no-same-permissions
    chown -R "$KULLANICI": "$1"
}
