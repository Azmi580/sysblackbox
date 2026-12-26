#!/usr/bin/env bash
# İmaj kurulurken çalışır: derleme paketleri ve Rust 1.85+ (önce dağıtım paketi, yoksa rustup).
set -euo pipefail
echo 'Acquire::Retries "8"; Acquire::http::Timeout "30";' >/etc/apt/apt.conf.d/80deneme
apt-get update
apt-get install -y --no-install-recommends build-essential pkg-config dpkg-dev binutils git ca-certificates curl \
    python3 dbus desktop-file-utils appstream lintian
if apt-cache show libadwaita-1-dev >/dev/null 2>&1; then
    apt-get install -y --no-install-recommends libgtk-4-dev libadwaita-1-dev
else
    touch /etc/deneme-gtk4-yok
fi
# Yeni imajlardaki hazır "ubuntu" kullanıcısı silinir: adı dağıtım adıyla aynı, kişisel bilgi testini yanıltır.
userdel -r ubuntu >/dev/null 2>&1 || true
id 1000 >/dev/null 2>&1 || useradd -m -u 1000 deneme

# Sürüm numaralı paketlerin (cargo-1.91) en yenisi; yoksa numarasız cargo yeterince yeniyse o.
numarali=$(apt-cache pkgnames cargo-1. | grep -xE 'cargo-1\.[0-9]+' | sort -V | tail -1 || true)
varsayilan=$(apt-cache policy cargo | sed -n 's/.*Candidate: //p')
yeterli() { dpkg --compare-versions "$1" ge 1.85; }
if [[ -n $numarali ]] && yeterli "${numarali#cargo-}"; then
    s=${numarali#cargo-}
    apt-get install -y --no-install-recommends "cargo-$s" "rustc-$s"
    for a in cargo rustc rustdoc; do ln -sf "/usr/lib/rust-$s/bin/$a" "/usr/local/bin/$a"; done
    echo "dağıtım paketi: cargo-$s" >/etc/deneme-rust
elif [[ $varsayilan =~ ^[0-9] ]] && yeterli "${varsayilan#*:}"; then
    apt-get install -y --no-install-recommends cargo rustc
    echo "dağıtım paketi: cargo" >/etc/deneme-rust
else
    cd /tmp
    taban=https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu
    curl -fsSLO --retry 8 "$taban/rustup-init" ||
        curl -fsSLO --retry 8 "$taban/rustup-init"
    curl -fsSLO --retry 8 "$taban/rustup-init.sha256"
    [[ $(cut -d' ' -f1 rustup-init.sha256) == "$(sha256sum rustup-init | cut -d' ' -f1)" ]]
    chmod +x rustup-init
    RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo ./rustup-init -y --no-modify-path --profile minimal
    rm -f rustup-init rustup-init.sha256
    yer=$(echo /opt/rustup/toolchains/*/bin)
    for a in cargo rustc rustdoc; do ln -sf "$yer/$a" "/usr/local/bin/$a"; done
    echo "rustup (dağıtımın en yenisi: ${numarali:-cargo $varsayilan})" >/etc/deneme-rust
fi
cargo --version
rm -rf /var/lib/apt/lists/*
