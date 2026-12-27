//! Konteyner izleme çekirdeği (GTK'sız): ayar dosyası (`konteyner.yaml`),
//! ad/imaj eşleme, zıplamasız kararlı CPU sıralaması, kullanılabilirlik durum
//! makinesi, demo üreticisi ve arka plan okuyucu iş parçacığı.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use kaynaklar::konteyner::soket::{
    konteynerleri_oku, Durum as SoketDurumu, KonteynerBilgisi, SoketHatasi, DOCKER_SOKETI,
};
use kaynaklar::konteyner::{Konteyner, KonteynerOkuyucu, Motor, CGROUP_KOKU};
use ortak::metin::{doldur, Metin};

use crate::gorunum::{ayar_dosyasi_yolu, kucuk_ayar_oku, kucuk_ayar_yaz};

const EN_BUYUK_AYAR_DOSYASI: u64 = 1024;
const GORUNUR_ARALIK: Duration = Duration::from_secs(2);
const GIZLI_ARALIK: Duration = Duration::from_secs(30);
/// Bu değerin altındaki CPU farklarında önceki satır sırası korunur (satırlar zıplamaz).
pub const SIRA_FARK_ESIGI: f32 = 1.5;

/// Ekranda gösterilecek tek bir konteyner satırının birleştirilmiş verisi.
#[derive(Debug, Clone, PartialEq)]
pub struct KonteynerSatirVeri {
    pub kimlik: String,
    pub kisa_kimlik: String,
    pub motor: Motor,
    pub ad: Option<String>,
    pub imaj: Option<String>,
    pub durum: Option<SoketDurumu>,
    pub cpu_yuzde: Option<f32>,
    pub bellek: Option<u64>,
    pub bellek_siniri: Option<u64>,
    pub okuma_bayt_sn: Option<u64>,
    pub yazma_bayt_sn: Option<u64>,
}

/// Bir okuma turunun özet ve satır çıktısı.
#[derive(Debug, Clone, PartialEq)]
pub struct KonteynerAnlik {
    pub satirlar: Vec<KonteynerSatirVeri>,
    pub toplam_cpu: Option<f32>,
    pub toplam_bellek: u64,
    pub soket_hatasi: Option<SoketHatasi>,
}

/// Konteyner sayfasının kenar çubuğu görünürlük durum makinesi.
///
/// - İlk okuma bitmeden gizli (titreme yok).
/// - Konteyner bulununca görünür.
/// - Sayfa açıkken son konteyner kapanırsa açık kalır; ancak sayfadan çıkılınca gizlenir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KullanilabilirlikDurumu {
    demo: bool,
    ilk_okuma_tamam: bool,
    konteyner_var: bool,
    sayfa_gorunur: bool,
}

impl KullanilabilirlikDurumu {
    pub fn yeni(demo: bool) -> Self {
        Self {
            demo,
            ilk_okuma_tamam: demo,
            konteyner_var: demo,
            sayfa_gorunur: false,
        }
    }

    pub fn kenar_gorunur(&self) -> bool {
        self.demo || self.sayfa_gorunur || (self.ilk_okuma_tamam && self.konteyner_var)
    }

    pub fn okuma_sonucu(&mut self, adet: usize) {
        self.ilk_okuma_tamam = true;
        self.konteyner_var = adet > 0;
    }

    pub fn goster(&mut self) {
        self.sayfa_gorunur = true;
    }

    pub fn gizle(&mut self) {
        self.sayfa_gorunur = false;
    }
}

/// `gorunum_yolu()` ile aynı klasörde `konteyner.yaml` yolunu döndürür.
pub fn ayar_yolu() -> Option<PathBuf> {
    ayar_dosyasi_yolu("konteyner.yaml")
}

/// `konteyner.yaml` dosyasından Docker soketi tercihini okur; yoksa/bozuksa `false` (kapalı).
pub fn docker_soketi_oku(yol: &Path) -> bool {
    let Some(icerik) = kucuk_ayar_oku(yol, EN_BUYUK_AYAR_DOSYASI) else {
        return false;
    };
    for satir in icerik.lines() {
        let kirpilmis = satir.trim();
        if kirpilmis.is_empty() || kirpilmis.starts_with('#') {
            continue;
        }
        if let Some((anahtar, deger)) = kirpilmis.split_once(':') {
            if anahtar.trim() == "docker_soketi" {
                let d = deger.trim().trim_matches('"').trim_matches('\'');
                return d == "true";
            }
        }
    }
    false
}

/// `konteyner.yaml` dosyasına Docker soketi tercihini atomik olarak yazar.
pub fn docker_soketi_yaz(yol: &Path, acik: bool) -> io::Result<()> {
    let deger = if acik { "true" } else { "false" };
    kucuk_ayar_yaz(yol, "konteyner.yaml", &format!("docker_soketi: {deger}\n"))
}

pub fn docker_soketi_yukle() -> bool {
    ayar_yolu().is_some_and(|y| docker_soketi_oku(&y))
}

pub fn docker_soketi_kaydet(acik: bool, m: &'static Metin) -> Result<(), String> {
    let yol = ayar_yolu().ok_or_else(|| m.konteyner_ayar_yol_hata.to_owned())?;
    docker_soketi_yaz(&yol, acik)
        .map_err(|e| doldur(m.konteyner_ayar_yaz_hata, &[("hata", &e.to_string())]))
}

/// cgroup ölçümlerini isteğe bağlı Docker soketi bilgileriyle kimlik üzerinden birleştirir.
///
/// Podman adları Docker soketinden gelmez; yalnızca `Motor::Docker` kayıtları eşlenir.
pub fn verileri_birlestir(
    konteynerler: Vec<Konteyner>,
    soket_bilgileri: Option<&[KonteynerBilgisi]>,
) -> Vec<KonteynerSatirVeri> {
    let bilgi_harita: HashMap<&str, &KonteynerBilgisi> = soket_bilgileri
        .into_iter()
        .flatten()
        .map(|b| (b.kimlik.as_str(), b))
        .collect();

    konteynerler
        .into_iter()
        .map(|k| {
            let kisa_kimlik = k.kisa_kimlik().to_owned();
            let eslesen = if k.motor == Motor::Docker {
                bilgi_harita.get(k.kimlik.as_str()).copied()
            } else {
                None
            };
            let ad = eslesen
                .and_then(|b| b.ad.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let imaj = eslesen
                .map(|b| b.imaj.trim())
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let durum = eslesen.map(|b| b.durum.clone());
            let cpu_yuzde = k
                .cpu_yuzde
                .filter(|v| v.is_finite() && *v >= 0.0)
                .map(|v| v.clamp(0.0, 100.0));
            KonteynerSatirVeri {
                kimlik: k.kimlik,
                kisa_kimlik,
                motor: k.motor,
                ad,
                imaj,
                durum,
                cpu_yuzde,
                bellek: k.bellek,
                bellek_siniri: k.bellek_siniri.filter(|&s| s > 0),
                okuma_bayt_sn: k.okuma_bayt_sn,
                yazma_bayt_sn: k.yazma_bayt_sn,
            }
        })
        .collect()
}

/// Satırları CPU'ya göre azalan sırada düzenler; küçük farklarda (`< SIRA_FARK_ESIGI`)
/// önceki sırayı koruyarak satırların her yenilemede zıplamasını önler.
pub fn sirala_kararli(satirlar: &mut [KonteynerSatirVeri], onceki_sira: &[String]) {
    let konum: HashMap<&str, usize> = onceki_sira
        .iter()
        .enumerate()
        .map(|(i, k)| (k.as_str(), i))
        .collect();

    // 1. Önce önceki sıraya göre diz; yeni gelenler sonda CPU azalan sırada başlar.
    satirlar.sort_by(|a, b| {
        let ka = konum.get(a.kimlik.as_str()).copied();
        let kb = konum.get(b.kimlik.as_str()).copied();
        match (ka, kb) {
            (Some(ia), Some(ib)) => ia.cmp(&ib),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => cpu_azalan_karsilastir(a, b),
        }
    });

    // 2. Yalnız eşik kadar büyük artışta (ya da None'dan gerçek ölçüme geçişte) öne geçir.
    let n = satirlar.len();
    for _ in 0..n {
        let mut degisti = false;
        for i in 0..n.saturating_sub(1) {
            let a_yeni = !konum.contains_key(satirlar[i].kimlik.as_str());
            let b_yeni = !konum.contains_key(satirlar[i + 1].kimlik.as_str());
            let one_gecmeli = match (satirlar[i].cpu_yuzde, satirlar[i + 1].cpu_yuzde) {
                (None, Some(_)) => true,
                (Some(va), Some(vb)) => {
                    if a_yeni && b_yeni {
                        vb > va
                    } else {
                        (vb - va) >= SIRA_FARK_ESIGI
                    }
                }
                _ => false,
            };
            if one_gecmeli {
                satirlar.swap(i, i + 1);
                degisti = true;
            }
        }
        if !degisti {
            break;
        }
    }
}

fn cpu_azalan_karsilastir(a: &KonteynerSatirVeri, b: &KonteynerSatirVeri) -> std::cmp::Ordering {
    match (a.cpu_yuzde, b.cpu_yuzde) {
        (Some(va), Some(vb)) => vb
            .total_cmp(&va)
            .then_with(|| a.kimlik.cmp(&b.kimlik)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.kimlik.cmp(&b.kimlik),
    }
}

pub fn anlik_ozetle(
    mut satirlar: Vec<KonteynerSatirVeri>,
    onceki_sira: &mut Vec<String>,
    soket_hatasi: Option<SoketHatasi>,
) -> KonteynerAnlik {
    sirala_kararli(&mut satirlar, onceki_sira);
    *onceki_sira = satirlar.iter().map(|s| s.kimlik.clone()).collect();

    let mut cpu_sayisi = 0usize;
    let mut cpu_toplam = 0.0_f32;
    let mut toplam_bellek = 0_u64;
    for s in &satirlar {
        if let Some(c) = s.cpu_yuzde {
            cpu_toplam += c;
            cpu_sayisi += 1;
        }
        if let Some(b) = s.bellek {
            toplam_bellek = toplam_bellek.saturating_add(b);
        }
    }
    let toplam_cpu = (cpu_sayisi > 0).then(|| cpu_toplam.clamp(0.0, 100.0));

    KonteynerAnlik {
        satirlar,
        toplam_cpu,
        toplam_bellek,
        soket_hatasi,
    }
}

/// `--demo` ve `--demo-sorun` için belirlenimli sahte konteyner üreticisi.
///
/// Sokete ve ayar dosyasına dokunmaz; Docker ad anahtarı demo içinde çalışır.
pub struct DemoKonteynerUretici {
    adim: u64,
    onceki_sira: Vec<String>,
}

impl DemoKonteynerUretici {
    pub fn yeni() -> Self {
        Self {
            adim: 0,
            onceki_sira: Vec::new(),
        }
    }

    pub fn uret(&mut self, docker_soketi_acik: bool) -> KonteynerAnlik {
        let t = self.adim as f64;
        self.adim = self.adim.wrapping_add(1);
        let mib: u64 = 1024 * 1024;

        let id_pg = "a1b2c3d4e5f60001".repeat(4);
        let id_rd = "b2c3d4e5f6a10002".repeat(4);
        let id_ng = "c3d4e5f6a1b20003".repeat(4);
        let id_wk = "d4e5f6a1b2c30004".repeat(4);

        let ham = vec![
            Konteyner {
                motor: Motor::Docker,
                kimlik: id_pg.clone(),
                cpu_yuzde: Some((14.0 + 9.0 * (t * 0.45).sin().abs()) as f32),
                bellek: Some(640 * mib + ((t as u64 % 5) * 8 * mib)),
                bellek_siniri: Some(1024 * mib),
                okuma_bayt_sn: Some(2_400_000 + ((t as u64 % 4) * 350_000)),
                yazma_bayt_sn: Some(5_100_000 + ((t as u64 % 3) * 600_000)),
            },
            Konteyner {
                motor: Motor::Docker,
                kimlik: id_rd.clone(),
                cpu_yuzde: Some((3.2 + 1.8 * (t * 0.7).cos().abs()) as f32),
                bellek: Some(148 * mib),
                bellek_siniri: Some(512 * mib),
                okuma_bayt_sn: Some(120_000),
                yazma_bayt_sn: Some(340_000),
            },
            Konteyner {
                motor: Motor::Podman,
                kimlik: id_wk,
                cpu_yuzde: Some((8.5 + 11.0 * (t * 0.35 + 1.2).sin().abs()) as f32),
                bellek: Some(410 * mib),
                bellek_siniri: None,
                okuma_bayt_sn: Some(890_000),
                yazma_bayt_sn: Some(420_000),
            },
            Konteyner {
                motor: Motor::Podman,
                kimlik: id_ng,
                cpu_yuzde: Some((1.4 + 0.6 * (t * 0.6).sin().abs()) as f32),
                bellek: Some(76 * mib),
                bellek_siniri: None,
                okuma_bayt_sn: None,
                yazma_bayt_sn: None,
            },
        ];

        let bilgiler = if docker_soketi_acik {
            Some(vec![
                KonteynerBilgisi {
                    kimlik: id_pg,
                    ad: Some("postgres-dev".to_owned()),
                    imaj: "postgres:16-alpine".to_owned(),
                    durum: SoketDurumu::Calisiyor,
                },
                KonteynerBilgisi {
                    kimlik: id_rd,
                    ad: Some("redis-cache".to_owned()),
                    imaj: "redis:7-alpine".to_owned(),
                    durum: SoketDurumu::Calisiyor,
                },
            ])
        } else {
            None
        };

        let satirlar = verileri_birlestir(ham, bilgiler.as_deref());
        anlik_ozetle(satirlar, &mut self.onceki_sira, None)
    }
}

/// Arka plan konteyner iş parçacığından arayüze taşınan olaylar.
pub enum KonteynerOlayi {
    BaslangicAyari(bool),
    Olcum(KonteynerAnlik),
    SoketAyarSonucu { acik: bool, sonuc: Result<(), String> },
}

struct PaylasilanKontrol {
    gorunur: bool,
    soket_acik: bool,
    bekleyen_kayit: Option<bool>,
    kapat: bool,
    hemen_oku: bool,
}

/// Arka plan konteyner okuyucusunu arayüz iş parçacığından beklemesiz yönlendirir.
pub struct KonteynerKolu {
    kontrol: Arc<(Mutex<PaylasilanKontrol>, Condvar)>,
}

impl KonteynerKolu {
    pub fn gorunurluk_ayarla(&self, gorunur: bool) {
        let mut d = self
            .kontrol
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let degisti = d.gorunur != gorunur;
        d.gorunur = gorunur;
        if gorunur && degisti {
            d.hemen_oku = true;
            self.kontrol.1.notify_one();
        }
    }

    pub fn soket_kaydet_ve_ayarla(&self, acik: bool) {
        let mut d = self
            .kontrol
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        d.bekleyen_kayit = Some(acik);
        d.hemen_oku = true;
        self.kontrol.1.notify_one();
    }

    pub fn kapat(&self) {
        let mut d = self
            .kontrol
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        d.kapat = true;
        self.kontrol.1.notify_one();
    }
}

/// cgroup v2, `konteyner.yaml` ve (yalnız kullanıcı açtıysa) Docker soketi okuyan
/// arka plan iş parçacığını başlatır; dosya I/O arayüz iş parçacığına taşınmaz.
pub fn arka_plan_baslat(
    m: &'static Metin,
) -> Result<(KonteynerKolu, Receiver<KonteynerOlayi>), String> {
    let (tx, rx) = mpsc::sync_channel::<KonteynerOlayi>(8);
    let kontrol = Arc::new((
        Mutex::new(PaylasilanKontrol {
            gorunur: false,
            soket_acik: false,
            bekleyen_kayit: None,
            kapat: false,
            hemen_oku: false,
        }),
        Condvar::new(),
    ));
    let k = kontrol.clone();

    thread::Builder::new()
        .name("konteyner-okuyucu".to_owned())
        .spawn(move || {
            let baslangic_soket = docker_soketi_yukle();
            {
                let mut d = k.0.lock().unwrap_or_else(|e| e.into_inner());
                if d.kapat {
                    return;
                }
                if d.bekleyen_kayit.is_none() {
                    d.soket_acik = baslangic_soket;
                }
            }
            if tx.send(KonteynerOlayi::BaslangicAyari(baslangic_soket)).is_err() {
                return;
            }

            let mut okuyucu = KonteynerOkuyucu::yeni(CGROUP_KOKU);
            let mut onceki_sira: Vec<String> = Vec::new();

            loop {
                let (gorunur, mut soket_acik, kayit_istegi) = {
                    let mut d = k.0.lock().unwrap_or_else(|e| e.into_inner());
                    if d.kapat {
                        return;
                    }
                    d.hemen_oku = false;
                    (d.gorunur, d.soket_acik, d.bekleyen_kayit.take())
                };

                if let Some(yeni_acik) = kayit_istegi {
                    let sonuc = docker_soketi_kaydet(yeni_acik, m);
                    if sonuc.is_ok() {
                        soket_acik = yeni_acik;
                        let mut d = k.0.lock().unwrap_or_else(|e| e.into_inner());
                        d.soket_acik = yeni_acik;
                    }
                    if tx
                        .send(KonteynerOlayi::SoketAyarSonucu {
                            acik: yeni_acik,
                            sonuc,
                        })
                        .is_err()
                    {
                        return;
                    }
                }

                let konteynerler = okuyucu.oku();
                // Sokete yalnız sayfa görünürken, anahtar açıkken ve Docker konteyneri varken bağlanılır.
                let docker_var = konteynerler.iter().any(|c| c.motor == Motor::Docker);
                let (soket_bilgileri, soket_hatasi) = if gorunur && soket_acik && docker_var {
                    match konteynerleri_oku(Path::new(DOCKER_SOKETI)) {
                        Ok(b) => (Some(b), None),
                        Err(h) => (None, Some(h)),
                    }
                } else {
                    (None, None)
                };

                let satirlar = verileri_birlestir(konteynerler, soket_bilgileri.as_deref());
                let anlik = anlik_ozetle(satirlar, &mut onceki_sira, soket_hatasi);
                if matches!(
                    tx.try_send(KonteynerOlayi::Olcum(anlik)),
                    Err(mpsc::TrySendError::Disconnected(_))
                ) {
                    return;
                }

                let bekle = if gorunur {
                    GORUNUR_ARALIK
                } else {
                    GIZLI_ARALIK
                };
                let d = k.0.lock().unwrap_or_else(|e| e.into_inner());
                let (son, _) = k
                    .1
                    .wait_timeout_while(d, bekle, |durum| {
                        !durum.kapat && !durum.hemen_oku && durum.bekleyen_kayit.is_none()
                    })
                    .unwrap_or_else(|e| e.into_inner());
                if son.kapat {
                    return;
                }
            }
        })
        .map_err(|e| e.to_string())?;

    Ok((KonteynerKolu { kontrol }, rx))
}

#[cfg(test)]
mod testler {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SAYAC: AtomicU64 = AtomicU64::new(0);

    fn gecici_klasor() -> PathBuf {
        let sira = TEST_SAYAC.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("sp-konteyner-{}-{sira}", std::process::id()))
    }

    fn ornek_satir(id: &str, cpu: Option<f32>) -> KonteynerSatirVeri {
        KonteynerSatirVeri {
            kimlik: id.to_owned(),
            kisa_kimlik: id.chars().take(12).collect(),
            motor: Motor::Docker,
            ad: None,
            imaj: None,
            durum: None,
            cpu_yuzde: cpu,
            bellek: Some(1024),
            bellek_siniri: None,
            okuma_bayt_sn: None,
            yazma_bayt_sn: None,
        }
    }

    #[test]
    fn siralama_kararliligi_kucuk_farkta_korunur_buyukte_guncellenir() {
        let mut ilk = vec![
            ornek_satir("aaa", Some(5.0)),
            ornek_satir("bbb", Some(30.0)),
            ornek_satir("ccc", Some(12.0)),
            ornek_satir("ddd", None),
        ];
        sirala_kararli(&mut ilk, &[]);
        let sira1: Vec<String> = ilk.iter().map(|s| s.kimlik.clone()).collect();
        assert_eq!(sira1, vec!["bbb", "ccc", "aaa", "ddd"]);

        // Küçük dalgalanma (ccc 12.8 > bbb 12.0, fark 0.8 < 1.5): sıra zıplamaz.
        let mut ikinci = vec![
            ornek_satir("aaa", Some(5.0)),
            ornek_satir("bbb", Some(12.0)),
            ornek_satir("ccc", Some(12.8)),
            ornek_satir("ddd", None),
        ];
        sirala_kararli(&mut ikinci, &sira1);
        let sira2: Vec<String> = ikinci.iter().map(|s| s.kimlik.clone()).collect();
        assert_eq!(sira2, vec!["bbb", "ccc", "aaa", "ddd"]);

        // Belirgin artış (ccc 20.0, bbb 12.0, fark 8.0 >= 1.5): ccc öne geçer.
        let mut ucuncu = vec![
            ornek_satir("aaa", Some(5.0)),
            ornek_satir("bbb", Some(12.0)),
            ornek_satir("ccc", Some(20.0)),
            ornek_satir("ddd", Some(1.0)),
        ];
        sirala_kararli(&mut ucuncu, &sira2);
        let sira3: Vec<String> = ucuncu.iter().map(|s| s.kimlik.clone()).collect();
        assert_eq!(sira3, vec!["ccc", "bbb", "aaa", "ddd"]);
    }

    #[test]
    fn ad_esleme_docker_icin_calisir_podman_kisa_kimlikte_kalir() {
        let id_d = "a".repeat(64);
        let id_p = "b".repeat(64);
        let konteynerler = vec![
            Konteyner {
                motor: Motor::Docker,
                kimlik: id_d.clone(),
                cpu_yuzde: None,
                bellek: Some(2048),
                bellek_siniri: Some(4096),
                okuma_bayt_sn: None,
                yazma_bayt_sn: None,
            },
            Konteyner {
                motor: Motor::Podman,
                kimlik: id_p.clone(),
                cpu_yuzde: Some(4.0),
                bellek: Some(1024),
                bellek_siniri: None,
                okuma_bayt_sn: None,
                yazma_bayt_sn: None,
            },
        ];
        let soket = vec![
            KonteynerBilgisi {
                kimlik: id_d.clone(),
                ad: Some("api-sunucu".to_owned()),
                imaj: "nginx:latest".to_owned(),
                durum: SoketDurumu::Calisiyor,
            },
            KonteynerBilgisi {
                kimlik: id_p.clone(),
                ad: Some("yanlis-esleme".to_owned()),
                imaj: "alpine".to_owned(),
                durum: SoketDurumu::Calisiyor,
            },
        ];

        let kapali = verileri_birlestir(konteynerler.clone(), None);
        assert_eq!(kapali[0].ad, None);
        assert_eq!(kapali[0].kisa_kimlik, "aaaaaaaaaaaa");

        let acik = verileri_birlestir(konteynerler, Some(&soket));
        assert_eq!(acik[0].ad.as_deref(), Some("api-sunucu"));
        assert_eq!(acik[0].imaj.as_deref(), Some("nginx:latest"));
        assert_eq!(acik[0].durum, Some(SoketDurumu::Calisiyor));
        assert_eq!(acik[1].ad, None);
        assert_eq!(acik[1].imaj, None);
    }

    #[test]
    fn anahtar_dosyasi_varsayilan_ve_bozukta_kapali() {
        let klasor = gecici_klasor();
        let yol = klasor.join("konteyner.yaml");

        // Yoksa kapalı
        assert!(!docker_soketi_oku(&yol));

        // Açık yazılır ve okunur
        docker_soketi_yaz(&yol, true).unwrap();
        assert!(docker_soketi_oku(&yol));

        // Kapalı yazılır ve okunur
        docker_soketi_yaz(&yol, false).unwrap();
        assert!(!docker_soketi_oku(&yol));

        // Bozuk ya da belirsiz değerde kapalı
        fs::write(&yol, "docker_soketi: evet\n").unwrap();
        assert!(!docker_soketi_oku(&yol));

        // Aşırı büyük dosya kapalı
        fs::write(&yol, "x".repeat(4096)).unwrap();
        assert!(!docker_soketi_oku(&yol));

        let _ = fs::remove_dir_all(&klasor);
    }

    #[test]
    fn kullanilabilirlik_gecisleri_titremez_ve_acik_sayfayi_cekmez() {
        let mut d = KullanilabilirlikDurumu::yeni(false);
        // İlk okuma bitmeden gizli
        assert!(!d.kenar_gorunur());

        // İlk okumada konteyner yoksa gizli kalır
        d.okuma_sonucu(0);
        assert!(!d.kenar_gorunur());

        // Konteyner başlayınca görünür
        d.okuma_sonucu(2);
        assert!(d.kenar_gorunur());

        // Kullanıcı sayfayı açtıktan sonra son konteyner kapanırsa sayfa altından çekilmez
        d.goster();
        d.okuma_sonucu(0);
        assert!(d.kenar_gorunur());

        // Kullanıcı başka sayfaya geçince satır gizlenir
        d.gizle();
        assert!(!d.kenar_gorunur());

        // Demo kipinde baştan görünür
        let demo = KullanilabilirlikDurumu::yeni(true);
        assert!(demo.kenar_gorunur());
    }

    #[test]
    fn demo_uretici_anahtara_gore_ad_gosterir() {
        let mut u = DemoKonteynerUretici::yeni();
        let kapali = u.uret(false);
        assert_eq!(kapali.satirlar.len(), 4);
        assert!(kapali.satirlar.iter().all(|s| s.ad.is_none()));

        let acik = u.uret(true);
        assert_eq!(acik.satirlar.len(), 4);
        let docker_adli = acik
            .satirlar
            .iter()
            .filter(|s| s.motor == Motor::Docker && s.ad.is_some())
            .count();
        let podman_adsiz = acik
            .satirlar
            .iter()
            .filter(|s| s.motor == Motor::Podman && s.ad.is_none())
            .count();
        assert_eq!(docker_adli, 2);
        assert_eq!(podman_adsiz, 2);
    }
}
