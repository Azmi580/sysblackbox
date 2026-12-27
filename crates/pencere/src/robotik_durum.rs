//! Robotik (ROS) sayfasının GTK'sız saf mantığı:
//! - Durum / hata / ölçüm / yaş / red çevirileri (`_` kolu olmadan)
//! - Kabuk açısından güvenli komut üretimi (`topic_gecerli` doğrulamasıyla)
//! - Node ↔ süreç eşleme (PID + başlangıç zamanı tik karşılaştırması) ve arka plan `/proc` tarayıcı
//! - `robotik::Nokta` serisini boşlukları koruyarak `ZamanNoktasi` parçalarına bölme
//! - Pencere kapandıktan sonra `Kopru::drop` bekleyen kapanış kuyruğu
//! - Geçmiş sayfasında seçilen anı kapsayan `RosOlayi` seçimi ve eşlik eden durum cümleleri

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ortak::islem::proc::ProcTarayici;
use ortak::islem::uygulama::UygulamaDizini;
use ortak::kayit::Kayit;
use ortak::metin::{doldur, Dil, Metin};
use ortak::teshis::ros::{EslikEdenDurum, EslikTuru, RosOlayi};
use robotik::sozlesme::{
    topic_gecerli, Dugum, DugumDurumu, Kaybolan, OlcumDurumu, RedNedeni, YasDurumu, EN_COK_IZLENEN,
};
use robotik::{BeklenenHiz, Durum as KopruDurumu, Goruntu, HataNedeni, HizKaynagi, Izlenen, Nokta};

use crate::bicim::{bayt, ondalik, sure, yuzde_ondalik};
use crate::kara_kutu::ZamanNoktasi;
use crate::renk::Durum;
use crate::sayfalar::ozet::olcu_bicimle;

/// İki nokta arası bundan uzunsa grafikte boşluk bırakılır (`robotik::gecmis::EN_UZUN_ARA_MS`).
const EN_UZUN_ARA_MS: u64 = 15_000;
const PROC_TARAMA_ARALIGI: Duration = Duration::from_secs(2);

struct KapanisGorevi {
    bitti: Arc<(Mutex<bool>, Condvar)>,
    azami_bekleme: Duration,
}

/// Pencere kapandıktan sonra `main`'de sınırlı süreyle beklenecek kapanış görevleri.
static KAPANIS_ISLERI: OnceLock<Mutex<Vec<KapanisGorevi>>> = OnceLock::new();

/// Köprüyü ayrı iş parçacığında bırakmak üzere kuyruğa alır; arayüz kapanırken donmaz.
pub fn kapanis_gorevi_ekle(bitti: Arc<(Mutex<bool>, Condvar)>, azami_bekleme: Duration) {
    let liste = KAPANIS_ISLERI.get_or_init(|| Mutex::new(Vec::new()));
    liste
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(KapanisGorevi {
            bitti,
            azami_bekleme,
        });
}

/// Uygulama döngüsü bittikten sonra (pencere kaybolduktan sonra) köprü süreçlerinin
/// kapanmasını sınırlı bir süre bekler; asılı kalan köprü süreci uygulamayı kilitlemez.
pub fn kapanis_gorevlerini_bekle() {
    let Some(liste) = KAPANIS_ISLERI.get() else {
        return;
    };
    let isler = std::mem::take(&mut *liste.lock().unwrap_or_else(|e| e.into_inner()));
    for gorev in isler {
        let bitis = Instant::now() + gorev.azami_bekleme;
        let mut kilit = gorev.bitti.0.lock().unwrap_or_else(|e| e.into_inner());
        while !*kilit {
            let kalan = bitis.saturating_duration_since(Instant::now());
            if kalan.is_zero() {
                break;
            }
            let (yeni_kilit, sonuc) = gorev
                .bitti
                .1
                .wait_timeout(kilit, kalan)
                .unwrap_or_else(|e| e.into_inner());
            kilit = yeni_kilit;
            if sonuc.timed_out() {
                break;
            }
        }
    }
}

/// Listede gösterilen etkin node sayısını döner (köprünün kendi node'u ve kaybolanlar sayılmaz).
pub fn gorunur_node_sayisi(g: &Goruntu, gizli_goster: bool) -> usize {
    g.dugumler
        .iter()
        .filter(|d| d.durum != DugumDurumu::Kayboldu)
        .filter(|d| gizli_goster || (!d.gizli && !d.kendi))
        .count()
}

/// Tam node adında `/_` parçası varsa (ör. `/_ros2cli_1234`) gizli node sayılır.
pub fn gizli_node_adi_mi(tam_ad: &str) -> bool {
    tam_ad.contains("/_")
}

/// Kaybolanlar listesini arayüz için süzer (en yenisi önce):
/// - Aynı tam adlı node şu an `Kayboldu` olmadan görünüyorsa (geri geldiyse) düşer.
/// - Gizli node'lar (`/_`) yalnız `gizli_goster` açıksa kalır.
pub fn gorunur_kaybolanlar<'a>(
    kaybolanlar: &'a [Kaybolan],
    dugumler: &[Dugum],
    gizli_goster: bool,
) -> Vec<&'a Kaybolan> {
    let etkin_adlar: HashSet<String> = dugumler
        .iter()
        .filter(|d| d.durum != DugumDurumu::Kayboldu)
        .map(Dugum::tam_ad)
        .collect();

    kaybolanlar
        .iter()
        .rev()
        .filter(|k| !etkin_adlar.contains(k.dugum.as_str()))
        .filter(|k| gizli_goster || !gizli_node_adi_mi(&k.dugum))
        .collect()
}

/// Köprünün tek-çekirdek CPU yüzdesini node'larla aynı tüm işlemci tabanına çevirir.
/// Çekirdek sayısı 0/bilinmiyorsa veya ham değer geçersizse `None`.
pub fn kopru_cpu_tum_islemci(
    tek_cekirdek_yuzde: f64,
    cekirdek_sayisi: Option<usize>,
) -> Option<f32> {
    let cekirdek = cekirdek_sayisi.filter(|&n| n > 0)?;
    if !tek_cekirdek_yuzde.is_finite() || tek_cekirdek_yuzde < 0.0 {
        return None;
    }
    Some((tek_cekirdek_yuzde / cekirdek as f64) as f32)
}

/// Köprü yükü metni (`%CPU · RAM`; çekirdek sayısı bilinmiyor ya da CPU geçersizse yalnız RAM).
pub fn kopru_yuku_metni(
    tek_cekirdek_yuzde: f64,
    rss_bayt: u64,
    cekirdek_sayisi: Option<usize>,
    dil: Dil,
) -> String {
    let ram_s = bayt(rss_bayt, dil);
    match kopru_cpu_tum_islemci(tek_cekirdek_yuzde, cekirdek_sayisi) {
        Some(cpu) => format!("{} · {ram_s}", yuzde_ondalik(cpu, dil)),
        None => ram_s,
    }
}

/// İzlenen topic kartındaki beklenen veya alışılmış hızı kaynağıyla birlikte metne çevirir.
pub fn beklenen_hiz_metni(beklenen: BeklenenHiz, dil: Dil, m: &'static Metin) -> String {
    let hz_s = hz_bicimle(beklenen.hz, dil);
    let sablon = match beklenen.kaynak {
        HizKaynagi::Verilen => m.robotik_beklenen_hiz_verilen,
        HizKaynagi::Ogrenilen => m.robotik_beklenen_hiz_ogrenilen,
    };
    doldur(sablon, &[("hz", &hz_s)])
}

/// Durum kartında gösterilecek özet bilgisi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KopruDurumOzeti {
    pub onem: Durum,
    pub rozet: &'static str,
    pub cumle: String,
    pub yeniden_dene: bool,
}

/// İzlenen topic'ler içinde şu an hızı düşmüş kaç tane olduğunu sayar.
pub fn dusuk_hizli_sayisi(izlenenler: &[Izlenen]) -> usize {
    izlenenler
        .iter()
        .filter(|i| i.dususler.last().is_some_and(|d| d.suruyor))
        .count()
}

/// Köprü durumunu rozet önemi, kısa rozet metni ve düz kullanıcı cümlesine çevirir.
pub fn kopru_durum_ozeti(
    durum: &KopruDurumu,
    izlenenler: &[Izlenen],
    simdi_ms: u64,
    m: &'static Metin,
) -> KopruDurumOzeti {
    match durum {
        KopruDurumu::Kapali => KopruDurumOzeti {
            onem: Durum::Normal,
            rozet: m.robotik_durum_rozet_kapali,
            cumle: m.robotik_durum_kapali.to_owned(),
            yeniden_dene: true,
        },
        KopruDurumu::RosYok => KopruDurumOzeti {
            onem: Durum::Uyari,
            rozet: m.robotik_durum_rozet_uyari,
            cumle: m.robotik_durum_ros_yok.to_owned(),
            yeniden_dene: false,
        },
        KopruDurumu::KopruYok => KopruDurumOzeti {
            onem: Durum::Uyari,
            rozet: m.robotik_durum_rozet_uyari,
            cumle: m.robotik_durum_kopru_yok.to_owned(),
            yeniden_dene: false,
        },
        KopruDurumu::Basliyor => KopruDurumOzeti {
            onem: Durum::Normal,
            rozet: m.robotik_durum_rozet_basliyor,
            cumle: m.robotik_durum_basliyor.to_owned(),
            yeniden_dene: false,
        },
        KopruDurumu::Calisiyor => {
            let dusuk = dusuk_hizli_sayisi(izlenenler);
            if dusuk == 0 {
                KopruDurumOzeti {
                    onem: Durum::Normal,
                    rozet: m.robotik_durum_rozet_calisiyor,
                    cumle: m.robotik_durum_calisiyor.to_owned(),
                    yeniden_dene: false,
                }
            } else {
                let cumle = if dusuk == 1 {
                    m.robotik_durum_dusuk_tekil.to_owned()
                } else {
                    doldur(m.robotik_durum_dusuk_cogul, &[("adet", &dusuk.to_string())])
                };
                KopruDurumOzeti {
                    onem: Durum::Uyari,
                    rozet: m.robotik_durum_rozet_dusuk,
                    cumle,
                    yeniden_dene: false,
                }
            }
        }
        KopruDurumu::RoscoreYok => KopruDurumOzeti {
            onem: Durum::Uyari,
            rozet: m.robotik_durum_rozet_uyari,
            cumle: m.robotik_durum_roscore_yok.to_owned(),
            yeniden_dene: false,
        },
        KopruDurumu::SurumUyusmuyor { gelen } => KopruDurumOzeti {
            onem: Durum::Kritik,
            rozet: m.robotik_durum_rozet_hata,
            cumle: doldur(
                m.robotik_durum_surum_uyusmuyor,
                &[("gelen", &gelen.to_string())],
            ),
            yeniden_dene: false,
        },
        KopruDurumu::Hata {
            neden,
            sonraki_deneme_ms,
        } => {
            let temel = hata_nedeni_metni(*neden, m);
            let ek = match sonraki_deneme_ms {
                Some(hedef_ms) => {
                    let kalan_sn = hedef_ms.saturating_sub(simdi_ms).div_ceil(1000).max(1);
                    doldur(m.robotik_sonraki_deneme, &[("sn", &kalan_sn.to_string())])
                }
                None => m.robotik_vazgecildi.to_owned(),
            };
            KopruDurumOzeti {
                onem: Durum::Kritik,
                rozet: m.robotik_durum_rozet_hata,
                cumle: format!("{temel} {ek}"),
                yeniden_dene: true,
            }
        }
    }
}

pub fn hata_nedeni_metni(neden: HataNedeni, m: &'static Metin) -> String {
    match neden {
        HataNedeni::Baslatilamadi => m.robotik_hata_baslatilamadi.to_owned(),
        HataNedeni::RosBaslamadi => m.robotik_hata_ros_baslamadi.to_owned(),
        HataNedeni::Kapandi { kod: Some(k) } => {
            doldur(m.robotik_hata_kapandi_kod, &[("kod", &k.to_string())])
        }
        HataNedeni::Kapandi { kod: None } => m.robotik_hata_kapandi_sinyal.to_owned(),
        HataNedeni::Dondu => m.robotik_hata_dondu.to_owned(),
    }
}

pub fn olcum_durumu_metni(durum: OlcumDurumu, m: &'static Metin) -> &'static str {
    match durum {
        OlcumDurumu::Olculuyor => m.robotik_olcum_olculuyor,
        OlcumDurumu::MesajYok => m.robotik_olcum_mesaj_yok,
        OlcumDurumu::Bekliyor => m.robotik_olcum_bekliyor,
        OlcumDurumu::YayinciYok => m.robotik_olcum_yayinci_yok,
        OlcumDurumu::TurBulunamadi => m.robotik_olcum_tur_bulunamadi,
        OlcumDurumu::QosUyumsuz => m.robotik_olcum_qos_uyumsuz,
        OlcumDurumu::AboneOlunamadi => m.robotik_olcum_abone_olunamadi,
        OlcumDurumu::Bilinmiyor => m.robotik_olcum_bilinmiyor,
    }
}

pub fn yas_durumu_metni(durum: YasDurumu, m: &'static Metin) -> &'static str {
    match durum {
        YasDurumu::Tamam => m.robotik_yas_tamam,
        YasDurumu::BaslikYok => m.robotik_yas_baslik_yok,
        YasDurumu::DamgaBos => m.robotik_yas_damga_bos,
        YasDurumu::SaatUyumsuz => m.robotik_yas_saat_uyumsuz,
        YasDurumu::SimSaati => m.robotik_yas_sim_saati,
        YasDurumu::Bilinmiyor => m.robotik_yas_bilinmiyor,
    }
}

pub fn red_nedeni_metni(neden: RedNedeni, m: &'static Metin) -> &'static str {
    match neden {
        RedNedeni::BozukJson => m.robotik_red_bozuk_json,
        RedNedeni::SatirCokUzun => m.robotik_red_satir_uzun,
        RedNedeni::BilinmeyenKomut => m.robotik_red_bilinmeyen_komut,
        RedNedeni::GecersizTopic => m.robotik_red_gecersiz_topic,
        RedNedeni::SinirDolu => m.robotik_red_sinir_dolu,
        RedNedeni::Izlenmiyor => m.robotik_red_izlenmiyor,
        RedNedeni::Bilinmiyor => m.robotik_red_bilinmiyor,
    }
}

/// Aynı anda izlenebilecek topic sınırına ulaşılıp ulaşılmadığını döner.
pub fn izleme_siniri_dolu_mu(izlenen_sayisi: usize) -> bool {
    izlenen_sayisi >= EN_COK_IZLENEN
}

/// Yalnız `topic_gecerli` kuralına uyan (kabuk için güvenli) node adı için komut üretir.
pub fn node_bilgi_komutu(tam_ad: &str, ros1: bool) -> Option<String> {
    if !topic_gecerli(tam_ad) {
        return None;
    }
    if ros1 {
        Some(format!("rosnode info {tam_ad}"))
    } else {
        Some(format!("ros2 node info {tam_ad}"))
    }
}

/// Yalnız `topic_gecerli` kuralına uyan (kabuk için güvenli) topic adı için komut üretir.
pub fn topic_hz_komutu(topic_ad: &str, ros1: bool) -> Option<String> {
    if !topic_gecerli(topic_ad) {
        return None;
    }
    if ros1 {
        Some(format!("rostopic hz {topic_ad}"))
    } else {
        Some(format!("ros2 topic hz {topic_ad}"))
    }
}

/// Hz değerini okunur biçimde (ondalık ayırıcı dile uygun) biçimler.
pub fn hz_bicimle(hz: f64, dil: Dil) -> String {
    if !hz.is_finite() || hz < 0.0 {
        return "—".to_owned();
    }
    if hz >= 100.0 {
        ondalik(hz, 0, dil)
    } else if hz >= 1.0 || hz == 0.0 {
        ondalik(hz, 1, dil)
    } else {
        ondalik(hz, 2, dil)
    }
}

/// Milisaniye değerini okunur biçimde biçimler.
pub fn ms_bicimle(ms: f64, dil: Dil) -> String {
    if !ms.is_finite() || ms < 0.0 {
        return "—".to_owned();
    }
    let sayi = if ms >= 100.0 {
        ondalik(ms, 0, dil)
    } else {
        ondalik(ms, 1, dil)
    };
    format!("{sayi} ms")
}

/// `robotik::Nokta` dilimini boşlukları (`None` veya > 15 sn ara) koruyarak grafik parçalarına böler.
pub fn noktalardan_zaman_parcalari(
    noktalar: &[Nokta],
    deger_al: impl Fn(&Nokta) -> Option<f64>,
) -> Vec<Vec<ZamanNoktasi>> {
    let mut parcalar: Vec<Vec<ZamanNoktasi>> = Vec::new();
    let mut mevcut: Vec<ZamanNoktasi> = Vec::new();
    let mut onceki_ms: Option<u64> = None;

    for n in noktalar {
        let bosluk = onceki_ms.is_some_and(|o| {
            n.zaman_ms < o || n.zaman_ms.saturating_sub(o) > EN_UZUN_ARA_MS
        });
        if bosluk && !mevcut.is_empty() {
            parcalar.push(std::mem::take(&mut mevcut));
        }

        if let Some(v) = deger_al(n).filter(|v| v.is_finite() && *v >= 0.0) {
            mevcut.push(ZamanNoktasi {
                zaman_ms: n.zaman_ms,
                ort: v,
                tepe: v,
            });
            onceki_ms = Some(n.zaman_ms);
        } else {
            if !mevcut.is_empty() {
                parcalar.push(std::mem::take(&mut mevcut));
            }
            onceki_ms = Some(n.zaman_ms);
        }
    }

    if !mevcut.is_empty() {
        parcalar.push(mevcut);
    }
    parcalar
}

/// Tek bir sürecin `/proc` kaynak ölçümü.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurecKaynak {
    pub cpu_yuzde: f32,
    pub ram_bayt: u64,
}

/// Node'un `(pid, surec_baslangic)` çiftini `/proc` haritasıyla güvenli biçimde eşler.
///
/// İki taraf da `/proc/<pid>/stat` alan 22 (tik) birimini kullanır; başlangıç zamanı
/// tutmazsa PID başka sürece geçmiş olabileceğinden `None` döner.
pub fn surec_kaynak_esle(
    pid: Option<u32>,
    surec_baslangic: Option<u64>,
    harita: &HashMap<(u32, u64), SurecKaynak>,
) -> Option<SurecKaynak> {
    let (p, b) = (pid?, surec_baslangic?);
    harita.get(&(p, b)).copied()
}

/// Demo node'ları için gerçek `/proc`'a dokunmayan sahte süreç kaynak haritası.
pub fn demo_surec_kaynaklari() -> HashMap<(u32, u64), SurecKaynak> {
    let mib: u64 = 1024 * 1024;
    // `robotik::demo::ILK_PID = 4_200_000`, `surec_baslangic = 1`
    let mut h = HashMap::new();
    h.insert(
        (4_200_000, 1),
        SurecKaynak {
            cpu_yuzde: 18.4,
            ram_bayt: 412 * mib,
        },
    );
    h.insert(
        (4_200_001, 1),
        SurecKaynak {
            cpu_yuzde: 9.2,
            ram_bayt: 265 * mib,
        },
    );
    h.insert(
        (4_200_002, 1),
        SurecKaynak {
            cpu_yuzde: 4.1,
            ram_bayt: 98 * mib,
        },
    );
    h.insert(
        (4_200_003, 1),
        SurecKaynak {
            cpu_yuzde: 3.5,
            ram_bayt: 84 * mib,
        },
    );
    h.insert(
        (4_200_005, 1),
        SurecKaynak {
            cpu_yuzde: 6.8,
            ram_bayt: 152 * mib,
        },
    );
    h
}

/// Yalnız Robotik sayfası görünürken `/proc` tarayan arka plan iş parçacığı kolu.
pub struct ProcOkuyucuKolu {
    etkin: Arc<AtomicBool>,
    durdur: Arc<AtomicBool>,
    uyandir: Arc<(Mutex<()>, Condvar)>,
}

impl ProcOkuyucuKolu {
    pub fn etkin_ayarla(&self, acik: bool) {
        self.etkin.store(acik, Ordering::Relaxed);
        let _k = self.uyandir.0.lock().unwrap_or_else(|e| e.into_inner());
        self.uyandir.1.notify_one();
    }

    pub fn kapat(&self) {
        self.etkin.store(false, Ordering::Relaxed);
        self.durdur.store(true, Ordering::Relaxed);
        let _k = self.uyandir.0.lock().unwrap_or_else(|e| e.into_inner());
        self.uyandir.1.notify_one();
    }
}

/// Node süreçlerinin CPU ve RAM'ini arka planda `ortak::islem::proc::ProcTarayici` ile tarar.
pub fn proc_tarayici_baslat() -> Option<(ProcOkuyucuKolu, Receiver<HashMap<(u32, u64), SurecKaynak>>)>
{
    let (tx, rx) = mpsc::sync_channel::<HashMap<(u32, u64), SurecKaynak>>(2);
    let etkin = Arc::new(AtomicBool::new(false));
    let durdur = Arc::new(AtomicBool::new(false));
    let uyandir = Arc::new((Mutex::new(()), Condvar::new()));

    let (e_k, d_k, u_k) = (etkin.clone(), durdur.clone(), uyandir.clone());
    thread::Builder::new()
        .name("robotik-proc".to_owned())
        .spawn(move || {
            let uygulamalar = UygulamaDizini::default();
            let mut tarayici = ProcTarayici::yeni();

            while !d_k.load(Ordering::Relaxed) {
                if !e_k.load(Ordering::Relaxed) {
                    let k = u_k.0.lock().unwrap_or_else(|e| e.into_inner());
                    drop(u_k.1.wait_while(k, |_| {
                        !e_k.load(Ordering::Relaxed) && !d_k.load(Ordering::Relaxed)
                    }));
                    continue;
                }

                let islemler = tarayici.tara(&uygulamalar);
                let mut harita = HashMap::with_capacity(islemler.len());
                for islem in islemler {
                    harita.insert(
                        (islem.pid, islem.baslangic_zamani),
                        SurecKaynak {
                            cpu_yuzde: islem.cpu_yuzde,
                            ram_bayt: islem.ram_bayt,
                        },
                    );
                }
                if matches!(tx.try_send(harita), Err(mpsc::TrySendError::Disconnected(_))) {
                    return;
                }

                let k = u_k.0.lock().unwrap_or_else(|e| e.into_inner());
                let _ = u_k
                    .1
                    .wait_timeout_while(k, PROC_TARAMA_ARALIGI, |_| {
                        !d_k.load(Ordering::Relaxed) && e_k.load(Ordering::Relaxed)
                    });
            }
        })
        .ok()?;

    Some((
        ProcOkuyucuKolu {
            etkin,
            durdur,
            uyandir,
        },
        rx,
    ))
}

/// Geçmiş sayfasında seçilen kaydın zaman aralığıyla kesişen `RosOlayi` kayıtlarını seçer.
pub fn ana_uyan_ros_olaylari<'a>(
    olaylar: &'a [RosOlayi],
    secilen: &Kayit,
) -> Vec<&'a RosOlayi> {
    let kayit_bas = secilen.baslangic_ms();
    let kayit_son = secilen.zaman_ms;
    olaylar
        .iter()
        .filter(|o| o.dusus.baslangic_ms <= kayit_son && o.dusus.bitis_ms >= kayit_bas)
        .collect()
}

/// Eşlik eden durum türü için düz kullanıcı cümlesi (`_` kolu olmadan).
pub fn eslik_turu_cumlesi(tur: EslikTuru, program: Option<&str>, m: &'static Metin) -> String {
    match tur {
        EslikTuru::IsiKismasi => m.gecmis_robot_eslik_isi.to_owned(),
        EslikTuru::CpuDoygunlugu => match program.map(str::trim).filter(|s| !s.is_empty()) {
            Some(p) => doldur(m.gecmis_robot_eslik_cpu_prog, &[("program", p)]),
            None => m.gecmis_robot_eslik_cpu.to_owned(),
        },
        EslikTuru::BellekBeklemesi => m.gecmis_robot_eslik_bellek.to_owned(),
        EslikTuru::DiskBeklemesi => m.gecmis_robot_eslik_disk.to_owned(),
    }
}

/// Eşlik eden durumun kanıt özetini (en çok 3 ölçü + süre) üretir.
pub fn eslik_kanit_metni(durum: &EslikEdenDurum, dil: Dil, m: &'static Metin) -> String {
    let mut parcalar: Vec<String> = durum
        .kanit
        .iter()
        .take(3)
        .map(|k| olcu_bicimle(*k, dil, m))
        .collect();
    if durum.sure_sn.is_finite() && durum.sure_sn >= 1.0 {
        parcalar.push(sure(durum.sure_sn.round() as u64, dil));
    }
    parcalar.join(", ")
}

pub fn simdi_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod testler {
    use super::*;
    use ortak::metin::metin;
    use ortak::teshis::ros::HizDususu;
    use robotik::Dusus;

    #[test]
    fn tum_durum_hata_olcum_yas_ve_red_iki_dilde_bos_olmaz() {
        let tr = metin(Dil::Tr);
        let en = metin(Dil::En);
        let dusuk_izlenen = vec![Izlenen {
            topic: "/robot/tarama".to_owned(),
            dususler: vec![Dusus {
                baslangic_ms: 1000,
                bitis_ms: 8000,
                suruyor: true,
                beklenen_hz: 10.0,
                en_dusuk_hz: 5.0,
            }],
            ..Default::default()
        }];

        let durumlar = [
            KopruDurumu::Kapali,
            KopruDurumu::RosYok,
            KopruDurumu::KopruYok,
            KopruDurumu::Basliyor,
            KopruDurumu::Calisiyor,
            KopruDurumu::RoscoreYok,
            KopruDurumu::SurumUyusmuyor { gelen: 2 },
            KopruDurumu::Hata {
                neden: HataNedeni::Baslatilamadi,
                sonraki_deneme_ms: Some(15_000),
            },
            KopruDurumu::Hata {
                neden: HataNedeni::RosBaslamadi,
                sonraki_deneme_ms: None,
            },
            KopruDurumu::Hata {
                neden: HataNedeni::Kapandi { kod: Some(4) },
                sonraki_deneme_ms: Some(12_000),
            },
            KopruDurumu::Hata {
                neden: HataNedeni::Kapandi { kod: None },
                sonraki_deneme_ms: None,
            },
            KopruDurumu::Hata {
                neden: HataNedeni::Dondu,
                sonraki_deneme_ms: Some(11_000),
            },
        ];
        for d in &durumlar {
            let tr_o = kopru_durum_ozeti(d, &[], 10_000, tr);
            let en_o = kopru_durum_ozeti(d, &[], 10_000, en);
            assert!(!tr_o.cumle.trim().is_empty() && !tr_o.rozet.trim().is_empty());
            assert!(!en_o.cumle.trim().is_empty() && !en_o.rozet.trim().is_empty());
        }

        // Çalışıyor + düşük hızlı topic uyarısı
        let tr_d = kopru_durum_ozeti(&KopruDurumu::Calisiyor, &dusuk_izlenen, 10_000, tr);
        assert_eq!(tr_d.onem, Durum::Uyari);
        assert!(tr_d.cumle.contains('1'));
        assert!(kopru_durum_ozeti(&KopruDurumu::KopruYok, &[], 0, tr)
            .cumle
            .contains("sysblackbox-ros"));

        let olcumler = [
            OlcumDurumu::Olculuyor,
            OlcumDurumu::MesajYok,
            OlcumDurumu::Bekliyor,
            OlcumDurumu::YayinciYok,
            OlcumDurumu::TurBulunamadi,
            OlcumDurumu::QosUyumsuz,
            OlcumDurumu::AboneOlunamadi,
            OlcumDurumu::Bilinmiyor,
        ];
        for o in olcumler {
            assert!(!olcum_durumu_metni(o, tr).trim().is_empty());
            assert!(!olcum_durumu_metni(o, en).trim().is_empty());
        }

        let yaslar = [
            YasDurumu::Tamam,
            YasDurumu::BaslikYok,
            YasDurumu::DamgaBos,
            YasDurumu::SaatUyumsuz,
            YasDurumu::SimSaati,
            YasDurumu::Bilinmiyor,
        ];
        for y in yaslar {
            assert!(!yas_durumu_metni(y, tr).trim().is_empty());
            assert!(!yas_durumu_metni(y, en).trim().is_empty());
        }

        let redler = [
            RedNedeni::BozukJson,
            RedNedeni::SatirCokUzun,
            RedNedeni::BilinmeyenKomut,
            RedNedeni::GecersizTopic,
            RedNedeni::SinirDolu,
            RedNedeni::Izlenmiyor,
            RedNedeni::Bilinmiyor,
        ];
        for r in redler {
            assert!(!red_nedeni_metni(r, tr).trim().is_empty());
            assert!(!red_nedeni_metni(r, en).trim().is_empty());
        }

        for e in [
            EslikTuru::IsiKismasi,
            EslikTuru::CpuDoygunlugu,
            EslikTuru::BellekBeklemesi,
            EslikTuru::DiskBeklemesi,
        ] {
            assert!(!eslik_turu_cumlesi(e, Some("rustc"), tr).trim().is_empty());
            assert!(!eslik_turu_cumlesi(e, None, en).trim().is_empty());
        }
    }

    #[test]
    fn komut_guvenligi_yalniz_gecerli_adlari_kabul_eder() {
        assert_eq!(
            node_bilgi_komutu("/robot/lidar", false).as_deref(),
            Some("ros2 node info /robot/lidar")
        );
        assert_eq!(
            node_bilgi_komutu("/robot/lidar", true).as_deref(),
            Some("rosnode info /robot/lidar")
        );
        assert_eq!(
            topic_hz_komutu("/robot/tarama_1", false).as_deref(),
            Some("ros2 topic hz /robot/tarama_1")
        );
        assert_eq!(
            topic_hz_komutu("/robot/tarama_1", true).as_deref(),
            Some("rostopic hz /robot/tarama_1")
        );

        let tehlikeliler = [
            "/robot/a b",
            "/robot/a;rm -rf /",
            "/robot/$(id)",
            "/robot/`whoami`",
            "/robot/a\nreboot",
            "/robot/a'b",
            "/robot/a\"b",
            "/robot/a|cat",
            "robot/a",
            "/",
            "",
        ];
        for ad in tehlikeliler {
            assert!(node_bilgi_komutu(ad, false).is_none(), "{ad}");
            assert!(node_bilgi_komutu(ad, true).is_none(), "{ad}");
            assert!(topic_hz_komutu(ad, false).is_none(), "{ad}");
            assert!(topic_hz_komutu(ad, true).is_none(), "{ad}");
        }
    }

    #[test]
    fn izleme_siniri_sekizde_dolar() {
        assert!(!izleme_siniri_dolu_mu(0));
        assert!(!izleme_siniri_dolu_mu(7));
        assert!(izleme_siniri_dolu_mu(8));
        assert!(izleme_siniri_dolu_mu(9));
    }

    #[test]
    fn surec_eslesmesi_baslangic_zamani_tutmazsa_deger_vermez() {
        let mut harita = HashMap::new();
        let kaynak = SurecKaynak {
            cpu_yuzde: 12.5,
            ram_bayt: 64 * 1024 * 1024,
        };
        harita.insert((4321, 999_000), kaynak);

        assert_eq!(surec_kaynak_esle(Some(4321), Some(999_000), &harita), Some(kaynak));
        // PID aynı ama başlangıç zamanı farklı (PID yeniden kullanılmış): değer gösterilmez.
        assert_eq!(surec_kaynak_esle(Some(4321), Some(111_000), &harita), None);
        assert_eq!(surec_kaynak_esle(Some(4321), None, &harita), None);
        assert_eq!(surec_kaynak_esle(None, Some(999_000), &harita), None);
    }

    #[test]
    fn gecmiste_o_ani_kapsayan_ros_olaylari_secilir() {
        let olay = |bas: u64, bit: u64, topic: &str| RosOlayi {
            dusus: HizDususu {
                topic: topic.to_owned(),
                baslangic_ms: bas,
                bitis_ms: bit,
                suruyor: false,
                beklenen_hz: 10.0,
                en_dusuk_hz: 5.0,
            },
            eslik_edenler: Vec::new(),
        };
        let olaylar = vec![
            olay(100_000, 130_000, "/a"),
            olay(200_000, 260_000, "/b"),
            olay(400_000, 450_000, "/c"),
        ];

        // 220..230 sn kaydı yalnız /b ile kesişir
        let k1 = Kayit {
            zaman_ms: 230_000,
            sure_ms: 10_000,
            ..Default::default()
        };
        let sec1: Vec<&str> = ana_uyan_ros_olaylari(&olaylar, &k1)
            .into_iter()
            .map(|o| o.dusus.topic.as_str())
            .collect();
        assert_eq!(sec1, vec!["/b"]);

        // 150..160 sn kaydı hiçbiriyle kesişmez
        let k2 = Kayit {
            zaman_ms: 160_000,
            sure_ms: 10_000,
            ..Default::default()
        };
        assert!(ana_uyan_ros_olaylari(&olaylar, &k2).is_empty());

        // Uzun özet kaydı (0..300 sn) /a ve /b'yi kapsar
        let k3 = Kayit {
            zaman_ms: 300_000,
            sure_ms: 300_000,
            ..Default::default()
        };
        let sec3: Vec<&str> = ana_uyan_ros_olaylari(&olaylar, &k3)
            .into_iter()
            .map(|o| o.dusus.topic.as_str())
            .collect();
        assert_eq!(sec3, vec!["/a", "/b"]);
    }

    #[test]
    fn noktalar_none_ve_boslukta_bolunur() {
        let noktalar = vec![
            Nokta { zaman_ms: 1_000, hz: Some(10.0), yas_ms: Some(4.0) },
            Nokta { zaman_ms: 2_000, hz: Some(9.5), yas_ms: None },
            Nokta { zaman_ms: 3_000, hz: None, yas_ms: Some(5.0) },
            Nokta { zaman_ms: 4_000, hz: Some(10.0), yas_ms: Some(6.0) },
            // 30 sn boşluk
            Nokta { zaman_ms: 34_000, hz: Some(10.0), yas_ms: Some(7.0) },
        ];
        let hz_parca = noktalardan_zaman_parcalari(&noktalar, |n| n.hz);
        assert_eq!(hz_parca.len(), 3);
        assert_eq!(hz_parca[0].len(), 2);
        assert_eq!(hz_parca[1].len(), 1);
        assert_eq!(hz_parca[2].len(), 1);

        let yas_parca = noktalardan_zaman_parcalari(&noktalar, |n| n.yas_ms);
        assert_eq!(yas_parca.len(), 3);
        assert_eq!(yas_parca[0].len(), 1);
        assert_eq!(yas_parca[1].len(), 2);
        assert_eq!(yas_parca[2].len(), 1);
    }

    #[test]
    fn kaybolanlar_geri_geleni_dusurur_ve_gizliyi_suzer() {
        let dugum = |ad: &str, uzay: &str, durum: DugumDurumu| Dugum {
            ad: ad.to_owned(),
            uzay: uzay.to_owned(),
            durum,
            ..Default::default()
        };
        let kaybolan = |tam: &str, zaman_ms: u64| Kaybolan {
            dugum: tam.to_owned(),
            zaman_ms,
        };

        let dugumler = vec![
            dugum("lidar", "/robot", DugumDurumu::Var),
            dugum("eski", "/robot", DugumDurumu::Kayboldu),
        ];
        let kaybolanlar = vec![
            kaybolan("/robot/lidar", 1_000),
            kaybolan("/_ros2cli_1234", 2_000),
            kaybolan("/robot/_gizli_dugum", 3_000),
            kaybolan("/robot/eski", 4_000),
            kaybolan("/kamera", 5_000),
        ];

        // Gizliler kapalı: geri gelen /robot/lidar düşer, /_ olanlar gizlenir; en yenisi önde.
        let gizlisiz: Vec<&str> = gorunur_kaybolanlar(&kaybolanlar, &dugumler, false)
            .into_iter()
            .map(|k| k.dugum.as_str())
            .collect();
        assert_eq!(gizlisiz, vec!["/kamera", "/robot/eski"]);

        // Gizliler açık: /_ olanlar görünür, geri gelen /robot/lidar yine de düşer.
        let gizlili: Vec<&str> = gorunur_kaybolanlar(&kaybolanlar, &dugumler, true)
            .into_iter()
            .map(|k| k.dugum.as_str())
            .collect();
        assert_eq!(
            gizlili,
            vec!["/kamera", "/robot/eski", "/robot/_gizli_dugum", "/_ros2cli_1234"]
        );
    }

    #[test]
    fn kopru_cpu_tum_islemciye_cevrilir_ve_bilinmiyorsa_gosterilmez() {
        let y = kopru_cpu_tum_islemci(40.0, Some(8)).unwrap();
        assert!((y - 5.0).abs() < 0.01);
        assert_eq!(kopru_cpu_tum_islemci(40.0, Some(0)), None);
        assert_eq!(kopru_cpu_tum_islemci(40.0, None), None);
        assert_eq!(kopru_cpu_tum_islemci(f64::NAN, Some(8)), None);
        assert_eq!(kopru_cpu_tum_islemci(-1.0, Some(8)), None);

        let normal = kopru_yuku_metni(80.0, 64 * 1024 * 1024, Some(8), Dil::En);
        assert!(normal.contains("10.0%") && normal.contains("·"), "{normal}");

        let cekirdeksiz = kopru_yuku_metni(80.0, 64 * 1024 * 1024, None, Dil::En);
        assert!(!cekirdeksiz.contains('%') && !cekirdeksiz.contains('·'), "{cekirdeksiz}");
    }

    #[test]
    fn beklenen_hiz_metni_verilen_ve_ogrenilen_kaynagi_ayirir() {
        let verilen = BeklenenHiz {
            hz: 10.0,
            kaynak: HizKaynagi::Verilen,
        };
        let ogrenilen = BeklenenHiz {
            hz: 10.0,
            kaynak: HizKaynagi::Ogrenilen,
        };
        for dil in [Dil::Tr, Dil::En] {
            let m = metin(dil);
            let v = beklenen_hiz_metni(verilen, dil, m);
            let o = beklenen_hiz_metni(ogrenilen, dil, m);
            assert_ne!(v, o, "{dil:?} iki kaynak ayrı metin üretmeli");
            assert!(v.contains("10") && !v.contains('{'), "{v}");
            assert!(o.contains("10") && !o.contains('{'), "{o}");
        }
    }
}
