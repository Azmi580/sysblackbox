//! Oyun sayfası arka plan iş parçacığı:
//! MangoHud sürüm kontrolü, 500 ms `Izleyici::yokla` döngüsü, sınırlı canlı tampon,
//! saniyede en çok 1 istatistik/grafik hesabı, kara kutu eşleştirmeli oyun raporu,
//! güvenli klasör oluşturma (0700) ve `*.csv` silme.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ortak::ayar::Ayar;
use ortak::kayit::{kayit_klasoru, oku as kara_kutu_oku, Katman};
use ortak::metin::{doldur, Metin};
use oyun::istatistik::{istatistik, takilmalar, Istatistik, TakilmaAyari};
use oyun::izleyici::{kayit_oku, Durum as IzleyiciDurumu, Izleyici, Sinir};
use oyun::rapor::rapor;
use oyun::yonerge::{mangohud_durumu, Baslatma, MangoHud};

use crate::oyun_durum::{
    grafik_serileri_hazirla, kayitlari_say, kayitlari_sil, kayittan_sistem_ornegi, klasor_hazirla,
    oyun_kayit_klasoru, rapor_ayari_olustur, yol_hatasi_metni, CanliGrafikVeri, CanliOrnekTamponu,
    CanliOyunOzeti, HazirOyunRaporu, KayitOzeti, EN_COK_CANLI_ORNEK, GRAFIK_PENCERE_NS,
    GRAFIK_SUTUN, KAYIT_GECIKME_SN,
};

const YOKLAMA_ARALIGI: Duration = Duration::from_millis(500);
const ISTATISTIK_ARALIGI: Duration = Duration::from_secs(1);
/// Rapor eksik ölçümle hazırlandıysa kara kutuya bakma sıklığı.
const OLCUM_BAKMA_ARALIGI: Duration = Duration::from_secs(10);

/// Hazırlanan raporun kaydı ve beklediği ölçümler. Ajan kara kutuyu toplu yazar; oyun bittiğinde son
/// dakikanın ölçümleri henüz diskte değildir.
struct RaporTakibi {
    yol: PathBuf,
    /// Üst kart rapordaki sayılarla aynı olsun diye.
    ozet: Option<(Istatistik, usize)>,
    bekleme: Option<Bekleme>,
}

struct Bekleme {
    bitis_ms: u64,
    sonraki: Instant,
    son: Instant,
}

impl RaporTakibi {
    fn yeni(yol: &Path, hazir: Option<&HazirOyunRaporu>, ayar: &Ayar, kara_kutu: Option<&Path>, simdi: Instant) -> Self {
        let k = &ayar.kara_kutu;
        let pay = Duration::from_secs(k.yazma_araligi_sn + k.ayrinti_araligi_sn + 5);
        let bekleme = hazir
            .filter(|_| k.acik)
            .and_then(|h| h.rapor.oturum.bitis_ms)
            // Çoktan bitmiş oyunun ölçümü varsa zaten diskte.
            .filter(|b| simdi_ms().saturating_sub(*b) < pay.as_millis() as u64)
            .filter(|b| !kara_kutu.is_some_and(|k| olcum_geldi(k, *b)))
            .map(|bitis_ms| Bekleme { bitis_ms, sonraki: simdi + OLCUM_BAKMA_ARALIGI, son: simdi + pay });
        Self {
            yol: yol.to_owned(),
            ozet: hazir.map(|h| (h.rapor.istatistik.clone(), h.rapor.takilmalar.len())),
            bekleme,
        }
    }

    /// Beklenen ölçümler geldiyse ya da süre dolduysa bir kez `true`.
    fn yenilenmeli(&mut self, kara_kutu: Option<&Path>, simdi: Instant) -> bool {
        let Some(b) = self.bekleme.as_mut().filter(|b| simdi >= b.sonraki) else { return false };
        b.sonraki = simdi + OLCUM_BAKMA_ARALIGI;
        let tamam = simdi >= b.son || kara_kutu.is_some_and(|k| olcum_geldi(k, b.bitis_ms));
        if tamam {
            self.bekleme = None;
        }
        tamam
    }
}

fn olcum_geldi(kara_kutu: &Path, bitis_ms: u64) -> bool {
    !kara_kutu_oku(kara_kutu, Katman::Ayrinti, bitis_ms, u64::MAX).is_empty()
}

fn simdi_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub enum OyunKomutu {
    Gorunur(bool),
    YenidenBak,
    KomutHazirla { steam: bool },
    KayitlariSil,
    Kapat,
}

pub enum OyunOlayi {
    MangoHudDurumu(MangoHud),
    Canli(CanliOyunOzeti),
    RaporHazir(Option<HazirOyunRaporu>),
    KayitOzeti(KayitOzeti),
    KomutSonucu(Result<String, String>),
    SilmeSonucu(Result<usize, String>),
}

pub struct OyunArkaPlanKolu {
    komut_tx: SyncSender<OyunKomutu>,
    uyandir: Arc<(Mutex<bool>, Condvar)>,
}

impl OyunArkaPlanKolu {
    pub fn gonder(&self, komut: OyunKomutu) {
        let _ = self.komut_tx.try_send(komut);
        let mut u = self.uyandir.0.lock().unwrap_or_else(|e| e.into_inner());
        *u = true;
        self.uyandir.1.notify_one();
    }
}

pub fn baslat(
    ayar: Ayar,
    m: &'static Metin,
) -> Result<(OyunArkaPlanKolu, Receiver<OyunOlayi>), String> {
    let (komut_tx, komut_rx) = mpsc::sync_channel::<OyunKomutu>(16);
    let (olay_tx, olay_rx) = mpsc::sync_channel::<OyunOlayi>(16);
    let uyandir = Arc::new((Mutex::new(false), Condvar::new()));
    let u_k = uyandir.clone();

    thread::Builder::new()
        .name("oyun-izleyici".to_owned())
        .spawn(move || {
            let mut gorunur = false;
            let mut izleyici: Option<Izleyici> = None;
            let mut tampon = CanliOrnekTamponu::yeni(EN_COK_CANLI_ORNEK);
            let mut son_durum = IzleyiciDurumu::KayitYok;
            let mut son_oyun: Option<String> = None;
            let mut takip: Option<RaporTakibi> = None;
            let kara_kutu = kayit_klasoru();
            let mut son_hesap: Option<Instant> = None;
            let mut degisti = false;

            // Açılışta bir kez MangoHud durumu ve mevcut kayıt/son rapor kontrol edilir.
            let mh = mangohud_durumu();
            if !olay_gonder(&olay_tx, OyunOlayi::MangoHudDurumu(mh)) {
                return;
            }
            if let Some(klasor) = oyun_kayit_klasoru() {
                if !olay_gonder(&olay_tx, OyunOlayi::KayitOzeti(kayitlari_say(&klasor))) {
                    return;
                }
                if klasor.is_dir() {
                    let mut ilk_izleyici = Izleyici::yeni(&klasor, Sinir::default());
                    if let Ok(y) = ilk_izleyici.yokla() {
                        if matches!(y.durum, IzleyiciDurumu::Bitti) {
                            if let Some(ref yol) = y.dosya {
                                if let Some(hazir) = rapor_hazirla(yol, &ayar, kara_kutu.as_deref()) {
                                    takip = Some(RaporTakibi::yeni(yol, Some(&hazir), &ayar, kara_kutu.as_deref(), Instant::now()));
                                    let _ = olay_gonder(&olay_tx, OyunOlayi::RaporHazir(Some(hazir)));
                                }
                            }
                        }
                    }
                    // Raporun yanında üst kart ve grafik de dolsun diye kayıt izleyicide baştan okunur.
                    izleyici = Some(Izleyici::yeni(&klasor, Sinir::default()));
                }
            }

            loop {
                // Önce bekleyen komutları tüket
                loop {
                    match komut_rx.try_recv() {
                        Ok(OyunKomutu::Kapat) => return,
                        Ok(OyunKomutu::Gorunur(g)) => {
                            gorunur = g;
                            if gorunur {
                                if let Some(klasor) = oyun_kayit_klasoru() {
                                    let _ = olay_gonder(
                                        &olay_tx,
                                        OyunOlayi::KayitOzeti(kayitlari_say(&klasor)),
                                    );
                                    if izleyici.is_none() && klasor.is_dir() {
                                        izleyici = Some(Izleyici::yeni(&klasor, Sinir::default()));
                                    }
                                }
                                degisti = true;
                            }
                        }
                        Ok(OyunKomutu::YenidenBak) => {
                            let mh = mangohud_durumu();
                            if !olay_gonder(&olay_tx, OyunOlayi::MangoHudDurumu(mh)) {
                                return;
                            }
                        }
                        Ok(OyunKomutu::KomutHazirla { steam }) => {
                            let sonuc = komut_hazirla(steam, m);
                            if sonuc.is_ok() {
                                if let Some(klasor) = oyun_kayit_klasoru() {
                                    if izleyici.is_none() && klasor.is_dir() {
                                        izleyici = Some(Izleyici::yeni(&klasor, Sinir::default()));
                                    }
                                }
                            }
                            if !olay_gonder(&olay_tx, OyunOlayi::KomutSonucu(sonuc)) {
                                return;
                            }
                        }
                        Ok(OyunKomutu::KayitlariSil) => {
                            let sonuc = match oyun_kayit_klasoru() {
                                Some(klasor) => match kayitlari_sil(&klasor) {
                                    Ok(n) => {
                                        tampon.temizle();
                                        son_durum = IzleyiciDurumu::KayitYok;
                                        son_oyun = None;
                                        takip = None;
                                        izleyici = Some(Izleyici::yeni(&klasor, Sinir::default()));
                                        let _ = olay_gonder(
                                            &olay_tx,
                                            OyunOlayi::KayitOzeti(kayitlari_say(&klasor)),
                                        );
                                        let _ =
                                            olay_gonder(&olay_tx, OyunOlayi::RaporHazir(None));
                                        let _ = olay_gonder(
                                            &olay_tx,
                                            OyunOlayi::Canli(CanliOyunOzeti {
                                                durum: IzleyiciDurumu::KayitYok,
                                                oyun_adi: None,
                                                anlik_fps: None,
                                                istatistik: None,
                                                takilma_sayisi: 0,
                                                grafik: CanliGrafikVeri::default(),
                                            }),
                                        );
                                        Ok(n)
                                    }
                                    Err(e) => Err(doldur(
                                        m.oyun_sil_hata,
                                        &[("hata", &e.to_string())],
                                    )),
                                },
                                None => Err(doldur(
                                    m.oyun_sil_hata,
                                    &[("hata", m.oyun_yol_mutlak_degil)],
                                )),
                            };
                            if !olay_gonder(&olay_tx, OyunOlayi::SilmeSonucu(sonuc)) {
                                return;
                            }
                        }
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => return,
                    }
                }

                if !gorunur {
                    let mut u = u_k.0.lock().unwrap_or_else(|e| e.into_inner());
                    while !*u {
                        u = u_k.1.wait(u).unwrap_or_else(|e| e.into_inner());
                    }
                    *u = false;
                    continue;
                }

                // Sayfa görünürken klasörü izle (klasör sonradan oluşturulmuş olabilir)
                if izleyici.is_none() {
                    if let Some(klasor) = oyun_kayit_klasoru() {
                        if klasor.is_dir() {
                            izleyici = Some(Izleyici::yeni(&klasor, Sinir::default()));
                        }
                    }
                }

                let mut devami_var = false;
                let mut hemen_gonder = false;
                if let Some(ref mut iz) = izleyici {
                    match iz.yokla() {
                        Ok(y) => {
                            if y.yeni_kayit {
                                tampon.temizle();
                                degisti = true;
                                if let Some(klasor) = oyun_kayit_klasoru() {
                                    let _ = olay_gonder(
                                        &olay_tx,
                                        OyunOlayi::KayitOzeti(kayitlari_say(&klasor)),
                                    );
                                }
                            }
                            if !y.ornekler.is_empty() {
                                tampon.ekle_dilim(&y.ornekler);
                                degisti = true;
                            }
                            let bitti = y.durum == IzleyiciDurumu::Bitti;
                            if y.durum != son_durum || y.oyun != son_oyun {
                                // Son kareler için saniyelik hesap sınırı beklenmez.
                                hemen_gonder = bitti;
                                son_durum = y.durum;
                                son_oyun = y.oyun.clone();
                                degisti = true;
                            }
                            devami_var = y.devami_var;
                            // Bitti sanılan ya da duraklayan oyun sürüyor: bitince rapor yeniden hazırlanır.
                            if !bitti || takip.as_ref().is_some_and(|t| Some(&t.yol) != y.dosya.as_ref()) {
                                takip = None;
                            }

                            // Oyun bittiğinde raporu arka planda kara kutuyla eşleştirip hazırla;
                            // üst kartın rapordaki sayılarla birebir tutması için son özeti hemen yolla.
                            if bitti && !y.devami_var {
                                if let Some(ref yol) = y.dosya {
                                    let simdi = Instant::now();
                                    let gerekli = match takip.as_mut() {
                                        Some(t) => t.yenilenmeli(kara_kutu.as_deref(), simdi),
                                        None => true,
                                    };
                                    if gerekli {
                                        let yenileme = takip.is_some();
                                        let hazir = rapor_hazirla(yol, &ayar, kara_kutu.as_deref());
                                        let mut t = RaporTakibi::yeni(yol, hazir.as_ref(), &ayar, kara_kutu.as_deref(), simdi);
                                        if yenileme {
                                            t.bekleme = None;
                                        }
                                        takip = Some(t);
                                        hemen_gonder = true;
                                        degisti = true;
                                        let _ = olay_gonder(
                                            &olay_tx,
                                            OyunOlayi::RaporHazir(hazir),
                                        );
                                        if let Some(klasor) = oyun_kayit_klasoru() {
                                            let _ = olay_gonder(
                                                &olay_tx,
                                                OyunOlayi::KayitOzeti(kayitlari_say(&klasor)),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        Err(_) => {
                            izleyici = None;
                        }
                    }
                }

                // Canlıyken saniyede en çok bir kez; kayıt bittiğinde son karelerle hemen hesaplanır.
                let zaman_uygun =
                    hemen_gonder || son_hesap.is_none_or(|t| t.elapsed() >= ISTATISTIK_ARALIGI);
                if degisti && !devami_var && zaman_uygun {
                    degisti = false;
                    son_hesap = Some(Instant::now());
                    let dilim = tampon.dilim();
                    let (ist, tak) = match takip.as_ref().and_then(|t| t.ozet.clone()) {
                        Some((r_ist, r_tak)) => (Some(r_ist), r_tak),
                        None => (
                            istatistik(dilim),
                            takilmalar(dilim, &TakilmaAyari::default()).len(),
                        ),
                    };
                    let grafik = grafik_serileri_hazirla(dilim, GRAFIK_PENCERE_NS, GRAFIK_SUTUN);
                    let anlik_fps = tampon.anlik_fps();
                    let ozet = CanliOyunOzeti {
                        durum: son_durum,
                        oyun_adi: son_oyun.clone(),
                        anlik_fps,
                        istatistik: ist,
                        takilma_sayisi: tak,
                        grafik,
                    };
                    if matches!(
                        olay_tx.try_send(OyunOlayi::Canli(ozet)),
                        Err(TrySendError::Disconnected(_))
                    ) {
                        return;
                    }
                }

                if devami_var {
                    continue;
                }

                let mut u = u_k.0.lock().unwrap_or_else(|e| e.into_inner());
                if !*u {
                    let (yeni_u, _) = u_k
                        .1
                        .wait_timeout(u, YOKLAMA_ARALIGI)
                        .unwrap_or_else(|e| e.into_inner());
                    u = yeni_u;
                }
                *u = false;
            }
        })
        .map_err(|e| e.to_string())?;

    Ok((OyunArkaPlanKolu { komut_tx, uyandir }, olay_rx))
}

fn olay_gonder(tx: &SyncSender<OyunOlayi>, olay: OyunOlayi) -> bool {
    tx.send(olay).is_ok()
}

fn komut_hazirla(steam: bool, m: &'static Metin) -> Result<String, String> {
    let klasor = oyun_kayit_klasoru().ok_or_else(|| m.oyun_yol_mutlak_degil.to_owned())?;
    klasor_hazirla(&klasor).map_err(|h| h.metin(m))?;
    let baslatma = Baslatma::yeni(&klasor, KAYIT_GECIKME_SN)
        .map_err(|h| yol_hatasi_metni(h, m).to_owned())?;
    if steam {
        baslatma
            .steam()
            .ok_or_else(|| m.oyun_steam_yuzde_neden.to_owned())
    } else {
        Ok(baslatma.kabuk(&[]))
    }
}

fn rapor_hazirla(yol: &Path, ayar: &Ayar, kara_kutu: Option<&Path>) -> Option<HazirOyunRaporu> {
    let kayit = kayit_oku(yol, &Sinir::default()).ok()?;
    let r_ayar = rapor_ayari_olustur(ayar.kara_kutu.ayrinti_araligi_sn);
    let mut sistem = Vec::new();
    let mut sistem_kaydi_var = false;

    if ayar.kara_kutu.acik {
        if let (Some(kk_klasor), Some(oturum)) = (
            kara_kutu,
            oyun::rapor::oturum(&kayit.ornekler, kayit.baslangic_ms),
        ) {
            if let (Some(bas), Some(son)) = (oturum.baslangic_ms, oturum.bitis_ms) {
                let genis_bas = bas.saturating_sub(r_ayar.eslesme_ms);
                let genis_son = son.saturating_add(r_ayar.eslesme_ms);
                let kayitlar = kara_kutu_oku(kk_klasor, Katman::Ayrinti, genis_bas, genis_son);
                if !kayitlar.is_empty() {
                    sistem_kaydi_var = true;
                    sistem = kayitlar.iter().map(kayittan_sistem_ornegi).collect();
                }
            }
        }
    }

    let r = rapor(&kayit, &sistem, &r_ayar)?;
    Some(HazirOyunRaporu {
        rapor: r,
        sistem_kaydi_var,
    })
}

#[cfg(test)]
mod testler {
    use super::*;
    use ortak::kayit::{dosya_adi, Deger, Kayit};
    use std::fs;

    fn gecici(ad: &str) -> PathBuf {
        let k = std::env::temp_dir().join(format!("sbb-oyun-arka-{ad}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&k);
        fs::create_dir_all(&k).unwrap();
        k
    }

    /// 10 saniye, 100 FPS, ortada 200 ms'lik takılma. Dosya şimdi yazılmış görünür.
    fn kayit_yaz(klasor: &Path) -> PathBuf {
        let mut metin = String::from("fps,frametime,elapsed\n");
        let mut gecen = 0_u64;
        for i in 0..1000 {
            let ms = if i == 500 { 200 } else { 10 };
            gecen += ms * 1_000_000;
            metin += &format!("{},{ms},{gecen}\n", 1000.0 / ms as f64);
        }
        let yol = klasor.join("oyun_2026-01-02_10-00-00.csv");
        fs::write(&yol, metin).unwrap();
        yol
    }

    fn olcum_yaz(kara_kutu: &Path, zaman_ms: u64) {
        let k = Kayit { zaman_ms, sure_ms: 10_000, cpu: Some(Deger::tek(50.0)), ..Default::default() };
        let satir = serde_json::to_string(&k).unwrap() + "\n";
        fs::write(kara_kutu.join(dosya_adi(Katman::Ayrinti, 1)), satir).unwrap();
    }

    #[test]
    fn rapor_olcumler_gelince_bir_kez_yenilenir() {
        let k = gecici("takip");
        let yol = kayit_yaz(&k);
        let ayar = Ayar::metinden("");
        let bas = Instant::now();
        let sn = Duration::from_secs;
        let hazir = rapor_hazirla(&yol, &ayar, Some(&k)).unwrap();
        assert!(!hazir.sistem_kaydi_var);
        let bitis = hazir.rapor.oturum.bitis_ms.unwrap();
        let takip = || RaporTakibi::yeni(&yol, Some(&hazir), &ayar, Some(&k), bas);

        let mut t = takip();
        assert_eq!(t.ozet.as_ref().unwrap().1, 1);
        assert!(!t.yenilenmeli(Some(&k), bas + sn(11)));
        // Oyun bitmeden önceki ölçüm yetmez, sonrası yeter.
        olcum_yaz(&k, bitis - 5000);
        assert!(!t.yenilenmeli(Some(&k), bas + sn(22)));
        olcum_yaz(&k, bitis + 3000);
        assert!(!t.yenilenmeli(Some(&k), bas + sn(23)), "her yoklamada diske bakılmaz");
        assert!(t.yenilenmeli(Some(&k), bas + sn(33)));
        assert!(!t.yenilenmeli(Some(&k), bas + sn(500)));
        assert!(rapor_hazirla(&yol, &ayar, Some(&k)).unwrap().sistem_kaydi_var);

        // Ölçümler baştan varsa ya da kara kutu kapalıysa beklenmez.
        assert!(takip().bekleme.is_none());
        fs::remove_file(k.join(dosya_adi(Katman::Ayrinti, 1))).unwrap();
        let kapali = Ayar::metinden("kara_kutu: {acik: false}");
        assert!(RaporTakibi::yeni(&yol, Some(&hazir), &kapali, Some(&k), bas).bekleme.is_none());
        // Hiç gelmezse süre dolunca son kez denenir.
        let mut t = takip();
        assert!(!t.yenilenmeli(Some(&k), bas + sn(30)));
        assert!(t.yenilenmeli(Some(&k), bas + sn(3600)));
        assert!(!t.yenilenmeli(Some(&k), bas + sn(7200)));
        let _ = fs::remove_dir_all(&k);
    }

    /// Kayıt klasörü ortam değişkeninden okunduğundan ayrı süreçte sınanır.
    #[test]
    fn acilista_ust_kart_ve_rapor_ayni_sayilarla_dolar() {
        const BAYRAK: &str = "SBB_OYUN_ACILIS_TESTI";
        if std::env::var_os(BAYRAK).is_none() {
            let k = gecici("acilis");
            let oyun = k.join("sysblackbox/oyun");
            fs::create_dir_all(&oyun).unwrap();
            let yol = kayit_yaz(&oyun);
            let eski = SystemTime::now() - Duration::from_secs(3600);
            fs::File::options().write(true).open(yol).unwrap().set_modified(eski).unwrap();
            let cikti = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["acilista_ust_kart_ve_rapor_ayni_sayilarla_dolar", "--nocapture"])
                .env(BAYRAK, "1")
                .env("XDG_STATE_HOME", &k)
                .output()
                .unwrap();
            let _ = fs::remove_dir_all(&k);
            assert!(cikti.status.success(), "{}", String::from_utf8_lossy(&cikti.stderr));
            return;
        }
        let (kol, olaylar) = baslat(Ayar::metinden(""), ortak::metin::metin(ortak::metin::Dil::Tr)).unwrap();
        kol.gonder(OyunKomutu::Gorunur(true));
        let (mut rapor, mut canli) = (None, None);
        while canli.is_none() {
            match olaylar.recv_timeout(Duration::from_secs(20)).unwrap() {
                OyunOlayi::RaporHazir(r) => rapor = r,
                OyunOlayi::Canli(c) if c.durum == IzleyiciDurumu::Bitti => canli = Some(c),
                _ => {}
            }
        }
        kol.gonder(OyunKomutu::Kapat);
        let (rapor, canli) = (rapor.unwrap().rapor, canli.unwrap());
        assert_eq!(canli.istatistik.as_ref(), Some(&rapor.istatistik));
        assert_eq!(canli.takilma_sayisi, rapor.takilmalar.len());
        assert_eq!(canli.oyun_adi.as_deref(), Some("oyun"));
        assert!(canli.anlik_fps.is_some() && !canli.grafik.fps_noktalar.is_empty());
    }
}
