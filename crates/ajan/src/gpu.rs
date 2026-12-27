//! Ekran kartı okuması ayrı iş parçacığında döner: NVML'in PCIe sorgusu 40 ms beklettiği için ana döngüye girmez.
//!
//! Kartları `/sys/class/drm` verir. NVIDIA'nın değerleri NVML'den, öbürlerininki `/sys` ve `/proc`tan gelir;
//! aynı kart PCI adresiyle eşlenir. Uyuyan karta hiçbir şey sorulmaz.
//!
//! NVML yaklaşık 25 MB bellek ister, tam okuma tek başına %1'e yakın CPU tüketir ve sık sorgu
//! dizüstünde GPU'yu uyanık tutabilir. Bu yüzden yalnız gereken kadar okunur.

mod fdinfo;
mod kart;
mod sysfs;

use crate::ham::nvml::{GucDurumu, Nvml, Yukleme};
use crate::toplayici::metin;
use fdinfo::{FdOkuyucu, KartKullanimi};
use kart::{Kart, Kesif};
use ortak::ayar::{Ayar, GpuSecimi, KaraKutuAyari};
use ortak::kayit::temiz_ad;
use ortak::olcum::{Gpu, GpuEki, GpuIslem, GpuIslemEki, GpuKisitlama, GpuSatici, KullanimKapsami};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Bir kartta gösterilen en çok süreç; en çok kullananlar kalır.
const EN_COK_ISLEM: usize = 32;
const EN_UZUN_ISLEM_ADI: usize = 64;
/// `--bir-kez`: süreç kullanımı iki okuma ister.
const IKI_OKUMA_ARASI: Duration = Duration::from_millis(500);
/// Sürücü yanıt vermediyse ya da kart eksikse yeniden bakma aralığı. Yeni kart da bu aralıkla aranır.
const YENIDEN_DENEME: Duration = Duration::from_secs(60);
/// Kapanışta sürücü yanıt vermezse en çok bu kadar beklenir.
const KAPANIS_BEKLEMESI: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Derinlik {
    /// GPU değerini kimse göstermiyor; hiçbir kart okunmaz.
    Kapali,
    /// Üst bar için yalnız kullanım ve sıcaklık.
    Hafif,
    /// Üst bar ve kara kutu: ek olarak seyrek okunan güç ve kısıtlama.
    Kayit,
    /// Pencere bağlı; bütün alanlar.
    Tam,
}

impl Derinlik {
    /// Kara kutu tek başına NVML'i açtırmaz: üst barda gösterilmeyen NVIDIA yalnız pencere açıkken kaydedilir.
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
    /// Bu ikisi `gpular` ile aynı sıradadır.
    pub ekler: Vec<GpuEki>,
    pub kisitlama: Vec<Option<GpuKisitlama>>,
}

#[derive(Default)]
enum Durum {
    /// Henüz okunmadı ya da okuma kapalı.
    #[default]
    Bilinmiyor,
    /// Kart yok.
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
    pub fn baslat(ayar: &Ayar) -> Self {
        let aralik = Duration::from_millis(ayar.gpu_yenileme_ms);
        let son = SonOkuma::default();
        let (kanal, al) = channel();
        let hedef = son.clone();
        let ayar = OkumaAyari::yeni(ayar);
        let is_parcacigi =
            std::thread::Builder::new().name("gpu".into()).spawn(move || dongu(&hedef, aralik, ayar, &al)).ok();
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

fn dongu(hedef: &Mutex<Durum>, aralik: Duration, ayar: OkumaAyari, al: &Receiver<Derinlik>) {
    let yaz = |d| *hedef.lock().unwrap_or_else(|z| z.into_inner()) = d;
    let mut kartlar = Kartlar::yeni(Path::new("/"), ayar);
    let mut derinlik = Derinlik::Kapali;
    loop {
        // Kapalıyken yeni derinlik gelene kadar uyunur; NVML bırakılınca GPU da uyuyabilir.
        let gelen = if derinlik == Derinlik::Kapali {
            kartlar.birak(Instant::now());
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
        let okuma = kartlar.oku(derinlik, Instant::now());
        yaz(if okuma.gpular.is_empty() { Durum::Yok } else { Durum::Okundu(Instant::now(), okuma) });
    }
}

#[derive(Clone)]
struct OkumaAyari {
    secim: GpuSecimi,
    /// Süreç listesinin gezilme aralığı.
    tarama: Duration,
    /// Boştaki harici kartın pencere kapalıyken okunma aralığı.
    uyku_firsati: Duration,
    kutu: KaraKutuAyari,
}

impl OkumaAyari {
    fn yeni(a: &Ayar) -> Self {
        OkumaAyari {
            secim: a.gpu_secimi,
            tarama: Duration::from_secs(a.gpu_tarama_sn),
            uyku_firsati: Duration::from_secs(a.gpu_uyku_firsati_sn),
            kutu: a.kara_kutu.clone(),
        }
    }
}

/// Bir kartın sonucu.
#[derive(Clone)]
struct Sonuc {
    gpu: Gpu,
    ek: GpuEki,
    kisitlama: Option<GpuKisitlama>,
}

/// Bütün satıcıların kartları ve okuma durumları.
struct Kartlar {
    kok: std::path::PathBuf,
    ayar: OkumaAyari,
    kesif: Kesif,
    kartlar: Vec<Kart>,
    son_kesif: Option<Instant>,
    nvml: Baglanti<Nvml>,
    guc: SeyrekGuc,
    /// NVML'in verdiği değişmeyen bilgiler. Kart uyurken ya da NVML kapalıyken adı değişmesin diye saklanır.
    nvml_sabit: HashMap<String, Gpu>,
    fd: FdOkuyucu,
    son_tarama: Option<Instant>,
    surecler: HashMap<String, KartKullanimi>,
    /// Uyuyabilsin diye seyrek okunan boştaki kartların son değeri.
    bostaki: HashMap<String, (Instant, Sonuc)>,
}

impl Kartlar {
    fn yeni(kok: &Path, ayar: OkumaAyari) -> Self {
        Kartlar {
            kok: kok.to_owned(),
            kesif: Kesif::yeni(kok),
            kartlar: Vec::new(),
            son_kesif: None,
            nvml: Baglanti::yeni(Nvml::yukle, Instant::now()),
            guc: SeyrekGuc::yeni(&ayar.kutu),
            nvml_sabit: HashMap::new(),
            fd: FdOkuyucu::yeni(kok),
            son_tarama: None,
            surecler: HashMap::new(),
            bostaki: HashMap::new(),
            ayar,
        }
    }

    fn birak(&mut self, simdi: Instant) {
        self.nvml.birak(simdi);
        self.surecler.clear();
        self.son_tarama = None;
        self.bostaki.clear();
    }

    fn oku(&mut self, derinlik: Derinlik, simdi: Instant) -> Okuma {
        if self.son_kesif.is_none_or(|s| simdi >= s + YENIDEN_DENEME) {
            self.kartlar = self.kesif.bul();
            self.son_kesif = Some(simdi);
        }
        let uykuda: Vec<bool> = self.kartlar.iter().map(Kart::uykuda).collect();
        let taslak: Vec<GpuEki> = self.kartlar.iter().map(|k| k.bos(false).1).collect();
        let secilen = self.ayar.secim.sec(&taslak);

        let mut nvidia = self.nvidia_oku(derinlik, taslak.get(secilen), simdi);
        let mut sonuclar: Vec<Sonuc> = Vec::new();
        for (k, uykuda) in self.kartlar.iter().zip(&uykuda) {
            sonuclar.push(if k.nvml_mi() {
                let bulunan = nvidia.iter().position(|(pci, _)| *pci == k.pci).map(|i| nvidia.remove(i).1);
                bulunan.unwrap_or_else(|| {
                    let (bos, ek) = k.bos(*uykuda);
                    Sonuc { gpu: self.nvml_sabit.get(&k.pci).cloned().unwrap_or(bos), ek, kisitlama: None }
                })
            } else if *uykuda {
                self.bostaki.remove(&k.pci);
                let (gpu, ek) = k.bos(true);
                Sonuc { gpu, ek, kisitlama: None }
            } else {
                kart_oku(k, derinlik, &mut self.bostaki, self.ayar.uyku_firsati, simdi)
            });
        }
        // DRM klasöründe görünmeyen NVIDIA (nvidia-drm yüklü değil).
        sonuclar.extend(nvidia.into_iter().map(|(_, s)| s));
        self.surecleri_ekle(&mut sonuclar, derinlik, secilen, simdi);
        sonuclar.sort_by(|a, b| (a.ek.paylasimli, &a.ek.pci).cmp(&(b.ek.paylasimli, &b.ek.pci)));

        let mut okuma = Okuma::default();
        for s in sonuclar {
            okuma.gpular.push(s.gpu);
            okuma.ekler.push(s.ek);
            okuma.kisitlama.push(s.kisitlama);
        }
        okuma
    }

    /// NVML yalnız pencere açıkken ya da üst barda NVIDIA gösteriliyorken açılır. Bütün NVIDIA kartlar
    /// uyuyorken de açılmaz: açılış onları uyandırır.
    fn nvidia_oku(&mut self, derinlik: Derinlik, secilen: Option<&GpuEki>, simdi: Instant) -> Vec<(String, Sonuc)> {
        let aygitlar = kart::nvidia_aygitlari(&self.kok);
        let gerekli = derinlik == Derinlik::Tam || secilen.is_none_or(|s| s.satici == GpuSatici::Nvidia);
        if !gerekli || aygitlar.is_empty() {
            self.nvml.birak(simdi);
            return Vec::new();
        }
        if self.nvml.surucu.is_none() && aygitlar.iter().all(|a| kart::uykuda(a)) {
            return Vec::new();
        }
        let Some(n) = self.nvml.al(simdi) else { return Vec::new() };
        // Adres bilinmiyorsa sıra aynıdır: ikisi de PCI sırasıdır.
        let mut drm = self.kartlar.iter().filter(|k| k.nvml_mi());
        let adresler: Vec<String> = n
            .adresler()
            .iter()
            .map(|a| {
                let sirali = drm.next();
                a.clone().or_else(|| sirali.map(|k| k.pci.clone())).unwrap_or_default()
            })
            .collect();
        let uykuda: Vec<bool> =
            adresler.iter().map(|a| kart::uykuda(&self.kok.join("sys/bus/pci/devices").join(a))).collect();
        let okuma = match derinlik {
            Derinlik::Tam => tam_oku(n, &uykuda),
            Derinlik::Kayit => self.guc.ekle(n.hafif_oku(&uykuda), simdi, |esik| n.guc_oku(esik, &uykuda)),
            _ => Okuma { gpular: n.hafif_oku(&uykuda), ..Default::default() },
        };
        if n.kayip() {
            // Kart çıkarıldı ya da sürücü yenilendi; tutamaçlar sonraki turda yeniden alınır.
            self.nvml.birak(simdi);
            return Vec::new();
        }
        let mut sonuclar = Vec::new();
        for (i, (mut gpu, pci)) in okuma.gpular.into_iter().zip(adresler).enumerate() {
            let mut kisitlama = okuma.kisitlama.get(i).copied().flatten();
            if uykuda[i] {
                // Seyrek okunan eski güç değeri uyuyan kartta gösterilmez.
                (gpu.guc_w, gpu.guc_siniri_w, kisitlama) = (None, None, None);
            }
            self.nvml_sabit.insert(pci.clone(), degismeyenler(&gpu));
            let ek = GpuEki {
                satici: GpuSatici::Nvidia,
                uykuda: uykuda[i],
                pci: pci.clone(),
                cekirdek_surucusu: Some("nvidia".into()),
                ..Default::default()
            };
            sonuclar.push((pci, Sonuc { gpu, ek, kisitlama }));
        }
        sonuclar
    }

    /// Pencere açıkken bütün kartların süreçleri; kapalıyken yalnız kullanımını başka yoldan vermeyen kartlar.
    fn surecleri_ekle(&mut self, sonuclar: &mut [Sonuc], derinlik: Derinlik, secilen: usize, simdi: Instant) {
        let tam = derinlik == Derinlik::Tam;
        // `sonuclar` burada `kartlar` ile aynı sıradadır.
        let mut dugumler: HashMap<String, String> = HashMap::new();
        for (i, (k, s)) in self.kartlar.iter().zip(sonuclar.iter()).enumerate() {
            let gerekli = tam || (s.gpu.kullanim_yuzde.is_none() && (derinlik == Derinlik::Kayit || i == secilen));
            if gerekli && !k.nvml_mi() && !s.ek.uykuda {
                dugumler.extend(k.dugumler.iter().map(|d| (d.clone(), k.pci.clone())));
            }
        }
        if dugumler.is_empty() {
            self.surecler.clear();
            self.son_tarama = None;
            return;
        }
        // Taramalar biraz erken de olabilir: okuma aralığı tarama aralığını tam bölmeyebilir.
        let ara = self.son_tarama.is_none_or(|s| simdi + Duration::from_millis(100) >= s + self.ayar.tarama);
        if ara || tam {
            self.surecler = self.fd.oku(&dugumler, ara, simdi);
        }
        if ara {
            self.son_tarama = Some(simdi);
        }
        for s in sonuclar {
            if let Some(k) = self.surecler.get(&s.ek.pci) {
                kullanimi_ekle(s, k, tam);
            }
        }
    }
}

/// NVML'in ad ve üst sınır gibi kart açıkken değişmeyen alanları.
fn degismeyenler(g: &Gpu) -> Gpu {
    Gpu {
        ad: g.ad.clone(),
        mimari: g.mimari.clone(),
        surucu: g.surucu.clone(),
        yavaslama_sicakligi_c: g.yavaslama_sicakligi_c,
        cekirdek_en_cok_mhz: g.cekirdek_en_cok_mhz,
        bellek_en_cok_mhz: g.bellek_en_cok_mhz,
        ..Default::default()
    }
}

/// Her okuma sürücünün uyku sayacını sıfırlar. Boşta duran ve uyuyabilen harici kart, pencere kapalıyken
/// `firsat` aralığıyla okunur; arada son değeri gösterilir.
fn kart_oku(
    k: &Kart,
    derinlik: Derinlik,
    bostaki: &mut HashMap<String, (Instant, Sonuc)>,
    firsat: Duration,
    simdi: Instant,
) -> Sonuc {
    let seyrek = derinlik != Derinlik::Tam && !k.paylasimli && k.uyuyabilir();
    if let Some((an, son)) = bostaki.get(&k.pci).filter(|_| seyrek) {
        if simdi < *an + firsat {
            return son.clone();
        }
    }
    let d = sysfs::oku(k, derinlik == Derinlik::Tam);
    let sonuc = Sonuc { gpu: d.gpu, ek: d.ek, kisitlama: d.kisitlama };
    // Kullanımı bilinmeyen (Intel) kart da uyuyabilmeli.
    if seyrek && sonuc.gpu.kullanim_yuzde.is_none_or(|y| y == 0) {
        bostaki.insert(k.pci.clone(), (simdi, sonuc.clone()));
    } else {
        bostaki.remove(&k.pci);
    }
    sonuc
}

fn kullanimi_ekle(s: &mut Sonuc, k: &KartKullanimi, tam: bool) {
    if s.gpu.kullanim_yuzde.is_none() {
        s.gpu.kullanim_yuzde = k.yuzde();
        s.ek.kullanim_kapsami = KullanimKapsami::KendiSurecleri;
    }
    if s.ek.paylasimli_kullanilan.is_none() {
        s.ek.paylasimli_kullanilan = k.paylasimli();
    }
    if !tam {
        return;
    }
    if s.ek.satici == GpuSatici::Amd {
        s.gpu.kodlayici_yuzde = k.motor(&["enc", "enc_1"]);
        s.gpu.cozucu_yuzde = k.motor(&["dec", "jpeg"]);
    } else {
        s.ek.video_yuzde = k.motor(&["video", "vcs"]);
    }
    let mut surecler: Vec<_> = k.surecler.iter().collect();
    let boy = |s: &fdinfo::Surec| s.vram.unwrap_or(0).saturating_add(s.paylasimli.unwrap_or(0));
    surecler.sort_by_key(|s| (std::cmp::Reverse((s.yuzde(), boy(s))), s.pid));
    for p in surecler.into_iter().take(EN_COK_ISLEM) {
        s.gpu.islemler.push(GpuIslem { pid: p.pid, ad: islem_adi(p.pid), vram: p.vram });
        s.ek.islemler.push(GpuIslemEki { pid: p.pid, kullanim_yuzde: p.yuzde(), paylasimli_bellek: p.paylasimli });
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
        Okuma { gpular, kisitlama: durumlar.iter().map(|d| d.kisitlama).collect(), ..Default::default() }
    }
}

pub fn bir_kez(ayar: &Ayar) -> Okuma {
    let ayar = OkumaAyari { tarama: Duration::ZERO, ..OkumaAyari::yeni(ayar) };
    let mut kartlar = Kartlar::yeni(Path::new("/"), ayar);
    kartlar.oku(Derinlik::Tam, Instant::now());
    std::thread::sleep(IKI_OKUMA_ARASI);
    kartlar.oku(Derinlik::Tam, Instant::now())
}

fn tam_oku(nvml: &Nvml, uykuda: &[bool]) -> Okuma {
    let (mut gpular, kisitlama): (Vec<_>, Vec<_>) = nvml.oku(uykuda).into_iter().unzip();
    for i in gpular.iter_mut().flat_map(|g: &mut Gpu| &mut g.islemler) {
        i.ad = islem_adi(i.pid);
    }
    Okuma { gpular, kisitlama, ..Default::default() }
}

/// Ad `comm` dosyasından gelir; parola içerebilen komut satırı okunmaz.
fn islem_adi(pid: u32) -> String {
    metin(format!("/proc/{pid}/comm")).map(|m| temiz_ad(m.trim_end(), EN_UZUN_ISLEM_ADI)).unwrap_or_default()
}

#[cfg(test)]
mod testler;
#[cfg(test)]
mod nvml_testleri {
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
