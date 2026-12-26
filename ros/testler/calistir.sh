#!/bin/sh
# Birim testlerini ve iki DDS ile canlı denemeyi aynı anda koşar. Biri bile başarısızsa 1 ile çıkar.
cd "$(dirname "$(readlink -f "$0")")" || exit 1
export PYTHONDONTWRITEBYTECODE=1
/usr/bin/python3 test_birim.py & birim=$!
/usr/bin/python3 test_dayaniklilik.py & dayaniklilik=$!
for dagitim in $ROS_DISTRO lyrical jazzy humble; do
    [ -r "/opt/ros/$dagitim/setup.sh" ] && { . "/opt/ros/$dagitim/setup.sh"; break; }
done
TEST_DOMAIN=87 RMW_IMPLEMENTATION=rmw_fastrtps_cpp /usr/bin/python3 test_canli.py & fast=$!
TEST_DOMAIN=88 RMW_IMPLEMENTATION=rmw_cyclonedds_cpp /usr/bin/python3 test_canli.py & cyclone=$!
sonuc=0
for p in $birim $dayaniklilik $fast $cyclone; do wait "$p" || sonuc=1; done
exit $sonuc
