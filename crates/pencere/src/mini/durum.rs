//! Mini (yüzen) gösterge penceresinin GTK'sız saf durumu, `mini.yaml` kalıcılığı,
//! ekran konum hesabı, geçmiş tamponu ve taşıma kararlılık takibi.

use std::io;
use std::path::{Path, PathBuf};

use ortak::olcum::Olcum;
use serde::{Deserialize, Serialize};
use serde_yaml_ng::Value;

use crate::bicim::{oran, temiz_yuzde};
use crate::gecmis::HalkaTampon;
use crate::gorunum::{ayar_dosyasi_yolu, kucuk_ayar_oku, kucuk_ayar_yaz};

const MINI_AYAR_DOSYASI: &str = "mini.yaml";
const EN_BUYUK_MINI_AYAR: u64 = 4096;

/// Desteklenen mini pencere saydamlık yüzdeleri.
pub const SAYDAMLIK_SECENEKLERI: [u8; 4] = [100, 85, 70, 55];

/// Mini pencere boy seçeneği.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MiniBoy {
    Kucuk,
    #[default]
    Normal,
}

impl MiniBoy {
    /// YAML ve ayar dosyalarında kullanılan sabit anahtar.
    pub fn anahtar(self) -> &'static str {
        match self {
            MiniBoy::Kucuk => "kucuk",
            MiniBoy::Normal => "normal",
        }
    }

    /// Sabit anahtardan `MiniBoy` çözer.
    pub fn anahtardan(deger: &str) -> Option<Self> {
        match deger {
            "kucuk" => Some(MiniBoy::Kucuk),
            "normal" => Some(MiniBoy::Normal),
            _ => None,
        }
    }
}

/// Bir monitörün GDK mantıksal geometrisi ve ölçek katsayısı.
///
/// `gdk::Monitor::geometry()` mantıksal piksel döndürür; X11 pencere çağrıları
/// (`configure_window`, `translate_coordinates`) ise fiziksel pikselde çalışır.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EkranAlani {
    pub x: i32,
    pub y: i32,
    pub genislik: i32,
    pub yukseklik: i32,
    pub olcek: i32,
}

impl EkranAlani {
    /// Ekran dikdörtgenini X11 fiziksel piksel koordinatlarına çevirir.
    pub fn fiziksel_dikdortgen(&self) -> (i32, i32, i32, i32) {
        let olcek = self.olcek.max(1);
        (
            self.x.saturating_mul(olcek),
            self.y.saturating_mul(olcek),
            self.genislik.max(0).saturating_mul(olcek),
            self.yukseklik.max(0).saturating_mul(olcek),
        )
    }
}

/// Kullanıcının `mini.yaml` dosyasında saklanan yüzen pencere tercihleri.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MiniAyar {
    /// X11 fiziksel pencere X koordinatı (sol monitörde negatif olabilir).
    pub x: Option<i32>,
    /// X11 fiziksel pencere Y koordinatı.
    pub y: Option<i32>,
    pub boy: MiniBoy,
    /// `SAYDAMLIK_SECENEKLERI` içindeki geçerli saydamlık yüzdesi.
    pub saydamlik: u8,
}

impl Default for MiniAyar {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            boy: MiniBoy::Normal,
            saydamlik: 100,
        }
    }
}

impl MiniAyar {
    /// Kayıtlı konum ikilisini yalnızca her iki eksen de doluysa döndürür.
    pub fn konum(self) -> Option<(i32, i32)> {
        self.x.zip(self.y)
    }

    /// Kayıtlı konumu günceller.
    pub fn konum_ayarla(&mut self, konum: Option<(i32, i32)>) {
        match konum {
            Some((x, y)) => {
                self.x = Some(x);
                self.y = Some(y);
            }
            None => {
                self.x = None;
                self.y = None;
            }
        }
    }
}

#[derive(Serialize)]
struct KayitMiniAyar {
    #[serde(skip_serializing_if = "Option::is_none")]
    x: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    y: Option<i32>,
    boy: MiniBoy,
    saydamlik: u8,
}

/// `mini.yaml` dosyasının tam yolunu döndürür.
pub fn mini_ayar_yolu() -> Option<PathBuf> {
    ayar_dosyasi_yolu(MINI_AYAR_DOSYASI)
}

fn degerden_i32(deger: &Value) -> Option<i32> {
    deger.as_i64().and_then(|v| i32::try_from(v).ok())
}

fn saydamlik_gecerli_mi(deger: u8) -> bool {
    SAYDAMLIK_SECENEKLERI.contains(&deger)
}

/// `mini.yaml` dosyasını güvenli biçimde okur.
///
/// Dosya yoksa, boyut sınırını aşıyorsa veya YAML bozuksa varsayılana düşer.
/// Tek bir alan geçersizse yalnızca o alan varsayılana düşer; `x` ve `y`
/// yalnızca ikisi birden geçerli `i32` ise korunur.
pub fn oku(yol: &Path) -> MiniAyar {
    let varsayilan = MiniAyar::default();
    let Some(icerik) = kucuk_ayar_oku(yol, EN_BUYUK_MINI_AYAR) else {
        return varsayilan;
    };
    let Ok(kok) = serde_yaml_ng::from_str::<Value>(&icerik) else {
        return varsayilan;
    };
    let Some(sozluk) = kok.as_mapping() else {
        return varsayilan;
    };

    let (x, y) = match (
        sozluk.get("x").and_then(degerden_i32),
        sozluk.get("y").and_then(degerden_i32),
    ) {
        (Some(x), Some(y)) => (Some(x), Some(y)),
        _ => (None, None),
    };

    let boy = sozluk
        .get("boy")
        .and_then(Value::as_str)
        .and_then(MiniBoy::anahtardan)
        .unwrap_or(varsayilan.boy);

    let saydamlik = sozluk
        .get("saydamlik")
        .and_then(Value::as_u64)
        .and_then(|v| u8::try_from(v).ok())
        .filter(|&v| saydamlik_gecerli_mi(v))
        .unwrap_or(varsayilan.saydamlik);

    MiniAyar {
        x,
        y,
        boy,
        saydamlik,
    }
}

/// `mini.yaml` dosyasını atomik olarak yazar.
pub fn yaz(yol: &Path, ayar: MiniAyar) -> io::Result<()> {
    let varsayilan = MiniAyar::default();
    let (x, y) = match (ayar.x, ayar.y) {
        (Some(x), Some(y)) => (Some(x), Some(y)),
        _ => (None, None),
    };
    let saydamlik = if saydamlik_gecerli_mi(ayar.saydamlik) {
        ayar.saydamlik
    } else {
        varsayilan.saydamlik
    };
    let kayit = KayitMiniAyar {
        x,
        y,
        boy: ayar.boy,
        saydamlik,
    };
    let icerik = serde_yaml_ng::to_string(&kayit)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    kucuk_ayar_yaz(yol, MINI_AYAR_DOSYASI, &icerik)
}

/// Kullanıcının kayıtlı mini pencere ayarını yükler.
pub fn mini_ayar_yukle() -> MiniAyar {
    mini_ayar_yolu().map(|yol| oku(&yol)).unwrap_or_default()
}

/// Mini pencere ayarını diske kaydeder; hata olursa stderr'e tek satır yazar.
pub fn mini_ayar_kaydet(ayar: MiniAyar) {
    let Some(yol) = mini_ayar_yolu() else {
        eprintln!("sysblackbox: mini.yaml yolu belirlenemedi");
        return;
    };
    if let Err(hata) = yaz(&yol, ayar) {
        eprintln!("sysblackbox: mini.yaml kaydedilemedi: {hata}");
    }
}

fn dikdortgene_mesafe_kare(px: i64, py: i64, ex: i64, ey: i64, ew: i64, eh: i64) -> i128 {
    let sag = ex + ew;
    let alt = ey + eh;
    let dx = if px < ex {
        ex - px
    } else if px > sag {
        px - sag
    } else {
        0
    } as i128;
    let dy = if py < ey {
        ey - py
    } else if py > alt {
        py - alt
    } else {
        0
    } as i128;
    dx * dx + dy * dy
}

fn ekrana_kistir(kx: i32, ky: i32, pencere_mantiksal: (i32, i32), ekran: &EkranAlani) -> (i32, i32) {
    let olcek = ekran.olcek.max(1);
    let (ex, ey, ew, eh) = ekran.fiziksel_dikdortgen();
    let pw = pencere_mantiksal.0.max(1).saturating_mul(olcek);
    let ph = pencere_mantiksal.1.max(1).saturating_mul(olcek);

    let max_x = ex.saturating_add(ew).saturating_sub(pw).max(ex);
    let max_y = ey.saturating_add(eh).saturating_sub(ph).max(ey);
    (kx.clamp(ex, max_x), ky.clamp(ey, max_y))
}

/// Kayıtlı konumu mevcut ekranlara göre doğrular veya ilk açılış konumunu hesaplar.
///
/// Dönen koordinatlar X11 fiziksel pikselindedir. `ekranlar` boşsa kayıtlı konumu
/// olduğu gibi döndürür.
pub fn hedef_konum_hesapla(
    kayitli: Option<(i32, i32)>,
    pencere_mantiksal: (i32, i32),
    ekranlar: &[EkranAlani],
) -> Option<(i32, i32)> {
    let gecerli: Vec<&EkranAlani> = ekranlar
        .iter()
        .filter(|e| e.genislik > 0 && e.yukseklik > 0)
        .collect();
    let Some(&ilk) = gecerli.first() else {
        return kayitli;
    };

    if let Some((kx, ky)) = kayitli {
        for ekran in &gecerli {
            let olcek = ekran.olcek.max(1);
            let (ex, ey, ew, eh) = ekran.fiziksel_dikdortgen();
            let pw = pencere_mantiksal.0.max(1).saturating_mul(olcek);
            let ph = pencere_mantiksal.1.max(1).saturating_mul(olcek);
            let icinde = i64::from(kx) >= i64::from(ex)
                && i64::from(ky) >= i64::from(ey)
                && i64::from(kx) + i64::from(pw) <= i64::from(ex) + i64::from(ew)
                && i64::from(ky) + i64::from(ph) <= i64::from(ey) + i64::from(eh);
            if icinde {
                return Some((kx, ky));
            }
        }

        let mut en_yakin = ilk;
        let mut en_kucuk_mesafe = i128::MAX;
        for ekran in &gecerli {
            let olcek = ekran.olcek.max(1);
            let (ex, ey, ew, eh) = ekran.fiziksel_dikdortgen();
            let pw = i64::from(pencere_mantiksal.0.max(1).saturating_mul(olcek));
            let ph = i64::from(pencere_mantiksal.1.max(1).saturating_mul(olcek));
            let mx = i64::from(kx) + pw / 2;
            let my = i64::from(ky) + ph / 2;
            let mesafe = dikdortgene_mesafe_kare(
                mx,
                my,
                i64::from(ex),
                i64::from(ey),
                i64::from(ew),
                i64::from(eh),
            );
            if mesafe < en_kucuk_mesafe {
                en_kucuk_mesafe = mesafe;
                en_yakin = ekran;
            }
        }

        return Some(ekrana_kistir(kx, ky, pencere_mantiksal, en_yakin));
    }

    let olcek = ilk.olcek.max(1);
    let (ex, ey, ew, eh) = ilk.fiziksel_dikdortgen();
    let pw = pencere_mantiksal.0.max(1).saturating_mul(olcek);
    let ph = pencere_mantiksal.1.max(1).saturating_mul(olcek);
    let sag_bosluk = 16_i32.saturating_mul(olcek);
    let ust_bosluk = 48_i32.saturating_mul(olcek);

    let x = ex
        .saturating_add(ew)
        .saturating_sub(pw)
        .saturating_sub(sag_bosluk)
        .max(ex);
    let alt_sinir = ey.saturating_add(eh).saturating_sub(ph).max(ey);
    let y = ey.saturating_add(ust_bosluk).min(alt_sinir);
    Some((x, y))
}

/// Mini pencere grafikleri için hafif halka tampon topluluğu.
#[derive(Debug, Clone)]
pub struct MiniGecmis {
    pub cpu: HalkaTampon,
    pub gpu: HalkaTampon,
    pub ram: HalkaTampon,
    gpu_var: bool,
}

impl MiniGecmis {
    pub fn yeni(grafik_sn: u64, yenileme_ms: u64) -> Self {
        let aralik_ms = yenileme_ms.max(250);
        let kapasite = (grafik_sn.saturating_mul(1000) / aralik_ms).clamp(10, 2400) as usize;
        Self {
            cpu: HalkaTampon::yeni(kapasite),
            gpu: HalkaTampon::yeni(kapasite),
            ram: HalkaTampon::yeni(kapasite),
            gpu_var: false,
        }
    }

    /// Yeni ölçümü CPU, RAM ve varsa ilk GPU tamponuna ekler.
    pub fn ekle(&mut self, olcum: &Olcum) {
        self.cpu.ekle(temiz_yuzde(olcum.cpu.kullanim_yuzde));
        let ram_yuzde = (oran(olcum.bellek.kullanilan, olcum.bellek.toplam) * 100.0) as f32;
        self.ram.ekle(ram_yuzde);

        if let Some(gpu) = olcum.gpular.first() {
            self.gpu_var = true;
            let gpu_yuzde = gpu
                .kullanim_yuzde
                .map(|v| (v as f32).min(100.0))
                .unwrap_or(0.0);
            self.gpu.ekle(gpu_yuzde);
        } else {
            self.gpu_var = false;
            self.gpu.temizle();
        }
    }

    pub fn gpu_var(&self) -> bool {
        self.gpu_var
    }

    pub fn temizle(&mut self) {
        self.cpu.temizle();
        self.gpu.temizle();
        self.ram.temizle();
        self.gpu_var = false;
    }
}

/// Pencere sürüklemesi bittiğinde konumu tam bir kez kaydetmek için kararlılık izleyici.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct KonumTakibi {
    aktif: bool,
    son: Option<(i32, i32)>,
    duragan: bool,
}

impl KonumTakibi {
    pub fn yeni() -> Self {
        Self::default()
    }

    /// Sürükleme başladıktan sonra izlemeyi etkinleştirir.
    pub fn baslat(&mut self) {
        self.aktif = true;
        self.son = None;
        self.duragan = false;
    }

    /// İzlemeyi durdurur.
    pub fn iptal(&mut self) {
        self.aktif = false;
        self.son = None;
        self.duragan = false;
    }

    pub fn aktif(&self) -> bool {
        self.aktif
    }

    /// Yeni okunan konumu işler; sürükleme sürerken (`surukleniyor == true`) erken karar
    /// vermez, bittikten sonra ardışık iki turda konum değişmediyse kararlı konumu
    /// döndürür ve izlemeyi kapatır.
    pub fn guncelle(&mut self, mevcut: (i32, i32), surukleniyor: bool) -> Option<(i32, i32)> {
        if !self.aktif {
            return None;
        }
        if surukleniyor {
            self.son = Some(mevcut);
            self.duragan = false;
            return None;
        }
        if self.duragan && self.son == Some(mevcut) {
            self.aktif = false;
            self.son = None;
            self.duragan = false;
            return Some(mevcut);
        }
        self.son = Some(mevcut);
        self.duragan = true;
        None
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use ortak::olcum::{Bellek, Cpu, Gpu};
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SAYAC: AtomicU64 = AtomicU64::new(0);

    fn gecici_klasor() -> PathBuf {
        let sira = TEST_SAYAC.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("sbb-mini-durum-{}-{sira}", std::process::id()))
    }

    #[test]
    fn mini_boy_anahtar_gidis_donus() {
        for boy in [MiniBoy::Kucuk, MiniBoy::Normal] {
            assert_eq!(MiniBoy::anahtardan(boy.anahtar()), Some(boy));
        }
        assert_eq!(MiniBoy::anahtardan("dev"), None);
    }

    #[test]
    fn mini_yaml_gidis_donus_ve_dogrulama() {
        let klasor = gecici_klasor();
        let yol = klasor.join("mini.yaml");
        let _ = fs::remove_dir_all(&klasor);

        // Dosya yokken varsayılan döner.
        assert_eq!(oku(&yol), MiniAyar::default());

        // Eksi koordinatlı gidiş-dönüş.
        let ayar = MiniAyar {
            x: Some(-420),
            y: Some(64),
            boy: MiniBoy::Kucuk,
            saydamlik: 70,
        };
        yaz(&yol, ayar).unwrap();
        assert_eq!(oku(&yol), ayar);

        // Bozuk YAML tamamını varsayılana düşürür.
        fs::write(&yol, "x: [bozuk: yaml:\n").unwrap();
        assert_eq!(oku(&yol), MiniAyar::default());

        // Aralık dışı saydamlık yalnız saydamlığı varsayılana düşürür.
        fs::write(&yol, "x: 120\ny: 80\nboy: kucuk\nsaydamlik: 42\n").unwrap();
        assert_eq!(
            oku(&yol),
            MiniAyar {
                x: Some(120),
                y: Some(80),
                boy: MiniBoy::Kucuk,
                saydamlik: 100,
            }
        );

        // Geçersiz boy yalnız boy alanını varsayılana düşürür.
        fs::write(&yol, "x: 50\ny: 60\nboy: buyuk\nsaydamlik: 55\n").unwrap();
        assert_eq!(
            oku(&yol),
            MiniAyar {
                x: Some(50),
                y: Some(60),
                boy: MiniBoy::Normal,
                saydamlik: 55,
            }
        );

        // y eksikse x tek başına kabul edilmez.
        fs::write(&yol, "x: 300\nboy: kucuk\nsaydamlik: 85\n").unwrap();
        assert_eq!(
            oku(&yol),
            MiniAyar {
                x: None,
                y: None,
                boy: MiniBoy::Kucuk,
                saydamlik: 85,
            }
        );

        // Boyut sınırını aşan dosya reddedilir.
        fs::write(&yol, " ".repeat((EN_BUYUK_MINI_AYAR + 64) as usize)).unwrap();
        assert_eq!(oku(&yol), MiniAyar::default());

        let _ = fs::remove_dir_all(&klasor);
    }

    #[test]
    fn hedef_konum_tek_ekran_coklu_ekran_ve_hidpi() {
        let ana = EkranAlani {
            x: 0,
            y: 0,
            genislik: 1920,
            yukseklik: 1080,
            olcek: 1,
        };

        // İlk açılış: sağ üst, 16px sağ / 48px üst boşluk.
        assert_eq!(
            hedef_konum_hesapla(None, (240, 120), &[ana]),
            Some((1920 - 240 - 16, 48))
        );

        // Ekran listesi boşsa kayıtlı konum döner.
        assert_eq!(hedef_konum_hesapla(Some((10, 20)), (240, 120), &[]), Some((10, 20)));
        assert_eq!(hedef_konum_hesapla(None, (240, 120), &[]), None);

        // Çoklu ekran: sol tarafta eksi koordinatlı monitör + sağda ikinci monitör.
        let sol = EkranAlani {
            x: -1920,
            y: 0,
            genislik: 1920,
            yukseklik: 1080,
            olcek: 1,
        };
        let sag = EkranAlani {
            x: 1920,
            y: 0,
            genislik: 1920,
            yukseklik: 1080,
            olcek: 1,
        };
        assert_eq!(
            hedef_konum_hesapla(Some((-400, 100)), (240, 120), &[ana, sol, sag]),
            Some((-400, 100))
        );
        assert_eq!(
            hedef_konum_hesapla(Some((2100, 200)), (240, 120), &[ana, sol, sag]),
            Some((2100, 200))
        );

        // Sağ monitör çıkarıldığında konum mevcut ana monitöre kıstırılır.
        assert_eq!(
            hedef_konum_hesapla(Some((2500, 200)), (240, 120), &[ana, sol]),
            Some((1920 - 240, 200))
        );

        // HiDPI (scale_factor = 2): fiziksel 3840x2160, pencere 480x240, boşluk 32 / 96.
        let hidpi = EkranAlani {
            x: 0,
            y: 0,
            genislik: 1920,
            yukseklik: 1080,
            olcek: 2,
        };
        assert_eq!(hidpi.fiziksel_dikdortgen(), (0, 0, 3840, 2160));
        assert_eq!(
            hedef_konum_hesapla(None, (240, 120), &[hidpi]),
            Some((3840 - 480 - 32, 96))
        );
        assert_eq!(
            hedef_konum_hesapla(Some((3600, 2000)), (240, 120), &[hidpi]),
            Some((3840 - 480, 2160 - 240))
        );
    }

    #[test]
    fn konum_takibi_kararlilik_sonrasi_kapanir() {
        let mut takip = KonumTakibi::yeni();
        assert!(!takip.aktif());
        assert_eq!(takip.guncelle((100, 100), false), None);

        takip.baslat();
        assert!(takip.aktif());
        // Fare basılıyken iki aynı konumda bile erken karar vermez ve kapanmaz.
        assert_eq!(takip.guncelle((100, 100), true), None);
        assert_eq!(takip.guncelle((100, 100), true), None);
        assert!(takip.aktif());

        // Yeni konuma taşındı, hâlâ sürükleniyor.
        assert_eq!(takip.guncelle((120, 140), true), None);
        assert!(takip.aktif());

        // Bırakıldıktan sonra ardışık iki aynı konumda karar verir ve kapanır.
        assert_eq!(takip.guncelle((120, 140), false), None);
        assert!(takip.aktif());
        assert_eq!(takip.guncelle((120, 140), false), Some((120, 140)));
        assert!(!takip.aktif());
        assert_eq!(takip.guncelle((120, 140), false), None);
    }

    #[test]
    fn mini_gecmis_olcumleri_kaydeder_ve_temizler() {
        let mut g = MiniGecmis::yeni(30, 1000);
        assert_eq!(g.cpu.kapasite(), 30);
        assert!(!g.gpu_var());

        let olcum = Olcum {
            cpu: Cpu {
                kullanim_yuzde: 42.5,
                ..Default::default()
            },
            bellek: Bellek {
                toplam: 1000,
                kullanilan: 500,
                ..Default::default()
            },
            gpular: vec![Gpu {
                kullanim_yuzde: Some(75),
                ..Default::default()
            }],
            ..Default::default()
        };
        g.ekle(&olcum);
        assert!(g.gpu_var());
        assert_eq!(g.cpu.uzunluk(), 1);
        assert_eq!(g.gpu.en_buyuk(), 75.0);
        assert_eq!(g.ram.en_buyuk(), 50.0);

        g.temizle();
        assert!(!g.gpu_var());
        assert_eq!(g.cpu.uzunluk(), 0);
        assert_eq!(g.gpu.uzunluk(), 0);
        assert_eq!(g.ram.uzunluk(), 0);
    }
}
