//! Ayarlar penceresinin arayüzsüz iş mantığı, doğrulama ve hata metni eşlemesi.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use ortak::ayar::{ros_topic_gecerli, Ayar, BildirimAyari, GpuSecimi, EN_COK_ROS_TOPIC};
use ortak::metin::{doldur, Dil, Metin};
use ortak::olcum::GpuSatici;
use rustix::fs::{self as rfs, FileType, Mode, OFlags};
use rustix::io::Errno;

use crate::ayar_yaz::{metni_duzenle, sinirlar, Deger, Hata};
use crate::bicim::ondalik;

const EN_BUYUK_AYAR_DOSYASI: usize = 64 * 1024;

/// `ayar_yaz::Hata` türünü kullanıcıya gösterilecek yerelleştirilmiş metne çevirir.
pub fn ayar_hata_metni(
    hata: &Hata,
    bolum: &str,
    anahtar: &str,
    yol: &Path,
    m: &'static Metin,
) -> String {
    let yol_metin = yol.display().to_string();
    match hata {
        Hata::BozukYaml { satir: Some(s) } => {
            doldur(m.ayar_yaz_hata_yaml_satir, &[("satir", &s.to_string())])
        }
        Hata::BozukYaml { satir: None } => m.ayar_yaz_hata_yaml.to_owned(),
        Hata::KokEslemeDegil => m.ayar_yaz_hata_kok.to_owned(),
        Hata::BolumEslemeDegil => doldur(m.ayar_yaz_hata_bolum, &[("bolum", bolum)]),
        Hata::BilinmeyenAyar => doldur(
            m.ayar_yaz_hata_bilinmeyen,
            &[("bolum", bolum), ("anahtar", anahtar)],
        ),
        Hata::DegerTuru => doldur(
            m.ayar_yaz_hata_deger_tur,
            &[("bolum", bolum), ("anahtar", anahtar)],
        ),
        Hata::SayiAralikDisi {
            deger,
            en_az,
            en_cok,
        } => doldur(
            m.ayar_yaz_hata_aralik,
            &[
                ("bolum", bolum),
                ("anahtar", anahtar),
                ("deger", &deger.to_string()),
                ("en_az", &en_az.to_string()),
                ("en_cok", &en_cok.to_string()),
            ],
        ),
        Hata::MetinGecersiz => doldur(
            m.ayar_yaz_hata_metin_gecersiz,
            &[("bolum", bolum), ("anahtar", anahtar)],
        ),
        Hata::TopicGecersiz(topic) => doldur(m.ayar_yaz_hata_ros_topic, &[("topic", topic)]),
        Hata::TopicYinelendi(topic) => {
            doldur(m.ayar_yaz_hata_ros_topic_yinelendi, &[("topic", topic)])
        }
        Hata::CokTopic { sinir } => doldur(
            m.ayar_yaz_hata_ros_topic_sinir,
            &[("sinir", &sinir.to_string())],
        ),
        Hata::GuvenliDuzenlenemedi => m.ayar_yaz_hata_guvenli_duzenlenemedi.to_owned(),
        Hata::SembolikBag => doldur(m.ayar_yaz_hata_sembolik, &[("yol", &yol_metin)]),
        Hata::NormalDosyaDegil => doldur(m.ayar_yaz_hata_normal_degil, &[("yol", &yol_metin)]),
        Hata::SahipBaskasi => doldur(m.ayar_yaz_hata_sahip, &[("yol", &yol_metin)]),
        Hata::CokBuyuk => m.ayar_yaz_hata_cok_buyuk.to_owned(),
        Hata::Utf8Degil => m.ayar_yaz_hata_utf8.to_owned(),
        Hata::DosyaDegisti => m.ayar_yaz_hata_dosya_degisti.to_owned(),
        Hata::Klasor(tur) => doldur(m.ayar_yaz_hata_klasor, &[("hata", &tur.to_string())]),
        Hata::Oku(tur) => doldur(m.ayar_yaz_hata_oku, &[("hata", &tur.to_string())]),
        Hata::Yaz(tur) => doldur(m.ayar_yaz_hata_yaz, &[("hata", &tur.to_string())]),
    }
}

/// Ayarlar penceresindeki tüm sayısal alanların `ayar_yaz::sinirlar` üzerinden
/// tek seferde hesaplanıp saklanan alt/üst sınırları.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SayiSinirlari {
    pub cpu_uyari: (u64, u64),
    pub cpu_kritik: (u64, u64),
    pub gpu_uyari: (u64, u64),
    pub gpu_kritik: (u64, u64),
    pub ayrinti_saat: (u64, u64),
    pub ozet_gun: (u64, u64),
    pub en_cok_mb: (u64, u64),
    pub ros_domain_id: (u64, u64),
    pub grafik_sn: (u64, u64),
    pub yoklama_ms: (u64, u64),
    pub fps_yenileme_ms: (u64, u64),
}

impl SayiSinirlari {
    /// Tüm sayısal sınırları `ayar_yaz::sinirlar` ile hesaplar.
    /// Birkaç on milisaniye sürebileceği için arka plan iş parçacığında çağrılıp saklanmalıdır.
    pub fn hesapla() -> Self {
        let al = |bolum: &str, anahtar: &str| {
            sinirlar(bolum, anahtar)
                .expect("Ayarlar penceresindeki sayısal anahtarın sınırı bulunmalı")
        };
        Self {
            cpu_uyari: al("esikler", "cpu_sicaklik_uyari_c"),
            cpu_kritik: al("esikler", "cpu_sicaklik_kritik_c"),
            gpu_uyari: al("esikler", "gpu_sicaklik_uyari_c"),
            gpu_kritik: al("esikler", "gpu_sicaklik_kritik_c"),
            ayrinti_saat: al("kara_kutu", "ayrinti_saat"),
            ozet_gun: al("kara_kutu", "ozet_gun"),
            en_cok_mb: al("kara_kutu", "en_cok_mb"),
            ros_domain_id: al("kara_kutu", "ros_domain_id"),
            grafik_sn: al("yuzen_gosterge", "grafik_sn"),
            yoklama_ms: al("yuzen_gosterge", "yoklama_ms"),
            fps_yenileme_ms: al("yuzen_gosterge", "fps_yenileme_ms"),
        }
    }
}

/// Uyarı sıcaklığı değiştiğinde kritik sıcaklığı geride bırakmamak için iter.
pub fn esik_it_uyari(uyari: u64, kritik: u64) -> (u64, u64) {
    if uyari > kritik {
        (uyari, uyari)
    } else {
        (uyari, kritik)
    }
}

/// Kritik sıcaklık değiştiğinde uyarı sıcaklığını üstünde bırakmamak için iter.
pub fn esik_it_kritik(uyari: u64, kritik: u64) -> (u64, u64) {
    if kritik < uyari {
        (kritik, kritik)
    } else {
        (uyari, kritik)
    }
}

fn saniyeyi_dakikaya(sn: u64, dil: Dil) -> String {
    if sn.is_multiple_of(60) {
        (sn / 60).to_string()
    } else {
        let dk = sn as f64 / 60.0;
        let metin = ondalik(dk, 1, dil);
        let ayrac = match dil {
            Dil::Tr => ',',
            Dil::En => '.',
        };
        metin
            .trim_end_matches('0')
            .trim_end_matches(ayrac)
            .to_owned()
    }
}

/// Bildirimlerin ne zaman gönderileceğini ayardaki sürelere göre tek cümlede özetler.
pub fn bildirim_ozet_cumlesi(ayar: &BildirimAyari, dil: Dil, m: &'static Metin) -> String {
    let pencere = saniyeyi_dakikaya(ayar.pencere_sn, dil);
    let en_az = saniyeyi_dakikaya(ayar.en_az_sn, dil);
    let sessizlik = ayar.sessizlik_dk.to_string();
    doldur(
        m.ayarlar_bildirim_ozet,
        &[
            ("pencere", &pencere),
            ("en_az", &en_az),
            ("sessizlik", &sessizlik),
        ],
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopicEkleHatasi {
    SinirDolu(usize),
    Gecersiz(String),
    Yinelendi(String),
}

impl TopicEkleHatasi {
    pub fn mesaj(&self, m: &'static Metin) -> String {
        match self {
            Self::SinirDolu(sinir) => doldur(
                m.ayar_yaz_hata_ros_topic_sinir,
                &[("sinir", &sinir.to_string())],
            ),
            Self::Gecersiz(topic) => doldur(m.ayar_yaz_hata_ros_topic, &[("topic", topic)]),
            Self::Yinelendi(topic) => {
                doldur(m.ayar_yaz_hata_ros_topic_yinelendi, &[("topic", topic)])
            }
        }
    }
}

/// Yeni ROS topic girişini mevcut listeye karşı doğrular.
pub fn topic_ekle_denetle(mevcut: &[String], ham: &str) -> Result<String, TopicEkleHatasi> {
    let temiz = ham.trim();
    if mevcut.len() >= EN_COK_ROS_TOPIC {
        return Err(TopicEkleHatasi::SinirDolu(EN_COK_ROS_TOPIC));
    }
    if !ros_topic_gecerli(temiz) {
        return Err(TopicEkleHatasi::Gecersiz(temiz.to_owned()));
    }
    if mevcut.iter().any(|t| t == temiz) {
        return Err(TopicEkleHatasi::Yinelendi(temiz.to_owned()));
    }
    Ok(temiz.to_owned())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RosDomainHatasi {
    Gecersiz { en_az: u64, en_cok: u64 },
}

impl RosDomainHatasi {
    pub fn mesaj(&self, m: &'static Metin) -> String {
        let Self::Gecersiz { en_az, en_cok } = self;
        doldur(
            m.ayarlar_ros_domain_hata,
            &[("en_az", &en_az.to_string()), ("en_cok", &en_cok.to_string())],
        )
    }
}

/// ROS ağ numarası metnini çözer: boş -> `Ok(None)` (`VarsayilanaDon`), geçerli sayı -> `Ok(Some(n))`.
pub fn ros_domain_coz(ham: &str, en_az: u64, en_cok: u64) -> Result<Option<u64>, RosDomainHatasi> {
    let temiz = ham.trim();
    if temiz.is_empty() {
        return Ok(None);
    }
    if !temiz.bytes().all(|b| b.is_ascii_digit()) {
        return Err(RosDomainHatasi::Gecersiz { en_az, en_cok });
    }
    let Ok(sayi) = temiz.parse::<u64>() else {
        return Err(RosDomainHatasi::Gecersiz { en_az, en_cok });
    };
    if (en_az..=en_cok).contains(&sayi) {
        Ok(Some(sayi))
    } else {
        Err(RosDomainHatasi::Gecersiz { en_az, en_cok })
    }
}

/// Üst bar kart seçimi ComboRow sırası (`otomatik`, `nvidia`, `intel`, `amd`).
pub fn gpu_secimi_indeksi(secim: GpuSecimi) -> u32 {
    match secim {
        GpuSecimi::Otomatik => 0,
        GpuSecimi::Satici(GpuSatici::Nvidia) => 1,
        GpuSecimi::Satici(GpuSatici::Intel) => 2,
        GpuSecimi::Satici(GpuSatici::Amd) => 3,
        GpuSecimi::Satici(GpuSatici::Bilinmiyor) => 0,
    }
}

/// ComboRow sırasından `ayar.yaml` anahtar metnine çevirir.
pub fn gpu_secimi_anahtari(indeks: u32) -> Option<&'static str> {
    match indeks {
        0 => Some("otomatik"),
        1 => Some("nvidia"),
        2 => Some("intel"),
        3 => Some("amd"),
        _ => None,
    }
}

/// `ayar.yaml` anahtar metninden `GpuSecimi` değerine çevirir.
pub fn gpu_secimi_anahtardan(metin: &str) -> Option<GpuSecimi> {
    match metin {
        "otomatik" => Some(GpuSecimi::Otomatik),
        "nvidia" => Some(GpuSecimi::Satici(GpuSatici::Nvidia)),
        "intel" => Some(GpuSecimi::Satici(GpuSatici::Intel)),
        "amd" => Some(GpuSecimi::Satici(GpuSatici::Amd)),
        _ => None,
    }
}

/// "Üst barda görünecek kart" seçimi iki karttan az varsa gizlenir (demoda görünür).
pub fn gpu_secimi_gorunur_mu(gpu_sayisi: usize, demo: bool) -> bool {
    demo || gpu_sayisi >= 2
}

/// Yalnız arka plan ajanını ilgilendiren ayar bölümleri yeniden başlatma gerektirir.
pub fn ajan_yeniden_baslatma_gerekli_mi(bolum: &str, _anahtar: &str) -> bool {
    matches!(bolum, "ust_bar" | "esikler" | "kara_kutu" | "bildirim")
}

/// Ajan yeniden başlatma gereksinimini artan değişiklik sayacıyla izler.
///
/// Yeniden başlatma sürerken yeni bir ajan ayarı yazılırsa sayaç ilerler;
/// önceki başlatma başarıyla bitse bile yeni değişiklik için şerit açık kalır.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct YenidenBaslatTakibi {
    yazilan_en_son: u64,
    son_uygulanan: u64,
    suruyor_kapsam: Option<u64>,
}

impl YenidenBaslatTakibi {
    pub fn yeni() -> Self {
        Self::default()
    }

    /// Ajanı ilgilendiren bir ayar başarıyla yazıldığında çağrılır (`yazma_no`: artan istek no).
    pub fn ajan_ayari_yazildi(&mut self, yazma_no: u64) {
        self.yazilan_en_son = self.yazilan_en_son.max(yazma_no);
    }

    /// Yeniden başlatma zaten sürmüyorsa başlatır ve bu başlatmanın kapsadığı en son istek
    /// numarasını döndürür.
    pub fn baslat(&mut self, kapsanan_no: u64) -> Option<u64> {
        if self.suruyor_kapsam.is_some() {
            return None;
        }
        self.suruyor_kapsam = Some(kapsanan_no);
        Some(kapsanan_no)
    }

    /// Yeniden başlatma tamamlandığında çağrılır.
    pub fn tamamlandi(&mut self, kapsanan_no: u64, basarili: bool) {
        self.suruyor_kapsam = None;
        if basarili {
            self.son_uygulanan = self.son_uygulanan.max(kapsanan_no);
        }
    }

    pub fn suruyor_mu(&self) -> bool {
        self.suruyor_kapsam.is_some()
    }

    /// Yeniden başlat şeridi görünmeli mi?
    pub fn serit_gosterilmeli_mi(&self) -> bool {
        self.suruyor_mu() || self.yazilan_en_son > self.son_uygulanan
    }
}

/// `ayar.yaml` dosyasını güvenli biçimde okuyup yükler ve dosya-geneli bozukluk varsa bildirir.
pub fn dosya_durumunu_denetle(yol: &Path) -> (Ayar, Option<Hata>) {
    let bayrak = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let fd = match rfs::open(yol, bayrak, Mode::empty()) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return (Ayar::metinden(""), None),
        Err(Errno::LOOP) => return (Ayar::metinden(""), Some(Hata::SembolikBag)),
        Err(Errno::NXIO) => return (Ayar::metinden(""), Some(Hata::NormalDosyaDegil)),
        Err(h) => return (Ayar::metinden(""), Some(Hata::Oku(h.kind()))),
    };
    let bilgi = match rfs::fstat(&fd) {
        Ok(b) => b,
        Err(h) => return (Ayar::metinden(""), Some(Hata::Oku(h.kind()))),
    };
    if FileType::from_raw_mode(bilgi.st_mode) != FileType::RegularFile {
        return (Ayar::metinden(""), Some(Hata::NormalDosyaDegil));
    }
    if bilgi.st_uid != rustix::process::geteuid().as_raw() {
        return (Ayar::metinden(""), Some(Hata::SahipBaskasi));
    }
    let mut ham = Vec::new();
    if let Err(h) = File::from(fd)
        .take(EN_BUYUK_AYAR_DOSYASI as u64 + 1)
        .read_to_end(&mut ham)
    {
        return (Ayar::metinden(""), Some(Hata::Oku(h.kind())));
    }
    if ham.len() > EN_BUYUK_AYAR_DOSYASI {
        return (Ayar::metinden(""), Some(Hata::CokBuyuk));
    }
    let Ok(metin) = String::from_utf8(ham) else {
        return (Ayar::metinden(""), Some(Hata::Utf8Degil));
    };

    // Dosya genelinde geçerli YAML ve eşleme kökü denetimi `ayar_yaz::metni_duzenle` ile yapılır.
    if let Err(hata @ (Hata::BozukYaml { .. } | Hata::KokEslemeDegil | Hata::CokBuyuk)) =
        metni_duzenle(&metin, "ust_bar", "gpu_goster", &Deger::Mantik(true))
    {
        return (Ayar::metinden(""), Some(hata));
    }
    (Ayar::metinden(&metin), None)
}

#[cfg(test)]
mod testler {
    use super::*;
    use ortak::metin::{metin, Dil};
    use std::io::ErrorKind;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn tum_ayar_hata_metinleri_iki_dilde_dolu_ve_yer_tutucusuz() {
        let yol = Path::new("/tmp/ornek/ayar.yaml");
        let hatalar = [
            Hata::BozukYaml { satir: Some(7) },
            Hata::BozukYaml { satir: None },
            Hata::KokEslemeDegil,
            Hata::BolumEslemeDegil,
            Hata::BilinmeyenAyar,
            Hata::DegerTuru,
            Hata::SayiAralikDisi {
                deger: 200,
                en_az: 30,
                en_cok: 110,
            },
            Hata::MetinGecersiz,
            Hata::TopicGecersiz("bad".into()),
            Hata::TopicYinelendi("/scan".into()),
            Hata::CokTopic { sinir: 8 },
            Hata::GuvenliDuzenlenemedi,
            Hata::SembolikBag,
            Hata::NormalDosyaDegil,
            Hata::SahipBaskasi,
            Hata::CokBuyuk,
            Hata::Utf8Degil,
            Hata::DosyaDegisti,
            Hata::Klasor(ErrorKind::PermissionDenied),
            Hata::Oku(ErrorKind::NotFound),
            Hata::Yaz(ErrorKind::ReadOnlyFilesystem),
        ];

        for dil in [Dil::Tr, Dil::En] {
            let m = metin(dil);
            for h in &hatalar {
                let s = ayar_hata_metni(h, "esikler", "cpu_sicaklik_uyari_c", yol, m);
                assert!(!s.trim().is_empty(), "{dil:?} {h:?} boş");
                assert!(
                    !s.contains('{') && !s.contains('}'),
                    "{dil:?} {h:?} doldurulmamış yer tutucu içeriyor: {s}"
                );
            }
            // ErrorKind Rust varyant adıyla değil okunaklı Display biçimiyle yazılmalı.
            let izin = ayar_hata_metni(
                &Hata::Klasor(ErrorKind::PermissionDenied),
                "ust_bar",
                "gpu_goster",
                yol,
                m,
            );
            assert!(!izin.contains("PermissionDenied"), "{izin}");
            assert!(izin.contains("permission denied"), "{izin}");
        }
    }

    #[test]
    fn esik_itme_uyari_ve_kritik_tutarliligi() {
        assert_eq!(esik_it_uyari(80, 95), (80, 95));
        assert_eq!(esik_it_uyari(95, 95), (95, 95));
        assert_eq!(esik_it_uyari(98, 95), (98, 98));

        assert_eq!(esik_it_kritik(80, 95), (80, 95));
        assert_eq!(esik_it_kritik(80, 80), (80, 80));
        assert_eq!(esik_it_kritik(80, 72), (72, 72));
    }

    #[test]
    fn bildirim_ozet_cumlesi_iki_dilde_sureleri_icerir() {
        let ayar = BildirimAyari {
            acik: true,
            pencere_sn: 180,
            en_az_sn: 120,
            sessizlik_dk: 60,
        };
        for dil in [Dil::Tr, Dil::En] {
            let cumle = bildirim_ozet_cumlesi(&ayar, dil, metin(dil));
            assert!(cumle.contains('3'), "{dil:?}: {cumle}");
            assert!(cumle.contains('2'), "{dil:?}: {cumle}");
            assert!(cumle.contains("60"), "{dil:?}: {cumle}");
            assert!(!cumle.contains('{'), "{dil:?}: {cumle}");
        }

        let kusurlu = BildirimAyari {
            acik: true,
            pencere_sn: 90,
            en_az_sn: 30,
            sessizlik_dk: 15,
        };
        let tr = bildirim_ozet_cumlesi(&kusurlu, Dil::Tr, metin(Dil::Tr));
        assert!(
            tr.contains("1,5") && tr.contains("0,5") && tr.contains("15") && !tr.contains("1.5"),
            "{tr}"
        );
        let en = bildirim_ozet_cumlesi(&kusurlu, Dil::En, metin(Dil::En));
        assert!(
            en.contains("1.5") && en.contains("0.5") && en.contains("15") && !en.contains("1,5"),
            "{en}"
        );
    }

    #[test]
    fn yeniden_baslat_surarken_yeni_ayar_gelirse_serit_kalir() {
        let mut t = YenidenBaslatTakibi::yeni();
        assert!(!t.serit_gosterilmeli_mi());
        assert!(!t.suruyor_mu());

        // 1. Ayar yazılır -> şerit açılır.
        t.ajan_ayari_yazildi(1);
        assert!(t.serit_gosterilmeli_mi());

        // 2. Başlatma açılır (kapsam 1); aynı anda ikinci başlatma reddedilir.
        assert_eq!(t.baslat(1), Some(1));
        assert!(t.suruyor_mu());
        assert_eq!(t.baslat(1), None);

        // 3. Başlatma sürerken yeni ajan ayarı (no=2) yazılır.
        t.ajan_ayari_yazildi(2);
        // Önceki başlatma (kapsam 1) başarıyla bitse bile no=2 yeni olduğu için şerit kalır!
        t.tamamlandi(1, true);
        assert!(!t.suruyor_mu());
        assert!(t.serit_gosterilmeli_mi());

        // 4. Hata durumunda şerit kalır.
        assert_eq!(t.baslat(2), Some(2));
        t.tamamlandi(2, false);
        assert!(t.serit_gosterilmeli_mi());

        // 5. İkinci başlatma (kapsam 2) başarıyla bitince ve yeni ayar yoksa şerit gizlenir.
        assert_eq!(t.baslat(2), Some(2));
        t.tamamlandi(2, true);
        assert!(!t.serit_gosterilmeli_mi());

        // 6. Kuyruktan başlatma öncesinde boşaltılan ayar (no=3, kapsam=3) başarıyla kapanır.
        assert_eq!(t.baslat(3), Some(3));
        t.ajan_ayari_yazildi(3);
        t.tamamlandi(3, true);
        assert!(!t.serit_gosterilmeli_mi());
    }

    #[test]
    fn topic_ekleme_kurallari() {
        let mut liste = Vec::new();
        assert_eq!(
            topic_ekle_denetle(&liste, "  /scan  "),
            Ok("/scan".to_owned())
        );
        assert_eq!(
            topic_ekle_denetle(&liste, "scan"),
            Err(TopicEkleHatasi::Gecersiz("scan".into()))
        );
        assert_eq!(
            topic_ekle_denetle(&liste, ""),
            Err(TopicEkleHatasi::Gecersiz(String::new()))
        );

        liste.push("/scan".to_owned());
        assert_eq!(
            topic_ekle_denetle(&liste, "/scan"),
            Err(TopicEkleHatasi::Yinelendi("/scan".into()))
        );

        for i in 1..EN_COK_ROS_TOPIC {
            liste.push(format!("/t{i}"));
        }
        assert_eq!(
            topic_ekle_denetle(&liste, "/fazla"),
            Err(TopicEkleHatasi::SinirDolu(EN_COK_ROS_TOPIC))
        );

        for dil in [Dil::Tr, Dil::En] {
            let m = metin(dil);
            for h in [
                TopicEkleHatasi::SinirDolu(8),
                TopicEkleHatasi::Gecersiz("x".into()),
                TopicEkleHatasi::Yinelendi("/scan".into()),
            ] {
                let s = h.mesaj(m);
                assert!(!s.trim().is_empty() && !s.contains('{'), "{s}");
            }
        }
    }

    #[test]
    fn ros_domain_cozme_kurallari() {
        assert_eq!(ros_domain_coz("", 0, 232), Ok(None));
        assert_eq!(ros_domain_coz("   ", 0, 232), Ok(None));
        assert_eq!(ros_domain_coz("0", 0, 232), Ok(Some(0)));
        assert_eq!(ros_domain_coz(" 42 ", 0, 232), Ok(Some(42)));
        assert_eq!(ros_domain_coz("232", 0, 232), Ok(Some(232)));
        for gecersiz in ["-1", "+5", "233", "abc", "1.5", "999999999999999999999"] {
            let hata = ros_domain_coz(gecersiz, 0, 232).unwrap_err();
            for dil in [Dil::Tr, Dil::En] {
                let s = hata.mesaj(metin(dil));
                assert!(!s.contains('{') && s.contains("232"), "{gecersiz}: {s}");
            }
        }
    }

    #[test]
    fn yeniden_baslatma_isteyen_bolumler() {
        for (b, a) in [
            ("ust_bar", "gpu_goster"),
            ("ust_bar", "gpu_secimi"),
            ("esikler", "cpu_sicaklik_uyari_c"),
            ("kara_kutu", "acik"),
            ("kara_kutu", "ros_topicleri"),
            ("bildirim", "acik"),
        ] {
            assert!(ajan_yeniden_baslatma_gerekli_mi(b, a), "{b}.{a}");
        }
        for (b, a) in [
            ("yuzen_gosterge", "grafik_sn"),
            ("yuzen_gosterge", "yoklama_ms"),
            ("gorunum", "tema"),
            ("baslangic", "ajan"),
        ] {
            assert!(!ajan_yeniden_baslatma_gerekli_mi(b, a), "{b}.{a}");
        }
    }

    #[test]
    fn gpu_secimi_esleme_ve_gorunurluk_kurallari() {
        let ciftler = [
            (0_u32, "otomatik", GpuSecimi::Otomatik),
            (1, "nvidia", GpuSecimi::Satici(GpuSatici::Nvidia)),
            (2, "intel", GpuSecimi::Satici(GpuSatici::Intel)),
            (3, "amd", GpuSecimi::Satici(GpuSatici::Amd)),
        ];
        for (idx, anahtar, secim) in ciftler {
            assert_eq!(gpu_secimi_indeksi(secim), idx);
            assert_eq!(gpu_secimi_anahtari(idx), Some(anahtar));
            assert_eq!(gpu_secimi_anahtardan(anahtar), Some(secim));
        }
        assert_eq!(gpu_secimi_anahtari(4), None);
        assert_eq!(gpu_secimi_anahtardan("gecersiz"), None);
        assert_eq!(gpu_secimi_indeksi(GpuSecimi::Satici(GpuSatici::Bilinmiyor)), 0);

        assert!(!gpu_secimi_gorunur_mu(0, false));
        assert!(!gpu_secimi_gorunur_mu(1, false));
        assert!(gpu_secimi_gorunur_mu(2, false));
        assert!(gpu_secimi_gorunur_mu(0, true));
        assert!(gpu_secimi_gorunur_mu(1, true));
    }

    #[test]
    fn dosya_durumu_denetimi_gecerli_bozuk_ve_bag() {
        static SIRA: AtomicU32 = AtomicU32::new(0);
        let no = SIRA.fetch_add(1, Ordering::Relaxed);
        let klasor: PathBuf =
            std::env::temp_dir().join(format!("sp-ayarlar-denetle-{}-{no}", std::process::id()));
        std::fs::create_dir_all(&klasor).unwrap();
        let yol = klasor.join("ayar.yaml");

        // Yokken varsayılan ve hatasız
        let (a, h) = dosya_durumunu_denetle(&yol);
        assert_eq!(a, Ayar::metinden(""));
        assert!(h.is_none());

        // Geçerli dosya
        std::fs::write(&yol, "esikler:\n  cpu_sicaklik_uyari_c: 77\n").unwrap();
        let (a, h) = dosya_durumunu_denetle(&yol);
        assert_eq!(a.cpu_sicaklik_uyari_c, 77);
        assert!(h.is_none());

        // Bozuk YAML satır numarasıyla yakalanır
        std::fs::write(&yol, "esikler:\n  cpu_sicaklik_uyari_c: [\n").unwrap();
        let (_, h) = dosya_durumunu_denetle(&yol);
        assert!(matches!(h, Some(Hata::BozukYaml { satir: Some(_) })));

        // Kök eşleme değil
        std::fs::write(&yol, "- liste\n").unwrap();
        assert_eq!(dosya_durumunu_denetle(&yol).1, Some(Hata::KokEslemeDegil));

        // Sembolik bağ
        std::fs::remove_file(&yol).unwrap();
        let hedef = klasor.join("hedef.yaml");
        std::fs::write(&hedef, "ust_bar:\n  gpu_goster: false\n").unwrap();
        symlink(&hedef, &yol).unwrap();
        assert_eq!(dosya_durumunu_denetle(&yol).1, Some(Hata::SembolikBag));

        let _ = std::fs::remove_dir_all(&klasor);
    }
}
