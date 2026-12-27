use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Olcum {
    /// Unix zamanı, milisaniye.
    pub zaman_ms: u64,
    pub cpu: Cpu,
    pub bellek: Bellek,
    pub diskler: Vec<Disk>,
    /// Önce harici, sonra paylaşımlı kartlar; aynı türde PCI adresi sırasında. Kart yoksa boş.
    pub gpular: Vec<Gpu>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cpu {
    pub model: String,
    pub kullanim_yuzde: f32,
    pub sicaklik_c: Option<f32>,
    /// Şimdilik hep boş: sayaç yalnız root'a açık.
    pub guc_w: Option<f32>,
    pub yuk_ortalamasi: [f32; 3],
    pub acik_kalma_sn: u64,
    /// Her mantıksal işlemci (iş parçacığı) için bir kayıt.
    pub cekirdekler: Vec<Cekirdek>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cekirdek {
    pub no: u32,
    /// Bağlı olduğu fiziksel çekirdek; iki iş parçacığı aynı değeri paylaşabilir.
    pub fiziksel_no: Option<u32>,
    pub kullanim_yuzde: f32,
    pub frekans_mhz: Option<u32>,
    pub sicaklik_c: Option<f32>,
}

/// Bütün boyutlar bayt.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bellek {
    pub toplam: u64,
    /// toplam - kullanilabilir
    pub kullanilan: u64,
    pub kullanilabilir: u64,
    pub onbellek: u64,
    pub takas_toplam: u64,
    pub takas_kullanilan: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Disk {
    /// Aygıt adı, ör. `nvme0n1`.
    pub ad: String,
    pub model: String,
    pub boyut: u64,
    pub okuma_bayt_sn: u64,
    pub yazma_bayt_sn: u64,
    pub mesgul_yuzde: f32,
    pub sicaklik_c: Option<f32>,
    pub bolumler: Vec<Bolum>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bolum {
    pub baglama_noktasi: String,
    pub dosya_sistemi: String,
    pub toplam: u64,
    pub kullanilan: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gpu {
    pub ad: String,
    pub mimari: Option<String>,
    pub surucu: Option<String>,
    pub kullanim_yuzde: Option<u32>,
    pub bellek_denetleyici_yuzde: Option<u32>,
    pub kodlayici_yuzde: Option<u32>,
    pub cozucu_yuzde: Option<u32>,
    pub vram_toplam: Option<u64>,
    pub vram_kullanilan: Option<u64>,
    pub sicaklik_c: Option<u32>,
    /// Sürücünün hızı düşürmeye başladığı sıcaklık.
    pub yavaslama_sicakligi_c: Option<u32>,
    pub guc_w: Option<f32>,
    pub guc_siniri_w: Option<f32>,
    pub fan_yuzde: Option<u32>,
    pub cekirdek_mhz: Option<u32>,
    pub cekirdek_en_cok_mhz: Option<u32>,
    pub bellek_mhz: Option<u32>,
    pub bellek_en_cok_mhz: Option<u32>,
    /// 0 en yüksek performans (P0).
    pub performans_durumu: Option<u32>,
    pub pcie_nesil: Option<u32>,
    pub pcie_hat: Option<u32>,
    pub pcie_gonderim_bayt_sn: Option<u64>,
    pub pcie_alim_bayt_sn: Option<u64>,
    /// Hızın düşürülme nedenleri, okunur metin; boşsa kısıtlama yok.
    pub kisitlama_nedenleri: Vec<String>,
    pub islemler: Vec<GpuIslem>,
}

/// Komut satırı bilerek yok: içinde parola bulunabilir.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GpuIslem {
    pub pid: u32,
    pub ad: String,
    pub vram: Option<u64>,
}

/// Sistemi zorlayan etkenler: ısı kısması, bekleme baskısı, takas trafiği, GPU sınırları.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Zorlanma {
    /// Önceki ölçümden beri en çok kısılan işlemcinin kısıldığı süre. AMD'de ve sanal makinede yoktur.
    pub cpu_isi_kisma_ms: Option<u64>,
    /// Süreyi vermeyen eski çekirdekte (5.5 öncesi) kısma olayı sayısı.
    pub cpu_isi_kisma_sayisi: Option<u64>,
    pub cpu_baski: Option<Baski>,
    pub bellek_baski: Option<Baski>,
    pub disk_baski: Option<Baski>,
    pub takas_giris_bayt_sn: Option<u64>,
    pub takas_cikis_bayt_sn: Option<u64>,
    /// `Olcum::gpular` ile aynı sırada; sürücü bildirmiyorsa `None`.
    pub gpu_kisitlama: Vec<Option<GpuKisitlama>>,
}

/// `/proc/pressure`: son 10 saniyenin yüzde kaçı bu kaynağı bekleyerek geçti.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Baski {
    /// En az bir işlem bekledi.
    pub bir_kismi: f32,
    /// Çalışmaya hazır bütün işlemler aynı anda bekledi.
    pub tamami: Option<f32>,
}

/// GPU hızını o anda düşüren nedenler.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GpuKisitlama {
    pub sicaklik: bool,
    pub guc: bool,
}

/// Soketten akan satır: `Olcum` alanları ve yanında `zorlanma`. Yalnız `Olcum` okuyan pencere de çalışır.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AjanOlcumu {
    #[serde(flatten)]
    pub olcum: Olcum,
    pub zorlanma: Zorlanma,
}

/// Arayüzün türü. Toplam hıza yalnız `Kablolu` ve `Kablosuz` girer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgTuru {
    Kablolu,
    Kablosuz,
    /// Konteyner, köprü, VPN gibi. Trafiği çoğunlukla fiziksel arayüzden de geçer.
    /// Tanınmayan (daha yeni ajandan gelen) tür de buraya düşer.
    #[default]
    #[serde(other)]
    Sanal,
}

/// IP, MAC ve Wi-Fi adı bilerek yok.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgArayuzu {
    /// Çekirdeğin verdiği ad, ör. `enp7s0`. İçinde MAC geçen adların yalnız ön eki kalır (`enx`).
    pub ad: String,
    pub tur: AgTuru,
    /// Hızlar iki okuma ister: arayüz yeni geldiyse ya da sayacı sıfırlandıysa `None`.
    pub indirme_bayt_sn: Option<u64>,
    pub yukleme_bayt_sn: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fan {
    /// Algılayıcı yongası, ör. `thinkpad`.
    pub aygit: String,
    /// Yongadaki sırası, 1'den başlar.
    pub no: u32,
    pub etiket: Option<String>,
    /// Dakikadaki devir; 0 duran fandır.
    pub devir: u32,
}

/// `AjanOlcumu` alanları, ağ ve fan. Yalnız `AjanOlcumu` okuyan pencere de çalışır.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AjanSatiri {
    #[serde(flatten)]
    pub ajan: AjanOlcumu,
    /// Önce fiziksel arayüzler. `lo` yoktur: trafiği bilgisayardan çıkmaz.
    pub ag: Vec<AgArayuzu>,
    /// Sistem fan algılayıcısı vermiyorsa boş.
    pub fanlar: Vec<Fan>,
}

/// Ajanın yolladığı satırın tamamı: `AjanSatiri` alanları ve kart ekleri. Yalnız `AjanSatiri` okuyan
/// pencere de çalışır.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TamSatir {
    #[serde(flatten)]
    pub satir: AjanSatiri,
    /// `Olcum::gpular` ile aynı sırada ve boyda; eski ajanda boştur.
    pub gpu_ekleri: Vec<GpuEki>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuSatici {
    Nvidia,
    Amd,
    Intel,
    #[default]
    #[serde(other)]
    Bilinmiyor,
}

/// `Gpu::kullanim_yuzde` neyi sayar?
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KullanimKapsami {
    /// Kartın bütün işi.
    #[default]
    Tam,
    /// Yalnız bu kullanıcının süreçleri; gerçek kullanım daha yüksek olabilir.
    /// Tanınmayan (daha yeni ajandan gelen) kapsam da buraya düşer.
    #[serde(other)]
    KendiSurecleri,
}

/// `Gpu`da olmayan alanlar. Okunamayan değer `None`dır.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GpuEki {
    pub satici: GpuSatici,
    /// Kart işlemcinin içinde, kendi belleği yok, RAM kullanır. AMD'de `Gpu::vram_*` o zaman
    /// RAM'in BIOS'ta karta ayrılmış bölümüdür.
    pub paylasimli: bool,
    /// Kart güç tasarrufunda uyuyor. Uyandırmamak için okunmaz; ölçüm alanları boştur.
    pub uykuda: bool,
    /// Kartın değişmeyen kimliği, ör. `0000:01:00.0`.
    pub pci: String,
    /// Çekirdek sürücüsünün adı, ör. `i915`. NVIDIA'nın sürüm numarası `Gpu::surucu` içindedir.
    pub cekirdek_surucusu: Option<String>,
    pub kullanim_kapsami: KullanimKapsami,
    /// Kartın kullandığı RAM, bayt. AMD'de bütün sistemin GTT kullanımı. Intel'de bu kullanıcının
    /// süreçlerinin toplamı: süreçlerin paylaştığı tampon birden çok sayılabilir.
    pub paylasimli_kullanilan: Option<u64>,
    /// Kartın kullanabileceği en çok RAM (AMD: GTT sınırı).
    pub paylasimli_toplam: Option<u64>,
    /// Yonganın en sıcak noktası (AMD junction). `Gpu::sicaklik_c` kenar sıcaklığıdır.
    pub sicaklik_nokta_c: Option<u32>,
    pub sicaklik_bellek_c: Option<u32>,
    pub fan_devir: Option<u32>,
    /// Kodlama ve çözmeyi aynı birim yapan kartlarda (Intel) o birimin kullanımı.
    pub video_yuzde: Option<u32>,
    /// `Gpu::guc_w` işlemciyi de içerir (AMD APU).
    pub guc_cpu_dahil: bool,
    /// `Gpu::islemler` ile aynı sırada; NVIDIA'da boştur.
    pub islemler: Vec<GpuIslemEki>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GpuIslemEki {
    pub pid: u32,
    pub kullanim_yuzde: Option<u32>,
    /// Sürecin kart için kullandığı RAM, bayt; VRAM değildir.
    pub paylasimli_bellek: Option<u64>,
}

impl AjanSatiri {
    /// Fiziksel arayüzlerin toplam indirme ve yükleme hızı, bayt/sn. Hızı bilinen arayüz yoksa `None`.
    pub fn ag_toplami(&self) -> Option<(u64, u64)> {
        self.ag
            .iter()
            .filter(|a| a.tur != AgTuru::Sanal)
            .filter_map(|a| Some((a.indirme_bayt_sn?, a.yukleme_bayt_sn?)))
            .reduce(|a, b| (a.0.saturating_add(b.0), a.1.saturating_add(b.1)))
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn ajan_satiri_iki_yonlu_uyumlu() {
        let zorlanma = Zorlanma { cpu_isi_kisma_ms: Some(120), ..Default::default() };
        let yeni = AjanOlcumu { olcum: Olcum { zaman_ms: 7, ..Default::default() }, zorlanma };
        let satir = serde_json::to_string(&yeni).unwrap();
        assert_eq!(serde_json::from_str::<AjanOlcumu>(&satir).unwrap(), yeni);
        // Eski pencere yeni alanı atlar, yeni pencere eski ajanın satırını okur.
        assert_eq!(serde_json::from_str::<Olcum>(&satir).unwrap(), yeni.olcum);
        let eski: AjanOlcumu = serde_json::from_str(r#"{"zaman_ms": 7}"#).unwrap();
        assert_eq!((eski.olcum.zaman_ms, eski.zorlanma), (7, Zorlanma::default()));
    }

    fn arayuz(tur: AgTuru, hiz: Option<(u64, u64)>) -> AgArayuzu {
        let (indirme_bayt_sn, yukleme_bayt_sn) = hiz.unzip();
        AgArayuzu { ad: "a".into(), tur, indirme_bayt_sn, yukleme_bayt_sn }
    }

    #[test]
    fn ag_ve_fan_satira_uyumlu_eklenir() {
        let ajan = AjanOlcumu {
            olcum: Olcum { zaman_ms: u64::MAX, ..Default::default() },
            zorlanma: Zorlanma { cpu_isi_kisma_ms: Some(1), ..Default::default() },
        };
        let yeni = AjanSatiri {
            ajan,
            ag: vec![arayuz(AgTuru::Kablosuz, Some((5, 6)))],
            fanlar: vec![Fan { aygit: "y".into(), no: 1, etiket: None, devir: 2400 }],
        };
        let satir = serde_json::to_string(&yeni).unwrap();
        assert!(satir.contains(r#""tur":"kablosuz""#), "{satir}");
        assert_eq!(serde_json::from_str::<AjanSatiri>(&satir).unwrap(), yeni);
        assert_eq!(serde_json::from_str::<AjanOlcumu>(&satir).unwrap(), yeni.ajan);
        let eski: AjanSatiri = serde_json::from_str(r#"{"zaman_ms": 7}"#).unwrap();
        assert_eq!((eski.ajan.olcum.zaman_ms, eski.ag.len(), eski.fanlar.len()), (7, 0, 0));
        let bilinmeyen: AgArayuzu = serde_json::from_str(r#"{"tur": "uydu"}"#).unwrap();
        assert_eq!(bilinmeyen.tur, AgTuru::Sanal);
    }

    #[test]
    fn gpu_ekleri_satira_uyumlu_eklenir() {
        let ek = GpuEki {
            satici: GpuSatici::Intel,
            paylasimli: true,
            kullanim_kapsami: KullanimKapsami::KendiSurecleri,
            ..Default::default()
        };
        let olcum = Olcum { zaman_ms: 7, gpular: vec![Gpu::default()], ..Default::default() };
        let satir = AjanSatiri { ajan: AjanOlcumu { olcum, ..Default::default() }, ..Default::default() };
        let yeni = TamSatir { satir, gpu_ekleri: vec![ek] };
        let metin = serde_json::to_string(&yeni).unwrap();
        assert!(metin.contains(r#""kullanim_kapsami":"kendi_surecleri""#), "{metin}");
        assert_eq!(serde_json::from_str::<TamSatir>(&metin).unwrap(), yeni);
        assert_eq!(serde_json::from_str::<AjanSatiri>(&metin).unwrap(), yeni.satir);
        assert_eq!(serde_json::from_str::<Olcum>(&metin).unwrap(), yeni.satir.ajan.olcum);
        let eski: TamSatir = serde_json::from_str(r#"{"zaman_ms": 7, "gpular": [{}]}"#).unwrap();
        assert_eq!((eski.satir.ajan.olcum.gpular.len(), eski.gpu_ekleri.len()), (1, 0));
        let bilinmeyen: GpuEki = serde_json::from_str(r#"{"satici": "yeni", "kullanim_kapsami": "x"}"#).unwrap();
        assert_eq!((bilinmeyen.satici, bilinmeyen.kullanim_kapsami), (GpuSatici::Bilinmiyor, KullanimKapsami::KendiSurecleri));
    }

    #[test]
    fn ag_toplaminda_sanal_ve_bilinmeyen_yok() {
        let toplam = |ag: Vec<AgArayuzu>| AjanSatiri { ag, ..Default::default() }.ag_toplami();
        let (kablolu, kablosuz) = (arayuz(AgTuru::Kablolu, Some((10, 1))), arayuz(AgTuru::Kablosuz, Some((5, 2))));
        let sanal = arayuz(AgTuru::Sanal, Some((10, 1)));
        assert_eq!(toplam(vec![kablolu, kablosuz.clone(), sanal.clone()]), Some((15, 3)));
        assert_eq!(toplam(vec![arayuz(AgTuru::Kablolu, None), kablosuz]), Some((5, 2)));
        assert_eq!(toplam(vec![arayuz(AgTuru::Kablolu, None), sanal]), None);
    }
}
