<img src="paketleme/simge/sysblackbox.svg" alt="" width="96" align="left">

# sysblackbox

[![CI](https://github.com/Azmi580/sysblackbox/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Azmi580/sysblackbox/actions/workflows/ci.yml)
[![Lisans: GPL-3.0-or-later](https://img.shields.io/badge/lisans-GPL--3.0--or--later-35C5F0)](LICENSE)
[![Ubuntu 20.04 | 22.04 | 24.04 | 26.04](https://img.shields.io/badge/Ubuntu-20.04%20%7C%2022.04%20%7C%2024.04%20%7C%2026.04-E95420?logo=ubuntu&logoColor=white)](#kurulum)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-B7410E?logo=rust&logoColor=white)](Cargo.toml)
![GTK 4](https://img.shields.io/badge/GTK-4-4A86CF?logo=gtk&logoColor=white)
[![ROS: Noetic | Foxy – Lyrical](https://img.shields.io/badge/ROS-Noetic%20%7C%20Foxy%20%E2%80%93%20Lyrical-22314E?logo=ros&logoColor=white)](#ros)
[![Telemetri yok](https://img.shields.io/badge/telemetri-yok-2EA44F)](#gizlilik)

[English](README.md) · **Azmi Öztaş** tarafından geliştirilmiştir · [GPL-3.0-or-later](LICENSE)

**Ubuntu için, bilgisayarının neden yavaşladığını söyleyen görev yöneticisi.**

Bilgisayarının kısa geçmişini tutar, yavaşlığın nedenini açık bir dille söyler ve dayandığı ölçümleri gösterir.
Kanıt yetmiyorsa tahmin yürütmez, bunu yazar.

![Yavaşlığın nedenini söyleyen Özet sayfası](docs/ekran/ozet-sorun.png)

> **Durum:** geliştirmenin başında, henüz yayınlanmış sürüm yok. Neyin denenmediği
> [Bilinen sınırlar](#bilinen-sınırlar) bölümünde.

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
- NVIDIA ekran kartı: kullanım, VRAM, sıcaklık, güç, saat hızları, kısıtlama nedenleri, işlemler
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
| ![Geçmiş: istediğin ana dön](docs/ekran/gecmis.png) | ![Her çekirdek ayrı](docs/ekran/islemci.png) |

| ROS topic'leri | FPS ve takılmalar |
|---|---|
| ![ROS topic'leri](docs/ekran/robotik.png) | ![FPS ve takılmalar](docs/ekran/oyun.png) |

| Docker ve Podman | Açık tema |
|---|---|
| ![Docker ve Podman](docs/ekran/konteyner.png) | ![Açık tema](docs/ekran/acik-tema.png) |

## Kurulum

> Henüz yayınlanmış sürüm yok. Bu adımlar ilk sürüm [Releases](https://github.com/Azmi580/sysblackbox/releases)
> sayfasına konunca geçerli olur. O zamana kadar [kaynaktan derle](#kaynaktan-derleme).

Ubuntu sürümüne uygun paketi indir, indirdiğin klasörde tek komut çalıştır:

| Ubuntu | Komut |
|---|---|
| 22.04, 24.04, 26.04 | `sudo apt install ./sysblackbox_0.1.0_amd64.deb` |
| 20.04 | `sudo apt install ./sysblackbox_0.1.0_ubuntu20.04_amd64.deb` |

20.04 paketinde **pencere yoktur**, çünkü Ubuntu 20.04'te GTK 4 bulunmuyor. Üst barda kullanım ve sıcaklığı, menüsünde
anlık değerleri gösterir.

Uygulama menüsünden **sysblackbox**'ı aç. Varsayılan olarak oturumla başlamaz; istersen üst bar simgesinin menüsünden
**Oturum açılınca başlat**'ı işaretle. Yüzen gösterge menüden ya da `sysblackbox --mini` komutuyla açılır.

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
| `sysblackbox-watt` | İşlemcinin watt cinsinden gücü | Ubuntu 22.04 veya üstü, bir sistem servisi |

Aynı şekilde kurulur: `sudo apt install ./sysblackbox-ros_0.1.0_all.deb`.

**`sysblackbox-watt` kurmadan önce:** Linux, işlemcinin güç sayacını yalnız root'a okutur. Servis geçici bir
kullanıcıyla ve tek yetkiyle çalışır: `CAP_DAC_READ_SEARCH`. Bu yetki, izinlerine bakmadan dosya okuyabilir. Servis
yalıtılmıştır, ağa çıkamaz ve dışarıdan girdi almaz. Yuvarlanmış watt değerini bilgisayardaki her kullanıcı ve program
görebilir; güvenmediğin kişilerle paylaştığın bilgisayara kurma.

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
seçeneklerin açıklaması [config/varsayilan.yaml](config/varsayilan.yaml) içinde. En çok işe yarayanlar:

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

Pencere ve ajan normal kullanıcı yetkisiyle çalışır, asla root istemez. Ayrıntı: [docs/GUVENLIK.md](docs/GUVENLIK.md).

## Kaynaktan derleme

Ubuntu 22.04'te:

```sh
sudo apt install build-essential dpkg-dev pkg-config cargo-1.91 rustc-1.91 libgtk-4-dev libadwaita-1-dev
git clone https://github.com/Azmi580/sysblackbox.git
cd sysblackbox
./paketleme/deb-olustur.sh
sudo apt install ./target/paket/sysblackbox_0.1.0_amd64.deb
```

İsteğe bağlı paketler aynı klasöre yazılır. Paketi paylaşacaksan 22.04'te üret: yeni Ubuntu'da üretilen
paket eskisine kurulmaz.

## Bilinen sınırlar

Paket temiz 22.04, 24.04 ve 26.04 konteynerlerinde; 20.04 paketi de 20.04 konteynerinde kuruldu, açıldı ve kaldırıldı
([sonuçlar](konteyner/SONUCLAR.md)). Geliştirme, Intel işlemcili ve NVIDIA ekran kartlı tek bir Ubuntu 22.04
dizüstünde yapılıyor.

**Henüz denenmedi**
- Wayland oturumu
- AMD işlemciler
- 20.04'te ve 24.04 ile sonrasında gerçek GNOME masaüstü
- Başka NVIDIA kartlar
- Gerçek bir oyunla FPS
- Gerçek donanımda işlemci gücü (`sysblackbox-watt`)

**Yok**
- Intel ve AMD ekran kartları
- NVMe disklerin sağlık bilgisi
- Bilgisayarın bildirmiyorsa fan hızı
- Root'a veya başka kullanıcılara ait işlemleri sonlandırma

Geliştirme makinesinde ajan boştayken tek çekirdeğin yaklaşık %0,5-0,8'ini ve 34 MB bellek kullanıyor. Seninkinde
farklı olabilir.

## Lisans

**Azmi Öztaş** tarafından geliştirilmiştir. Telif hakkı © 2026 Azmi Öztaş.

Özgür ve açık kaynaktır; [GNU Genel Kamu Lisansı v3.0 veya üstü](LICENSE) ile dağıtılır. Herkes kullanabilir,
inceleyebilir, değiştirebilir ve paylaşabilir. Paylaşılan sürümler aynı lisansla açık kalmalı ve telif bildirimini korumalıdır.
