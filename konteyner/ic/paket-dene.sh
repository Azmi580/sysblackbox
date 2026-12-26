#!/usr/bin/env bash
# Temiz ubuntu imajında çalışır: kur, denetle, çalıştır, kaldır, artık ara. /paket.deb bağlı olmalı.
set -uo pipefail
export DEBIAN_FRONTEND=noninteractive
# Yeni imajlardaki hazır "ubuntu" kullanıcısı silinir: adı dağıtım adıyla aynı, kişisel bilgi testini yanıltır.
userdel -r ubuntu >/dev/null 2>&1 || true
id 1000 >/dev/null 2>&1 || useradd -m -u 1000 deneme
. /ic/ortak.sh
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
    'for f in /usr/bin/sysblackbox /usr/bin/sysblackbox-agent; do ldd "$f"; done | tee /tmp/ldd; ! grep "not found" /tmp/ldd'
kaydet "kitaplık sürümleri" bilgi "$(dpkg-query -W -f '${Package} ${Version}; ' libc6 libgtk-4-1 libadwaita-1-0)"
adim "sysblackbox-agent --bir-kez" bir-kez yetkisiz timeout 20 sysblackbox-agent --bir-kez

# Pencere denemesinin araçları paketin bağımlılık denetiminden SONRA kurulur; eksiği örtmesinler.
apt-get install -y --no-install-recommends xvfb xauth dbus at-spi2-core x11-utils imagemagick procps >"$CIKTI/arac.log" 2>&1 ||
    kaydet "deneme araçları" KALDI arac.log
mkdir -p /tmp/calisma; chown "$KULLANICI": /tmp/calisma; chmod 700 /tmp/calisma
cat >/tmp/pencere.sh <<'S'
# pencere.sh AD SÜRE komut...: geçici D-Bus içinde açar, pencereyi arar, görüntü alır, kapatır.
ad=$1 sure=$2; shift 2
"$@" & p=$!
sleep "$sure"
if ! kill -0 $p 2>/dev/null; then wait $p; echo "ERKEN ÇIKTI: kod $?"; exit 1; fi
xwininfo -root -tree >"/tmp/calisma/$ad.pencereler"
import -window root "/tmp/calisma/$ad.png" 2>/dev/null
kill $p; wait $p
grep -qiE 'sysblackbox|sistem' "/tmp/calisma/$ad.pencereler" || { echo "PENCERE YOK"; cat "/tmp/calisma/$ad.pencereler"; exit 1; }
S
pencere() { # ad süre komut...
    yetkisiz env XDG_RUNTIME_DIR=/tmp/calisma \
        xvfb-run -a -s '-screen 0 1280x900x24' dbus-run-session -- bash /tmp/pencere.sh "$@"
}
hatalar() { grep -hE 'CRITICAL|WARNING|panicked|ERROR|error while' "$CIKTI/$1.log" |
    sed -E 's/^\([^)]*\): //; s/[0-9]{2}:[0-9]{2}:[0-9]{2}\.[0-9]+: //' | sort | uniq -c; }
uyari_yaz() { # madde günlük
    local h; h=$(hatalar "$2")
    if [[ -z $h ]]; then kaydet "$1: GTK uyarısı" yok; else kaydet "$1: GTK uyarısı" VAR "$(head -4 <<<"$h" | tr -s ' \n' ' ')"; fi
}
adim "pencere --demo 12 sn açık kaldı" pencere-demo pencere pencere-demo 12 sysblackbox --demo
uyari_yaz "pencere --demo" pencere-demo
# Sayfa kimlikleri kaynaktan okunur; yeni sayfa eklenince burası değişmez.
sayfalar=$(mkdir /tmp/s && tar -xf /kaynak.tar -C /tmp/s --no-same-permissions ./crates/pencere/src/sayfalar && grep -rhA1 'fn kimlik' /tmp/s |
    grep -oE '"[a-z_-]+"' | tr -d '"' | sort -u)
[[ -n $sayfalar ]] || kaydet "sayfa listesi" KALDI "kaynakta bulunamadı"
for s in $sayfalar; do
    adim "sayfa $s" "sayfa-$s" pencere "sayfa-$s" 5 sysblackbox --demo --sayfa "$s"
    [[ -z $(hatalar "sayfa-$s") ]] || uyari_yaz "sayfa $s" "sayfa-$s"
done
adim "ajan + pencere (demosuz)" canli pencere canli 10 sh -c 'sysblackbox-agent & exec sysblackbox'
uyari_yaz "ajan + pencere" canli
pkill -u "$KULLANICI" sysblackbox 2>/dev/null
cp /tmp/calisma/*.png "$CIKTI/" 2>/dev/null

adim "apt ile kaldırma" kaldirma apt-get purge -y sysblackbox
liste >/tmp/sonra
kalan=$(comm -13 /tmp/once /tmp/sonra | grep -iE 'sysblackbox|sistem-paneli')
if [[ -z $kalan ]]; then kaydet "sistemde artık dosya" yok; else kaydet "sistemde artık dosya" VAR "$(tr '\n' ' ' <<<"$kalan")"; fi
find "/home/$KULLANICI" -newer /tmp/once -type f ! -path "*/mesa_shader_cache*" >"$CIKTI/ev-klasorunde-kalan.log"
kaydet "ev klasöründe kalan" bilgi "$(tr '\n' ' ' <"$CIKTI/ev-klasorunde-kalan.log")"
exit 0
