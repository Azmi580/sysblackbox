#!/usr/bin/env bash
# Temiz ubuntu imajında çalışır: kur, denetle, çalıştır, kaldır, artık ara. /paket.deb bağlı olmalı.
set -uo pipefail
export DEBIAN_FRONTEND=noninteractive
# Yeni imajlardaki hazır "ubuntu" kullanıcısı silinir: adı dağıtım adıyla aynı, kişisel bilgi testini yanıltır.
userdel -r ubuntu >/dev/null 2>&1 || true
id 1000 >/dev/null 2>&1 || useradd -m -u 1000 deneme
. /scripts/common.sh
# Ubuntu konteyner imajı man sayfalarını ve belgeleri kurdurmaz; gerçek sistem gibi olsun.
rm -f /etc/dpkg/dpkg.cfg.d/excludes
echo 'Acquire::Retries "8"; Acquire::http::Timeout "30";' >/etc/apt/apt.conf.d/80deneme
apt-get update >"$CIKTI/apt-update.log" 2>&1 || { kaydet "apt update" KALDI; exit 1; }
liste() { find /usr /etc /opt /var/lib -xdev \( -path /var/lib/dpkg -o -path /var/lib/apt \) -prune -o -print | sort; }

cp /paket.deb /tmp/sysblackbox.deb; chmod 644 /tmp/sysblackbox.deb
dpkg-deb -f /tmp/sysblackbox.deb Depends >"$CIKTI/depends.txt"
apt-get install -s /tmp/sysblackbox.deb >"$CIKTI/kurulum-onerilenlerle.log" 2>&1
kaydet "kurulacak paket (önerilenlerle)" bilgi "$(grep -c '^Inst ' "$CIKTI/kurulum-onerilenlerle.log")"
liste >/tmp/once
if ! adim "apt ile kurulum" kurulum apt-get install -y --no-install-recommends /tmp/sysblackbox.deb; then
    kaydet "çözülemeyen bağımlılık" bilgi "$(grep -E 'Depends:' "$CIKTI/kurulum.log" | tr -s ' ' | tr '\n' ';')"
    exit 0
fi

adim "dosyalar bozulmamış (dpkg -V)" dpkg-v bash -c 'c=$(dpkg -V sysblackbox); echo "$c"; [[ -z $c ]]'
adim "bütün kitaplıklar bulunuyor (ldd)" ldd bash -c \
    'for f in /usr/bin/sysblackbox*; do ldd "$f"; done | tee /tmp/ldd; ! grep "not found" /tmp/ldd'
kaydet "kitaplık sürümleri" bilgi "$(dpkg-query -W -f '${Package} ${Version}; ' libc6 libgtk-4-1 libadwaita-1-0 2>/dev/null)"
adim "sysblackbox-agent --bir-kez" bir-kez yetkisiz timeout 20 sysblackbox-agent --bir-kez

mkdir -p /tmp/calisma; chown "$KULLANICI": /tmp/calisma; chmod 700 /tmp/calisma
if [[ -e /usr/bin/sysblackbox ]]; then
    . /scripts/test-window.sh
else
    kaydet "pencere" yok "penceresiz paket"
    apt-get install -y --no-install-recommends dbus libglib2.0-bin python3 desktop-file-utils >"$CIKTI/arac.log" 2>&1 ||
        kaydet "deneme araçları" KALDI arac.log
    adim ".desktop yalnız ajanı başlatıyor" desktop bash -c 'desktop-file-validate /usr/share/applications/*.desktop &&
        grep -hE "^(Try)?Exec=" /usr/share/applications/io.github.*.desktop | tee /tmp/exec &&
        [[ $(sort -u /tmp/exec | tr "\n" " ") == "Exec=sysblackbox-agent TryExec=sysblackbox-agent " ]]'
    adim "ajan özel D-Bus'ta: üst bar ögesi, menüde değerler, soket, düzgün kapanma" ajan \
        yetkisiz env XDG_RUNTIME_DIR=/tmp/calisma dbus-run-session -- bash /scripts/test-agent.sh
    kaydet "üst bar menüsü" bilgi "$(grep '^menü: ' "$CIKTI/ajan.log" | cut -d' ' -f2-)"
fi

adim "apt ile kaldırma" kaldirma apt-get purge -y sysblackbox
liste >/tmp/sonra
kalan=$(comm -13 /tmp/once /tmp/sonra | grep -i sysblackbox)
if [[ -z $kalan ]]; then kaydet "sistemde artık dosya" yok; else kaydet "sistemde artık dosya" VAR "$(tr '\n' ' ' <<<"$kalan")"; fi
find "/home/$KULLANICI" -newer /tmp/once -type f ! -path "*/mesa_shader_cache*" >"$CIKTI/ev-klasorunde-kalan.log"
kaydet "ev klasöründe kalan" bilgi "$(tr '\n' ' ' <"$CIKTI/ev-klasorunde-kalan.log")"
exit 0
