#!/bin/sh
# Köprüyü ROS 1 Noetic ortamıyla başlatır. Ortam zaten yüklüyse (ör. kendi çalışma alanın) ona dokunmaz.
# setup.sh'nin yazabileceği hiçbir şey stdout'a karışmaz.
if [ "$ROS_DISTRO" != noetic ] && [ -r /opt/ros/noetic/setup.sh ]; then
    . /opt/ros/noetic/setup.sh >&2
fi
exec /usr/bin/python3 -B "$(dirname "$(readlink -f "$0")")/kopru1.py" "$@"
