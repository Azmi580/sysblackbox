#!/bin/sh
# Testleri ros:noetic konteynerinde koşar. Yalnız ros ve ros1 klasörleri, salt okunur bağlanır; ağ kapalıdır.
kok="$(dirname "$(dirname "$(dirname "$(readlink -f "$0")")")")"
exec podman run --rm --name "sysblackbox-noetic-$$" --network none \
    -v "$kok/ros:/kopru/ros:ro" -v "$kok/ros1:/kopru/ros1:ro" \
    docker.io/library/ros:noetic /kopru/ros1/testler/calistir.sh
