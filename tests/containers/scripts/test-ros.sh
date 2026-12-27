#!/usr/bin/env bash
# ROS konteynerinde çalışır (ağsız): köprünün birim ve canlı testleri, dağıtımı kendisi bulması.
set -uo pipefail
. /scripts/common.sh
kaynak_ac /tmp/k
kaydet ortam bilgi "ROS $ROS_DISTRO, Python $(/usr/bin/python3 -c 'import platform; print(platform.python_version())')"
dagitim=$ROS_DISTRO
set +u; . "/opt/ros/$ROS_DISTRO/setup.sh"; set -u
export ROS_LOG_DIR=/tmp/roslog
ortamla() { yetkisiz env PYTHONDONTWRITEBYTECODE=1 "$@"; }
T=/tmp/k/ros/tests
adim "ROS gerektirmeyen testler" birim ortamla "$T/run.sh" --unit
if [[ $dagitim == noetic ]]; then
    for t in test_olcum test_roscore_kesintisi test_sim; do
        adim "canlı test $t" "canli-$t" ortamla timeout 180 /usr/bin/python3 "$T/ros1/test_live.py" "Canli.$t"
    done
else
    # İki DDS art arda; aynı anda koşmak 2 çekirdekte zamanlamayı bozar.
    for d in fastrtps cyclonedds; do
        adim "canlı test $d" "canli-$d" ortamla TEST_DOMAIN=87 RMW_IMPLEMENTATION=rmw_${d}_cpp \
            timeout 180 /usr/bin/python3 "$T/ros2/test_live.py"
    done
fi
# Masaüstünden açılmış gibi: ROS ortamı yüklü değil. Noetic'te roscore olmadan hazır satırı beklenmez.
adim "ros/start.sh dağıtımı kendisi buluyor" baslat runuser -u "$KULLANICI" -- \
    env -i HOME="/home/$KULLANICI" PATH=/usr/bin:/bin sh -c '(sleep 6) | /tmp/k/ros/start.sh'
if [[ $dagitim != noetic ]] && ! grep -q "\"ros\": *\"$dagitim\"" "$CIKTI/baslat.log"; then
    kaydet "start.sh hazır satırı" KALDI baslat.log
fi
kaydet "start.sh ilk satırları" bilgi "$(grep '^{' "$CIKTI/baslat.log" | head -2 | cut -c1-140 | tr '\n' ' ')"
exit 0
