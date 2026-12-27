# ROS köprüsü ortamı: podman build --build-arg DAGITIM=humble -f ros.Containerfile .
ARG DAGITIM=humble
FROM docker.io/library/ros:${DAGITIM}
ENV DEBIAN_FRONTEND=noninteractive LANG=C.UTF-8
RUN set -e; echo 'Acquire::Retries "8";' >/etc/apt/apt.conf.d/80deneme; apt-get update; paketler="python3-yaml patch"; \
    if [ "$ROS_DISTRO" != noetic ]; then \
        paketler="$paketler ros-$ROS_DISTRO-rmw-fastrtps-cpp ros-$ROS_DISTRO-rmw-cyclonedds-cpp"; fi; \
    apt-get install -y --no-install-recommends $paketler; \
    rm -rf /var/lib/apt/lists/*; id 1000 >/dev/null 2>&1 || useradd -m -u 1000 deneme
