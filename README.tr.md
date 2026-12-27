<div align="center">

<img src="packaging/icons/sysblackbox.svg" alt="sysblackbox logosu: üstünde nabız çizgisi olan kara kutu" width="128">

# sysblackbox

### Bilgisayarın neden yavaşladı? Artık söylüyor.

Ubuntu için, geçmişi kara kutu gibi kaydeden ve yavaşlığın nedenini açık bir dille söyleyen görev yöneticisi.

<p>
  <a href="https://github.com/Azmi580/sysblackbox/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/Azmi580/sysblackbox/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <a href="https://github.com/Azmi580/sysblackbox/releases/latest"><img alt="Son sürüm" src="https://img.shields.io/github/v/release/Azmi580/sysblackbox?label=s%C3%BCr%C3%BCm&color=FF7A45"></a>
  <a href="LICENSE"><img alt="Lisans" src="https://img.shields.io/badge/lisans-GPL--3.0--or--later-35C5F0"></a>
  <a href="#gizlilik"><img alt="Telemetri yok" src="https://img.shields.io/badge/telemetri-yok-2EA44F"></a>
  <a href="#gizlilik"><img alt="Root gerekmez" src="https://img.shields.io/badge/root-gerekmez-2EA44F"></a>
  <a href="CONTRIBUTING.md"><img alt="Katkıya açık" src="https://img.shields.io/badge/katk%C4%B1ya-a%C3%A7%C4%B1k-FF7A45"></a>
  <a href="https://github.com/Azmi580/sysblackbox/commits/main"><img alt="Son commit" src="https://img.shields.io/github/last-commit/Azmi580/sysblackbox?label=son%20commit&color=6E7781"></a>
  <img alt="Türkçe, İngilizce" src="https://img.shields.io/badge/dil-T%C3%BCrk%C3%A7e%20%7C%20English-8957E5">
</p>
<p>
  <a href="#kurulum"><img alt="Ubuntu 20.04, 22.04, 24.04, 26.04" src="https://img.shields.io/badge/Ubuntu-20.04%20%7C%2022.04%20%7C%2024.04%20%7C%2026.04-E95420?logo=ubuntu&logoColor=white"></a>
  <a href="Cargo.toml"><img alt="Rust" src="https://img.shields.io/badge/Rust-1.85%2B-B7410E?logo=rust&logoColor=white"></a>
  <img alt="GTK 4" src="https://img.shields.io/badge/GTK-4-4A86CF?logo=gtk&logoColor=white">
  <a href="#ros"><img alt="ROS: Noetic, Foxy – Lyrical" src="https://img.shields.io/badge/ROS-Noetic%20%7C%20Foxy%20%E2%80%93%20Lyrical-22314E?logo=ros&logoColor=white"></a>
  <img alt="Docker, Podman" src="https://img.shields.io/badge/Docker%20%7C%20Podman-izleme-2496ED?logo=docker&logoColor=white">
</p>

**[Kurulum](#kurulum) · [Özellikler](#özellikler) · [Görüntüler](#görüntüler) · [ROS](#ros) · [Gizlilik](#gizlilik) · [English](README.md)**

<img src="docs/images/tour.gif" alt="Özet, Geçmiş, İşlemci, Robotik ve Oyun sayfaları sırayla" width="860">

<sub>Görüntülerdeki değerler deneme verisidir. **Azmi Öztaş** tarafından geliştirilmiştir.</sub>

</div>

> [!NOTE]
> İlk herkese açık sürüm, pürüzler çıkabilir. Neyin denenmediği [Bilinen sınırlar](#bilinen-sınırlar) bölümünde;
> sorun görürsen [bildir](https://github.com/Azmi580/sysblackbox/issues).

## Neden bir görev yöneticisi daha?

| Alışılmış görev yöneticisi | sysblackbox |
|---|---|
| **Şu an** ne olduğunu gösterir | **O an** ne olduğunu da gösterir: son 24 saat ayrıntılı, 30 gün özet |
| "İşlemci %100" | "İşlemci ısındığı için hızını düşürüyor", yanında kanıtıyla |
| Yorumu sana bırakır | Nedeni söyler; kanıt yetmiyorsa tahmin yürütmez |
| ROS'u bilmez | Topic yavaşlayınca bilgisayarın o anda ne durumda olduğunu gösterir |

## Özellikler

**Nedeni bul**
- **Neden yavaşladı?** Aşırı ısınmayı, bellek yetersizliğini, disk beklemesini, dolan işlemciyi (ve onu dolduran
  programı) ve ekran kartının sınırlarını fark eder.
- **Kara kutu:** 24 saatlik ayrıntılı, 30 günlük özet geçmiş. İstediğin ana dön; o sırada ne olduğunu ve en çok
  hangi programların çalıştığını gör.
- **Karşılaştırma:** iki zaman aralığını yan yana koyar. "Dün hızlıydı, bugün yavaş."
- **Bildirim:** uzun süren sorunları haber verir, varsayılan kapalı.

**Her şeyi gör**
- İşlemci (her çekirdek), bellek, disk, ağ, pil, fan
- Ekran kartı: NVIDIA, Intel ve AMD; paylaşımlı ve harici. Kartın verdiği kadarıyla kullanım, bellek, sıcaklık, güç ve
  saat hızları
- Disk sağlığı (SATA disklerde bozuk sektör) ve pil yıpranması
- Docker ve Podman konteynerleri, yalnız izleme
- Üst barda kullanım ve sıcaklık
- Yüzen gösterge (`sysblackbox --mini`): CPU, GPU, RAM ve canlı FPS için küçük, üstte kalan pencere

**Müdahale et**
- İşlemleri ara, sırala, sonlandır; her birinin işlemciyi ne kadar beklediğini gör
- Başlangıç uygulamalarını aç, kapat
- Oyun modu: geçici performans güç profili
- Kopyalanabilir sistem raporu; kullanıcı adı, bilgisayar adı, seri numarası ve ağ adresi içermez

**ROS** (isteğe bağlı paket): node'lar, topic hızı, sapma ve mesaj yaşı. Bkz. [ROS](#ros).

**Oyun** (deneysel): MangoHud 0.6.9 ve üstüyle FPS grafiği, %1 low, takılmalar ve oturum sonu raporu. Yalnız MangoHud
ile başlatılan oyunlarda çalışır; gerçek bir oyunla henüz denenmedi.

Türkçe ve İngilizce, açık ve koyu tema, biri renk körü dostu birkaç grafik paleti. Sende olmayan donanımın sayfası
gizlenir ya da olmadığını yazar.

## Görüntüler

| Geçmiş: istediğin ana dön | Her çekirdek ayrı |
|---|---|
| ![Geçmiş: istediğin ana dön](docs/images/history.png) | ![Her çekirdek ayrı](docs/images/processor.png) |

| ROS topic'leri | FPS ve takılmalar |
|---|---|
| ![ROS topic'leri](docs/images/robotics.png) | ![FPS ve takılmalar](docs/images/games.png) |

| Docker ve Podman | Açık tema |
|---|---|
| ![Docker ve Podman](docs/images/containers.png) | ![Açık tema](docs/images/light-theme.png) |

## Kurulum

**Ubuntu 22.04, 24.04 ve 26.04.** Terminale tek komut yapıştır:

```sh
wget -O /tmp/sysblackbox.deb https://github.com/Azmi580/sysblackbox/releases/latest/download/sysblackbox.deb && sudo apt install /tmp/sysblackbox.deb
```

**Ubuntu 20.04:**

```sh
wget -O /tmp/sysblackbox-ubuntu20.04.deb https://github.com/Azmi580/sysblackbox/releases/latest/download/sysblackbox-ubuntu20.04.deb && sudo apt install /tmp/sysblackbox-ubuntu20.04.deb
```

Terminalde indirmek istemezsen `.deb` dosyasını [Releases](https://github.com/Azmi580/sysblackbox/releases/latest)
sayfasından al. Güncellemek için aynı komutu yeniden çalıştır.

Kurunca uygulama menüsünden **sysblackbox**'ı aç. Varsayılan olarak oturumla başlamaz; istersen üst bar simgesinin
menüsünden **Oturum açılınca başlat**'ı işaretle. Yüzen gösterge menüden ya da `sysblackbox --mini` ile açılır.

20.04 paketinde **pencere yoktur**, çünkü Ubuntu 20.04'te GTK 4 bulunmuyor. Üst barda kullanım ve sıcaklığı, menüsünde
anlık değerleri gösterir.

<details>
<summary>Kaldırma</summary>

Üst bar menüsünden **Oturum açılınca başlat**'ı kapatıp **Çıkış**'ı seç, sonra:

```sh
sudo apt remove sysblackbox
rm -r ~/.local/state/sysblackbox ~/.config/sysblackbox   # isteğe bağlı: geçmiş kaydı ve ayarlar
```
</details>

### İsteğe bağlı paketler

| Paket | Ne ekler | Ne ister |
|---|---|---|
| `sysblackbox-ros` | Robotik sayfası ve ROS kaydı | Kurulu bir ROS |

Ana paketten sonra aynı şekilde kurulur:

```sh
wget -O /tmp/sysblackbox-ros.deb https://github.com/Azmi580/sysblackbox/releases/latest/download/sysblackbox-ros.deb && sudo apt install /tmp/sysblackbox-ros.deb
```

## ROS

| ROS | Ubuntu | Köprünün konteynerde canlı denemesi | Aynı deneme, kurulu paketle |
|---|---|---|---|
| Noetic (ROS 1) | 20.04 | geçti | geçti |
| Foxy | 20.04 | geçti | denenmedi |
| Galactic | 20.04 | geçti | denenmedi |
| Humble | 22.04 | geçti | geçti |
| Iron | 22.04 | geçti | denenmedi |
| Jazzy | 24.04 | geçti | geçti |
| Kilted | 24.04 | geçti | denenmedi |
| Lyrical | 26.04 | geçti | geçti |
| Rolling | 26.04 | geçti | denenmedi |

- Birden çoğu kuruluysa en yeni ROS 2 kullanılır. Başkasını seçmek için `ros_dagitimi` yaz (bkz. [Ayarlar](#ayarlar)).
- Yalnız izler: yayın yapmaz, servis çağırmaz, parametre değiştirmez.
- Bir topic'i ölçmek için ona abone olur. Hangileri olduğunu sen seçersin, en çok 8.
- Ubuntu 20.04'te pencere olmadığından ROS verisi kaydedilebilir ama görüntülenemez.

## Ayarlar

Kendi ayarlarını `~/.config/sysblackbox/ayar.yaml` dosyasına yaz, sonra sysblackbox'tan çıkıp yeniden aç. Bütün
seçeneklerin açıklaması [config/default.yaml](config/default.yaml) içinde. En çok işe yarayanlar:

```yaml
kara_kutu:
  acik: true               # false: hiçbir şey kaydedilmez
  ayrinti_saat: 24         # ayrıntılı geçmiş, saat
  ozet_gun: 30             # özet geçmiş, gün
  en_cok_mb: 64            # boyut sınırı; önce en eskisi silinir
  ros_kaydi: false         # true: ROS da kaydedilir; köprü oturum boyunca çalışır
  ros_topicleri: ["/scan"] # kaydedilecek topic'ler, en çok 8
  ros_domain_id: 0         # yalnız ROS 2; .bashrc'de veriyorsan buraya da yaz
  ros_dagitimi:            # ör. noetic: birden çok ROS kuruluysa hangisi kullanılsın; tek başına bir satırda durmalı
bildirim:
  acik: false              # true: uzun süren sorunlar haber verilir
```

## Gizlilik

- **Hiçbir şey bilgisayarından çıkmaz.** Telemetri, hesap ve internet bağlantısı yok.
- **İstisna:** `sysblackbox-ros`, çoğunlukla şifresiz olan ROS ağına katılır. Yalnız Robotik sayfası açıkken ya da
  ROS kaydı açıksa çalışır.
- **Kaydedilenler:** kullanım, sıcaklık, disk hızı ve en çok kaynak kullanan programların adı. ROS kaydı açıksa topic
  hızı, mesaj yaşı ve kaybolan node adları.
- **Hiç kaydedilmeyenler:** komut satırı, pencere başlığı, dosya yolu, ROS mesajlarının içeriği.
- **Yeri:** `~/.local/state/sysblackbox`; yalnız senin kullanıcın okuyabilir.
- **Silmek için:** Geçmiş sayfası → **Kaydı sil**. Kaydı durdurmak için `acik: false` yaz.

Pencere ve ajan normal kullanıcı yetkisiyle çalışır, asla root istemez. Ayrıntı: [docs/security.md](docs/security.md).

## Kaynaktan derleme

Ubuntu 22.04'te:

```sh
sudo apt install build-essential dpkg-dev pkg-config cargo-1.91 rustc-1.91 libgtk-4-dev libadwaita-1-dev
git clone https://github.com/Azmi580/sysblackbox.git
cd sysblackbox
./packaging/build-deb.sh
sudo apt install ./target/paket/sysblackbox_0.1.0_amd64.deb
```

İsteğe bağlı paketler aynı klasöre yazılır. Paketi paylaşacaksan 22.04'te üret: yeni Ubuntu'da üretilen
paket eskisine kurulmaz.

## Bilinen sınırlar

Paket temiz 22.04, 24.04 ve 26.04 konteynerlerinde; 20.04 paketi de 20.04 konteynerinde kuruldu, açıldı ve kaldırıldı
([sonuçlar](tests/containers/RESULTS.md)). Geliştirme, Intel işlemcili ve NVIDIA ekran kartlı tek bir Ubuntu 22.04
dizüstünde yapılıyor.

**Henüz denenmedi**
- Wayland oturumu
- AMD işlemciler ve AMD ekran kartları (yalnız benzetilmiş veriyle sınandı)
- 20.04'te ve 24.04 ile sonrasında gerçek GNOME masaüstü
- Başka NVIDIA kartlar
- Gerçek bir oyunla FPS

**Yok**
- İşlemcinin watt değeri: Linux bunu yalnız root'a okutur
- NVMe disklerin sağlık bilgisi
- Intel ekran kartında sıcaklık ve güç; kullanım yüzdesi yalnız senin programlarını sayar
- Bilgisayarın bildirmiyorsa fan hızı
- Root'a veya başka kullanıcılara ait işlemleri sonlandırma

Geliştirme makinesinde ajan boştayken tek çekirdeğin yaklaşık %0,5-0,8'ini ve 34 MB bellek kullanıyor. Seninkinde
farklı olabilir.

## Lisans

**Azmi Öztaş** tarafından geliştirilmiştir. Telif hakkı © 2026 Azmi Öztaş.

Özgür ve açık kaynaktır; [GNU Genel Kamu Lisansı v3.0 veya üstü](LICENSE) ile dağıtılır. Herkes kullanabilir,
inceleyebilir, değiştirebilir ve paylaşabilir. Paylaşılan sürümler aynı lisansla açık kalmalı ve telif bildirimini korumalıdır.
