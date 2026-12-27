#!/bin/sh
# Köprülerin bütün testlerini aynı anda koşar. Biri bile başarısızsa 1 ile çıkar.
# Canlı testler kurulu (ya da ROS_DISTRO ile seçilen) ROS'ta koşar; yalnız `--unit` verilirse atlanır.
cd "$(dirname "$(readlink -f "$0")")" || exit 1
export PYTHONDONTWRITEBYTECODE=1
surecler=
kos() { "$@" & surecler="$surecler $!"; }

for t in test_common.py test_start.py ros1/test_units.py ros2/test_bridge.py; do
    kos /usr/bin/python3 "$t"
done
if [ "$1" != --unit ]; then
    for dagitim in $ROS_DISTRO lyrical kilted jazzy iron humble galactic foxy rolling noetic; do
        [ -r "/opt/ros/$dagitim/setup.sh" ] || continue
        set --
        . "/opt/ros/$dagitim/setup.sh"
        break
    done
    case $ROS_DISTRO in
        "") echo "ROS yok: canlı testler atlandı (tests/containers/run.sh ile koşulabilir)" ;;
        noetic)
            for t in test_olcum test_roscore_kesintisi test_sim; do
                kos /usr/bin/python3 ros1/test_live.py "Canli.$t"
            done ;;
        *)
            kos env TEST_DOMAIN=87 RMW_IMPLEMENTATION=rmw_fastrtps_cpp /usr/bin/python3 ros2/test_live.py
            kos env TEST_DOMAIN=88 RMW_IMPLEMENTATION=rmw_cyclonedds_cpp /usr/bin/python3 ros2/test_live.py ;;
    esac
fi
sonuc=0
for p in $surecler; do wait "$p" || sonuc=1; done
exit $sonuc
