# ROS 1 köprüsü (Noetic)

Sözleşme `../ros/SOZLESME.md` ile aynıdır: aynı satırlar, aynı alanlar, aynı komutlar ve çıkış kodları. Pencere
`ros1/baslat.sh` dosyasını başlatır. Burada yalnız ROS 1'de anlamı değişen yerler yazılıdır.

## Alanlar

| Alan | ROS 1'de |
|---|---|
| `hazir`: `rmw`, `domain` | null. `hazir`, roscore beklenmeden gelir |
| `durum`: `roscore` | **Ek alan.** roscore cevap veriyor mu. Kapalıysa son bilinen liste durur |
| `durum`: `sim_saati` | **Ek alan.** Genel `/use_sim_time` değeri; ayarlanmamışsa null. Node'daki `sim_saati` de budur |
| `tipler`, `tip` | ROS 1 yazımı: `sensor_msgs/LaserScan` (arada `/msg/` yok). roscore topic başına tek tür bilir |
| `yayin_qos`, `abone_qos` | Hep boş; `qos_uyumsuz` hep false. ROS 1'de QoS yoktur |
| `kanit` | `xmlrpc`: PID'i node söyledi; `port`: o sürecin node'un portunu dinlediği doğrulandı; `kendi` |
| `kesinlik` | İki kanıt varsa `kesin`. Süreç başka kullanıcınınsa port denetlenemez, `olasi` |
| `aday_pidler` | Hep boş |
| `ayni_adli` | En çok 1: roscore aynı adlı eski node'u kapatır |
| `makine` | `baska` ise `pid` null. Hiç ulaşılamayan node'da null |
| `tur_bulunamadi`, `qos_uyumsuz` | Bu durumlar oluşmaz: ölçmek için mesaj paketi gerekmez |

Konteynerdeki node kendi iç PID'ini söyler; port doğrulaması tutmadığı için `pid` null kalır.

## Davranış

- **Node'un yaşaması:** roscore ölen node'u listesinden silmez. Köprü sürece ve node'un kendisine (`getPid`) bakar;
  bağlantıyı reddeden node birkaç tur sonra `kayboldu` olur. Hiç ulaşılamayan (zaman aşımı, bulunamayan makine adı)
  node ölü sayılmaz. Köprü açılmadan önce ölmüş node'un kalıntısı listeye girmez.
- **roscore kapanırsa:** kurulmuş bağlantılar sürer, ölçüm devam eder, yaşayan node'lar kaybolmuş sayılmaz.
- **roscore geri gelirse:** abonelikler kendiliğinden yeniden kaydedilir. ROS 1 node'ları yeni roscore'a kendileri
  kaydolmaz; yeniden başlatılmayan node `kayboldu` olur, ama açık bağlantısından gelen mesajlar ölçülmeye devam eder.
- **Köprünün node'u** ilk `izle` komutunda açılır, adı `sysblackbox_kopru_PID`'dir. `rosnode kill` ile kapatılırsa
  köprü `hata` / `ros_baslamadi` yazıp 4 ile çıkar.
- **Varış zamanı** köprüde damgalanır (ROS 1 bildirmez). Kernelde birikmiş mesajlar aynı anda gelmiş görünebilir.
- **Bağlantı TCP'dir:** mesaj kaybolmaz; ağ yavaşsa hız düşer, yaş artar.
- `ROS_MASTER_URI`, `ROS_IP` ve `ROS_HOSTNAME` köprünün ortamından okunur; `.bashrc`'deki değer, masaüstünden açılan
  programa ulaşmaz.

## Yapmadıkları

- rospy'nin kendiliğinden açtığı `/rosout` ve `/statistics` yayınları, `~get_loggers` ve `~set_logger_level` servisleri
  ve `~/.ros/log` dosyası kapatılır.
- roscore'da yalnız sorgu çağrıları yapılır. İstisna: abonelik ve onun geri alınması kayıt gerektirir.
- rospy node olduğu için iki port açar. roscore bu makinedeyse (`localhost`) portlar ağa kapalıdır; değilse açıktır
  ve ROS 1'de kimlik denetimi yoktur.
- Mesaj boyunun üst sınırı yoktur: rospy mesajı bütün olarak belleğe alır, köprü ölçüp hemen bırakır.

## Ortak kod ve kurulum

`ros1/ortak.py`, yanındaki `ros` klasöründen `cekirdek`, `surecler` ve `ayar` modüllerini kullanır. Tek yol kuralı:
**`ros1` ve `ros` aynı klasörde yan yana durur.** Noetic paketi `ros1/*` ile birlikte bu üç dosyayı da kurmalı.
Ortak modüller Python 3.8'de içe aktarılabilir kalmalı. `SurecTablosu.tara` 3.9 ister, burada kullanılmaz.

## Testler

`testler/calistir.sh` saf testleri, ROS 1 kuruluysa canlı senaryoları da aynı anda koşar. ROS 1 olmayan makinede
`testler/konteyner.sh` aynısını ağsız `ros:noetic` konteynerinde yapar.
