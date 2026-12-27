# Derleme ortamı: podman build --build-arg SURUM=22.04 -f ubuntu.Containerfile .
ARG SURUM=22.04
FROM docker.io/library/ubuntu:${SURUM}
ENV DEBIAN_FRONTEND=noninteractive LANG=C.UTF-8
COPY scripts/setup-env.sh /usr/local/lib/deneme/
RUN bash /usr/local/lib/deneme/setup-env.sh
