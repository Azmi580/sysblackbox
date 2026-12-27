<div align="center">

<img src="packaging/icons/sysblackbox.svg" alt="sysblackbox logo: a black box with a pulse line" width="128">

# sysblackbox

### Your computer slowed down. Now it tells you why.

A task manager for Ubuntu that records like a flight recorder and names the cause of a slowdown in plain language.

<p>
  <a href="https://github.com/Azmi580/sysblackbox/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/Azmi580/sysblackbox/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <a href="https://github.com/Azmi580/sysblackbox/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Azmi580/sysblackbox?label=release&color=FF7A45"></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-GPL--3.0--or--later-35C5F0"></a>
  <a href="#privacy"><img alt="No telemetry" src="https://img.shields.io/badge/telemetry-none-2EA44F"></a>
  <a href="#privacy"><img alt="No root needed" src="https://img.shields.io/badge/root-not%20needed-2EA44F"></a>
  <a href="CONTRIBUTING.md"><img alt="PRs welcome" src="https://img.shields.io/badge/PRs-welcome-FF7A45"></a>
  <a href="https://github.com/Azmi580/sysblackbox/commits/main"><img alt="Last commit" src="https://img.shields.io/github/last-commit/Azmi580/sysblackbox?label=last%20commit&color=6E7781"></a>
  <img alt="Turkish, English" src="https://img.shields.io/badge/language-English%20%7C%20T%C3%BCrk%C3%A7e-8957E5">
</p>
<p>
  <a href="#install"><img alt="Ubuntu 20.04, 22.04, 24.04, 26.04" src="https://img.shields.io/badge/Ubuntu-20.04%20%7C%2022.04%20%7C%2024.04%20%7C%2026.04-E95420?logo=ubuntu&logoColor=white"></a>
  <a href="Cargo.toml"><img alt="Rust" src="https://img.shields.io/badge/Rust-1.85%2B-B7410E?logo=rust&logoColor=white"></a>
  <img alt="GTK 4" src="https://img.shields.io/badge/GTK-4-4A86CF?logo=gtk&logoColor=white">
  <a href="#ros"><img alt="ROS: Noetic, Foxy – Lyrical" src="https://img.shields.io/badge/ROS-Noetic%20%7C%20Foxy%20%E2%80%93%20Lyrical-22314E?logo=ros&logoColor=white"></a>
  <img alt="Docker, Podman" src="https://img.shields.io/badge/Docker%20%7C%20Podman-monitoring-2496ED?logo=docker&logoColor=white">
</p>

**[Install](#install) · [Features](#features) · [Screenshots](#screenshots) · [ROS](#ros) · [Privacy](#privacy) · [Türkçe](README.tr.md)**

<img src="docs/images/en/tour.gif" alt="Overview, History, Processor, Robotics and Games pages in turn" width="860">

<sub>Values in the screenshots are demo data. Developed by **Azmi Öztaş**.</sub>

</div>

> [!NOTE]
> First public version. Expect rough edges; see [Known limits](#known-limits) for what has not been tested and
> [report problems](https://github.com/Azmi580/sysblackbox/issues).

## Why another task manager?

| A usual task manager | sysblackbox |
|---|---|
| Shows what is happening **now** | Also shows what happened **then**: 24 hours in detail, 30 days in summary |
| "CPU 100%" | "The processor is slowing itself down because it is hot", with the evidence |
| Leaves the reading to you | Names the cause; if the evidence is not enough, it does not guess |
| Does not know about ROS | When a topic slows down, shows what the computer was going through |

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
- Graphics cards: NVIDIA, Intel and AMD, integrated and discrete. Usage, memory, temperature, power and clocks, as far as
  the card reports them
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
| ![History: go back to any moment](docs/images/en/history.png) | ![Every core on its own](docs/images/en/processor.png) |

| ROS topics | FPS and stutters |
|---|---|
| ![ROS topics](docs/images/en/robotics.png) | ![FPS and stutters](docs/images/en/games.png) |

| Docker and Podman | Light theme |
|---|---|
| ![Docker and Podman](docs/images/en/containers.png) | ![Light theme](docs/images/en/light-theme.png) |

## Install

**Ubuntu 22.04, 24.04 and 26.04.** Paste one command into a terminal:

```sh
wget -O /tmp/sysblackbox.deb https://github.com/Azmi580/sysblackbox/releases/latest/download/sysblackbox.deb && sudo apt install /tmp/sysblackbox.deb
```

**Ubuntu 20.04:**

```sh
wget -O /tmp/sysblackbox-ubuntu20.04.deb https://github.com/Azmi580/sysblackbox/releases/latest/download/sysblackbox-ubuntu20.04.deb && sudo apt install /tmp/sysblackbox-ubuntu20.04.deb
```

If you would rather not download from the terminal, get the `.deb` from
[Releases](https://github.com/Azmi580/sysblackbox/releases/latest). To update, run the same command again.

Then open **sysblackbox** from the app menu. It does not start at login by default; tick **Start at login** in the
top bar icon's menu if you want that. Open the floating overlay from the menu or with `sysblackbox --mini`.

The 20.04 package has **no window**, because Ubuntu 20.04 does not ship GTK 4. It shows usage and temperature in the top
bar and current values in its menu.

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

Install them the same way, after the main package:

```sh
wget -O /tmp/sysblackbox-ros.deb https://github.com/Azmi580/sysblackbox/releases/latest/download/sysblackbox-ros.deb && sudo apt install /tmp/sysblackbox-ros.deb
```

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
explained, in Turkish, in [config/default.yaml](config/default.yaml). The most useful ones:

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
[docs/security.md](docs/security.md).

## Build from source

On Ubuntu 22.04:

```sh
sudo apt install build-essential dpkg-dev pkg-config cargo-1.91 rustc-1.91 libgtk-4-dev libadwaita-1-dev
git clone https://github.com/Azmi580/sysblackbox.git
cd sysblackbox
./packaging/build-deb.sh
sudo apt install ./target/paket/sysblackbox_0.1.0_amd64.deb
```

The optional packages are written to the same folder. To share a package, build it on 22.04: one built on a newer
Ubuntu will not install on older ones.

## Known limits

The package was installed, opened and removed in clean 22.04, 24.04 and 26.04 containers; the 20.04 package in a
20.04 container ([results](tests/containers/RESULTS.md), in Turkish). Development happens on one Ubuntu 22.04 laptop with
an Intel processor and an NVIDIA card.

**Not tested yet**
- Wayland sessions
- AMD processors and AMD graphics cards (checked with simulated data only)
- A real GNOME desktop on 20.04, 24.04 or later
- Other NVIDIA cards
- FPS with a real game

**Not available**
- Processor power in watts: Linux lets only root read it
- Health data for NVMe drives
- Temperature and power on Intel graphics; its usage counts only your own programs
- Fan speed, if your computer does not report it
- Ending processes that belong to root or other users

On the development machine the idle agent uses about 0.5–0.8% of one core and 34 MB of memory. Yours may differ.

## License

Developed by **Azmi Öztaş**. Copyright © 2026 Azmi Öztaş.

Free and open source under the [GNU General Public License v3.0 or later](LICENSE): anyone may use, study, change and
share it. Shared versions must stay open under the same license and keep the copyright notice.
