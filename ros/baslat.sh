#!/bin/sh
# Köprüyü kurulu ROS ortamıyla başlatır. Ortam zaten yüklüyse (ör. kendi çalışma alanın) ona dokunmaz.
# Yüklü değilse ROS_DISTRO ile adı verilen, o da yoksa kurulu en yeni ROS 2 seçilir. Yalnız Noetic varsa
# ROS 1 köprüsüne geçilir. setup.sh'nin yazabileceği hiçbir şey stdout'a karışmaz.
yer=$(dirname "$(readlink -f "$0")")

if [ -z "$ROS_DISTRO" ] || [ -z "$AMENT_PREFIX_PATH$ROS_PACKAGE_PATH" ]; then
    # Yeniden eskiye; yeni dağıtım çıkınca başa eklenir.
    for dagitim in $ROS_DISTRO lyrical jazzy humble noetic; do
        [ -r "/opt/ros/$dagitim/setup.sh" ] || continue
        # Noetic'i ros1/baslat.sh kendisi yükler.
        [ "$dagitim" = noetic ] || . "/opt/ros/$dagitim/setup.sh" >&2
        ROS_DISTRO=$dagitim
        break
    done
fi

if [ "$ROS_DISTRO" = noetic ]; then
    if [ -r "$yer/../ros1/baslat.sh" ]; then
        # Noetic henüz yüklenmedi; ros1/baslat.sh bunu ROS_DISTRO'nun boş olmasından anlar.
        [ -n "$ROS_PACKAGE_PATH" ] || unset ROS_DISTRO
        exec /bin/sh "$yer/../ros1/baslat.sh" "$@"
    fi
    echo "ros-kopru: yalnız ROS 1 (Noetic) bulundu ama ROS 1 köprüsü (ros1/baslat.sh) kurulu değil" >&2
fi
# ROS 2 yoksa köprü sözleşmeye uygun `ros_yok` hatasını yazar.
exec /usr/bin/python3 -B "$yer/kopru.py" "$@"
