//! Köprü sürecinin yaşam döngüsü.
//!
//! Sürecin tek sahibi bir yönetici iş parçacığıdır; arayüz yalnız istek bırakır ve `Goruntu` okur, hiç beklemez.
//! stdout ve stderr ayrı iş parçacıklarında okunur. Köprü takılsa bile yönetici takılmaz: komutlar, cevabı
//! gelmeyenler azken yollanır ve borunun boyunu aşamaz.

use crate::akis::{gunluge_oku, satir_oku, Gunluk, Okunan};
use crate::ayar::Ayar;
use crate::demo::Demo;
use crate::konum;
use crate::model::{ros_yok, Durum, Goruntu, HataNedeni, IzlemeHatasi, Model};
use crate::sozlesme::{
    komut_satiri, topic_gecerli, Cevap, HataKodu, RedNedeni, Satir, EN_BUYUK_SATIR, EN_COK_IZLENEN, SOZLESME,
};
use std::collections::BTreeMap;
use std::io::{BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const KUYRUK: usize = 4;
const EN_COK_CEVAPSIZ: usize = 8;
/// Satır yağmurunda görüntü en sık bu aralıkla yenilenir.
const YAYIN_ARALIGI: Duration = Duration::from_millis(100);
/// Çıkışın yoklanma aralığı: stdout'u başka süreç açık tutarsa kapanış oradan anlaşılmaz.
const YOKLAMA: Duration = Duration::from_secs(1);
const KAPANMA_YOKLAMASI: Duration = Duration::from_millis(10);
const DEMO_ARALIGI: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Istek {
    calissin: bool,
    /// Her `baslat` çağrısında artar; vazgeçilmiş köprüyü yeniden denetir.
    baslat_no: u64,
    bitir: bool,
    /// Değer her `izle` çağrısında artar; reddedilen topic yeniden denenir.
    topicler: BTreeMap<String, u64>,
}

#[derive(Default)]
struct Paylasilan {
    istek: Mutex<Istek>,
    goruntu: Mutex<Arc<Goruntu>>,
    gunluk: Mutex<Gunluk>,
}

fn kilitle<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|z| z.into_inner())
}

enum Olay {
    /// `Istek` değişti.
    Uyan,
    Satir { surec_no: u64, satir: Box<Satir> },
    Atilan { surec_no: u64 },
    /// stdout kapandı.
    Son { surec_no: u64 },
}

/// ROS köprüsü. Bırakılınca köprü süreci de kapanır.
pub struct Kopru {
    ortak: Arc<Paylasilan>,
    uyandir: SyncSender<Olay>,
    yonetici: Option<JoinHandle<()>>,
}

impl Kopru {
    /// Süreç başlatmaz; `baslat` beklenir.
    pub fn yeni(ayar: Ayar) -> Self {
        Self::kur(ayar, None)
    }

    /// ROS gerektirmeyen sahte veri. Birkaç topic baştan izlenir, geçmişleri doludur.
    pub fn demo(ayar: Ayar) -> Self {
        let k = Self::kur(ayar, Some(Demo::yeni(simdi_ms())));
        for t in Demo::IZLENEN {
            let _ = k.izle(t);
        }
        k
    }

    fn kur(ayar: Ayar, demo: Option<Demo>) -> Self {
        let ortak = Arc::new(Paylasilan::default());
        let (uyandir, olaylar) = sync_channel(KUYRUK);
        let y = Yonetici {
            ayar,
            demo,
            ortak: ortak.clone(),
            gonderen: uyandir.clone(),
            olaylar,
            surec: None,
            surec_no: 0,
            model: Model::default(),
            bildirilen: BTreeMap::new(),
            baslat_no: 0,
            deneme: 0,
            sonraki: None,
            kirli: false,
            son_yayin: Instant::now(),
        };
        let yonetici = std::thread::Builder::new()
            .name("ros-kopru".into())
            .spawn(move || y.calis())
            .expect("iş parçacığı açılabilmeli");
        Kopru { ortak, uyandir, yonetici: Some(yonetici) }
    }

    /// Köprüyü çalıştırır; çalışıyorsa bir şey yapmaz. Vazgeçilmişse baştan dener.
    pub fn baslat(&self) {
        self.iste(|i| {
            i.calissin = true;
            i.baslat_no += 1;
        });
    }

    /// Köprüyü kapatır; beklemez. İzlenen topic'ler ve geçmişleri durur, `baslat` ile sürer.
    pub fn durdur(&self) {
        self.iste(|i| i.calissin = false);
    }

    /// Topic'i ölçmeye başlar. Köprü kapalıysa ya da yeniden başlarsa kendiliğinden bildirilir.
    /// Köprünün reddi sonradan `Izlenen::red` alanında görünür; yeniden çağırmak yeniden denetir.
    pub fn izle(&self, topic: &str) -> Result<(), IzlemeHatasi> {
        if !topic_gecerli(topic) {
            return Err(IzlemeHatasi::GecersizTopic);
        }
        self.iste(|i| {
            if i.topicler.len() >= EN_COK_IZLENEN && !i.topicler.contains_key(topic) {
                return Err(IzlemeHatasi::SinirDolu);
            }
            *i.topicler.entry(topic.to_owned()).or_default() += 1;
            Ok(())
        })
    }

    /// Ölçmeyi bırakır; geçmişi de silinir.
    pub fn birak(&self, topic: &str) {
        self.iste(|i| i.topicler.remove(topic));
    }

    pub fn goruntu(&self) -> Arc<Goruntu> {
        kilitle(&self.ortak.goruntu).clone()
    }

    /// Köprünün stderr çıktısının sonu; hata ayrıntısı için. Dosya yolu içerebilir, rapora konmamalı.
    pub fn hata_ciktisi(&self) -> String {
        kilitle(&self.ortak.gunluk).metin()
    }

    fn iste<T>(&self, f: impl FnOnce(&mut Istek) -> T) -> T {
        let sonuc = f(&mut kilitle(&self.ortak.istek));
        // Kuyruk doluysa yönetici zaten uyanık; isteğe her olaydan sonra bakar.
        let _ = self.uyandir.try_send(Olay::Uyan);
        sonuc
    }
}

impl Drop for Kopru {
    fn drop(&mut self) {
        self.iste(|i| i.bitir = true);
        if let Some(y) = self.yonetici.take() {
            let _ = y.join();
        }
    }
}

struct Surec {
    cocuk: Child,
    stdin: ChildStdin,
    baslangic: Instant,
    /// Son geçerli satır.
    son_satir: Instant,
    surum_tamam: bool,
    hazir: Option<Instant>,
    hata: Option<HataKodu>,
    cikis_goruldu: Option<Instant>,
    cevapsiz: usize,
}

enum Bildirim {
    Gonderildi,
    Red { neden: RedNedeni, istek_no: u64 },
}

/// Sürecin neden kapatıldığı.
enum Son {
    Cikti,
    Dondu,
    SurumUyusmuyor(u32),
}

struct Yonetici {
    ayar: Ayar,
    demo: Option<Demo>,
    ortak: Arc<Paylasilan>,
    gonderen: SyncSender<Olay>,
    olaylar: Receiver<Olay>,
    surec: Option<Surec>,
    /// Kapanan sürecin kuyrukta kalan satırları yenisine karışmasın diye.
    surec_no: u64,
    model: Model,
    bildirilen: BTreeMap<String, Bildirim>,
    baslat_no: u64,
    deneme: u32,
    /// Sürecin başlatılacağı an; `None`: başlatılmayacak.
    sonraki: Option<Instant>,
    kirli: bool,
    son_yayin: Instant,
}

impl Yonetici {
    fn calis(mut self) {
        loop {
            let (calissin, baslat_no, bitir) = {
                let i = kilitle(&self.ortak.istek);
                (i.calissin, i.baslat_no, i.bitir)
            };
            if bitir {
                self.sureci_kapat(true);
                return;
            }
            self.izlenenleri_yansit();
            let bekleme = if !calissin {
                // Süreç kapanırken kuyruk boşaltılır; o arada gelen istek kaçmasın diye yeniden bakılır.
                let kapatildi = self.surec.is_some();
                self.dur();
                kapatildi.then_some(Duration::ZERO)
            } else {
                if baslat_no != self.baslat_no {
                    self.baslat_no = baslat_no;
                    let demo_suruyor = self.demo.is_some() && self.sonraki.is_some();
                    if self.surec.is_none() && !demo_suruyor {
                        self.model.sifirla();
                        self.deneme = 0;
                        self.sonraki = Some(Instant::now());
                    }
                }
                Some(self.ilerlet())
            };
            let Some(olay) = self.olay_bekle(bekleme) else { continue };
            self.isle(olay);
        }
    }

    /// Sıradaki olay. Görüntüyü, bekleyen satır kalmayınca ya da aralık dolunca yayınlar.
    fn olay_bekle(&mut self, bekleme: Option<Duration>) -> Option<Olay> {
        let ilk = self.olaylar.try_recv();
        if self.kirli && (ilk.is_err() || self.son_yayin.elapsed() >= YAYIN_ARALIGI) {
            self.kirli = false;
            self.son_yayin = Instant::now();
            self.model.g.degisim_no += 1;
            *kilitle(&self.ortak.goruntu) = Arc::new(self.model.g.clone());
        }
        match (ilk, bekleme) {
            (Ok(o), _) => Some(o),
            (Err(TryRecvError::Disconnected), _) => None,
            (Err(TryRecvError::Empty), None) => self.olaylar.recv().ok(),
            (Err(TryRecvError::Empty), Some(b)) => self.olaylar.recv_timeout(b).ok(),
        }
    }

    fn durum(&mut self, d: Durum) {
        if self.model.g.durum != d {
            self.model.g.durum = d;
            self.kirli = true;
        }
    }

    fn dur(&mut self) {
        self.sureci_kapat(true);
        self.sonraki = None;
        if self.model.g.durum != Durum::Kapali {
            self.model.kopru_durdu();
            self.durum(Durum::Kapali);
        }
    }

    /// Zamanı gelen işleri yapar, bir sonrakine kadar beklenecek süreyi döner.
    fn ilerlet(&mut self) -> Duration {
        let simdi = Instant::now();
        if self.demo.is_some() {
            if self.sonraki.is_some_and(|s| simdi >= s) {
                self.demo_adimi();
                self.sonraki = Some(simdi + DEMO_ARALIGI);
            }
            return self.kalan();
        }
        if self.surec.is_none() && self.sonraki.is_some_and(|s| simdi >= s) {
            self.sonraki = None;
            self.ac();
        }
        self.komutlari_yolla();
        let (baslatma, donma) = (ms(self.ayar.baslatma_siniri_ms), ms(self.ayar.donma_siniri_ms));
        let Some(s) = &mut self.surec else { return self.kalan() };
        if s.cikis_goruldu.is_none() && matches!(s.cocuk.try_wait(), Ok(Some(_))) {
            s.cikis_goruldu = Some(simdi);
        }
        // Normalde stdout kapanır ve `Son` gelir; son satırlar okunsun diye ona süre tanınır.
        if s.cikis_goruldu.is_some_and(|c| c.elapsed() >= YOKLAMA) {
            self.surec_bitti(Son::Cikti);
            return Duration::ZERO;
        }
        let son_an = if s.hazir.is_some() { s.son_satir + donma } else { s.baslangic + baslatma };
        let kalan = son_an.saturating_duration_since(simdi);
        if kalan.is_zero() {
            self.surec_bitti(Son::Dondu);
            return Duration::ZERO;
        }
        kalan.min(YOKLAMA)
    }

    fn kalan(&self) -> Duration {
        // Yapılacak iş yoksa yalnız istek beklenir; uzun süre onun yerine geçer.
        self.sonraki.map_or(Duration::from_secs(3600), |s| s.saturating_duration_since(Instant::now()))
    }

    fn demo_adimi(&mut self) {
        let Some(demo) = &self.demo else { return };
        let bos: Vec<String> = (self.model.g.izlenenler.iter())
            .filter(|i| i.gecmis.noktalar().len() == 0)
            .map(|i| i.topic.clone())
            .collect();
        let tumu: Vec<String> = self.model.g.izlenenler.iter().map(|i| i.topic.clone()).collect();
        for s in demo.satirlar(simdi_ms(), &tumu, &bos, self.ayar.gecmis_boyu) {
            self.model.isle(s, &self.ayar);
        }
        if self.model.g.kaybolanlar.is_empty() {
            self.model.g.kaybolanlar.push(demo.kaybolan());
        }
        self.kirli = true;
        self.durum(Durum::Calisiyor);
    }

    // --- Süreç ---

    fn ac(&mut self) {
        let yol = match &self.ayar.kopru_yolu {
            Some(y) => y.clone(),
            None => {
                if !konum::ros_var_mi() {
                    return self.durum(Durum::RosYok);
                }
                let Some(y) = konum::kopru_yolu() else { return self.durum(Durum::KopruYok) };
                y
            }
        };
        *kilitle(&self.ortak.gunluk) = Gunluk::default();
        self.surec_no += 1;
        self.bildirilen.clear();
        match self.surec_ac(&yol) {
            Ok(s) => {
                self.surec = Some(s);
                self.durum(Durum::Basliyor);
            }
            Err(_) => self.yeniden_dene(HataNedeni::Baslatilamadi),
        }
    }

    fn surec_ac(&self, yol: &Path) -> std::io::Result<Surec> {
        let mut cocuk = Command::new(yol)
            .envs(self.ayar.ortam.iter().map(|(a, d)| (a, d)))
            .envs(self.ayar.domain.map(|d| ("ROS_DOMAIN_ID", d.to_string())))
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let (stdin, stdout, stderr) = (cocuk.stdin.take(), cocuk.stdout.take(), cocuk.stderr.take());
        let (Some(stdin), Some(stdout), Some(stderr)) = (stdin, stdout, stderr) else {
            unreachable!("üçü de boru olarak istendi")
        };
        let (no, gonderen, ortak) = (self.surec_no, self.gonderen.clone(), self.ortak.clone());
        let okuyucular = std::thread::Builder::new()
            .name("ros-kopru-veri".into())
            .spawn(move || satirlari_oku(stdout, no, &gonderen))
            .and_then(|_| {
                std::thread::Builder::new()
                    .name("ros-kopru-hata".into())
                    .spawn(move || gunluge_oku(stderr, |v| kilitle(&ortak.gunluk).ekle(v)))
            });
        if let Err(h) = okuyucular {
            let _ = cocuk.kill();
            let _ = cocuk.wait();
            return Err(h);
        }
        let simdi = Instant::now();
        Ok(Surec {
            cocuk,
            stdin,
            baslangic: simdi,
            son_satir: simdi,
            surum_tamam: false,
            hazir: None,
            hata: None,
            cikis_goruldu: None,
            cevapsiz: 0,
        })
    }

    /// Süreci kapatır ve toplar. `nazik` değilse (donmuşsa) stdin'in kapanmasına cevap beklenmez.
    fn sureci_kapat(&mut self, nazik: bool) -> Option<(Kapanan, Option<ExitStatus>)> {
        let Surec { mut cocuk, stdin, hazir, hata, .. } = self.surec.take()?;
        drop(stdin);
        self.surec_no += 1;
        let bilgi = Kapanan { hazir, hata };
        let bekleme = if nazik { self.ayar.kapanma_bekleme_ms } else { 0 };
        if let Some(d) = self.cikisi_bekle(&mut cocuk, ms(bekleme)) {
            return Some((bilgi, Some(d)));
        }
        sigterm(&cocuk);
        if let Some(d) = self.cikisi_bekle(&mut cocuk, ms(self.ayar.sonlandirma_bekleme_ms)) {
            return Some((bilgi, Some(d)));
        }
        let _ = cocuk.kill();
        Some((bilgi, cocuk.wait().ok()))
    }

    /// Beklerken gelen satırları atar: dolu kuyruk, yazmakta olan köprünün çıkmasını engellerdi.
    fn cikisi_bekle(&self, cocuk: &mut Child, sure: Duration) -> Option<ExitStatus> {
        let son = Instant::now() + sure;
        loop {
            if let Ok(Some(d)) = cocuk.try_wait() {
                return Some(d);
            }
            let ara = Instant::now() + KAPANMA_YOKLAMASI;
            if ara > son {
                return None;
            }
            while self.olaylar.recv_timeout(ara.saturating_duration_since(Instant::now())).is_ok()
                && Instant::now() < ara
            {}
        }
    }

    fn surec_bitti(&mut self, son: Son) {
        let Some((s, cikis)) = self.sureci_kapat(!matches!(son, Son::Dondu)) else { return };
        self.model.kopru_durdu();
        self.kirli = true;
        if s.hazir.is_some_and(|h| h.elapsed() >= ms(self.ayar.saglam_calisma_ms)) {
            self.deneme = 0;
        }
        let kod = cikis.and_then(|c| c.code());
        match son {
            Son::SurumUyusmuyor(gelen) => self.durum(Durum::SurumUyusmuyor { gelen }),
            Son::Dondu => self.yeniden_dene(HataNedeni::Dondu),
            Son::Cikti if ros_yok(s.hata, kod) => self.durum(Durum::RosYok),
            Son::Cikti if s.hata == Some(HataKodu::RosBaslamadi) => self.yeniden_dene(HataNedeni::RosBaslamadi),
            Son::Cikti => self.yeniden_dene(HataNedeni::Kapandi { kod }),
        }
    }

    fn yeniden_dene(&mut self, neden: HataNedeni) {
        let mut sonraki_deneme_ms = None;
        if self.deneme < self.ayar.en_cok_deneme {
            let bekleme = deneme_araligi(self.deneme, &self.ayar);
            self.deneme += 1;
            self.sonraki = Some(Instant::now() + ms(bekleme));
            sonraki_deneme_ms = Some(simdi_ms() + bekleme);
        }
        self.durum(Durum::Hata { neden, sonraki_deneme_ms });
    }

    // --- Satırlar ---

    fn isle(&mut self, olay: Olay) {
        match olay {
            Olay::Uyan => {}
            Olay::Satir { surec_no, satir } if surec_no == self.surec_no => self.satir(*satir),
            Olay::Atilan { surec_no } if surec_no == self.surec_no => {
                self.model.g.atilan_satir += 1;
                self.kirli = true;
            }
            Olay::Son { surec_no } if surec_no == self.surec_no => self.surec_bitti(Son::Cikti),
            Olay::Satir { .. } | Olay::Atilan { .. } | Olay::Son { .. } => {}
        }
    }

    fn satir(&mut self, satir: Satir) {
        let Some(s) = &mut self.surec else { return };
        s.son_satir = Instant::now();
        if !s.surum_tamam {
            let gelen = if let Satir::Surum(v) = &satir { v.sozlesme } else { 0 };
            if gelen != SOZLESME {
                return self.surec_bitti(Son::SurumUyusmuyor(gelen));
            }
            s.surum_tamam = true;
            return;
        }
        match &satir {
            Satir::Hazir(b) => {
                s.hazir = Some(Instant::now());
                // ROS 1 köprüsü roscore'u beklemeden hazır olur; ilk `durum` satırı beklenir.
                if !b.ros1_mi() {
                    self.durum(Durum::Calisiyor);
                }
            }
            Satir::Hata(h) => {
                s.hata = Some(h.kod);
                return;
            }
            Satir::Durum(d) if s.hazir.is_some() => {
                let d = if d.roscore == Some(false) { Durum::RoscoreYok } else { Durum::Calisiyor };
                self.durum(d);
            }
            Satir::Cevap(c) => return self.cevap(c),
            Satir::Taninmayan => return,
            _ => {}
        }
        self.model.isle(satir, &self.ayar);
        self.kirli = true;
    }

    // --- İzlenen topic'ler ---

    /// İstenen ile köprüye bildirileni eşitler; köprü yeniden başlayınca hepsi yeniden bildirilir.
    fn komutlari_yolla(&mut self) {
        let Some(s) = self.surec.as_mut().filter(|s| s.hazir.is_some()) else { return };
        let istek = kilitle(&self.ortak.istek);
        let mut yolla = |komut: &str, topic: &str| {
            let sigar = s.cevapsiz < EN_COK_CEVAPSIZ;
            if sigar {
                s.cevapsiz += 1;
                // Boru kapandıysa sürecin bittiği stdout'tan anlaşılır.
                let _ = s.stdin.write_all(komut_satiri(komut, topic).as_bytes());
            }
            sigar
        };
        self.bildirilen.retain(|t, b| {
            istek.topicler.contains_key(t) || (matches!(b, Bildirim::Gonderildi) && !yolla("birak", t))
        });
        for (t, no) in &istek.topicler {
            let gerekli = match self.bildirilen.get(t) {
                None => true,
                Some(Bildirim::Gonderildi) => false,
                Some(Bildirim::Red { istek_no, .. }) => istek_no != no,
            };
            if gerekli && yolla("izle", t) {
                self.bildirilen.insert(t.clone(), Bildirim::Gonderildi);
            }
        }
    }

    fn cevap(&mut self, c: &Cevap) {
        if let Some(s) = &mut self.surec {
            s.cevapsiz = s.cevapsiz.saturating_sub(1);
        }
        match (c.komut.as_deref(), &c.topic) {
            (Some("izle"), Some(t)) if c.sonuc != "tamam" => {
                let Some(istek_no) = kilitle(&self.ortak.istek).topicler.get(t).copied() else { return };
                let neden = c.neden.unwrap_or(RedNedeni::Bilinmiyor);
                self.bildirilen.insert(t.clone(), Bildirim::Red { neden, istek_no });
            }
            // Bırakılıp yeniden istenen topic'in ilk reddi, sonraki kabulü gölgelemesin.
            (Some("izle"), Some(t)) => {
                if let Some(b) = self.bildirilen.get_mut(t) {
                    *b = Bildirim::Gonderildi;
                }
            }
            // Yer açıldı: sınır yüzünden reddedilenler yeniden denenir.
            (Some("birak"), _) => self
                .bildirilen
                .retain(|_, b| !matches!(b, Bildirim::Red { neden: RedNedeni::SinirDolu, .. })),
            _ => {}
        }
    }

    fn izlenenleri_yansit(&mut self) {
        let istek = kilitle(&self.ortak.istek);
        let red = |t: &str| match self.bildirilen.get(t) {
            Some(Bildirim::Red { neden, .. }) => Some(*neden),
            _ => None,
        };
        let simdiki = self.model.g.izlenenler.iter().map(|i| (&i.topic, i.red));
        if !simdiki.eq(istek.topicler.keys().map(|t| (t, red(t)))) {
            self.model.izlenenleri_esitle(istek.topicler.keys().map(|t| (t, red(t))));
            self.kirli = true;
            if self.demo.is_some() && self.sonraki.is_some() {
                self.sonraki = Some(Instant::now());
            }
        }
    }
}

/// Kapanan süreçten geriye kalan bilgi.
struct Kapanan {
    hazir: Option<Instant>,
    hata: Option<HataKodu>,
}

fn satirlari_oku(stdout: impl std::io::Read, surec_no: u64, gonderen: &SyncSender<Olay>) {
    let mut kaynak = BufReader::with_capacity(64 * 1024, stdout);
    let mut tampon = Vec::new();
    loop {
        let olay = match satir_oku(&mut kaynak, &mut tampon, EN_BUYUK_SATIR) {
            Ok(Okunan::Satir) => match Satir::coz(&tampon) {
                Ok(s) => Olay::Satir { surec_no, satir: Box::new(s) },
                Err(_) => Olay::Atilan { surec_no },
            },
            Ok(Okunan::Uzun) => Olay::Atilan { surec_no },
            Ok(Okunan::Son) | Err(_) => {
                let _ = gonderen.send(Olay::Son { surec_no });
                return;
            }
        };
        if gonderen.send(olay).is_err() {
            return;
        }
    }
}

/// Standart kütüphane yalnız SIGKILL yollar. Süreç henüz toplanmadığı için PID başkasına geçmiş olamaz.
fn sigterm(cocuk: &Child) {
    let _ = Command::new("/usr/bin/kill")
        .args(["-TERM", &cocuk.id().to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn deneme_araligi(deneme: u32, a: &Ayar) -> u64 {
    a.ilk_deneme_ms.saturating_mul(1 << deneme.min(20)).min(a.en_uzun_deneme_ms)
}

fn ms(sure: u64) -> Duration {
    Duration::from_millis(sure)
}

fn simdi_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn deneme_araligi_artar_ve_sinirlidir() {
        let a = Ayar::default();
        let l: Vec<u64> = (0..7).map(|d| deneme_araligi(d, &a)).collect();
        assert_eq!(l, [1000, 2000, 4000, 8000, 16_000, 30_000, 30_000]);
        assert_eq!(deneme_araligi(u32::MAX, &a), 30_000);
    }
}
