#!/bin/sh
# Saf testleri ve (ROS 1 kuruluysa) canlı senaryoları aynı anda koşar. Biri bile başarısızsa 1 ile çıkar.
cd "$(dirname "$(readlink -f "$0")")" || exit 1
export PYTHONDONTWRITEBYTECODE=1
/usr/bin/python3 test_saf.py & surecler=$!
if [ -r /opt/ros/noetic/setup.sh ]; then
    [ "$ROS_DISTRO" = noetic ] && command -v rosmaster >/dev/null || . /opt/ros/noetic/setup.sh
    for t in test_olcum test_roscore_kesintisi test_sim; do
        /usr/bin/python3 test_canli.py "Canli.$t" & surecler="$surecler $!"
    done
else
    echo "ROS 1 Noetic yok: canlı deneme atlandı (konteyner.sh ile koşulabilir)"
fi
sonuc=0
for p in $surecler; do wait "$p" || sonuc=1; done
exit $sonuc
