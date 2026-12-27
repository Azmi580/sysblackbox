# ROS köprüsü

sysblackbox'ın Robotik sayfasına ve ROS kaydına veri veren ayrı süreç. ROS ağını izler, gördüğünü satır başına bir
JSON olarak yazar. Yayın yapmaz, servis çağırmaz, parametre değiştirmez. Biçim: [PROTOCOL.md](PROTOCOL.md).

## Neden Python

Programın geri kalanı Rust'tır; yalnız bu klasör Python'dur.

- `rclpy` ve `rospy`, desteklenen her ROS ile hazır gelir. Aynı dosyalar Noetic'ten Rolling'e derlenmeden çalışır;
  Rust veya C++ köprüyü her dağıtım için ayrı derlemek gerekirdi.
- Ana program ROS'a bağlanmaz: ROS kurulu değilse ya da köprü çökerse o etkilenmez.
- Köprü yalnız gerekince açılır; kendi yükü sayfada gösterilir.

## Klasörler

| Yer | İçerik |
|---|---|
| `start.sh` | Tek giriş: kurulu ROS'u bulur, doğru köprüyü açar |
| `ros2/` | ROS 2 köprüsü (`rclpy`). Foxy'nin eksikleri `legacy_rclpy.py` içinde |
| `ros1/` | ROS 1 Noetic köprüsü (`rospy`) |
| `common/` | İkisinin ortak parçaları ve varsayılan ayarlar. ROS gerektirmez |
| `tests/` | Testler; `tests/helpers/` yayıncıları ve Rust testlerinin sahte köprüsünü tutar |

Bütün kod Python 3.8'de çalışmalıdır (Noetic ve Foxy).

## Denemek

```sh
ros/start.sh              # köprüyü elle açar; Ctrl+D ile kapanır
ros/tests/run.sh --unit   # ROS gerektirmeyen testler
ros/tests/run.sh          # kurulu ROS ile canlı testler de
tests/containers/run.sh noetic foxy humble jazzy lyrical   # konteynerlerde
```

Canlı testler gerçek robot ağına karışmaz: ROS 2'de kendi domain'lerini (87, 88) ve `ROS_LOCALHOST_ONLY=1`, ROS 1'de
kendi roscore'larını kullanır ve yalnız kendi süreçlerini kapatırlar. Sonuçlar:
[tests/containers/RESULTS.md](../tests/containers/RESULTS.md).
