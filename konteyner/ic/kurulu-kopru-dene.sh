#!/usr/bin/env bash
# ROS konteynerinde çalışır: ana paketi ve sysblackbox-ros'u kurar, köprüyü yalnız kurulu yoldan canlı dener.
# Paketleri kurmak için ağ açıktır; ROS testleri yalnız localhost'u kullanır.
set -uo pipefail
export DEBIAN_FRONTEND=noninteractive
. /ic/ortak.sh
KURULU=/usr/lib/sysblackbox/ros/baslat.sh
cp /paket.deb /ros.deb /tmp/; chmod 644 /tmp/*.deb
apt-get update >"$CIKTI/apt-update.log" 2>&1
kaydet "apt update" bilgi "çıkış $?"
adim "sysblackbox ve sysblackbox-ros kuruluyor" kurulum apt-get install -y --no-install-recommends /tmp/paket.deb /tmp/ros.deb || exit 0
kaydet "kurulu sürümler" bilgi "$(dpkg-query -W -f '${Package} ${Version}; ' sysblackbox sysblackbox-ros)"

# Kaynaktan yalnız testler ve denetledikleri sözleşme alınır. Testler bir üst klasördeki baslat.sh'yi açar;
# orada kurulu betiğe geçiş durur.
k=ros; [[ $ROS_DISTRO == noetic ]] && k=ros1
kaynak_ac /tmp/k
mkdir -p "/tmp/dene/$k" /tmp/dene/ros
cp /tmp/k/ros/SOZLESME.md /tmp/dene/ros/
cp -r "/tmp/k/$k/testler" "/tmp/dene/$k/"
printf '#!/bin/sh\nexec %s "$@"\n' "$KURULU" >"/tmp/dene/$k/baslat.sh"
chmod 755 "/tmp/dene/$k/baslat.sh"
rm -rf /tmp/k; chown -R "$KULLANICI": /tmp/dene

# Masaüstünden açılmış gibi: ROS ortamı yüklü değil.
adim "kurulu köprü dağıtımı kendisi buluyor" baslat runuser -u "$KULLANICI" -- \
    env -i HOME="/home/$KULLANICI" PATH=/usr/bin:/bin sh -c "(sleep 6) | $KURULU"
kaydet "ilk satırlar" bilgi "$(grep '^{' "$CIKTI/baslat.log" | head -2 | cut -c1-140 | tr '\n' ' ')"
set +u; . "/opt/ros/$ROS_DISTRO/setup.sh"; set -u
export ROS_LOG_DIR=/tmp/roslog
adim "canlı test, kurulu köprü" canli yetkisiz env PYTHONDONTWRITEBYTECODE=1 TEST_DOMAIN=87 \
    timeout 300 /usr/bin/python3 "/tmp/dene/$k/testler/test_canli.py" -v
kaydet "test sayısı" bilgi "$(grep -E '^Ran ' "$CIKTI/canli.log")"
adim "kaldırma" kaldirma apt-get purge -y sysblackbox sysblackbox-ros
kalan=$(find /usr /etc /opt -xdev -iname '*sysblackbox*')
if [[ -z $kalan ]]; then kaydet "sistemde artık dosya" yok; else kaydet "sistemde artık dosya" VAR "$(tr '\n' ' ' <<<"$kalan")"; fi
exit 0
