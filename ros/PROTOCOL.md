# ROS köprüsü sözleşmesi, sürüm 1

ROS 1 ve ROS 2 köprüleri aynı sözleşmeyi konuşur; ROS 1'de anlamı değişen yerler [en sonda](#ros-1-farkları).

Program `ros/start.sh` dosyasını başlatır. Köprü stdout'a satır başına bir JSON nesnesi yazar, stdin'den
satır başına bir JSON komut okur. Log yalnız stderr'e gider.

- Bir satır, satır sonu dahil en çok 262144 bayttır (256 KB) ve yalnız ASCII içerir.
- Her satırda `tur` alanı vardır. Tanınmayan `tur` ve alanlar yok sayılmalı: yeni alan eklemek sürümü değiştirmez.
- Bilinmeyen değer `null` olur. Zamanlar Unix zamanı, milisaniyedir.
- Adlar ağdan gelir, güvenilmezdir: 256 karakterde kesilir, ROS adında olamayacak karakterler `?` olur.
  Yine de düz metin olarak gösterilmeli.
- stdin kapanınca veya SIGTERM/SIGINT gelince köprü çıkar; takılırsa (ör. stdout okunmuyorsa) 3 saniye sonra
  kendini kapatır.
- `start.sh` ROS'u şu sırayla seçer: kullanıcının `ayar.yaml` dosyasındaki `ros_dagitimi`, yüklü ortam, `ROS_DISTRO`,
  kurulu en yeni ROS 2, Noetic. Noetic seçilirse ROS 1 köprüsü başlar.
- Ayarlar `common/defaults.yaml` içindedir; `--ayar DOSYA` ile değiştirilir.

## Komutlar (stdin)

Başka komut yoktur. Bir satır en çok 4096 bayttır; topic tam adıyla (`/` ile başlayarak) yazılır.

```json
{"komut":"izle","topic":"/tarama"}
{"komut":"birak","topic":"/tarama"}
```

## Satırlar (stdout)

### `surum`: her zaman ilk satır

```json
{"tur":"surum","sozlesme":1,"kopru":"0.1.0"}
```

`sozlesme` tanınmıyorsa pencere köprüyü kapatmalı.

### `hazir` veya `hata`

```json
{"tur":"hazir","ros":"humble","rmw":"rmw_fastrtps_cpp","domain":0,"yalniz_yerel":false}
{"tur":"hata","kod":"ros_yok"}
```

| `kod` | Anlamı | Çıkış kodu |
|---|---|---|
| `ros_yok` | ROS 2 kurulu değil ya da ortamı yüklenemedi | 3 |
| `ros_baslamadi` | ROS başlatılamadı | 4 |

`RMW_IMPLEMENTATION` kurulu olmayan bir pakete ayarlıysa ROS süreci kendisi kapatır ve `hata` satırı gelmez.
`hazir` gelmeden biten süreç de başlatılamamış sayılmalı.

### `dugumler`: node listesi

İlk keşifte, liste değişince ve değişmese de seyrek olarak (varsayılan 15 turda bir) gönderilir.
Her gönderim tam listedir. Büyük liste birden çok satıra bölünür: `tur_no` aynı olan `parca`lar (1'den
`parca_sayisi`na) birleştirilir. `alinmayan`, sınırı aştığı için listeye girmeyenlerin sayısıdır.

```json
{"tur":"dugumler","zaman_ms":1700000004000,"tur_no":2,"alinmayan":0,"parca":1,"parca_sayisi":1,"dugumler":[{"ad":"lidar","uzay":"/robot","gizli":false,"kendi":false,"durum":"var","gorunme_ms":1700000002000,"kaybolma_ms":null,"geri_gelme":0,"ayni_adli":1,"yayinlar":["/robot/tarama"],"abonelikler":[],"servisler":["/robot/lidar/get_parameters"],"kirpilan":0,"pid":4321,"surec_baslangic":123456,"kesinlik":"kesin","kanit":["kimlik","arguman"],"aday_pidler":[],"surec":"calisiyor","surecteki_node":1,"makine":"bu","sim_saati":null}]}
```

| Alan | Anlamı |
|---|---|
| `gizli`, `kendi` | Adının bir parçası `_` ile başlıyor; köprünün kendi node'u |
| `durum` | `var`; `bekliyor`: son turda görünmedi, henüz kayıp sayılmaz; `kayboldu` |
| `gorunme_ms`, `kaybolma_ms` | İlk (ya da geri geldiğinde yeniden) görülme; kaybolduysa **son görülme** zamanı |
| `geri_gelme` | Kaybolup geri gelme sayısı |
| `ayni_adli` | Ağda bu tam adı taşıyan node sayısı. 1'den büyükse ad çakışması vardır (öldürülüp yeniden başlayan node'da kısa süre 2 olur) |
| `yayinlar`, `abonelikler`, `servisler` | Tam adlar, her biri en çok 200; `kirpilan` sığmayanların toplamı |
| `pid`, `surec_baslangic` | Süreç ve `/proc/PID/stat` başlangıç değeri (tik). PID başka programa geçmiş olabilir; kullanmadan önce ikisi de karşılaştırılmalı |
| `kesinlik` | `kesin`, `olasi` (ekranda "olası" yazılmalı), `bilinmiyor` (`pid` null) |
| `kanit` | `kimlik`: Fast DDS kimliğindeki PID; `arguman`: `__node:=`/`__ns:=`; `ayni_katilimci`: aynı süreçteki başka node'dan; `ad`: süreç adı; `kendi` |
| `aday_pidler` | Birden çok süreç uyduğunda adaylar; seçim yapılmaz |
| `surec` | `calisiyor` / `bitti`. Öldürülen node ağda ~20 sn daha görünebilir; `bitti` bunu hemen söyler |
| `surecteki_node` | Bu süreçteki node sayısı. 1'den büyükse CPU ve RAM ortaktır |
| `makine` | `bu` / `baska` / null (anlaşılamadı) |
| `sim_saati` | Komut satırındaki `use_sim_time` değeri; orada yoksa null. Parametre servisi çağrılmadığı için başka yoldan verilen değer görülmez |

Kesinlik kuralı: Fast DDS kimliği PID'in yalnız son 16 bitini taşır. Makine kimliği bu bilgisayara ait olduğu
doğrulanmadan tek başına `olasi` sayılır. Doğrulama: argümanı da tutan bir node, köprünün kendi aboneliği veya
`ROS_LOCALHOST_ONLY=1`. CycloneDDS'te kimlik PID taşımaz; argümansız node'lar çoğu zaman `bilinmiyor` kalır.
Aynı tam adı taşıyan birden çok node varsa argüman kanıt sayılmaz, süreçler `aday_pidler`e yazılır.
Yalnız argümana dayanan `kesin`, ağdaki başka bir makinede aynı tam adlı node varken yanılabilir.

### `kayboldu`: node kaybı kesinleşince bir kez

Varsayılan 3 tur arka arkaya görünmeyince yazılır. `zaman_ms` son görülme zamanıdır.

```json
{"tur":"kayboldu","dugum":"/robot/lidar","zaman_ms":1700000050000}
```

### `topicler`: topic listesi

Gönderilme ve bölünme kuralı `dugumler` ile aynıdır. Sayılara köprünün kendi aboneliği katılmaz.

```json
{"tur":"topicler","zaman_ms":1700000004000,"tur_no":2,"alinmayan":0,"parca":1,"parca_sayisi":1,"topicler":[{"ad":"/robot/tarama","gizli":false,"tipler":["sensor_msgs/msg/LaserScan"],"yayinci_sayisi":1,"abone_sayisi":1,"yayin_qos":[{"guvenilirlik":"best_effort","kalicilik":"volatile","gecmis":null,"derinlik":null,"deadline_ms":null,"canlilik":"automatic"}],"abone_qos":[{"guvenilirlik":"reliable","kalicilik":"volatile","gecmis":null,"derinlik":null,"deadline_ms":null,"canlilik":"automatic"}],"qos_uyumsuz":true,"izleniyor":false}]}
```

- `yayin_qos`, `abone_qos`: birbirinden farklı QoS'ler, en çok 10. Fast DDS `gecmis` ve `derinlik` bilgisini
  ağda paylaşmaz, null olur.
- `qos_uyumsuz`: en az bir yayıncı ile bir abone QoS yüzünden birbirini duyamıyor.

### `olcum`: izlenen topic varken saniyede bir

```json
{"tur":"olcum","zaman_ms":1700000010000,"pencere_ms":5000,"topicler":[{"topic":"/robot/tarama","tip":"sensor_msgs/msg/LaserScan","durum":"olculuyor","birden_cok_tip":false,"hz":10.0,"sapma_ms":1.4,"en_uzun_bosluk_ms":104.2,"sessizlik_ms":37.5,"bayt_sn":29120,"yas_ms":0.7,"yas_en_cok_ms":2.1,"yas_durumu":"tamam","mesaj_sayisi":212}]}
```

| Alan | Anlamı |
|---|---|
| `hz`, `sapma_ms`, `bayt_sn` | Son `pencere_ms` içinde hız, mesaj aralığının standart sapması, veri miktarı |
| `en_uzun_bosluk_ms` | Pencerede iki mesaj arası en uzun süre; şu anki sessizlik de sayılır |
| `sessizlik_ms` | Son mesajdan beri geçen süre |
| `yas_ms`, `yas_en_cok_ms` | Damga ile varış arasındaki süre: ortalama ve en çok |
| `mesaj_sayisi` | İzleme başladığından beri |

`durum`:

| Değer | Anlamı |
|---|---|
| `olculuyor` | Mesaj geldi |
| `mesaj_yok` | Abone olundu, henüz mesaj gelmedi |
| `bekliyor` | Yayıncı bulundu, abonelik sonraki keşif turunda açılacak |
| `yayinci_yok` | Yayıncı görünmüyor; gelirse kendiliğinden ölçülür |
| `tur_bulunamadi` | Mesaj türünün paketi köprünün ortamında yok. Kendi türlerin için çalışma alanının ortamı yüklenmeli |
| `qos_uyumsuz` | Yayıncının QoS'i dinlenemiyor |
| `abone_olunamadi` | ROS aboneliği reddetti |

`yas_durumu`:

| Değer | Anlamı |
|---|---|
| `tamam` | Yaş geçerli |
| `baslik_yok` | Mesaj `header` ile başlamıyor |
| `damga_bos` | Damga doldurulmamış (0) veya okunamadı |
| `saat_uyumsuz` | Yaş negatif veya aşırı: makinelerin saatleri farklı olabilir |
| `sim_saati` | Aynısı, ama ağda `/clock` yayını var: damga simülasyon saatinden olabilir. Yaş hesaplanmaz |

Köprü `best_effort` dinler; yayıncıyı yavaşlatmaz. Kablosuz ağda kaybolan mesajlar hızı düşük gösterebilir.
CycloneDDS varış zamanını bildirmez; yaş ve sapmaya birkaç milisaniyelik okuma gecikmesi eklenir.

### `durum`: saniyede bir

```json
{"tur":"durum","zaman_ms":1700000010000,"cpu_yuzde":1.1,"rss_bayt":56082432,"kesif_ms":12.4,"dugum_sayisi":5,"topic_sayisi":7,"izlenen_sayisi":1,"clock_yayinci":0}
```

`cpu_yuzde` köprünün kendi yüküdür (tek çekirdek = 100). `kesif_ms` son keşif turunun süresidir.
`clock_yayinci` 0'dan büyükse ağda simülasyon saati vardır.

### `cevap`: her komuta

```json
{"tur":"cevap","komut":"izle","topic":"/robot/tarama","sonuc":"tamam","neden":null}
{"tur":"cevap","komut":null,"topic":null,"sonuc":"hata","neden":"bozuk_json"}
```

`neden`: `bozuk_json`, `satir_cok_uzun`, `bilinmeyen_komut`, `gecersiz_topic`, `sinir_dolu` (en çok 8),
`izlenmiyor`, `kuyruk_dolu`. Sonuncusu: 100 komut beklerken gelen bir veya daha çok komut atıldı; atılanlara ayrı
cevap yazılmaz. Zaten izlenen topic için `izle` `tamam` döner.

## Yapmadıkları

ROS 1'in istisnaları [aşağıda](#ros-1-farkları). Yayın, servis çağrısı, parametre okuma veya yazma yoktur. Köprünün node'u rosout, parametre servisleri ve
`/parameter_events` yayıncısı olmadan açılır. Mesaj içeriği saklanmaz ve yazılmaz. Komut satırları bellekte
ayrıştırılıp atılır; çıktıya ve log'a girmez.

## ROS 1 farkları

Satırlar, alanlar, komutlar ve çıkış kodları aynıdır.

### Alanlar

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

### Davranış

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

### ROS 1 köprüsünün yapmadıkları

- rospy'nin kendiliğinden açtığı `/rosout` ve `/statistics` yayınları, `~get_loggers` ve `~set_logger_level` servisleri
  ve `~/.ros/log` dosyası kapatılır.
- roscore'da yalnız sorgu çağrıları yapılır. İstisna: abonelik ve onun geri alınması kayıt gerektirir.
- rospy node olduğu için iki port açar. roscore bu makinedeyse (`localhost`) portlar ağa kapalıdır; değilse açıktır
  ve ROS 1'de kimlik denetimi yoktur.
- XML-RPC'de belge türü tanımı ve UTF-8 dışı kodlama reddedilir; bu, rospy'nin kendi istekleri ve sunucusu için de
  geçerlidir.
- Mesaj boyunun üst sınırı yoktur: rospy mesajı bütün olarak belleğe alır, köprü ölçüp hemen bırakır.
