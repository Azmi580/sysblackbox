# sysblackbox

[English](README.md)

Ubuntu 22.04 için, bilgisayarının yalnız ne kadar meşgul olduğunu değil **neden** yavaşladığını söylemeyi
amaçlayan bir sistem izleyici.

Çoğu izleyici sayıları gösterir, sonucu çıkarmayı sana bırakır. sysblackbox bilgisayarın kısa geçmişini tutmak,
bir şey yavaşladığında bu geçmişe bakmak ve nedeni, dayandığı ölçümlerle birlikte açık bir dille söylemek için
geliştiriliyor.

> **Durum:** geliştirmenin başında, henüz yayınlanmış sürüm yok. Canlı izleme bugün çalışıyor. Geçmiş kaydı ve
> "Neden yavaşladı?" açıklaması hâlâ yazılıyor; ayrıntı aşağıdaki tabloda.

<!-- Ekran görüntüsü yeri: docs/images/window.png buraya eklenecek. -->
*Ekran görüntüsü yakında.*

## Özellikler

| Özellik | Durum |
|---|---|
| Üst bar: işlemci ve NVIDIA ekran kartı kullanımı, sıcaklığı | Var |
| İşlemci: toplam ve çekirdek başına kullanım, saat hızı, sıcaklık | Var |
| Bellek ve takas alanı | Var |
| Diskler: okuma/yazma hızı, meşguliyet, bölümler | Var |
| NVIDIA ekran kartı: kullanım, VRAM, sıcaklık, güç, saat hızları, kısıtlama nedenleri, işlemler | Var |
| İşlemler: arama, sıralama, kendi işlemlerini sonlandırma veya zorla kapatma | Var |
| Başlangıç uygulamaları: açma ve kapatma | Var |
| Açık/koyu tema, grafik paletleri (biri renk körü dostu), Türkçe ve İngilizce pencere | Var |
| Kara kutu: 24 saatlik ayrıntılı, 30 günlük özet geçmiş | Yazılıyor |
| "Neden yavaşladı?": kanıtıyla birlikte teşhis | Yazılıyor |
| Konteynerler (Docker, Podman), yalnız izleme | Planlandı |
| Disk sağlığı ve pil yıpranması | Planlandı |
| ROS 2 node ve topic'leri, ayrı paket olarak | Planlandı |
| MangoHud ile oyun FPS grafiği | Planlandı |
| Intel ve AMD ekran kartları | Planlandı |

Donanımının veya sürücünün bildirmediği değerler gösterilmez.

## Kurulum

Henüz yayınlanmış paket yok. Yayınlandığında [sürümler sayfasından](https://github.com/Azmi580/sysblackbox/releases)
indirip şunu çalıştır:

```sh
sudo apt install ./sysblackbox_0.1.0_amd64.deb
```

Sonra uygulama menüsünden **sysblackbox**'ı aç. Bu, üst bar simgesini ekleyen ajanı da başlatır.

- **Oturum açılınca başlama** varsayılan olarak kapalıdır. Üst bar simgesinin menüsündeki
  *Oturum açılınca başlat* seçeneğiyle açabilirsin.
- Üst bar simgesi, Ubuntu'da hazır gelen AppIndicator eklentisini kullanır.
- NVIDIA sürücüsü zorunlu değildir. Yoksa ekran kartı bilgisi gösterilmez.
- Ayarların açıklaması: `/usr/share/doc/sysblackbox/examples/varsayilan.yaml`.

Kaldırmak için önce aynı menüden oturum açılınca başlamayı kapatıp *Çıkış*'ı seç, sonra şunu çalıştır:

```sh
sudo apt remove sysblackbox
```

Ayarların ev klasöründe kalır; paket onlara dokunmaz.

## Kaynaktan derleme

Ubuntu 22.04'te:

```sh
sudo apt install build-essential dpkg-dev pkg-config cargo-1.91 rustc-1.91 libgtk-4-dev libadwaita-1-dev
git clone https://github.com/Azmi580/sysblackbox.git
cd sysblackbox
./paketleme/deb-olustur.sh
sudo apt install ./target/paket/sysblackbox_0.1.0_amd64.deb
```

İlk derleme Rust bağımlılıklarını indirir. Paket yapmadan derlemek için:

```sh
PATH=/usr/lib/rust-1.91/bin:$PATH cargo build --release --locked
```

## Gizlilik

- Telemetri yok, hesap yok, ağ bağlantısı yok.
- Normal kullanıcı yetkisiyle çalışır, asla root istemez.
- Pencere ile ajan, yalnız senin kullanıcının açabildiği yerel bir soketle konuşur.
- Kara kutu tamamlandığında program adlarını tutacak, komut satırlarını tutmayacak; kayıt bilgisayarından çıkmayacak.

Kuralların tamamı: [docs/GUVENLIK.md](docs/GUVENLIK.md).

## Bilinen sınırlar

- Ubuntu 22.04 kurulu tek bir Intel + NVIDIA makinede geliştirildi. Diğer Ubuntu sürümleri denenmedi.
- Wayland oturumu ve AMD işlemciler denenmedi.
- Şimdilik yalnız NVIDIA ekran kartları destekleniyor.
- Fan hızı her makinede yoktur; yalnız NVIDIA sürücüsü bildirirse gösterilir.
- Root'a veya başka kullanıcılara ait işlemler listelenir ama sonlandırılamaz.

## Yol haritası

1. Kara kutu, "Neden yavaşladı?", özet sayfası
2. Konteynerler, disk sağlığı, pil yıpranması, sistem raporu
3. `.deb` olarak ilk sürüm (0.1)
4. ROS 2 sayfası (0.2)
5. Oyun FPS'i ve raporları
6. İsteğe bağlı işlemci gücü servisi, ardından PPA

Tasarım notları: [docs/MIMARI.md](docs/MIMARI.md).

## Lisans

Henüz seçilmedi (TBD).
