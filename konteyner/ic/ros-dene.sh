#!/usr/bin/env bash
# ROS konteynerinde çalışır (ağsız): köprünün birim ve canlı testleri, dağıtımı kendisi bulması.
set -uo pipefail
. /ic/ortak.sh
kaynak_ac /tmp/k
kaydet ortam bilgi "ROS $ROS_DISTRO, Python $(/usr/bin/python3 -c 'import platform; print(platform.python_version())')"
dagitim=$ROS_DISTRO
set +u; . "/opt/ros/$ROS_DISTRO/setup.sh"; set -u
export ROS_LOG_DIR=/tmp/roslog
ortamla() { yetkisiz env PYTHONDONTWRITEBYTECODE=1 "$@"; }
if [[ $dagitim == noetic ]]; then
    adim "ros1 köprüsü testleri" ros1 ortamla timeout 300 /tmp/k/ros1/testler/calistir.sh
else
    adim "birim testleri" birim ortamla /usr/bin/python3 /tmp/k/ros/testler/test_birim.py
    adim "dayanıklılık testleri" dayaniklilik ortamla /usr/bin/python3 /tmp/k/ros/testler/test_dayaniklilik.py
    # İki DDS art arda; aynı anda koşmak 2 çekirdekte zamanlamayı bozar.
    for d in fastrtps cyclonedds; do
        adim "canlı test $d" "canli-$d" ortamla TEST_DOMAIN=87 RMW_IMPLEMENTATION=rmw_${d}_cpp \
            timeout 180 /usr/bin/python3 /tmp/k/ros/testler/test_canli.py
    done
fi
# Masaüstünden açılmış gibi: ROS ortamı yüklü değil. Noetic'te roscore olmadan hazır satırı beklenmez.
adim "ros/baslat.sh dağıtımı kendisi buluyor" baslat runuser -u "$KULLANICI" -- \
    env -i HOME="/home/$KULLANICI" PATH=/usr/bin:/bin sh -c '(sleep 6) | /tmp/k/ros/baslat.sh'
if [[ $dagitim != noetic ]] && ! grep -q "\"ros\": *\"$dagitim\"" "$CIKTI/baslat.log"; then
    kaydet "baslat.sh hazır satırı" KALDI baslat.log
fi
kaydet "baslat.sh ilk satırları" bilgi "$(grep '^{' "$CIKTI/baslat.log" | head -2 | cut -c1-140 | tr '\n' ' ')"
exit 0
