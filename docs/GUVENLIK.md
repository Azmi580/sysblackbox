# Güvenlik

[Mimarinin](MIMARI.md) güvenlik kuralları. Bunlar hedeftir; her kural, ilgili parça yazılırken uygulanıp
test edilecek. Kurala uymayan değişiklik birleştirilmez.

## Temel ilkeler

1. Ajan ve pencere normal kullanıcı yetkisiyle çalışır, asla root istemez.
2. Programın internet bağlantısı yoktur: telemetri, hesap, otomatik indirme yok.
3. Sistemden gelen her metin güvenilmez veridir: işlem adı, kayıt dosyası, ayar dosyası.
4. Bir şey okunamazsa program çökmez; alanı gizler, yetki yükseltmeye çalışmaz.

## Parça parça

### Ajan ile pencere arasındaki soket

| Risk | Kural |
|---|---|
| Başka kullanıcının bağlanması | Soket `$XDG_RUNTIME_DIR` altında, klasör 0700, soket 0600; bağlananın kullanıcı kimliği `SO_PEERCRED` ile denetlenir |
| Soket üzerinden komut çalıştırma | Soket yalnız ölçüm verir. Komut, dosya yolu veya PID kabul etmez |
| Bağlantı yığarak belleği şişirme | Bağlantı sayısı ve mesaj boyu sınırlı |

`$XDG_RUNTIME_DIR` yoksa `/tmp`'ye düşülmez, soket açılmaz.

### İşlem listesi ve sonlandırma

- Yalnız kullanıcının kendi yetkisiyle sonlandırılır; `sudo` veya `pkexec` ile yükseltme yok.
- Sonlandırmadan önce onay sorulur; önce `SIGTERM`, `SIGKILL` ayrı seçenektir.
- PID başka işleme geçmiş olabilir. Yanlış işlemi öldürmemek için `pidfd` kullanılır ve başlangıç zamanı denetlenir.
- Komut satırlarında parola veya anahtar bulunabilir: kayda yazılmaz, sokete konmaz.
- İşlem adları düz metin gösterilir, biçimlendirme (Pango markup) olarak yorumlanmaz.

### Watt servisi

Projede ek yetki isteyen tek parça. İsteğe bağlıdır ve ayrı paketlenir.

- Hedef: root yerine geçici bir kullanıcı (`DynamicUser`) ve yalnız `CAP_DAC_READ_SEARCH` yetkisi.
- systemd kısıtları: `ProtectSystem=strict`, `ProtectHome=yes`, `PrivateNetwork=yes`, `NoNewPrivileges=yes`,
  `ProtectKernelTunables=yes`, `RestrictAddressFamilies=AF_UNIX`.
- Parametre almaz. Ham sayacı asla vermez; en az 1 saniyelik ortalamayı yuvarlanmış watt olarak verir.
  Sık sorulsa da değer daha sık yenilenmez (PLATYPUS, CVE-2020-8694).
- `energy_uj` izinleri hiçbir zaman `chmod` veya udev kuralıyla gevşetilmez.
- Kalan risk: makinedeki diğer kullanıcılar kaba güç değerini görebilir.

### Kara kutu ve sistem raporu

- Kayıt klasörü 0700, dosyalar 0600; boyu sınırlı, panelden silinebilir ve kapatılabilir.
- Program adı tutulur; komut satırı, pencere başlığı ve dosya yolu tutulmaz.
- Rapor hiçbir yere gönderilmez. Kişisel alanlar baştan toplanmaz.

### Docker soketi

Sokete erişim pratikte root yetkisine denktir. Bu yüzden varsayılan kapalıdır; açılırsa yalnız sabit
`GET` istekleri (konteyner listesi) yollanır. Ortam değişkenleri ve etiketler parola içerebilir: okunup
gösterilmez, kaydedilmez. Uzak Docker adresi (`DOCKER_HOST`) kullanılmaz.

### ROS köprüsü

- ROS 2 ağı varsayılan olarak şifresiz ve kimliksizdir: gelen her ad ve mesaj güvenilmez veridir.
- Köprü kullanıcı yetkisiyle, ayrı süreçte çalışır; çökerse ana program etkilenmez.
- Köprü ağa katıldığı için "internete/ağa çıkmaz" ilkesinin tek istisnasıdır; ayrı paket olmasının nedeni budur.
- Mesaj içeriği kaydedilmez; yalnız boyut, zaman ve hız tutulur.
- Noetic: roscore başka makinedeyse `rospy` iki portu ağa açar; köprü bunu kapatamaz, yalnız güvenilen ağda kullanılmalı.

### Dosyalar

- **Ayar (yaml):** boyutu sınırlı okunur, her sayı izin verilen aralıkta mı bakılır, hatalıysa varsayılan kullanılır.
  Ayardan komut çalıştırılmaz.
- **MangoHud kaydı:** yalnız kullanıcının seçtiği klasörden, sınırlı boyda okunur; bozuk satır atlanır.
- **NVML:** yalnız `libnvidia-ml.so.1` adıyla sistem yolundan yüklenir; kullanıcı ayarından yol alınmaz.

## Kod ve yayın

- `unsafe` yalnız NVML gibi zorunlu yerlerde, tek modülde ve gerekçesiyle.
- Az bağımlılık; `Cargo.lock` repoda durur, yayından önce `cargo audit` çalışır.
- `.deb` kurulum betikleri internetten bir şey indirmez.
- Yayınlarla SHA256 özetleri verilir.
- Public yapmadan önce repo ve ekran görüntüleri kişisel bilgi için taranır: kullanıcı adı, makine adı, dosya yolları.
