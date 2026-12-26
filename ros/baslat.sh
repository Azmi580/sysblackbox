#!/bin/sh
# Köprüyü ROS 2 Humble ortamıyla başlatır. Ortam zaten yüklüyse (ör. kendi çalışma alanın) ona dokunmaz.
# setup.sh'nin yazabileceği hiçbir şey stdout'a karışmaz.
if [ "$ROS_DISTRO" != humble ] && [ -r /opt/ros/humble/setup.sh ]; then
    . /opt/ros/humble/setup.sh >&2
fi
exec /usr/bin/python3 -B "$(dirname "$(readlink -f "$0")")/kopru.py" "$@"
