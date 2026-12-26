use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Olcum {
    /// Unix zamanı, milisaniye.
    pub zaman_ms: u64,
    pub cpu: Cpu,
    pub bellek: Bellek,
    pub diskler: Vec<Disk>,
    /// NVIDIA sürücüsü yoksa boş.
    pub gpular: Vec<Gpu>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cpu {
    pub model: String,
    pub kullanim_yuzde: f32,
    pub sicaklik_c: Option<f32>,
    /// Yalnız watt servisi kuruluysa dolu.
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

/// Ajanın yolladığı satırın tamamı: `AjanOlcumu` alanları, ağ ve fan. Yalnız `AjanOlcumu` okuyan pencere de çalışır.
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
    fn ag_toplaminda_sanal_ve_bilinmeyen_yok() {
        let toplam = |ag: Vec<AgArayuzu>| AjanSatiri { ag, ..Default::default() }.ag_toplami();
        let (kablolu, kablosuz) = (arayuz(AgTuru::Kablolu, Some((10, 1))), arayuz(AgTuru::Kablosuz, Some((5, 2))));
        let sanal = arayuz(AgTuru::Sanal, Some((10, 1)));
        assert_eq!(toplam(vec![kablolu, kablosuz.clone(), sanal.clone()]), Some((15, 3)));
        assert_eq!(toplam(vec![arayuz(AgTuru::Kablolu, None), kablosuz]), Some((5, 2)));
        assert_eq!(toplam(vec![arayuz(AgTuru::Kablolu, None), sanal]), None);
    }
}
