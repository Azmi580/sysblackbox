# Konteyner denemeleri

Rootless podman 3.4.4 ile, resmi `ubuntu` ve `ros` imajlarında, 27 Aralık 2026. "Geçti" yalnız burada gerçekten
çalıştırılan adım için yazılır. Kaynak commit'leri:

- `d7324e0`: Ubuntu bölümünün tamamı, 20.04 paketi, yükseltme, kurulu köprü. Paketler, bu commit'in üstüne yalnız
  `packaging/` ve `tests/containers/` değişiklikleri (tek klasör, SHA256SUMS, lintian açıklaması) eklenerek üretildi.
- `edf3662` üstüne ROS değişiklikleri: Galactic, Iron, Kilted ve Rolling denemeleri. Klasörler o gün yeni düzene
  geçmemişti.
- `7e83b8b` üstüne yeni klasör düzeni ve XML düzeltmesi: Noetic, Foxy, Humble, Jazzy, Lyrical kaynaktan; Noetic ve
  Humble ayrıca kurulu paketle.

Yinelemek için: `tests/containers/run.sh` (hepsi), `tests/containers/run.sh 24.04 jazzy` (seçerek),
`COMMIT=HEAD tests/containers/run.sh` (yarım kalmış değişiklikler karışmadan).

## Ubuntu

| Madde | 22.04 | 24.04 | 26.04 | 20.04 |
|---|---|---|---|---|
| **Tek paket:** 22.04'te üretilen `.deb`, değiştirilmeden | **geçti** | **geçti** | **geçti** | **kurulmadı**, kendi paketi var |
| Rust | 1.91 (dağıtım) | 1.97 (dağıtım) | 1.97 (dağıtım) | rustup (depodaki en yeni 1.80, gereken 1.85) |
| Yerel derleme | geçti | geçti | geçti | penceresiz geçti |
| Birim testleri | 377 geçti | 377 geçti | 377 geçti | penceresiz 281 geçti |
| Yerel `.deb` üretimi, `check-deb.sh` | geçti | geçti | geçti | penceresiz geçti |
| Yerel `.deb` ile kurma, çalıştırma, kaldırma | geçti | geçti | geçti | penceresiz geçti |
| Ajan `--bir-kez` | geçti | geçti | geçti | geçti |

Her sistemde 3 test atlandı; canlı servis isterler.

`check-deb.sh` bu imajlarda bağımlılık çözümünü atlar (apt paket listesi yok); bağımlılıklar gerçek kurulumla sınandı.
Paketi durdurmayan, bilinen bulgular:

- 24.04 ve 26.04'ün appstreamcli'si `app-categories-missing` hatası da verir.

### Tek paket ayrıntısı

| Adım | 22.04 | 24.04 | 26.04 |
|---|---|---|---|
| `apt install ./paket.deb` (temiz imaj) | geçti | geçti | geçti |
| `dpkg -V`, `ldd` | geçti | geçti | geçti |
| Pencere `--demo`, 13 sayfanın her biri, Xvfb | geçti | geçti | geçti |
| Ajan ve pencere birlikte, demosuz | geçti | geçti | geçti |
| GTK uyarısı veya hatası | yok | yok | yok |
| Kaldırınca sistemde kalan dosya | yok | yok | yok |
| GTK / libadwaita / glibc | 4.6.9 / 1.1.7 / 2.35 | 4.14.5 / 1.5.0 / 2.39 | 4.22.4 / 1.9.1 / 2.43 |

- Paketin 22.04'te üretilmesi şarttır: glibc yalnız ileriye uyumludur.
- 24.04'te adı değişen paketler (`libglib2.0-0` yerine `libglib2.0-0t64`) eski adı da sağladığı için `Depends`
  değişmeden çözülür.
- Kaldırınca ev klasöründe kara kutu kayıtları (`~/.local/state/sysblackbox`) kalır.

### 20.04 paketi (penceresiz)

Tek paket 20.04'te şu bağımlılıklarda durur: `libc6 >= 2.35` (20.04'te 2.31), `libgtk-4-1` ve `libadwaita-1-0`
(depoda yok). Bu yüzden 20.04 için yalnız ajanı içeren ayrı paket üretilir:
`sysblackbox_0.1.0_ubuntu20.04_amd64.deb`, sürümü `0.1.0~focal`, bağımlılıkları `libc6 >= 2.30` ve `libgcc-s1`.

| Adım (temiz `ubuntu:20.04`) | Sonuç |
|---|---|
| Kurma, `dpkg -V`, `ldd`, `--bir-kez` | geçti |
| Uygulama menüsü kaydı yalnız ajanı başlatıyor | geçti |
| Ajan özel D-Bus'ta: üst bar ögesi, soketten ölçüm, düzgün kapanma | geçti |
| Menüde "Paneli aç" yerine işlemci ve bellek değerleri | geçti |
| Kaldırınca sistemde kalan dosya | yok |
| 22.04'te bu paketin üstüne ana paketi kurma (apt yükseltme sayıyor) | geçti |

Pencereyi 20.04'e getirmek için seçenekler; hiçbiri denenmedi:

| Seçenek | Değerlendirme |
|---|---|
| GTK4'ü pakete gömmek | GTK 4.6.9 GLib 2.66, Pango 1.50, Wayland 1.20 ister; 20.04'te 2.64, 1.44, 1.18 var. Bunları da derleyip güvenlik güncellemelerini üstlenmek gerekir |
| Flatpak | Kitaplık sorununu çözer. Ama uygulama kendi süreç alanında çalışır: işlem listesi ve sonlandırma ana makineyi göremez |

## ROS

Köprü kaynak klasöründen, konteynerler ağsız.

| ROS | Ubuntu | Python | Birim testleri | Canlı, Fast DDS | Canlı, CycloneDDS | Canlı, roscore (`ros/ros1/`) | `ros/start.sh` ROS'u kendisi buluyor |
|---|---|---|---|---|---|---|---|
| Noetic | 20.04 | 3.8 | geçti | ROS 1 | ROS 1 | geçti | geçti |
| Foxy | 20.04 | 3.8 | geçti | geçti | geçti | ROS 2 | geçti |
| Galactic | 20.04 | 3.8 | geçti | geçti | geçti | ROS 2 | geçti |
| Humble | 22.04 | 3.10 | geçti | geçti | geçti | ROS 2 | geçti |
| Iron | 22.04 | 3.10 | geçti | geçti | geçti | ROS 2 | geçti |
| Jazzy | 24.04 | 3.12 | geçti | geçti | geçti | ROS 2 | geçti |
| Kilted | 24.04 | 3.12 | geçti | geçti | geçti | ROS 2 | geçti |
| Lyrical | 26.04 | 3.14 | geçti | geçti | geçti | ROS 2 | geçti |
| Rolling | 26.04 | 3.14 | geçti | geçti | geçti | ROS 2 | geçti |

Humble, ana makinede de iki DDS ile geçti. Ubuntu sürümleri imajların kendisinden okundu. Foxy, Galactic, Iron ve
Kilted'ın desteği bitti ([REP-2000](https://ros.org/reps/rep-2000.html)).

### Noetic ve Foxy birlikte

Foxy imajına Noetic imajının `/opt/ros/noetic` klasörü eklenerek denendi (bir kerelik deneme, `run.sh` içinde yok).

| Durum | Seçilen |
|---|---|
| Hiçbir ortam yüklü değil | Foxy |
| Yalnız `ROS_DISTRO=noetic` verilmiş | Noetic |
| Noetic ortamı yüklü | Noetic |
| Foxy ortamı yüklü | Foxy |
| Foxy yüklü, ayarda `ros_dagitimi: noetic` | Noetic |
| Noetic yüklü, ayarda `ros_dagitimi: foxy` | Foxy |

### Kurulu köprü

`sysblackbox-ros` paketi ana paketle birlikte kuruldu; köprü `/usr/lib/sysblackbox/ros/baslat.sh` yolundan (yeni düzende `start.sh`) açıldı.

| Madde | Noetic (20.04 paketiyle) | Humble | Jazzy | Lyrical |
|---|---|---|---|---|
| İki paketi birlikte kurma | geçti | geçti | geçti | geçti |
| ROS ortamı yüklü değilken dağıtımı kendisi buluyor | geçti | geçti | geçti | geçti |
| Canlı test (ROS 2'de Fast DDS) | geçti (3 senaryo) | geçti | geçti | geçti |
| Kaldırınca sistemde kalan dosya | yok | yok | yok | yok |

Kurulu paket Foxy, Galactic, Iron, Kilted ve Rolling'de denenmedi.

## Konteyner sayfası

Rootless podman konteynerinin ana makinedeki yolu:

    /sys/fs/cgroup/user.slice/user-UID.slice/user@UID.service/user.slice/libpod-<kimlik>.scope/container

- `crates/kaynaklar` konteyneri buldu; işlemci yüzdesi ve bellek doğru okundu.
- **Hata:** bellek sınırı "yok" görünüyor. `crun` sınırı `.scope` altındaki `container` grubuna yazıyor, kod ise
  `.scope` düzeyine bakıyor. Alt grubu da okuyan yama kopyada denendi, sınır doğru okundu.
- Disk hızı görünmüyor: Ubuntu 22.04 kullanıcıya yalnız `memory` ve `pids` denetleyicisini açıyor. Bu beklenen durum.

## Denenmeyenler

Gerçek GNOME oturumu ve üst bar simgesi, Wayland, oturum açılışında başlama, NVIDIA, önerilen paketlerle
(`Recommends`) gerçek kurulum, Docker, root ile çalışan podman.

`sysblackbox-watt` paketi iptal edildi.

## Ortam notları

- 22.04'ün podman/crun sürümü yeni `fchmodat2` çağrısını yanlış kodla reddediyor; 24.04 ve 26.04 içinde `tar` ve
  `dpkg-deb -x` hata veriyor. `scripts/common.sh` bunu yalnız deneme konteynerinde aşar; paketle ilgisi yoktur.
- `--cpus` rootless modda kullanılamadı; onun yerine her konteyner iki çekirdeğe bağlandı.
