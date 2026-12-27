<img src="paketleme/simge/sysblackbox.svg" alt="" width="96" align="left">

# sysblackbox

[![CI](https://github.com/Azmi580/sysblackbox/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Azmi580/sysblackbox/actions/workflows/ci.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-35C5F0)](LICENSE)
[![Ubuntu 20.04 | 22.04 | 24.04 | 26.04](https://img.shields.io/badge/Ubuntu-20.04%20%7C%2022.04%20%7C%2024.04%20%7C%2026.04-E95420?logo=ubuntu&logoColor=white)](#install)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-B7410E?logo=rust&logoColor=white)](Cargo.toml)
![GTK 4](https://img.shields.io/badge/GTK-4-4A86CF?logo=gtk&logoColor=white)
[![ROS: Noetic | Foxy – Lyrical](https://img.shields.io/badge/ROS-Noetic%20%7C%20Foxy%20%E2%80%93%20Lyrical-22314E?logo=ros&logoColor=white)](#ros)
[![No telemetry](https://img.shields.io/badge/telemetry-none-2EA44F)](#privacy)

[Türkçe](README.tr.md) · Developed by **Azmi Öztaş** · [GPL-3.0-or-later](LICENSE)

**A task manager for Ubuntu that tells you why your computer is slow.**

It keeps a short history of your computer, names the cause of a slowdown in plain language and shows the
measurements behind it. If the evidence is not enough, it says so instead of guessing.

![Summary page naming the cause of a slowdown](docs/ekran/en/ozet-sorun.png)

> **Status:** early development, no release yet. See [Known limits](#known-limits) for what has not been tested.

## Features

**Find the cause**
- **Why is it slow?** Detects overheating, low memory, disk waits, a saturated processor (and the program behind
  it) and graphics card limits.
- **Black box:** 24 hours of detailed and 30 days of summarized history. Go back to any moment and see what was
  happening and which programs were busiest.
- **Compare** two time ranges: "it was fast yesterday, slow today".
- **Notifications** for long-lasting problems, off by default.

**See everything**
- Processor (every core), memory, disks, network, battery, fans
- NVIDIA graphics: usage, VRAM, temperature, power, clocks, throttling reasons, processes
- Disk health (bad sectors on SATA drives) and battery wear
- Docker and Podman containers, view only
- Usage and temperature in the top bar
- Floating overlay (`sysblackbox --mini`): small always-on-top window for CPU, GPU, RAM and live FPS

**Take action**
- Search, sort and end processes; see how long each one waits for the processor
- Turn startup applications on or off
- Game mode: a temporary performance power profile
- System report to copy, without your user name, computer name, serial numbers or network addresses

**ROS** (optional package): nodes, topic rates, jitter and message age. See [ROS](#ros).

**Games** (experimental): FPS chart, 1% low, stutters and a report after each session, using MangoHud 0.6.9 or newer.
Works only for games started with MangoHud; not yet tested with a real game.

English and Turkish, light and dark themes, several chart palettes including a color-blind friendly one.
Pages for hardware you do not have stay hidden or say so.

## Screenshots

| History: go back to any moment | Every core on its own |
|---|---|
| ![History: go back to any moment](docs/ekran/en/gecmis.png) | ![Every core on its own](docs/ekran/en/islemci.png) |

| ROS topics | FPS and stutters |
|---|---|
| ![ROS topics](docs/ekran/en/robotik.png) | ![FPS and stutters](docs/ekran/en/oyun.png) |

| Docker and Podman | Light theme |
|---|---|
| ![Docker and Podman](docs/ekran/en/konteyner.png) | ![Light theme](docs/ekran/en/acik-tema.png) |

## Install

> No release has been published yet. These steps apply once the first one is on the
> [Releases](https://github.com/Azmi580/sysblackbox/releases) page. Until then, [build from source](#build-from-source).

Download the package for your Ubuntu version and run one command in the download folder:

| Ubuntu | Command |
|---|---|
| 22.04, 24.04, 26.04 | `sudo apt install ./sysblackbox_0.1.0_amd64.deb` |
| 20.04 | `sudo apt install ./sysblackbox_0.1.0_ubuntu20.04_amd64.deb` |

The 20.04 package has **no window**, because Ubuntu 20.04 does not include GTK 4. It shows usage and temperature in
the top bar and the current values in its menu.

Open **sysblackbox** from the application menu. It does not start at login by default; turn on **Start at login**
in the top bar icon's menu if you want it. Open the floating overlay from the menu or with `sysblackbox --mini`.

<details>
<summary>Uninstall</summary>

Turn off **Start at login** and choose **Quit** in the top bar menu, then:

```sh
sudo apt remove sysblackbox
rm -r ~/.local/state/sysblackbox ~/.config/sysblackbox   # optional: recorded history and settings
```
</details>

### Optional packages

| Package | Adds | Needs |
|---|---|---|
| `sysblackbox-ros` | Robotics page and ROS recording | An existing ROS installation |
| `sysblackbox-watt` | Processor power in watts | Ubuntu 22.04 or later, a system service |

Install them the same way, for example `sudo apt install ./sysblackbox-ros_0.1.0_all.deb`.

**Before installing `sysblackbox-watt`:** Linux lets only root read the processor's power counter. The service runs
as a temporary user with one capability, `CAP_DAC_READ_SEARCH`, which can read files regardless of permissions. It is
sandboxed, has no network access and takes no input. Every user and program on the computer can see the rounded watt
value, so do not install it on a computer shared with people you do not trust.

## ROS

| ROS | Ubuntu | Live test of the bridge in a container | Same test with the installed package |
|---|---|---|---|
| Noetic (ROS 1) | 20.04 | passed | passed |
| Foxy | 20.04 | passed | not tested |
| Galactic | 20.04 | passed | not tested |
| Humble | 22.04 | passed | passed |
| Iron | 22.04 | passed | not tested |
| Jazzy | 24.04 | passed | passed |
| Kilted | 24.04 | passed | not tested |
| Lyrical | 26.04 | passed | passed |
| Rolling | 26.04 | passed | not tested |

- If several are installed, the newest ROS 2 is used. To choose another, set `ros_dagitimi` (see [Settings](#settings)).
- It only observes: no publishing, service calls or parameter changes.
- Measuring a topic means subscribing to it. You choose which ones, up to 8.
- Ubuntu 20.04 has no window, so there you can record ROS data but not view it.

## Settings

Put your own settings in `~/.config/sysblackbox/ayar.yaml`, then quit and reopen sysblackbox. Every option is
explained, in Turkish, in [config/varsayilan.yaml](config/varsayilan.yaml). The most useful ones:

```yaml
kara_kutu:                 # black box
  acik: true               # false: record nothing
  ayrinti_saat: 24         # hours of detailed history
  ozet_gun: 30             # days of summarized history
  en_cok_mb: 64            # size limit; the oldest data is deleted first
  ros_kaydi: false         # true: also record ROS; the bridge then runs for the whole session
  ros_topicleri: ["/scan"] # topics to record, up to 8
  ros_domain_id: 0         # ROS 2 only; set it here if you set it in .bashrc
  ros_dagitimi:            # e.g. noetic: which ROS to use if several are installed; keep it on its own line
bildirim:
  acik: false              # true: notify about long-lasting problems
```

## Privacy

- **Nothing leaves your computer.** No telemetry, no account, no internet connection.
- **Exception:** `sysblackbox-ros` joins your ROS network, which is usually unencrypted. It runs only while the
  Robotics page is open or ROS recording is on.
- **Recorded:** usage, temperatures, disk speed and the names of the busiest programs. With ROS recording: topic
  rates, message age and lost node names.
- **Never recorded:** command lines, window titles, file paths, ROS message contents.
- **Where:** `~/.local/state/sysblackbox`, readable only by your user.
- **Delete it:** History page → **Delete history**. To stop recording, set `acik: false`.

The window and the agent run as your normal user and never ask for root. Details, in Turkish:
[docs/GUVENLIK.md](docs/GUVENLIK.md).

## Build from source

On Ubuntu 22.04:

```sh
sudo apt install build-essential dpkg-dev pkg-config cargo-1.91 rustc-1.91 libgtk-4-dev libadwaita-1-dev
git clone https://github.com/Azmi580/sysblackbox.git
cd sysblackbox
./paketleme/deb-olustur.sh
sudo apt install ./target/paket/sysblackbox_0.1.0_amd64.deb
```

The optional packages are written to the same folder. To share a package, build it on 22.04: one built on a newer
Ubuntu will not install on older ones.

## Known limits

The package was installed, opened and removed in clean 22.04, 24.04 and 26.04 containers; the 20.04 package in a
20.04 container ([results](konteyner/SONUCLAR.md), in Turkish). Development happens on one Ubuntu 22.04 laptop with
an Intel processor and an NVIDIA card.

**Not tested yet**
- Wayland sessions
- AMD processors
- A real GNOME desktop on 20.04, 24.04 or later
- Other NVIDIA cards
- FPS with a real game
- Processor power (`sysblackbox-watt`) on real hardware

**Not available**
- Intel and AMD graphics cards
- Health data for NVMe drives
- Fan speed, if your computer does not report it
- Ending processes that belong to root or other users

On the development machine the idle agent uses about 0.5–0.8% of one core and 34 MB of memory. Yours may differ.

## License

Developed by **Azmi Öztaş**. Copyright © 2026 Azmi Öztaş.

Free and open source under the [GNU General Public License v3.0 or later](LICENSE): anyone may use, study, change and
share it. Shared versions must stay open under the same license and keep the copyright notice.
