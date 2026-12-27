//! Oyun sayfasının GTK'sız saf mantığı:
//! - Durum / MangoHud / YolHatasi / Neden / Olcu çevirileri (`_` kolu olmadan)
//! - Sınırlı canlı örnek tamponu, son 2 dakika grafik penceresi ve takılmayı tepe olarak koruyan seyreltme
//! - Kara kutu `Kayit` -> `oyun::rapor::SistemOrnegi` dönüşümü ve eşleşme aralığı hesabı
//! - Kayıt klasörünü güvenli (0700, sembolik bağ reddi) hazırlama ve yalnız olağan `*.csv` dosyalarını silme
//! - `--demo` ve `--demo-sorun` için dosya/süreç dokunmayan belirlenimli üreteç

use std::collections::VecDeque;
use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use ortak::kayit::{kayit_klasoru, Kayit};
use ortak::metin::{doldur, Dil, Metin};
use oyun::bicim::Ornek;
use oyun::istatistik::{istatistik, takilmalar, Istatistik, TakilmaAyari};
use oyun::izleyici::{Durum as IzleyiciDurumu, Kayit as OyunKaydi};
use oyun::rapor::{rapor, Kanit, Neden, Olcu, Rapor, RaporAyari, SistemOrnegi};
use oyun::yonerge::{onerilen_surum, MangoHud, Surum, YolHatasi, RELEASES};

use crate::bicim::{ondalik, sicaklik, yuzde_tam};
use crate::kara_kutu::{bellek_yuzde, ZamanNoktasi};

/// Oyun açıldıktan kaç saniye sonra MangoHud kaydının kendiliğinden başlayacağı (tek sabit).
pub const KAYIT_GECIKME_SN: u32 = 5;
/// Kurulum için kopyalanan adres (program kurulum yapmaz). Depo komutu değil: 22.04 deposundaki 0.6.5
/// canlı FPS vermez.
pub const MANGOHUD_KURULUM_KOMUTU: &str = oyun::yonerge::RELEASES;
/// Anlık FPS'in ve grafikteki her FPS noktasının ortalandığı en kısa süre: tek karenin FPS'i sabit
/// 60'ta bile 35 ile 650 arasında oynar.
const FPS_ORTALAMA_NS: u64 = 500_000_000;
/// Canlı grafik penceresi: son 2 dakika (nanosaniye).
pub const GRAFIK_PENCERE_NS: u64 = 120 * 1_000_000_000;
/// Canlı örnek belleği üst sınırı (~60 bin örnek ≈ 960 KB).
pub const EN_COK_CANLI_ORNEK: usize = 60_000;
/// Canlı grafikte arayüze gönderilecek en çok sütun sayısı.
pub const GRAFIK_SUTUN: usize = 240;
/// Rapor kartında gösterilecek en çok takılma satırı.
pub const EN_COK_RAPOR_TAKILMA: usize = 20;

/// Oyun kayıtlarının saklandığı klasör (`$XDG_STATE_HOME/sysblackbox/oyun`).
pub fn oyun_kayit_klasoru() -> Option<PathBuf> {
    kayit_klasoru().map(|k| k.join("oyun"))
}

/// Klasör hazırlama hatası.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KlasorHatasi {
    SembolikBag,
    Olustur(String),
}

impl KlasorHatasi {
    pub fn metin(&self, m: &'static Metin) -> String {
        match self {
            KlasorHatasi::SembolikBag => m.oyun_klasor_hata_bag.to_owned(),
            KlasorHatasi::Olustur(h) => doldur(m.oyun_klasor_hata_olustur, &[("hata", h)]),
        }
    }
}

/// Klasör yoksa 0700 izinle oluşturur; kendisi veya mevcut bir yol sembolik bağ ise reddeder.
pub fn klasor_hazirla(yol: &Path) -> Result<(), KlasorHatasi> {
    if let Ok(meta) = fs::symlink_metadata(yol) {
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(KlasorHatasi::SembolikBag);
        }
        return Ok(());
    }
    if let Some(ebeveyn) = yol.parent() {
        if let Ok(em) = fs::symlink_metadata(ebeveyn) {
            if em.file_type().is_symlink() {
                return Err(KlasorHatasi::SembolikBag);
            }
        } else {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(ebeveyn)
                .map_err(|e| KlasorHatasi::Olustur(e.to_string()))?;
        }
    }
    fs::DirBuilder::new()
        .mode(0o700)
        .create(yol)
        .map_err(|e| KlasorHatasi::Olustur(e.to_string()))?;
    let _ = fs::set_permissions(yol, fs::Permissions::from_mode(0o700));
    Ok(())
}

/// Kayıt klasöründeki olağan `*.csv` dosyalarının özeti.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KayitOzeti {
    pub dosya_sayisi: usize,
    pub toplam_bayt: u64,
}

fn silinebilir_csv_mu(girdi: &fs::DirEntry) -> Option<u64> {
    let ad = girdi.file_name();
    let ad_s = ad.to_str()?;
    if !ad_s.ends_with(".csv") {
        return None;
    }
    // `DirEntry::metadata` sembolik bağı izlemez.
    let meta = girdi.metadata().ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    Some(meta.len())
}

/// Klasörün doğrudan içindeki olağan `*.csv` dosyalarını sayar; alt klasör ve sembolik bağı atlar.
pub fn kayitlari_say(klasor: &Path) -> KayitOzeti {
    let Ok(meta) = fs::symlink_metadata(klasor) else {
        return KayitOzeti::default();
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return KayitOzeti::default();
    }
    let Ok(girdiler) = fs::read_dir(klasor) else {
        return KayitOzeti::default();
    };
    let mut ozet = KayitOzeti::default();
    for girdi in girdiler.flatten() {
        if let Some(boyut) = silinebilir_csv_mu(&girdi) {
            ozet.dosya_sayisi += 1;
            ozet.toplam_bayt = ozet.toplam_bayt.saturating_add(boyut);
        }
    }
    ozet
}

/// Yalnız bu klasörün doğrudan içindeki olağan `*.csv` dosyalarını siler;
/// alt klasörlere ve sembolik bağlara asla dokunmaz.
pub fn kayitlari_sil(klasor: &Path) -> io::Result<usize> {
    let meta = fs::symlink_metadata(klasor)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "sembolik bağ veya klasör değil",
        ));
    }
    let mut silinen = 0usize;
    for girdi in fs::read_dir(klasor)?.flatten() {
        if silinebilir_csv_mu(&girdi).is_some() {
            fs::remove_file(girdi.path())?;
            silinen += 1;
        }
    }
    Ok(silinen)
}

/// Kara kutu `Kayit` satırını `oyun::rapor::SistemOrnegi`'ye dönüştürür.
pub fn kayittan_sistem_ornegi(k: &Kayit) -> SistemOrnegi {
    let ilk_gpu = k.gpular.first();
    SistemOrnegi {
        zaman_ms: k.zaman_ms,
        cpu_yuzde: k.cpu.map(|d| d.ort),
        gpu_yuzde: ilk_gpu.and_then(|g| g.kullanim).map(|d| d.ort),
        cpu_sicaklik_c: k.cpu_sicaklik_c.map(|d| d.tepe),
        gpu_sicaklik_c: ilk_gpu.and_then(|g| g.sicaklik_c).map(|d| d.tepe),
        ram_yuzde: bellek_yuzde(k).map(|d| d.ort),
    }
}

/// Eşleşme penceresi kara kutu ayrıntı kayıt aralığından kısa olmaz.
pub fn rapor_ayari_olustur(ayrinti_araligi_sn: u64) -> RaporAyari {
    let varsayilan = RaporAyari::default();
    let eslesme_ms = ayrinti_araligi_sn
        .saturating_mul(1_000)
        .max(varsayilan.eslesme_ms);
    RaporAyari {
        eslesme_ms,
        ..varsayilan
    }
}

/// Sınırlı bellekli canlı örnek tamponu.
#[derive(Debug, Default)]
pub struct CanliOrnekTamponu {
    sinir: usize,
    ornekler: VecDeque<Ornek>,
}

impl CanliOrnekTamponu {
    pub fn yeni(sinir: usize) -> Self {
        Self {
            sinir: sinir.max(1),
            ornekler: VecDeque::new(),
        }
    }

    pub fn temizle(&mut self) {
        self.ornekler.clear();
    }

    pub fn ekle_dilim(&mut self, yeni: &[Ornek]) {
        for &o in yeni {
            if self.ornekler.len() >= self.sinir {
                self.ornekler.pop_front();
            }
            self.ornekler.push_back(o);
        }
    }

    pub fn dilim(&mut self) -> &[Ornek] {
        self.ornekler.make_contiguous()
    }

    /// Son yarım saniyenin kare sayısı / süresi.
    pub fn anlik_fps(&mut self) -> Option<f64> {
        let dilim = self.dilim();
        aralik_fps(dilim, dilim.last()?.gecen_ns.saturating_sub(FPS_ORTALAMA_NS))
    }

    #[cfg(test)]
    pub fn uzunluk(&self) -> usize {
        self.ornekler.len()
    }
}

/// Arayüzde çizilecek seyreltilmiş son 2 dakika FPS ve kare süresi verisi.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CanliGrafikVeri {
    pub bas_ms: u64,
    pub son_ms: u64,
    pub fps_noktalar: Vec<ZamanNoktasi>,
    pub kare_noktalar: Vec<ZamanNoktasi>,
    pub fps_tavan: f64,
    pub kare_tavan_ms: f64,
    pub seyreltildi: bool,
}

/// `bas_ns`den sonra biten karelerin ortalama FPS'i; en az son kare sayılır.
fn aralik_fps(ornekler: &[Ornek], bas_ns: u64) -> Option<f64> {
    let ilk = ornekler.partition_point(|o| o.gecen_ns <= bas_ns).min(ornekler.len().checked_sub(1)?);
    Some(istatistik(&ornekler[ilk..])?.ort_fps.clamp(0.0, 10_000.0))
}

/// `gecmis`in sonundaki an için FPS noktası; `kova_bas_ns`: sütunun ilk karesi.
fn fps_nokta_ekle(noktalar: &mut Vec<ZamanNoktasi>, gecmis: &[Ornek], kova_bas_ns: u64) {
    let Some(son) = gecmis.last() else { return };
    let bas_ns = son.gecen_ns.saturating_sub(FPS_ORTALAMA_NS).min(kova_bas_ns.saturating_sub(1));
    if let Some(f) = aralik_fps(gecmis, bas_ns) {
        noktalar.push(ZamanNoktasi { zaman_ms: son.gecen_ns / 1_000_000, ort: f, tepe: f });
    }
}

/// Son `pencere_ns` içindeki örnekleri en çok `sutun` sütuna seyreltir.
///
/// Kısa takılmalar kaybolmasın diye kare süresi serisinde sütunun **en uzun** karesi
/// `tepe` alanında korunur. FPS noktası sütunun ve en az son yarım saniyenin ortalamasıdır; takılma
/// FPS'i aşağı çeker. `son_ms` son örneğin zamanında sabitlenir (kayıt durunca uzamaz).
pub fn grafik_serileri_hazirla(
    ornekler: &[Ornek],
    pencere_ns: u64,
    sutun: usize,
) -> CanliGrafikVeri {
    let Some(son) = ornekler.last() else {
        return CanliGrafikVeri::default();
    };
    let son_ns = son.gecen_ns;
    let bas_ns = son_ns.saturating_sub(pencere_ns);
    let ilk_idx = ornekler.partition_point(|o| o.gecen_ns < bas_ns);
    let dilim = &ornekler[ilk_idx..];
    if dilim.is_empty() {
        return CanliGrafikVeri::default();
    }

    let gercek_bas_ms = dilim[0].gecen_ns / 1_000_000;
    let son_ms = son_ns / 1_000_000;
    let pencere_bas_ms = bas_ns / 1_000_000;
    let bas_ms = if son_ms.saturating_sub(gercek_bas_ms) >= pencere_ns / 1_000_000 {
        pencere_bas_ms
    } else {
        gercek_bas_ms
    };

    let sutun = sutun.max(1);
    let mut fps_noktalar = Vec::new();
    let mut kare_noktalar = Vec::new();
    let seyreltildi = dilim.len() > sutun;

    if !seyreltildi {
        for (i, o) in dilim.iter().enumerate() {
            let z = o.gecen_ns / 1_000_000;
            fps_nokta_ekle(&mut fps_noktalar, &dilim[..=i], o.gecen_ns);
            kare_noktalar.push(ZamanNoktasi {
                zaman_ms: z,
                ort: o.kare_ms,
                tepe: o.kare_ms,
            });
        }
    } else {
        let aralik_ms = son_ms.saturating_sub(bas_ms).max(1) as f64;
        let sutun_no = |o: &Ornek| {
            let gecen = (o.gecen_ns / 1_000_000).saturating_sub(bas_ms) as f64;
            ((gecen / aralik_ms).clamp(0.0, 1.0) * (sutun - 1) as f64).round() as usize
        };
        let mut bas = 0;
        for kova in dilim.chunk_by(|a, b| sutun_no(a) == sutun_no(b)) {
            let bit = bas + kova.len();
            fps_nokta_ekle(&mut fps_noktalar, &dilim[..bit], kova[0].gecen_ns);
            kare_noktalar.push(ZamanNoktasi {
                zaman_ms: dilim[bit - 1].gecen_ns / 1_000_000,
                ort: kova.iter().map(|o| o.kare_ms).sum::<f64>() / kova.len() as f64,
                tepe: kova.iter().map(|o| o.kare_ms).fold(0.0, f64::max),
            });
            bas = bit;
        }
    }

    let fps_tavan = fps_noktalar
        .iter()
        .map(|n| n.tepe)
        .fold(60.0_f64, f64::max)
        * 1.1;
    let kare_tavan_ms = kare_noktalar
        .iter()
        .map(|n| n.tepe)
        .fold(33.3_f64, f64::max)
        * 1.1;

    CanliGrafikVeri {
        bas_ms,
        son_ms: son_ms.max(bas_ms.saturating_add(1)),
        fps_noktalar,
        kare_noktalar,
        fps_tavan,
        kare_tavan_ms,
        seyreltildi,
    }
}

/// Arka plan iş parçacığından arayüze taşınan tam anlık durum özeti.
#[derive(Debug, Clone)]
pub struct CanliOyunOzeti {
    pub durum: IzleyiciDurumu,
    pub oyun_adi: Option<String>,
    pub anlik_fps: Option<f64>,
    pub istatistik: Option<Istatistik>,
    pub takilma_sayisi: usize,
    pub grafik: CanliGrafikVeri,
}

/// Oyun bitince arka planda hazırlanmış rapor paketi.
#[derive(Debug, Clone)]
pub struct HazirOyunRaporu {
    pub rapor: Rapor,
    pub sistem_kaydi_var: bool,
}

pub fn durum_rozeti(durum: IzleyiciDurumu, m: &'static Metin) -> (&'static str, &'static str) {
    match durum {
        IzleyiciDurumu::KayitYok => (m.oyun_durum_kayit_yok, "durum-bilgi"),
        IzleyiciDurumu::Yaziliyor => (m.oyun_durum_yaziliyor, "durum-normal"),
        IzleyiciDurumu::Durgun => (m.oyun_durum_durgun, "durum-bilgi"),
        IzleyiciDurumu::Bitti => (m.oyun_durum_bitti, "durum-normal"),
    }
}

pub fn mangohud_aciklamasi(mh: MangoHud, m: &'static Metin) -> String {
    static ONERI: LazyLock<Option<Surum>> =
        LazyLock::new(|| onerilen_surum(&fs::read_to_string("/etc/os-release").unwrap_or_default()));
    mangohud_metni(mh, *ONERI, m)
}

/// `oneri`: bu sistemde çalışan sürüm; `None` ise en yenisi.
fn mangohud_metni(mh: MangoHud, oneri: Option<Surum>, m: &'static Metin) -> String {
    let nereden = match oneri {
        Some(s) => doldur(m.oyun_mh_oneri_surum, &[("surum", &s.to_string()), ("adres", RELEASES)]),
        None => doldur(m.oyun_mh_oneri_yeni, &[("adres", RELEASES)]),
    };
    match mh {
        MangoHud::Yok => format!("{} {nereden}", m.oyun_mh_yok),
        MangoHud::SurumBilinmiyor => m.oyun_mh_bilinmiyor.to_owned(),
        MangoHud::CanliYok(s) => {
            format!("{} {nereden}", doldur(m.oyun_mh_canli_yok, &[("surum", &s.to_string())]))
        }
        MangoHud::Uygun(s) => doldur(m.oyun_mh_uygun, &[("surum", &s.to_string())]),
    }
}

pub fn yol_hatasi_metni(hata: YolHatasi, m: &'static Metin) -> &'static str {
    match hata {
        YolHatasi::MutlakDegil => m.oyun_yol_mutlak_degil,
        YolHatasi::GecersizKarakter => m.oyun_yol_gecersiz_karakter,
        YolHatasi::CokUzun => m.oyun_yol_cok_uzun,
    }
}

pub fn neden_cumlesi(neden: Neden, m: &'static Metin) -> &'static str {
    match neden {
        Neden::RamDolu => m.oyun_neden_ram,
        Neden::CpuSicak => m.oyun_neden_cpu_sicak,
        Neden::GpuSicak => m.oyun_neden_gpu_sicak,
        Neden::CpuDolu => m.oyun_neden_cpu_dolu,
        Neden::GpuDolu => m.oyun_neden_gpu_dolu,
        Neden::Bilinmiyor => m.oyun_neden_bilinmiyor,
    }
}

pub fn kanit_satiri(kanit: Kanit, dil: Dil, m: &'static Metin) -> String {
    let (sablon, deger, ort) = match kanit.olcu {
        Olcu::RamYuzde => (
            m.oyun_olcu_ram,
            yuzde_tam(kanit.deger as f32, dil),
            yuzde_tam(kanit.oturum_ort as f32, dil),
        ),
        Olcu::CpuSicaklikC => (
            m.oyun_olcu_cpu_sicak,
            sicaklik(kanit.deger as f32),
            sicaklik(kanit.oturum_ort as f32),
        ),
        Olcu::GpuSicaklikC => (
            m.oyun_olcu_gpu_sicak,
            sicaklik(kanit.deger as f32),
            sicaklik(kanit.oturum_ort as f32),
        ),
        Olcu::CpuYuzde => (
            m.oyun_olcu_cpu,
            yuzde_tam(kanit.deger as f32, dil),
            yuzde_tam(kanit.oturum_ort as f32, dil),
        ),
        Olcu::GpuYuzde => (
            m.oyun_olcu_gpu,
            yuzde_tam(kanit.deger as f32, dil),
            yuzde_tam(kanit.oturum_ort as f32, dil),
        ),
    };
    let ort_metin = doldur(m.oyun_rapor_oturum_ort, &[("ort", &ort)]);
    doldur(sablon, &[("deger", &deger), ("ort", &ort_metin)])
}

pub fn fps_bicimle(fps: f64, dil: Dil) -> String {
    if !fps.is_finite() || fps < 0.0 {
        return "—".to_owned();
    }
    if fps >= 100.0 {
        ondalik(fps, 0, dil)
    } else {
        ondalik(fps, 1, dil)
    }
}

pub fn dakika_saniye_bicimle(gecen_ns: u64) -> String {
    let toplam_sn = gecen_ns / 1_000_000_000;
    let dk = toplam_sn / 60;
    let sn = toplam_sn % 60;
    format!("{dk:02}:{sn:02}")
}

/// `--demo` ve `--demo-sorun` için dosya ve sürece dokunmayan belirlenimli oyun üreteci.
pub struct DemoOyunUretici {
    sorun: bool,
    adim: u64,
    tampon: CanliOrnekTamponu,
    son_ns: u64,
    kayit_ozeti: KayitOzeti,
    hazir_rapor: Option<HazirOyunRaporu>,
}

impl DemoOyunUretici {
    pub fn yeni(sorun: bool) -> Self {
        let mut tampon = CanliOrnekTamponu::yeni(EN_COK_CANLI_ORNEK);
        let mut gecen_ns = 0_u64;
        // Açılışta 30 saniyelik canlı geçmiş hazır olsun
        for i in 0..3600_u64 {
            let kare_ms = demo_kare_ms(i, sorun);
            gecen_ns = gecen_ns.saturating_add((kare_ms * 1e6) as u64);
            tampon.ekle_dilim(&[Ornek { gecen_ns, kare_ms }]);
        }
        let hazir_rapor = demo_onceki_rapor(sorun);
        Self {
            sorun,
            adim: 3600,
            tampon,
            son_ns: gecen_ns,
            kayit_ozeti: KayitOzeti {
                dosya_sayisi: 3,
                toplam_bayt: 4_850_000,
            },
            hazir_rapor,
        }
    }

    pub fn mangohud(&self) -> MangoHud {
        MangoHud::Uygun(oyun::yonerge::Surum(0, 8, 1))
    }

    pub fn kayit_ozeti(&self) -> KayitOzeti {
        self.kayit_ozeti
    }

    pub fn kayitlari_sil(&mut self) {
        self.kayit_ozeti = KayitOzeti::default();
        self.hazir_rapor = None;
    }

    pub fn hazir_rapor(&self) -> Option<HazirOyunRaporu> {
        self.hazir_rapor.clone()
    }

    pub fn adim_uret(&mut self) -> CanliOyunOzeti {
        let mut yeni = Vec::with_capacity(60);
        for _ in 0..60 {
            let kare_ms = demo_kare_ms(self.adim, self.sorun);
            self.adim = self.adim.wrapping_add(1);
            self.son_ns = self.son_ns.saturating_add((kare_ms * 1e6) as u64);
            yeni.push(Ornek {
                gecen_ns: self.son_ns,
                kare_ms,
            });
        }
        self.tampon.ekle_dilim(&yeni);
        let dilim = self.tampon.dilim();
        let ist = istatistik(dilim);
        let tak = takilmalar(dilim, &TakilmaAyari::default()).len();
        let grafik = grafik_serileri_hazirla(dilim, GRAFIK_PENCERE_NS, GRAFIK_SUTUN);
        let anlik_fps = self.tampon.anlik_fps();
        CanliOyunOzeti {
            durum: IzleyiciDurumu::Yaziliyor,
            oyun_adi: Some(if self.sorun {
                "Cyberpunk2077".to_owned()
            } else {
                "Hades II".to_owned()
            }),
            anlik_fps,
            istatistik: ist,
            takilma_sayisi: tak,
            grafik,
        }
    }
}

fn demo_kare_ms(indeks: u64, sorun: bool) -> f64 {
    let faz = indeks as f64 * 0.045;
    let taban_fps = if sorun {
        92.0 + 18.0 * (faz.sin() * 0.5 + 0.5)
    } else {
        112.0 + 30.0 * (faz.sin() * 0.5 + 0.5)
    };
    let mut kare_ms = 1000.0 / taban_fps;
    if sorun && indeks % 420 == 210 {
        kare_ms = 74.0;
    } else if !sorun && indeks % 1100 == 550 {
        kare_ms = 42.0;
    }
    kare_ms
}

fn demo_onceki_rapor(sorun: bool) -> Option<HazirOyunRaporu> {
    let bas_ms = 1_735_000_000_000_u64;
    let mut gecen_ns = 0_u64;
    let mut ornekler = Vec::with_capacity(4800);
    for i in 0..4800_u64 {
        let mut kare_ms = if sorun { 10.2 } else { 8.4 };
        if i == 1600 || i == 3100 || (sorun && i == 4000) {
            kare_ms = if sorun { 88.0 } else { 46.0 };
        }
        gecen_ns = gecen_ns.saturating_add((kare_ms * 1e6) as u64);
        ornekler.push(Ornek { gecen_ns, kare_ms });
    }
    let kayit = OyunKaydi {
        oyun: Some(if sorun {
            "Cyberpunk2077".to_owned()
        } else {
            "Hollow Knight".to_owned()
        }),
        ornekler,
        baslangic_ms: Some(bas_ms),
        atlanan_satir: 0,
        sinir_asildi: false,
    };

    let mut sistem = Vec::with_capacity(60);
    for sn in 1..=55_u64 {
        let isinma_ani = sorun && ((15..=18).contains(&sn) || (30..=33).contains(&sn) || (39..=42).contains(&sn));
        sistem.push(SistemOrnegi {
            zaman_ms: bas_ms + sn * 1_000,
            cpu_yuzde: Some(if isinma_ani { 88.0 } else { 52.0 }),
            gpu_yuzde: Some(92.0),
            cpu_sicaklik_c: Some(if isinma_ani { 97.0 } else { 71.0 }),
            gpu_sicaklik_c: Some(if isinma_ani { 89.0 } else { 70.0 }),
            ram_yuzde: Some(64.0),
        });
    }
    let r = rapor(&kayit, &sistem, &RaporAyari::default())?;
    Some(HazirOyunRaporu {
        rapor: r,
        sistem_kaydi_var: true,
    })
}

#[cfg(test)]
mod testler {
    use super::*;
    use ortak::kayit::{Deger, GpuKaydi};
    use ortak::metin::metin;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SAYAC: AtomicU64 = AtomicU64::new(0);

    fn gecici_klasor() -> PathBuf {
        let sira = TEST_SAYAC.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("sbb-oyun-{}-{sira}", std::process::id()))
    }

    #[test]
    fn mangohud_yol_hatasi_neden_ve_durum_iki_dilde_bos_olmaz() {
        let (tr, en) = (metin(Dil::Tr), metin(Dil::En));

        for mh in [
            MangoHud::Yok,
            MangoHud::SurumBilinmiyor,
            MangoHud::CanliYok(Surum(0, 6, 5)),
            MangoHud::Uygun(Surum(0, 8, 1)),
        ] {
            assert!(!mangohud_aciklamasi(mh, tr).trim().is_empty());
            assert!(!mangohud_aciklamasi(mh, en).trim().is_empty());
        }
        for yh in [
            YolHatasi::MutlakDegil,
            YolHatasi::GecersizKarakter,
            YolHatasi::CokUzun,
        ] {
            assert!(!yol_hatasi_metni(yh, tr).trim().is_empty());
            assert!(!yol_hatasi_metni(yh, en).trim().is_empty());
        }
        for n in [
            Neden::RamDolu,
            Neden::CpuSicak,
            Neden::GpuSicak,
            Neden::CpuDolu,
            Neden::GpuDolu,
            Neden::Bilinmiyor,
        ] {
            assert!(!neden_cumlesi(n, tr).trim().is_empty());
            assert!(!neden_cumlesi(n, en).trim().is_empty());
        }
        for d in [
            IzleyiciDurumu::KayitYok,
            IzleyiciDurumu::Yaziliyor,
            IzleyiciDurumu::Durgun,
            IzleyiciDurumu::Bitti,
        ] {
            let (tr_y, sinif) = durum_rozeti(d, tr);
            assert!(!tr_y.trim().is_empty());
            assert!(!durum_rozeti(d, en).0.trim().is_empty());
            assert!(matches!(
                sinif,
                "durum-normal" | "durum-bilgi" | "durum-uyari" | "durum-kritik"
            ));
        }
        assert_eq!(durum_rozeti(IzleyiciDurumu::KayitYok, tr).1, "durum-bilgi");
        assert_eq!(durum_rozeti(IzleyiciDurumu::Durgun, tr).1, "durum-bilgi");
        for olcu in [
            Olcu::RamYuzde,
            Olcu::CpuSicaklikC,
            Olcu::GpuSicaklikC,
            Olcu::CpuYuzde,
            Olcu::GpuYuzde,
        ] {
            let k = Kanit {
                olcu,
                deger: 96.0,
                oturum_ort: 70.0,
            };
            assert!(!kanit_satiri(k, Dil::Tr, tr).trim().is_empty());
            assert!(!kanit_satiri(k, Dil::En, en).trim().is_empty());
        }
    }

    #[test]
    fn kayittan_sistem_ornegi_dogru_donusur() {
        let gib = 1024_u64 * 1024 * 1024;
        let k = Kayit {
            zaman_ms: 1_700_000_050_000,
            sure_ms: 10_000,
            cpu: Some(Deger { ort: 64.0, tepe: 88.0 }),
            cpu_sicaklik_c: Some(Deger { ort: 74.0, tepe: 95.5 }),
            ram: Some(Deger::tek((24 * gib) as f64)),
            ram_toplam: 32 * gib,
            gpular: vec![GpuKaydi {
                ad: "GPU0".to_owned(),
                kullanim: Some(Deger { ort: 92.0, tepe: 99.0 }),
                sicaklik_c: Some(Deger { ort: 78.0, tepe: 86.0 }),
                ..Default::default()
            }],
            ..Default::default()
        };
        let o = kayittan_sistem_ornegi(&k);
        assert_eq!(o.zaman_ms, 1_700_000_050_000);
        assert_eq!(o.cpu_yuzde, Some(64.0));
        assert_eq!(o.gpu_yuzde, Some(92.0));
        assert_eq!(o.cpu_sicaklik_c, Some(95.5));
        assert_eq!(o.gpu_sicaklik_c, Some(86.0));
        assert_eq!(o.ram_yuzde, Some(75.0));

        // Eşleşme aralığı kayıt aralığından kısa olmaz
        assert!(rapor_ayari_olustur(10).eslesme_ms >= 10_000);
        assert!(rapor_ayari_olustur(1).eslesme_ms >= 2_000);
    }

    #[test]
    fn silme_yalniz_olagan_csv_dosyalarini_siler_bag_ve_alt_klasore_dokunmaz() {
        let kok = gecici_klasor();
        let disari = gecici_klasor();
        let _ = fs::remove_dir_all(&kok);
        let _ = fs::remove_dir_all(&disari);
        klasor_hazirla(&kok).unwrap();
        fs::create_dir_all(&disari).unwrap();

        let csv1 = kok.join("oyun_2026-01-01_10-00-00.csv");
        let csv2 = kok.join("oyun_2026-01-01_10-00-00_summary.csv");
        let not_csv = kok.join("not.txt");
        let alt = kok.join("alt");
        let alt_csv = alt.join("ic.csv");
        let dis_csv = disari.join("hedef.csv");
        let bag = kok.join("bag.csv");

        fs::write(&csv1, "a,b\n1,2\n").unwrap();
        fs::write(&csv2, "ozet\n").unwrap();
        fs::write(&not_csv, "dokunma").unwrap();
        fs::create_dir_all(&alt).unwrap();
        fs::write(&alt_csv, "alt").unwrap();
        fs::write(&dis_csv, "disari").unwrap();
        std::os::unix::fs::symlink(&dis_csv, &bag).unwrap();

        let ozet = kayitlari_say(&kok);
        assert_eq!(ozet.dosya_sayisi, 2);

        let silinen = kayitlari_sil(&kok).unwrap();
        assert_eq!(silinen, 2);
        assert!(!csv1.exists() && !csv2.exists());
        assert!(not_csv.exists());
        assert!(alt_csv.exists());
        assert!(fs::symlink_metadata(&bag).is_ok());
        assert!(dis_csv.exists());

        // Sembolik bağ klasör reddedilir
        let bag_klasor = gecici_klasor();
        std::os::unix::fs::symlink(&disari, &bag_klasor).unwrap();
        assert_eq!(klasor_hazirla(&bag_klasor), Err(KlasorHatasi::SembolikBag));
        assert!(kayitlari_sil(&bag_klasor).is_err());

        let _ = fs::remove_file(&bag_klasor);
        let _ = fs::remove_dir_all(&kok);
        let _ = fs::remove_dir_all(&disari);
    }

    #[test]
    fn grafik_penceresi_seyreltme_tepeyi_korur_ve_bellek_sinirlidir() {
        // Sınırlı bellek: sınır 500, 1000 örnek eklenince en fazla 500 tutulur
        let mut tampon = CanliOrnekTamponu::yeni(500);
        let mut ornekler = Vec::new();
        for i in 0..1000_u64 {
            let kare_ms = if i == 800 { 95.0 } else { 10.0 };
            ornekler.push(Ornek {
                gecen_ns: i * 10_000_000,
                kare_ms,
            });
        }
        tampon.ekle_dilim(&ornekler);
        assert_eq!(tampon.uzunluk(), 500);

        // Seyreltme: 500 örnek -> 50 sütun, 95 ms takılma tepe olarak korunur
        let grafik = grafik_serileri_hazirla(tampon.dilim(), GRAFIK_PENCERE_NS, 50);
        assert!(grafik.seyreltildi && grafik.kare_noktalar.len() <= 50);
        let en_uzun_tepe = grafik.kare_noktalar.iter().map(|n| n.tepe).fold(0.0_f64, f64::max);
        assert!((en_uzun_tepe - 95.0).abs() < 0.01);

        // 2 dakikadan eski örnekler pencere dışındadır
        let uzun: Vec<Ornek> = (0..200_u64)
            .map(|sn| Ornek {
                gecen_ns: sn * 1_000_000_000,
                kare_ms: if sn == 10 { 200.0 } else { 10.0 },
            })
            .collect();
        let g2 = grafik_serileri_hazirla(&uzun, GRAFIK_PENCERE_NS, 240);
        assert!(g2.bas_ms >= 79_000);
        let max_k = g2.kare_noktalar.iter().map(|n| n.tepe).fold(0.0_f64, f64::max);
        assert!(max_k < 20.0);
    }

    #[test]
    fn sabit_60_oynamaz_takilma_fps_i_dusurur() {
        // Sabit 60 FPS ama kareler ikişer ikişer sunuluyor: tek kare 33 ile 1000 FPS arası oynar.
        let uret = |adet: usize| {
            let mut gecen_ns = 0;
            (0..adet)
                .map(|i| {
                    let kare_ms = if i == adet / 2 { 300.0 } else if i % 2 == 0 { 1.0 } else { 32.333 };
                    gecen_ns += (kare_ms * 1e6) as u64;
                    Ornek { gecen_ns, kare_ms }
                })
                .collect::<Vec<_>>()
        };
        // Seyreltilmeyen, sütunu dar ve sütunu geniş kayıt.
        for adet in [200, 600, 6000] {
            let o = uret(adet);
            let g = grafik_serileri_hazirla(&o, GRAFIK_PENCERE_NS, GRAFIK_SUTUN);
            let an = o[adet / 2].gecen_ns / 1_000_000;
            let dip = g.fps_noktalar.iter().map(|n| n.ort).fold(f64::MAX, f64::min);
            assert!(dip < 50.0, "{adet}: takılma aşağı görünmeli, dip {dip}");
            for n in g.fps_noktalar.iter().filter(|n| n.zaman_ms > 600 && !(an..an + 1000).contains(&n.zaman_ms)) {
                assert!((n.ort - 60.0).abs() < 5.0, "{adet}: {n:?}");
            }
            assert!(g.fps_noktalar.iter().filter(|n| n.zaman_ms > 600).all(|n| n.tepe < 66.0));
            assert!((g.kare_noktalar.iter().map(|n| n.tepe).fold(0.0, f64::max) - 300.0).abs() < 0.01);
        }
        let mut t = CanliOrnekTamponu::yeni(1000);
        assert_eq!(t.anlik_fps(), None);
        for o in uret(400) {
            t.ekle_dilim(&[o]);
        }
        assert!((t.anlik_fps().unwrap() - 60.0).abs() < 4.0);
        // Yarım saniyeden uzun takılma: son kare tek başına.
        let son = t.dilim().last().unwrap().gecen_ns;
        t.ekle_dilim(&[Ornek { gecen_ns: son + 2_000_000_000, kare_ms: 2000.0 }]);
        assert!((t.anlik_fps().unwrap() - 0.5).abs() < 0.01);
    }

    #[test]
    fn yonerge_surume_ve_sisteme_gore_releases_gosterir() {
        for m in [metin(Dil::Tr), metin(Dil::En)] {
            for mh in [MangoHud::Yok, MangoHud::CanliYok(Surum(0, 6, 5))] {
                let eski = mangohud_metni(mh, Some(Surum(0, 7, 2)), m);
                assert!(eski.contains("0.7.2") && eski.contains(RELEASES) && !eski.contains('{'), "{eski}");
                let yeni = mangohud_metni(mh, None, m);
                assert!(!yeni.contains("0.7.2") && yeni.contains(RELEASES) && !yeni.contains('{'), "{yeni}");
            }
            assert!(!mangohud_metni(MangoHud::Uygun(Surum(0, 7, 2)), None, m).contains(RELEASES));
        }
    }

    #[test]
    fn demo_sorun_isinma_eslikli_rapor_uretir() {
        let mut normal = DemoOyunUretici::yeni(false);
        let o = normal.adim_uret();
        assert_eq!(o.durum, IzleyiciDurumu::Yaziliyor);
        assert!(normal.hazir_rapor().is_some());

        let sorun = DemoOyunUretici::yeni(true);
        let r = sorun.hazir_rapor().unwrap();
        assert!(r
            .rapor
            .takilmalar
            .iter()
            .any(|t| matches!(t.neden, Neden::CpuSicak | Neden::GpuSicak)));
    }
}
