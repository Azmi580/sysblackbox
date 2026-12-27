#!/bin/sh
# Köprüyü kurulu ROS ortamıyla başlatır. Hangi ROS'un seçileceği, sırayla:
#   1. ayar.yaml içindeki `ros_dagitimi`
#   2. zaten yüklü ortam (ör. kendi çalışma alanın); ona dokunulmaz
#   3. ROS_DISTRO ile adı verilen
#   4. kurulu en yeni ROS 2, o da yoksa Noetic
# setup.sh'nin yazabileceği hiçbir şey stdout'a karışmaz.
yer=$(dirname "$(readlink -f "$0")")

# Yalnız satır başına bir ayar biçimi okunur; ad küçük harflerden oluşur, dosya yolu verilemez.
secilen=$(head -c 65536 "${XDG_CONFIG_HOME:-$HOME/.config}/sysblackbox/ayar.yaml" 2>/dev/null |
    sed -n "s/^[[:space:]]*ros_dagitimi:[[:space:]]*[\"']\{0,1\}\([a-z][a-z]*\)[\"']\{0,1\}[[:space:]]*\(#.*\)\{0,1\}$/\1/p" |
    head -n 1)
if [ -n "$secilen" ] && [ "$secilen" != "$ROS_DISTRO" ]; then
    if [ -r "/opt/ros/$secilen/setup.sh" ]; then
        # Başka dağıtımın yüklü ortamıyla karışmasın.
        unset AMENT_PREFIX_PATH AMENT_CURRENT_PREFIX CMAKE_PREFIX_PATH COLCON_PREFIX_PATH ROS_PACKAGE_PATH \
            PYTHONPATH LD_LIBRARY_PATH ROS_VERSION ROS_PYTHON_VERSION
        ROS_DISTRO=$secilen
    else
        echo "ros-kopru: ayardaki ros_dagitimi ($secilen) kurulu değil, yok sayıldı" >&2
    fi
fi

if [ -z "$ROS_DISTRO" ] || [ -z "$AMENT_PREFIX_PATH$ROS_PACKAGE_PATH" ]; then
    # Yeniden eskiye; yeni dağıtım çıkınca başa eklenir. Rolling sürekli değiştiği için kararlılardan sonra gelir.
    for dagitim in $ROS_DISTRO lyrical kilted jazzy iron humble galactic foxy rolling noetic; do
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
    echo "ros-kopru: ROS 1 (Noetic) seçildi ama ROS 1 köprüsü (ros1/baslat.sh) kurulu değil" >&2
fi
# ROS 2 yoksa köprü sözleşmeye uygun `ros_yok` hatasını yazar.
exec /usr/bin/python3 -B "$yer/kopru.py" "$@"
