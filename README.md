# sysblackbox

[Türkçe](README.tr.md)

A system monitor for Ubuntu 22.04 that aims to tell you **why** your computer is slow, not only how busy it is.

Most monitors show numbers and leave the conclusion to you. sysblackbox is being built to keep a short history
of your computer, look at it when something slows down, and name the cause in plain language together with the
measurements behind it.

> **Status:** early development, no release yet. Live monitoring works today. The history and the
> "Why is it slow?" explanation are still being written; see the table below.

<!-- Screenshot placeholder: add docs/images/window.png here. -->
*Screenshot coming soon.*

## Features

| Feature | Status |
|---|---|
| Top bar: CPU and NVIDIA GPU usage and temperature | Available |
| Processor: overall and per-core usage, clock speed, temperature | Available |
| Memory and swap | Available |
| Disks: read/write speed, activity, partitions | Available |
| NVIDIA graphics: usage, VRAM, temperature, power, clocks, throttling reasons, processes | Available |
| Processes: search, sort, end or force kill your own processes | Available |
| Startup applications: turn on or off | Available |
| Light/dark theme, chart palettes (one color-blind friendly), English and Turkish window | Available |
| Black box: 24 hours of detailed and 30 days of summarized history | In progress |
| "Why is it slow?": diagnosis with evidence | In progress |
| Containers (Docker, Podman), view only | Planned |
| Disk health and battery wear | Planned |
| ROS 2 nodes and topics, as a separate package | Planned |
| Game FPS chart through MangoHud | Planned |
| Intel and AMD graphics | Planned |

Values your hardware or driver does not report are left out.

## Install

There is no published package yet. Once there is one, download it from the
[releases page](https://github.com/Azmi580/sysblackbox/releases) and run:

```sh
sudo apt install ./sysblackbox_0.1.0_amd64.deb
```

Then open **sysblackbox** from the application menu. This also starts the agent, which adds the top bar icon.

- **Start at login** is off by default. Turn it on from the top bar icon's menu: *Oturum açılınca başlat*.
  That menu is only in Turkish for now.
- The top bar icon needs the AppIndicator extension, which Ubuntu includes by default.
- The NVIDIA driver is optional. Without it, graphics data is not shown.
- Settings are explained in `/usr/share/doc/sysblackbox/examples/varsayilan.yaml` (in Turkish).

To uninstall, first turn off start at login and choose *Çıkış* (Quit) in the same menu, then run:

```sh
sudo apt remove sysblackbox
```

Your settings stay in your home folder; the package never touches them.

## Build from source

On Ubuntu 22.04:

```sh
sudo apt install build-essential dpkg-dev pkg-config cargo-1.91 rustc-1.91 libgtk-4-dev libadwaita-1-dev
git clone https://github.com/Azmi580/sysblackbox.git
cd sysblackbox
./paketleme/deb-olustur.sh
sudo apt install ./target/paket/sysblackbox_0.1.0_amd64.deb
```

The first build downloads Rust dependencies. To build without packaging:

```sh
PATH=/usr/lib/rust-1.91/bin:$PATH cargo build --release --locked
```

## Privacy

- No telemetry, no account, no network connections.
- Runs as your normal user and never asks for root.
- The window and the agent talk over a local socket that only your user can open.
- The black box, when finished, will store program names but not command lines, and only on your computer.

The rules are in [docs/GUVENLIK.md](docs/GUVENLIK.md) (in Turkish).

## Known limits

- Developed on one Intel + NVIDIA machine running Ubuntu 22.04. Other Ubuntu versions are untested.
- Wayland sessions and AMD processors are untested.
- Only NVIDIA graphics cards are supported for now.
- Fan speed is not available on every machine; it is shown only when the NVIDIA driver reports it.
- Processes owned by root or other users are listed but cannot be ended.

## Roadmap

1. Black box, "Why is it slow?", summary page
2. Containers, disk health, battery wear, system report
3. First release (0.1) as a `.deb`
4. ROS 2 page (0.2)
5. Game FPS and reports
6. Optional CPU power service, then a PPA

Design notes are in [docs/MIMARI.md](docs/MIMARI.md) (in Turkish).

## License

TBD. No license has been chosen yet.
