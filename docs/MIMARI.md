# sysblackbox: Mimari

Bilgisayarın neden yavaşladığını söyleyen görev yöneticisi. Ubuntu 22.04 için hafif ve açık kaynak.
Durum: 0.1 adayı (2026-12-27); robotik, oyun ve watt parçaları da yazıldı, gerçek donanım denemeleri bekliyor. Güvenlik kuralları: [GUVENLIK.md](GUVENLIK.md).

## Hedefler

- Ubuntu 22.04 (GNOME 42) kullanan her makinede çalışmak: Intel/AMD, NVIDIA'lı/NVIDIA'sız, X11/Wayland.
- Bütün gün açık kalabilecek kadar az kaynak tüketmek.
- Bir sensör ya da sürücü yoksa çökmemek, o bölümü gizlemek veya nedenini yazmak.

## Genel yapı

```
 /proc, /sys, NVML                      MangoHud kayıt dosyası
        |                                       |
        v                                       |
 +--------------+    Unix soketi     +----------v---------+
 |    ajan      | -----------------> |      pencere       |
 | sürekli açık |                    | tıklayınca açılır, |
 | GTK yüklemez |                    | kapanınca biter    |
 +--------------+                    +--------------------+
   |         ^
   | D-Bus   | Unix soketi (yuvarlanmış watt)
   v         |
 üst bar   +-------------------------+
 yazısı    | watt servisi            |
           | root, isteğe bağlı      |
           +-------------------------+
```

| Parça | Görevi | Ne zaman çalışır |
|---|---|---|
| Ajan | Sensörleri okur, üst bara `CPU %100 70°C` yazar | Oturum boyunca |
| Pencere | Grafikler, çekirdekler, GPU, RAM, işlemler, FPS | Yalnız açıkken |
| Watt servisi | CPU güç sayacını okur | Kuruluysa |

## Kararlar ve nedenleri

### 1. Dil: Rust, arayüz: GTK4 + libadwaita

Python + GTK4 de değerlendirildi. İlk sürümü daha hızlı çıkarırdı ve katkı vermek daha kolay olurdu.
Belirleyici olan, programın bütün gün açık kalması. Geliştirme makinesindeki Python ölçümleri:

- psutil ile bütün işlemleri taramak: 42-65 ms CPU
- GTK4 yüklü Python süreci, pencere çizilmeden: 133-169 MB RSS (paylaşılan kütüphaneler dahil)

Rust karşılığı henüz ölçülmedi; kazanç aşağıdaki hedeflerle sınanacak.
22.04 deposunda GTK 4.6.9, libadwaita 1.1.7 ve Rust 1.75-1.91 var. Arayüz bağlaması GTK 4.6 ile
uyumlu bir sürüme sabitlenecek (aday: gtk4-rs 0.9).

### 2. Ajan ve pencere ayrı süreç

GTK bir kez yüklenince belleği kolay geri vermez. Ayırınca, pencere kapalıyken yalnız küçük ajan kalır.
İşlem listesi de yalnız ilgili sekme açıkken taranır.

### 3. Üst bar: StatusNotifierItem etiketi

Ubuntu'nun hazır AppIndicator eklentisi `XAyatanaLabel` alanını saatin olduğu bölgede yazı olarak
gösteriyor (22.04'teki eklentinin kodunda doğrulandı). D-Bus üzerinden konuşulur, GTK3 gerekmez.

Sınır: tek sol tık menüyü açar, çift tık doğrudan "aç" sinyali yollar. Bu yüzden menünün ilk satırı
"Paneli aç" olacak. Tek tıkla açılması için ayrı bir GNOME eklentisi yazıp her GNOME sürümünde
bakımını yapmak gerekir; ilk sürümde yok.

### 4. NVIDIA: NVML, çalışma anında yüklenir

`libnvidia-ml.so.1` varsa kullanım, sıcaklık, watt ve VRAM gösterilir; yoksa bölüm gizlenir.
Sürücü paketin zorunlu bağımlılığı değildir.

**Intel ve AMD** kartlar `/sys/class/drm`, `hwmon` ve `/proc/PID/fdinfo` üzerinden, root'suz okunur:

- Intel kullanım yüzdesi yalnız kullanıcının kendi süreçlerinden toplanır; eksik olabileceği ekranda belirtilir.
  Intel sıcaklık ve güç vermez.
- Paylaşımlı kartın kendi belleği yoktur; kullandığı RAM ayrı gösterilir, VRAM gibi sunulmaz.
- Harici kart uykudaysa okunmaz ki uyanıp pil yemesin; "uykuda" yazılır.
- Üst barda hangi kartın görüneceği `ust_bar.gpu_secimi` ayarıyla seçilir.
- Intel UHD 630 ile denendi. AMD, Arc ve uyuyan kart yalnız sahte veriyle sınandı.

### 5. FPS: MangoHud 0.6.9 ve üstü

Linux'ta çalışan her uygulamanın FPS'ini dışarıdan veren genel bir yol bilmiyoruz; oyunun içinden ölçülmeli.
MangoHud ölçer, panel kayıt dosyasını izleyip grafiğe çevirir.

- 22.04 deposundaki 0.6.5 kaydı ancak bitince yazıyor, canlı grafik için kullanılamaz.
- 0.6.9 ve 0.8.1 her örneği hemen dosyaya yazıyor (kaynak kodda doğrulandı).
- 0.8.2-0.8.4 glibc 2.38 ister, 22.04'te çalışmaz. 0.8.1 FPS'i doğru verdi ama vkcube ve glmark2 çıkışta çöktü;
  0.7.2 birer denemede temizdi. Bu yüzden 20.04 ve 22.04'te 0.7.2 önerilir (az denendi).
- Yalnız MangoHud ile başlatılan oyunların FPS'i görünür. Kurulu değilse panel yönerge gösterir.

### 6. CPU watt: isteğe bağlı küçük root servisi

Güç sayacı (`energy_uj`), PLATYPUS açığı (CVE-2020-8694) yüzünden yalnız root'a açık. İzinleri herkese açmak
veya bütün paneli root çalıştırmak güvenli değil. Servis dışarıdan girdi almaz, ağa kapalıdır, yalnız
1 saniyelik ortalamayı yuvarlanmış watt olarak verir. Kurulu değilse watt alanı gizlenir.

### 7. Otomatik başlama

Oturum açılınca ajan başlar, varsayılan 10 saniye bekler ve pencere açmadan üst bara yerleşir.
Panelden açılıp kapatılabilir. Çarpı yalnız pencereyi kapatır; tam çıkış menüdeki "Çıkış" ile olur.

### 8. Ayarlar: açıklamalı yaml

Yenileme süreleri, sıcaklık eşikleri, renk sınırları, açılış gecikmesi, grafik uzunluğu ve üst bar yazısının
biçimi koda gömülmez, `config/varsayilan.yaml` dosyasından okunur. Kullanıcı ayarı `~/.config` altında durur.

### 9. Dağıtım: önce .deb, sonra PPA

`.deb` otomatik başlatmayı ve servisi doğal kurar. PPA otomatik güncelleme sağlar.
Flatpak'in yalıtımı işlem listesi ve root servisiyle çatışır; AppImage servis kurulumuna uygun değil.

### 10. Güvenlik

Ek yetki yalnız isteğe bağlı watt servisinde bulunur; ajan ve pencere normal kullanıcıyla çalışır, internete
çıkmaz. Kuralların tamamı [GUVENLIK.md](GUVENLIK.md) dosyasında.

### 11. Görev yöneticisi

- **İşlemler:** uygulamalar ve arka plan işlemleri; CPU, RAM, disk, kullanıcı; arama, sıralama, sonlandırma.
- **Başlangıç uygulamaları:** kullanıcının `~/.config/autostart` kayıtlarını açıp kapatma.
- Listeyi pencere kendisi okur, yalnız ilgili sayfa açıkken. Ajan bu işe karışmaz.
- Root'a veya başka kullanıcıya ait işlemler görünür ama sonlandırılamaz. Sistem servisleri kapsam dışı.

### 12. Görünüm

Tema: sistem (varsayılan), açık, koyu. Grafik paletleri: Ubuntu, Okyanus, Orman, Neon, Renk körü dostu.
Seçim `~/.config/sysblackbox/gorunum.yaml` dosyasında durur.

### 13. Üst barın görünümü

CPU ve GPU ayrı ayrı görünür: renkli simge, kullanım yüzdesi, sıcaklık. Renk sıcaklık eşiğine göre değişir.
Ubuntu eklentisi etiketi hep tema renginde yazdığından renk simgede (ya da çizilmiş resimde) taşınır.
GPU yoksa yalnız CPU görünür.

### 14. Kara kutu

Ajan geçmişi iki katmanda tutar: son 24 saat ayrıntılı, son 30 gün 5 dakikalık özetler halinde.
Pencere bir ana gidip o sırada ne olduğunu gösterir.

- Ayrıntılı katmanda 10 saniyede bir özet: CPU, GPU, RAM, sıcaklıklar, disk, hız kısma durumu.
- En çok kaynak kullanan birkaç program yalnız seyrek aralıkla ve sıçrama olunca taranır.
- `~/.local/state/sysblackbox/` altında, yalnız kullanıcının okuyabildiği (0600), boyu sınırlı dosyalar.
  Diske toplu yazılır. Program adı tutulur, komut satırı tutulmaz. Kayıt bilgisayardan çıkmaz.
- Pencere dosyaları doğrudan okur; soket tek yönlü kalır. Kayıt ayardan kapatılabilir ve panelden silinebilir.

### 15. "Neden yavaşladı?"

Ölçümlerden düz cümle üreten kurallar: ısınıp hız kısma (`thermal_throttle`, NVML nedenleri), bellek
yetersizliği ve takas, disk beklemesi (`/proc/pressure`), oyunu GPU'nun mu CPU'nun mu sınırladığı.
Kurallar test edilebilir saf fonksiyonlardır. Kanıt yetersizse tahmin yürütmez, "belirgin bir neden yok" der
ve her sonucun yanında dayandığı ölçümü gösterir.

### 16. Oyun raporu ve pil

- FPS aşamasıyla gelir: oyun bitince ortalama FPS, %1 low, takılma anları ve o anki sıcaklık/kullanım.
- Pildeyken NVIDIA kartını kullanan programlar listelenir.

### 17. Bildirimler

İsteğe bağlı, varsayılan kapalı. Anlık sıçramada değil, uzun süren sorunda bir kez haber verir.

### 18. İki zamanı karşılaştırma

"Dün hızlıydı, bugün yavaş": iki zaman aralığının ortalama ve tepe değerlerini, en çok kaynak kullanan
programlarını yan yana koyar. Kara kutunun 30 günlük katmanını kullanır; ayrı kayıt tutmaz.

### 19. Sistem raporu

Donanım, sürücü ve son ölçümlerin metin özeti. Kullanıcı adı, makine adı, ev klasörü yolu, seri numarası,
UUID ve ağ adresi hiç toplanmaz (sonradan silinmez, baştan alınmaz). Program adları varsayılan olarak
eklenmez. Kullanıcı metni görür, kendisi kopyalar; program hiçbir yere göndermez.

### 20. Oyun modu

`power-profiles-daemon` üzerinden, D-Bus ile performans profili. Profil kalıcı değiştirilmez, `HoldProfile`
ile tutulur; program çökse bile servis tutmayı kaldırır. Servis yoksa düğme gizlenir. Root gerekmez.

22.04'teki servis (0.10.1), tutma kalkınca önceki profile değil `balanced`a döndü. Bu yüzden oyun modu yalnız etkin
profil `balanced` iken açılır: `performance` ise zaten etkindir, `power-saver` ise ayara dokunulmaz ve nedeni yazılır.
Kullanıcı profili elle değiştirirse oyun modu biter. Gerçek serviste henüz denenmedi.

### 21. Yüzen gösterge

- `--mini` kipi ayrı `application_id` ile ayrı süreç olarak çalışır; ana pencereden bağımsız açık kalır.
- Çerçevesiz küçük pencere iki boyda çalışır: normal (satır satır, mini grafikli) ve küçük (tek satır, grafiksiz);
  CPU, varsa GPU, RAM ve canlı MangoHud kaydı varsa FPS gösterir.
- Kendi ayarını `mini.yaml` (konum, boy, saydamlık), zamanlamaları `ayar.yaml` (`yuzen_gosterge`) içinde tutar;
  tema ve palet değişimlerini `gorunum.yaml` üzerinden canlı izler.
- Küçük pencerede GL bağlamı bellek harcamasın diye kullanıcı aksini vermedikçe `GSK_RENDERER=cairo` seçilir;
  paneli açarken bu değişken çocuğa aktarılmaz.
- X11'de `gdk4-x11` ve saf Rust `x11rb` ile `_NET_WM_STATE_ABOVE` üstte tutma ve ekran içi konum geri yükleme
  yapılır; Wayland'da pencere kendini üste sabitleyemez, sağ tık menüsünde pencere menüsü notu gösterilir.

### 22. Disk sağlığı ve pil yıpranması

- SATA diskler: UDisks2'nin zaten okuduğu SMART sonucu (bozuk sektör, çalışma saati, sıcaklık), D-Bus ile.
- NVMe: 22.04'teki UDisks2 2.9.4 sağlık bilgisini vermiyor, aygıt da yalnız root'a açık. Yalnız sıcaklık gösterilir.
- Pil: bugünkü tam kapasite / fabrika kapasitesi (`/sys/class/power_supply`).
- Bozuk sektör varsa açık dille yedek alma uyarısı verilir; diskin ne zaman bozulacağı tahmin edilmez.

### 23. Dil: Türkçe ve İngilizce

Metinler `ortak` içinde tek tabloda durur; eksik çeviri derlemede yakalanır. Dil sistemden gelir, menüden
değiştirilebilir. README iki dilde olur.

### 24. Konteynerler (Docker, Podman)

- CPU, RAM ve (sistem sunuyorsa) disk kullanımı `/sys/fs/cgroup` içindeki konteyner gruplarından okunur. Bunun için Docker
  soketi, `docker` grubu veya root gerekmez; soket kapalıysa konteyner kısa kimliğiyle görünür.
- Ad, imaj ve durum yalnız soketten gelir. Kullanıcı ayardan açarsa ve sokete zaten erişimi varsa okunur;
  varsayılan kapalı. Program kullanıcıyı `docker` grubuna eklemez, eklemesini de önermez.
- Yalnız izleme: başlatma, durdurma, silme ve konteyner içinde komut çalıştırma yok.
- Konteyner yoksa sayfa gizlenir. Kara kutu konteynerleri de tanır: "yavaşlığın nedeni: postgres konteyneri".

### 25. İşlemci sırası bekleme gecikmesi

Hazır olduğu halde işlemci bekleyen programlar: `/proc/PID/schedstat` içindeki bekleme süresinin farkı.
İşlemler sayfasında sütun olur, "Neden yavaşladı?" kurallarına da girer. ROS gerektirmez.

### 26. Robotik sayfası (ROS 2)

Amaç, ROS'taki bir aksamayı bilgisayarın o anki durumuna bağlamak: "lidar 10 Hz'den 6 Hz'e düştü, o anda
işlemci ısınıp hız kısmıştı."

- **Ayrı paket:** `sysblackbox-ros`. Ana program ROS'a bağlanmaz; köprü ayrı süreçtir, kurulu değilse
  sayfa görünmez. İlk hedef ROS 2 Humble.
- **Köprü yalnız gerekince çalışır:** sayfa açıkken ya da kullanıcı ROS kaydını açtıysa.
- **Node listesi:** ad, yayınladığı/dinlediği topic'ler, CPU, RAM, kaybolma anı. Bir süreçte birden çok node
  varsa kaynak kullanımı ortak gösterilir; eşleşme bulunamazsa "bilinmiyor" yazılır, tahmin edilmez.
- **Topic'ler:** Hz, sapma, veri miktarı. Ölçmek için abone olmak gerektiğinden yalnız seçilen topic'ler
  dinlenir; ölçümün kendi yükü de gösterilir.
- **Mesaj yaşı:** `header.stamp` olan mesajlarda. Birden çok makinede saatler eşit değilse sonuç yanıltır;
  bu durum ekranda belirtilir. Simülasyon saati ayrıca ele alınır.
- **Düğmeler:** log'u aç, parametreleri gör, komutu kopyala. Gömülü terminal yok.
- **Yalnız izleme:** yayın yapma, servis çağırma, parametre değiştirme, node kapatma yok.
- **Kara kutu kaydı:** varsayılan kapalı; açılırsa seçilen topic'lerin hızı ve yaşı ile kaybolan node adları tutulur.
  Hız düşüşünün yanında o anki sistem durumu "eşlik eden durum" diye gösterilir; aynı anda olmak neden sayılmaz.
- Callback süresi (`ros2_tracing`) sonraki sürümlerde.

### 27. Genişleme kuralları

Yeni özellik eklemek var olan sayfalara dokunmayı gerektirmemeli.

- **Sayfa arayüzü:** her sayfa aynı trait'i uygular (kimlik, başlık, grup, kullanılabilir mi, göster, gizle,
  güncelle, çiz) ve tek listeye kaydolur. Ana pencere sayfaları tek tek tanımaz.
- **Kaynaklar yalnız gerekince çalışır:** görünmeyen sayfa veri okumaz. Kaynağı olmayan sayfa listede çıkmaz.
- **Ortak mantık `ortak`ta:** işlem tarama, teşhis kuralları ve konteyner okuma hem ajan hem pencere
  tarafından kullanılır; iki kez yazılmaz.
- **Sözleşme sürümü:** ilk satır sürüm bilgisidir. Yeni alan eklemek uyumludur; ajan ve pencere sürümü
  uyuşmazsa pencere bozuk veri göstermek yerine ajanı yeniden başlatmayı önerir.
- **Riskli veya ağır iş ayrı süreçte:** ROS köprüsü, watt servisi. Çökerse yalnız kendi sayfası etkilenir.
- **Bütçe:** ajan boştaki hedef ölçüsünü aşan özellik varsayılan kapalı gelir.

### 28. Arayüz düzeni

Sayfa sayısı arttığında menü kalabalıklaşmasın diye gruplanır; olmayan donanımın veya aracın satırı görünmez.

| Grup | Sayfalar |
|---|---|
| Genel | Özet (açılış sayfası), Geçmiş |
| Donanım | İşlemci, Ekran kartı, Bellek, Disk, Ağ, Pil |
| Programlar | İşlemler, Başlangıç, Konteynerler |
| Özel | Robotik, Oyun |

- **Özet** açılınca tek bakışta durumu söyler: "Her şey yolunda" ya da "Neden yavaşladı?" kartı, altında
  dört ana değer. Ayrıntı isteyen sayfasına gider.
- Her sayfada sıra aynıdır: önce sonuç, sonra grafik, en altta ayrıntı.

### 29. Desteklenen sistemler

Tek `.deb`: 22.04'te derlenen paket 24.04 ve 26.04 konteynerlerinde de kuruldu ve çalıştı
([sonuçlar](../konteyner/SONUCLAR.md)). 20.04 için penceresiz ayrı paket düşünülüyor. ROS köprüsü kurulu ROS sürümünü kendisi bulur. Kod tek dalda (`main`) durur.
Dağıtım başına dal açılmaz: aynı düzeltmeyi her dala ayrı taşımak gerekir ve dallar zamanla birbirinden kopar.
Farklar derleme ayarında ve küçük uyum katmanlarında tutulur.

| Ubuntu | ROS | Durum |
|---|---|---|
| 22.04 | Humble, Iron | Ana hedef |
| 24.04 | Jazzy, Kilted | Hedef |
| 26.04 | Lyrical, Rolling | Hedef |
| 20.04 | Noetic (ROS 1), Foxy, Galactic | Sınırlı: aşağıya bak |

- **20.04'te GTK4 ve libadwaita depoda yok**; pencere bu haliyle derlenmez. Üst bar ajanı ve ROS köprüsü GTK
  istemez. Pencere için ayrı çözüm (GTK4'ü pakete gömme ya da Flatpak) denenmeden söz verilmez.
- **Noetic ROS 1'dir:** `rospy` ve roscore kullanır, Python 3.8'dir. Aynı JSON sözleşmesini konuşan ayrı köprü gerekir;
  pencere farkı bilmez. Noetic ve 20.04'ün standart desteği 2025'te bitti.
- **Konteynerde denenir:** derleme, birim testleri, paket kurma/kaldırma, ROS köprüsü, pencerenin sanal ekranda açılması.
- **Konteynerde denenemez:** gerçek GNOME üst barı, oturum açılışı, sensörler, NVIDIA. Bunlar için sanal makine veya
  gerçek bilgisayar gerekir; denenmeyen sistem README'de öyle yazılır.

### 30. Ağ ve fan

- **Ağ:** indirme/yükleme hızı ve grafiği, arayüz başına (`/proc/net/dev`). IP adresi, Wi-Fi adı ve bağlantı
  listesi okunmaz. Program başına ağ kullanımı root istediğinden kapsam dışı.
- **Fan:** sistem `hwmon` üzerinden fan sensörü veriyorsa İşlemci sayfasında gösterilir; vermiyorsa alan gizlenir.
  Laptop modeline özel sürücü kurulmaz veya önerilmez.

## Hedef ölçüler

Tahmindir, 1. aşamanın sonunda ölçülüp kesinleşecek:

- Ajan boşta: tek çekirdeğin %1'inden az CPU, 30 MB'tan az RAM
- Pencerenin açılması: 0,5 saniyeden kısa

## Yol haritası

1. **Ajan:** CPU, sıcaklık, RAM, NVIDIA okuma; renkli üst bar; otomatik başlama
2. **Pencere:** çekirdek kartları, canlı grafikler, tema ve paletler, görev yöneticisi
3. **Temel:** sayfa arayüzü ve gruplu menü, işlem taramayı `ortak`a taşıma, sözleşme sürümü, dil tablosu;
   özellikler çoğalmadan önce yapılır
4. **Kara kutu**, **"Neden yavaşladı?"**, Özet sayfası, işlemci bekleme gecikmesi, iki zamanı karşılaştırma
5. **Küçük eklemeler:** ağ ve fan, konteyner sayfası, disk sağlığı, pil yıpranması, sistem raporu, oyun modu
6. **İlk yayın (0.1):** `sudo apt install ./sysblackbox.deb` ile kurulan tek paket, README, lisans, public repo
7. **Robotik (0.2):** ROS 2 köprüsü, node ve topic sayfası, mesaj yaşı, kara kutuya ROS kaydı
8. **Oyun:** FPS grafiği, oyun raporu, yüzen gösterge, pil dedektifi, isteğe bağlı bildirimler
9. **Watt servisi**, ardından PPA

Her aşama çalışır durumda biter; sonraki aşama öncekinin denetimi bitmeden başlamaz.

## Notlar: sonra bakılacak

Sırası belirlenmedi, şimdi yapılmayacak.

- Uzak masaüstü ve sanal makinede sanal ekran kartları.

## Henüz denenmeyenler

- Üst bar yazısının Wayland oturumunda görünmesi
- MangoHud 0.6.9+ hazır paketinin 22.04'te çalışması ve kaydın gecikmesi
- Konteyner sayfası (geliştirme makinesinde Docker/Podman yok)
- AMD işlemcide sıcaklık ve watt okuma (eldeki makine Intel)
- Sık NVML sorgusunun dizüstünde GPU'yu uyanık tutup pil tüketmesi
