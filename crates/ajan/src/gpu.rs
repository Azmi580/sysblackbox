//! NVIDIA okuması ayrı iş parçacığında döner: PCIe sorgusu 40 ms beklettiği için ana döngüye girmez.
//!
//! NVML yaklaşık 25 MB bellek ister, tam okuma tek başına %1'e yakın CPU tüketir ve sık sorgu
//! dizüstünde GPU'yu uyanık tutabilir. Bu yüzden yalnız gereken kadar okunur.

use crate::ham::nvml::{GucDurumu, Nvml, Yukleme};
use ortak::ayar::KaraKutuAyari;
use ortak::olcum::{Gpu, GpuKisitlama};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Sürücü yanıt vermediyse ya da kart eksikse yeniden bakma aralığı.
const YENIDEN_DENEME: Duration = Duration::from_secs(60);
/// Kapanışta sürücü yanıt vermezse en çok bu kadar beklenir.
const KAPANIS_BEKLEMESI: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Derinlik {
    /// GPU değerini kimse göstermiyor; NVML açılmaz.
    Kapali,
    /// Üst bar için yalnız kullanım ve sıcaklık.
    Hafif,
    /// Üst bar ve kara kutu: ek olarak seyrek okunan güç ve kısıtlama.
    Kayit,
    /// Pencere bağlı; bütün alanlar.
    Tam,
}

impl Derinlik {
    /// Kara kutu tek başına NVML'i açtırmaz: üst barda gösterilmeyen kart yalnız pencere açıkken kaydedilir.
    pub fn sec(pencere_bagli: bool, ust_barda: bool, kayit: bool) -> Self {
        match (pencere_bagli, ust_barda, kayit) {
            (true, _, _) => Derinlik::Tam,
            (false, true, true) => Derinlik::Kayit,
            (false, true, false) => Derinlik::Hafif,
            (false, false, _) => Derinlik::Kapali,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Okuma {
    pub gpular: Vec<Gpu>,
    /// `gpular` ile aynı sırada.
    pub kisitlama: Vec<Option<GpuKisitlama>>,
}

#[derive(Default)]
enum Durum {
    /// Henüz okunmadı ya da okuma kapalı.
    #[default]
    Bilinmiyor,
    /// Sürücü şu an yok.
    Yok,
    Okundu(Instant, Okuma),
}

type SonOkuma = Arc<Mutex<Durum>>;

pub struct GpuOkuyucu {
    son: SonOkuma,
    aralik: Duration,
    derinlik: Derinlik,
    kanal: Option<Sender<Derinlik>>,
    is_parcacigi: Option<JoinHandle<()>>,
}

impl GpuOkuyucu {
    pub fn baslat(aralik: Duration, ayar: &KaraKutuAyari) -> Self {
        let son = SonOkuma::default();
        let (kanal, al) = channel();
        let hedef = son.clone();
        let guc = SeyrekGuc::yeni(ayar);
        let is_parcacigi =
            std::thread::Builder::new().name("gpu".into()).spawn(move || dongu(&hedef, aralik, guc, &al)).ok();
        GpuOkuyucu { son, aralik, derinlik: Derinlik::Kapali, kanal: Some(kanal), is_parcacigi }
    }

    /// Değişiklik hemen yeni bir okuma başlatır.
    pub fn derinlik_sec(&mut self, derinlik: Derinlik) {
        if derinlik != self.derinlik {
            self.derinlik = derinlik;
            if let Some(k) = &self.kanal {
                let _ = k.send(derinlik);
            }
        }
    }

    /// Son okuma. Sürücü takılıp değer eskirse boş döner; donmuş sayı gösterilmez.
    pub fn son(&self) -> Okuma {
        match &*self.son.lock().unwrap_or_else(|z| z.into_inner()) {
            Durum::Okundu(an, okuma) if an.elapsed() < self.aralik * 5 => okuma.clone(),
            _ => Okuma::default(),
        }
    }

    pub fn bilinmiyor(&self) -> bool {
        matches!(*self.son.lock().unwrap_or_else(|z| z.into_inner()), Durum::Bilinmiyor)
    }
}

impl Drop for GpuOkuyucu {
    fn drop(&mut self) {
        // Kanal kapanınca döngü biter.
        self.kanal = None;
        let Some(p) = self.is_parcacigi.take() else { return };
        let bitis = Instant::now() + KAPANIS_BEKLEMESI;
        while !p.is_finished() && Instant::now() < bitis {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Sürücü bağlantısı ve ne zaman yeniden kurulacağı.
struct Baglanti<S> {
    yukle: fn() -> Yukleme<S>,
    surucu: Option<S>,
    /// Bu andan sonra yeniden yüklenir; `None` ise gerek yok.
    deneme: Option<Instant>,
    /// Kütüphane yok; bir daha denenmez.
    hic_yok: bool,
}

impl<S> Baglanti<S> {
    fn yeni(yukle: fn() -> Yukleme<S>, simdi: Instant) -> Self {
        Baglanti { yukle, surucu: None, deneme: Some(simdi), hic_yok: false }
    }

    fn al(&mut self, simdi: Instant) -> Option<&S> {
        if !self.hic_yok && self.deneme.is_some_and(|d| d <= simdi) {
            // Eskisi yenisinden önce kapatılır.
            self.surucu = None;
            self.deneme = Some(simdi + YENIDEN_DENEME);
            match (self.yukle)() {
                Yukleme::Tamam { surucu, eksik } => {
                    self.surucu = Some(surucu);
                    self.deneme = self.deneme.filter(|_| eksik);
                }
                Yukleme::Baslamadi => {}
                Yukleme::Yok => self.hic_yok = true,
            }
        }
        self.surucu.as_ref()
    }

    /// Sürücüyü kapatır; sonraki `al` yeniden yükler.
    fn birak(&mut self, simdi: Instant) {
        self.surucu = None;
        self.deneme = Some(simdi);
    }
}

fn dongu(hedef: &Mutex<Durum>, aralik: Duration, mut guc: SeyrekGuc, al: &Receiver<Derinlik>) {
    let yaz = |d| *hedef.lock().unwrap_or_else(|z| z.into_inner()) = d;
    let mut baglanti = Baglanti::yeni(Nvml::yukle, Instant::now());
    let mut derinlik = Derinlik::Kapali;
    loop {
        // Kapalıyken yeni derinlik gelene kadar uyunur; NVML bırakılınca GPU da uyuyabilir.
        let gelen = if derinlik == Derinlik::Kapali {
            baglanti.birak(Instant::now());
            yaz(Durum::Bilinmiyor);
            al.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            al.recv_timeout(aralik)
        };
        match gelen {
            Ok(d) => derinlik = al.try_iter().last().unwrap_or(d),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if derinlik == Derinlik::Kapali {
            continue;
        }
        let Some(n) = baglanti.al(Instant::now()) else {
            yaz(Durum::Yok);
            if baglanti.hic_yok {
                return;
            }
            continue;
        };
        let okuma = match derinlik {
            Derinlik::Tam => tam_oku(n),
            Derinlik::Kayit => guc.ekle(n.hafif_oku(), Instant::now(), |esik| n.guc_oku(esik)),
            _ => Okuma { gpular: n.hafif_oku(), kisitlama: Vec::new() },
        };
        if n.kayip() {
            // Kart çıkarıldı ya da sürücü yenilendi; tutamaçlar sonraki turda yeniden alınır.
            yaz(Durum::Yok);
            baglanti.birak(Instant::now());
        } else {
            yaz(Durum::Okundu(Instant::now(), okuma));
        }
    }
}

/// Pahalı güç ve kısıtlama sorgularının son sonucu; aradaki okumalarda yinelenir.
struct SeyrekGuc {
    aralik: Duration,
    esik_yuzde: u32,
    son: Option<(Instant, Vec<GucDurumu>)>,
}

impl SeyrekGuc {
    fn yeni(ayar: &KaraKutuAyari) -> Self {
        let esik_yuzde = ayar.gpu_kisitlama_yuzde as u32;
        SeyrekGuc { aralik: Duration::from_secs(ayar.gpu_guc_araligi_sn), esik_yuzde, son: None }
    }

    fn ekle(&mut self, mut gpular: Vec<Gpu>, simdi: Instant, oku: impl FnOnce(u32) -> Vec<GucDurumu>) -> Okuma {
        let taze = |(an, d): &(Instant, Vec<GucDurumu>)| simdi < *an + self.aralik && d.len() == gpular.len();
        if !self.son.as_ref().is_some_and(taze) {
            self.son = Some((simdi, oku(self.esik_yuzde)));
        }
        let durumlar = self.son.as_ref().map_or(&[][..], |(_, d)| d);
        for (g, d) in gpular.iter_mut().zip(durumlar) {
            (g.guc_w, g.guc_siniri_w) = (d.guc_w, d.guc_siniri_w);
        }
        Okuma { gpular, kisitlama: durumlar.iter().map(|d| d.kisitlama).collect() }
    }
}

pub fn bir_kez() -> Okuma {
    match Nvml::yukle() {
        Yukleme::Tamam { surucu, .. } => tam_oku(&surucu),
        _ => Okuma::default(),
    }
}

/// İşlem adı `comm` dosyasından gelir; parola içerebilen komut satırı okunmaz.
fn tam_oku(nvml: &Nvml) -> Okuma {
    let (mut gpular, kisitlama): (Vec<_>, Vec<_>) = nvml.oku().into_iter().unzip();
    for i in gpular.iter_mut().flat_map(|g: &mut Gpu| &mut g.islemler) {
        let ham = std::fs::read(format!("/proc/{}/comm", i.pid)).unwrap_or_default();
        i.ad = String::from_utf8_lossy(&ham).trim_end().to_owned();
    }
    Okuma { gpular, kisitlama }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn yalniz_gereken_kadar_okunur() {
        assert_eq!(Derinlik::sec(false, false, true), Derinlik::Kapali);
        assert_eq!(Derinlik::sec(false, true, false), Derinlik::Hafif);
        assert_eq!(Derinlik::sec(false, true, true), Derinlik::Kayit);
        assert_eq!(Derinlik::sec(true, false, false), Derinlik::Tam);
    }

    fn saniye(sn: u64) -> Duration {
        Duration::from_secs(sn)
    }

    #[test]
    fn baslamayan_surucu_seyrek_denenir_yoksa_denenmez() {
        let t = Instant::now();
        let mut b: Baglanti<()> = Baglanti::yeni(|| Yukleme::Baslamadi, t);
        assert!(b.al(t).is_none() && !b.hic_yok);
        b.yukle = || Yukleme::Tamam { surucu: (), eksik: false };
        assert!(b.al(t + saniye(59)).is_none());
        assert!(b.al(t + saniye(60)).is_some());

        let mut b: Baglanti<()> = Baglanti::yeni(|| Yukleme::Yok, t);
        assert!(b.al(t).is_none() && b.hic_yok);
        b.yukle = || panic!("yeniden denenmemeli");
        assert!(b.al(t + saniye(600)).is_none());
    }

    #[test]
    fn kayip_ve_eksik_kart_yeniden_yuklenir() {
        let t = Instant::now();
        let mut b: Baglanti<u8> = Baglanti::yeni(|| Yukleme::Tamam { surucu: 1, eksik: false }, t);
        assert_eq!(b.al(t), Some(&1));
        b.yukle = || Yukleme::Tamam { surucu: 2, eksik: true };
        assert_eq!(b.al(t + saniye(600)), Some(&1));
        b.birak(t + saniye(600));
        assert_eq!(b.al(t + saniye(600)), Some(&2));
        // Kart eksikken eldeki kullanılır, sonra yeniden bakılır.
        b.yukle = || Yukleme::Tamam { surucu: 3, eksik: false };
        assert_eq!(b.al(t + saniye(659)), Some(&2));
        assert_eq!(b.al(t + saniye(660)), Some(&3));
        assert_eq!(b.deneme, None);
    }

    #[test]
    fn pahali_guc_sorgusu_seyrek_yapilir() {
        let t = Instant::now();
        let mut s = SeyrekGuc::yeni(&ortak::ayar::Ayar::metinden("").kara_kutu);
        let durum = |w| GucDurumu { guc_w: Some(w), kisitlama: Some(GpuKisitlama::default()), ..Default::default() };
        let mut watt = |sn, w| {
            let o = s.ekle(vec![Gpu::default()], t + saniye(sn), |esik| {
                assert_eq!(esik, 30);
                vec![durum(w)]
            });
            assert_eq!(o.kisitlama.len(), 1);
            o.gpular[0].guc_w
        };
        assert_eq!([watt(0, 5.0), watt(9, 6.0), watt(10, 7.0)], [Some(5.0), Some(5.0), Some(7.0)]);
    }
}
