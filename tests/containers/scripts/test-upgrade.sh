#!/usr/bin/env bash
# 20.04'ün penceresiz paketi kuruluyken ana pakete geçiş. /eski.deb ve /yeni.deb bağlı olmalı.
set -uo pipefail
export DEBIAN_FRONTEND=noninteractive
id 1000 >/dev/null 2>&1 || useradd -m -u 1000 deneme
. /scripts/common.sh
rm -f /etc/dpkg/dpkg.cfg.d/excludes
cp /eski.deb /yeni.deb /tmp/; chmod 644 /tmp/*.deb
apt-get update >"$CIKTI/apt-update.log" 2>&1 || { kaydet "apt update" KALDI; exit 1; }
adim "20.04 paketi 22.04'e kuruluyor" eski apt-get install -y --no-install-recommends /tmp/eski.deb
eski=$(dpkg-query -W -f '${Version}' sysblackbox)
# Olağan komut: --allow-downgrades yok. Sürüm sıralaması yanlışsa apt burada durur.
adim "ana paket onun yerine geçiyor" yeni apt-get install -y --no-install-recommends /tmp/yeni.deb
kaydet "sürüm" bilgi "$eski -> $(dpkg-query -W -f '${Version}' sysblackbox)"
adim "apt bunu yükseltme sayıyor" sayim grep -E '^1 upgraded' "$CIKTI/yeni.log"
adim "pencere geldi, menü kaydı değişti" gecis bash -c 'test -x /usr/bin/sysblackbox &&
    grep -l "exec sysblackbox" /usr/share/applications/io.github.*.desktop && [[ -z $(dpkg -V sysblackbox) ]]'
adim "kaldırma" kaldirma apt-get purge -y sysblackbox
kalan=$(find /usr /etc /opt -xdev -iname '*sysblackbox*')
if [[ -z $kalan ]]; then kaydet "sistemde artık dosya" yok; else kaydet "sistemde artık dosya" VAR "$(tr '\n' ' ' <<<"$kalan")"; fi
exit 0
