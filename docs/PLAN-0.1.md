# 0.1 çalışma planı

Kararların nedeni [MIMARI.md](MIMARI.md), kurallar [GUVENLIK.md](GUVENLIK.md) içinde. Burada yalnız sıra ve bitiş ölçütü var.

## Kurallar

- Bir dosyanın aynı anda tek yazarı olur. Pencere en dar boğazdır; sayfaları sırayla eklenir.
- Yazan ile denetleyen farklıdır. "Bitti" demek yetmez: derleme, testler ve ekran görüntüsü yeniden denetlenir.
- Her adım derlenir halde commit edilir. Denenmeyen şey "denenmedi" diye yazılır.
- Süre yetmezse kapsam sondan kesilir; çekirdek özelliklerin denetimi kısaltılmaz.

## Adımlar

| # | İş | Bitti sayılması için |
|---|---|---|
| 1 | Kara kutu, teşhis, ajan düzeltmeleri | Testler geçer; pencere kapalıyken CPU < %1; yapay yükte doğru neden, boşta "neden yok" |
| 2 | Özet sayfası | İki dilde, normal/sorunlu/veri yok durumlarında ekran görüntüsü düzgün |
| 3 | Adların `sysblackbox` olması, ilk kod commit'i | Eski ad kaynakta kalmaz; ajan pencereyi açar; bütün testler geçer |
| 4 | Geçmiş ve iki zamanı karşılaştırma | Gerçek kayıt dosyasıyla açılır; boş ve bozuk kayıtta çökmez |
| 5 | Ağ, fan, konteyner, disk sağlığı, pil, sistem raporu sayfaları | Konteyner gerçek Podman ile; raporda kişisel bilgi çıkmaz |
| 6 | Tek `.deb` | Temiz 22.04, 24.04, 26.04 konteynerinde kurulur, açılır, iz bırakmadan kalkar |
| 7 | Son denetim | Farklı modelle kod ve güvenlik incelemesi; bulgular düzeltilir; kişisel bilgi taraması temiz |
| 8 | README ve ekran görüntüleri | Yalnız çalışan özellikler "var" diye yazılır |

0.1 bitince durulmaz, sırayla devam edilir:

1. **0.2:** Robotik sayfası, dört ROS sürümüyle deneme, kara kutuya ROS kaydı
2. **0.3:** FPS sayfası, oyun raporu, yüzen gösterge, pil dedektifi, isteğe bağlı bildirimler
3. **0.4:** watt servisi (kodu paralel yazılır; kurulumu root istediğinden gerçek denemesi proje sahibine kalır)
4. 20.04 için pencere araştırması

Her sürüm bir öncekinin denetimi bitince başlar. Gerçek oyun, robot veya donanım isteyen denemeler "denenmedi" kalır.

Oyun modu yalnız `balanced` profilinde açılacak biçimde yeniden yazıldı; düğmesi pencereye eklenebilir.

## Yayından önce proje sahibinin kararı

Lisans: GPL-3.0-or-later (seçildi). Kalanlar: gerçek bilgisayarda kurulum ve oturum açılışında başlama denemesi.
