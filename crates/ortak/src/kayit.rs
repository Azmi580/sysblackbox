//! Kara kutu kaydı: satır biçimi, güvenli okuma, birleştirme ve iki zamanı karşılaştırma.
//!
//! Her satır bir JSON `Kayit`. Dosyalar `ayrinti-v1-00000012.jsonl` gibi numaralıdır; numara yazılış
//! sırasıdır, saat geri alınsa da artar. Yazma işi ajandadır.

use crate::olcum::{AjanOlcumu, AjanSatiri, Baski};
use serde::{Deserialize, Serialize, Serializer};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, ErrorKind, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// Tek dosyanın üst boyu. Ajan daha büyüğünü yazmaz, okuyan fazlasını okumaz.
pub const EN_BUYUK_KAYIT_DOSYASI: u64 = 8 * 1024 * 1024;
/// CPU'da ve RAM'de ayrı ayrı ilk kaç program tutulur.
pub const PROGRAM_SAYISI: usize = 5;

const EN_BUYUK_KAYIT_SATIRI: usize = 64 * 1024;
const EN_COK_DOSYA: usize = 1000;
const EN_COK_KAYIT: usize = 200_000;
const EN_COK_GPU: usize = 16;
/// Çekirdek program adını 15 baytla sınırlar; dosyadan gelen daha uzunu kesilir.
const EN_UZUN_AD: usize = 15;
const EN_UZUN_GPU_ADI: usize = 64;
/// Tek kayıtta en çok 8 topic olur; birleşen kayıtlarda ayar değişmiş olabilir.
const EN_COK_TOPIC: usize = 16;
const EN_COK_KAYBOLAN: usize = 16;
const EN_UZUN_ROS_ADI: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Katman {
    /// Kısa aralıklı kayıtlar (varsayılan 10 saniye, son 24 saat).
    Ayrinti,
    /// Uzun aralıklı özetler (varsayılan 5 dakika, son 30 gün).
    Ozet,
}

/// Bir süre içindeki ortalama ve en yüksek değer. Dosyada `[ortalama, tepe]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(from = "(f64, f64)")]
pub struct Deger {
    pub ort: f64,
    pub tepe: f64,
}

impl Deger {
    pub fn tek(d: f64) -> Self {
        Deger { ort: d, tepe: d }
    }
}

impl From<(f64, f64)> for Deger {
    fn from((ort, tepe): (f64, f64)) -> Self {
        Deger { ort, tepe }
    }
}

/// Bir ondalık yeter; tam sayı ondalıksız yazılır, dosya küçülür.
impl Serialize for Deger {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(untagged)]
        enum Sayi {
            Tam(i64),
            Ondalik(f64),
        }
        let yuvarla = |d: f64| {
            let y = (d * 10.0).round() / 10.0;
            if y.fract() == 0.0 { Sayi::Tam(y as i64) } else { Sayi::Ondalik(y) }
        };
        (yuvarla(self.ort), yuvarla(self.tepe)).serialize(s)
    }
}

/// Topic hızının ortalaması ve en düşüğü (yavaşlama tepede değil dipte görünür). Dosyada `[ortalama, en az]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(from = "(f64, f64)")]
pub struct Hiz {
    pub ort: f64,
    pub en_az: f64,
}

impl From<(f64, f64)> for Hiz {
    fn from((ort, en_az): (f64, f64)) -> Self {
        Hiz { ort, en_az }
    }
}

/// Saniyede birden seyrek topic'ler için iki ondalık.
impl Serialize for Hiz {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let yuvarla = |d: f64| (d * 100.0).round() / 100.0;
        (yuvarla(self.ort), yuvarla(self.en_az)).serialize(s)
    }
}

/// `zaman_ms - sure_ms` ile `zaman_ms` arasının özeti. Boyutlar bayt, hızlar bayt/sn, oranlar yüzde.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kayit {
    /// Bitiş anı, Unix zamanı.
    #[serde(rename = "z")]
    pub zaman_ms: u64,
    /// Gerçekten ölçülen süre; bilgisayarın uykuda geçirdiği zaman girmez.
    #[serde(rename = "s")]
    pub sure_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu: Option<Deger>,
    #[serde(rename = "cpu_c", skip_serializing_if = "Option::is_none")]
    pub cpu_sicaklik_c: Option<Deger>,
    /// Şimdilik hep boş: sayaç yalnız root'a açık.
    #[serde(rename = "cpu_w", skip_serializing_if = "Option::is_none")]
    pub cpu_guc_w: Option<Deger>,
    /// Bu süre içinde ısı yüzünden kısılan toplam süre.
    #[serde(rename = "kisma", skip_serializing_if = "Option::is_none")]
    pub cpu_isi_kisma_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ram: Option<Deger>,
    #[serde(rename = "ram_t")]
    pub ram_toplam: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub takas: Option<Deger>,
    #[serde(rename = "takas_g", skip_serializing_if = "Option::is_none")]
    pub takas_giris_sn: Option<Deger>,
    #[serde(rename = "takas_c", skip_serializing_if = "Option::is_none")]
    pub takas_cikis_sn: Option<Deger>,
    /// Bütün disklerin toplamı.
    #[serde(rename = "disk_o", skip_serializing_if = "Option::is_none")]
    pub disk_okuma_sn: Option<Deger>,
    #[serde(rename = "disk_y", skip_serializing_if = "Option::is_none")]
    pub disk_yazma_sn: Option<Deger>,
    /// En meşgul diskin yüzdesi.
    #[serde(rename = "disk_m", skip_serializing_if = "Option::is_none")]
    pub disk_mesgul: Option<Deger>,
    /// Baskı alanları: `olcum::Baski` açıklamasına bak.
    #[serde(rename = "b_cpu", skip_serializing_if = "Option::is_none")]
    pub cpu_baski: Option<Deger>,
    #[serde(rename = "b_ram", skip_serializing_if = "Option::is_none")]
    pub bellek_baski: Option<Deger>,
    #[serde(rename = "b_ram_t", skip_serializing_if = "Option::is_none")]
    pub bellek_tam_baski: Option<Deger>,
    #[serde(rename = "b_disk", skip_serializing_if = "Option::is_none")]
    pub disk_baski: Option<Deger>,
    #[serde(rename = "b_disk_t", skip_serializing_if = "Option::is_none")]
    pub disk_tam_baski: Option<Deger>,
    /// Fiziksel ağ arayüzlerinin toplamı. Arayüz adı yazılmaz: VPN adı kişisel olabilir.
    #[serde(rename = "ag_i", skip_serializing_if = "Option::is_none")]
    pub ag_indirme_sn: Option<Deger>,
    #[serde(rename = "ag_y", skip_serializing_if = "Option::is_none")]
    pub ag_yukleme_sn: Option<Deger>,
    /// En hızlı dönen fan, devir/dakika.
    #[serde(rename = "fan", skip_serializing_if = "Option::is_none")]
    pub fan_devir: Option<Deger>,
    #[serde(rename = "gpu", skip_serializing_if = "Vec::is_empty")]
    pub gpular: Vec<GpuKaydi>,
    /// CPU sırasında. Çoğu ayrıntılı kayıtta boştur; programlara seyrek bakılır.
    #[serde(rename = "prog", skip_serializing_if = "Vec::is_empty")]
    pub programlar: Vec<Program>,
    /// Program değerlerinin kapsadığı süre; 0 ise programlara bakılmamıştır.
    #[serde(rename = "prog_s", skip_serializing_if = "sifir")]
    pub program_sure_ms: u64,
    /// Diski en çok kullanan program. Yalnız disk beklemesi varken aranır.
    #[serde(rename = "prog_d", skip_serializing_if = "Option::is_none")]
    pub disk_programi: Option<DiskProgrami>,
    /// ROS kaydı kapalıysa ya da o sürede köprüden veri gelmediyse `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ros: Option<RosKaydi>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiskProgrami {
    /// Süreçlere bakıldı ama disk kullanan görülmediyse boş; o zaman pay 0'dır.
    pub ad: String,
    /// Bütün disk trafiğindeki payı, yüzde. Okunamayan süreçlerin trafiği bu payı düşürür.
    pub pay: f64,
}

/// Mesaj içeriği, türü ve node'un komut satırı bilerek yok. Adlar ROS ağından gelir, güvenilmez metindir.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RosKaydi {
    /// Ayarda seçilen ve bu sürede ölçülebilen topic'ler.
    #[serde(rename = "t", skip_serializing_if = "Vec::is_empty")]
    pub topicler: Vec<TopicKaydi>,
    /// Kaybolduğu bu sürede anlaşılan node'lar, en yenisi sonda.
    #[serde(rename = "kayip", skip_serializing_if = "Vec::is_empty")]
    pub kaybolanlar: Vec<KaybolanDugum>,
    /// Sınır yüzünden listeye girmeyen kaybolmuş node sayısı.
    #[serde(rename = "kayip_f", skip_serializing_if = "sifir")]
    pub kaybolan_fazla: u64,
    /// Köprünün dinlediği ROS 2 ağı. ROS 1'de yoktur.
    #[serde(rename = "d", skip_serializing_if = "Option::is_none")]
    pub domain: Option<u32>,
    /// Bu sürede ağda görülen en çok node; köprünün kendisi ve gizli node'lar sayılmaz. 0: ağda node yok.
    /// `None`: ağ henüz taranmadı.
    #[serde(rename = "n", skip_serializing_if = "Option::is_none")]
    pub dugum_sayisi: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TopicKaydi {
    pub ad: String,
    /// Susan topic'te 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hz: Option<Hiz>,
    /// Mesajın damgası ile varışı arasındaki süre; damgasız türde yoktur.
    #[serde(rename = "yas", skip_serializing_if = "Option::is_none")]
    pub yas_ms: Option<Deger>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KaybolanDugum {
    /// Tam ad, ör. `/robot/lidar`.
    pub ad: String,
    /// Son görülme anı; kaybın anlaşılmasından birkaç saniye öncedir.
    #[serde(rename = "z")]
    pub son_gorulme_ms: u64,
}

impl RosKaydi {
    /// Sınırı aşan en eski kayıplar atılır, sayıları tutulur.
    fn sinirla(&mut self) {
        self.topicler.truncate(EN_COK_TOPIC);
        let fazla = self.kaybolanlar.len().saturating_sub(EN_COK_KAYBOLAN);
        self.kaybolanlar.drain(..fazla);
        self.kaybolan_fazla = self.kaybolan_fazla.saturating_add(fazla as u64);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GpuKaydi {
    pub ad: String,
    #[serde(rename = "k", skip_serializing_if = "Option::is_none")]
    pub kullanim: Option<Deger>,
    #[serde(rename = "c", skip_serializing_if = "Option::is_none")]
    pub sicaklik_c: Option<Deger>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vram: Option<Deger>,
    #[serde(rename = "w", skip_serializing_if = "Option::is_none")]
    pub guc_w: Option<Deger>,
    #[serde(rename = "w_s", skip_serializing_if = "Option::is_none")]
    pub guc_siniri_w: Option<Deger>,
    /// Ortalaması, sıcaklık yüzünden kısılan sürenin yüzdesidir.
    #[serde(rename = "kis_c", skip_serializing_if = "Option::is_none")]
    pub sicaklik_kisma: Option<Deger>,
    /// Ortalaması, güç sınırı yüzünden kısılan sürenin yüzdesidir.
    #[serde(rename = "kis_w", skip_serializing_if = "Option::is_none")]
    pub guc_kisma: Option<Deger>,
}

/// Aynı adlı işlemlerin toplamı.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Program {
    /// Çekirdeğin verdiği kısa ad; güvenilmez metindir, biçimlendirme olarak yorumlanmamalı.
    pub ad: String,
    /// Bütün işlemciler dolu = 100.
    pub cpu: Deger,
    pub ram: Deger,
    /// Hazır olduğu halde işlemci sırası beklediği sürenin yüzdesi. En çok bekleyen işlemin
    /// ana iş parçacığıdır; öbür iş parçacıkları girmez.
    #[serde(rename = "bek", skip_serializing_if = "Option::is_none")]
    pub bekleme: Option<Deger>,
}

fn sifir(d: &u64) -> bool {
    *d == 0
}

impl Kayit {
    /// Tek ölçümden kayıt. `sure_ms`: önceki ölçümden beri geçen süre.
    pub fn olcumden(o: &AjanOlcumu, sure_ms: u64) -> Self {
        let (olcum, z) = (&o.olcum, &o.zorlanma);
        let bayt = |d: u64| Deger::tek(d as f64);
        let yuzde = |d: f32| Deger::tek(f64::from(d));
        let some = |b: Option<Baski>| b.map(|b| yuzde(b.bir_kismi));
        let full = |b: Option<Baski>| b.and_then(|b| b.tamami).map(yuzde);
        let diskler = &olcum.diskler;
        let disk = |d: f64| (!diskler.is_empty()).then(|| Deger::tek(d));
        let bellek_var = olcum.bellek.toplam > 0;
        let gpular = olcum.gpular.iter().take(EN_COK_GPU).enumerate().map(|(i, g)| {
            let kisitlama = z.gpu_kisitlama.get(i).copied().flatten();
            let var = |k: bool| Deger::tek(if k { 100.0 } else { 0.0 });
            GpuKaydi {
                ad: g.ad.clone(),
                kullanim: g.kullanim_yuzde.map(|d| Deger::tek(d.into())),
                sicaklik_c: g.sicaklik_c.map(|d| Deger::tek(d.into())),
                vram: g.vram_kullanilan.map(bayt),
                guc_w: g.guc_w.map(yuzde),
                guc_siniri_w: g.guc_siniri_w.map(yuzde),
                sicaklik_kisma: kisitlama.map(|k| var(k.sicaklik)),
                guc_kisma: kisitlama.map(|k| var(k.guc)),
            }
        });
        Kayit {
            zaman_ms: olcum.zaman_ms,
            sure_ms,
            cpu: (!olcum.cpu.cekirdekler.is_empty()).then(|| yuzde(olcum.cpu.kullanim_yuzde)),
            cpu_sicaklik_c: olcum.cpu.sicaklik_c.map(yuzde),
            cpu_guc_w: olcum.cpu.guc_w.map(yuzde),
            cpu_isi_kisma_ms: z.cpu_isi_kisma_ms,
            ram: bellek_var.then(|| bayt(olcum.bellek.kullanilan)),
            ram_toplam: olcum.bellek.toplam,
            takas: bellek_var.then(|| bayt(olcum.bellek.takas_kullanilan)),
            takas_giris_sn: z.takas_giris_bayt_sn.map(bayt),
            takas_cikis_sn: z.takas_cikis_bayt_sn.map(bayt),
            disk_okuma_sn: disk(diskler.iter().map(|d| d.okuma_bayt_sn as f64).sum()),
            disk_yazma_sn: disk(diskler.iter().map(|d| d.yazma_bayt_sn as f64).sum()),
            disk_mesgul: disk(diskler.iter().map(|d| f64::from(d.mesgul_yuzde)).fold(0.0, f64::max)),
            cpu_baski: some(z.cpu_baski),
            bellek_baski: some(z.bellek_baski),
            bellek_tam_baski: full(z.bellek_baski),
            disk_baski: some(z.disk_baski),
            disk_tam_baski: full(z.disk_baski),
            ag_indirme_sn: None,
            ag_yukleme_sn: None,
            fan_devir: None,
            gpular: gpular.collect(),
            programlar: Vec::new(),
            program_sure_ms: 0,
            disk_programi: None,
            ros: None,
        }
    }

    /// `olcumden` gibi; ağ ve fan da girer.
    pub fn satirdan(s: &AjanSatiri, sure_ms: u64) -> Self {
        let (indirme, yukleme) = s.ag_toplami().unzip();
        let bayt = |d: u64| Deger::tek(d as f64);
        Kayit {
            ag_indirme_sn: indirme.map(bayt),
            ag_yukleme_sn: yukleme.map(bayt),
            fan_devir: s.fanlar.iter().map(|f| f.devir).max().map(|d| Deger::tek(d.into())),
            ..Self::olcumden(&s.ajan, sure_ms)
        }
    }

    pub fn baslangic_ms(&self) -> u64 {
        self.zaman_ms.saturating_sub(self.sure_ms)
    }

    /// Dosyadan gelen veri güvenilmez: uzun listeler ve adlar kesilir, denetim karakterleri atılır.
    fn temizle(mut self) -> Self {
        self.programlar.truncate(2 * PROGRAM_SAYISI);
        for p in &mut self.programlar {
            p.ad = temiz_ad(&p.ad, EN_UZUN_AD);
        }
        if let Some(p) = &mut self.disk_programi {
            p.ad = temiz_ad(&p.ad, EN_UZUN_AD);
        }
        self.gpular.truncate(EN_COK_GPU);
        for g in &mut self.gpular {
            g.ad = temiz_ad(&g.ad, EN_UZUN_GPU_ADI);
        }
        if let Some(r) = &mut self.ros {
            r.sinirla();
            let adlar = r.topicler.iter_mut().map(|t| &mut t.ad).chain(r.kaybolanlar.iter_mut().map(|k| &mut k.ad));
            for ad in adlar {
                *ad = temiz_ad(ad, EN_UZUN_ROS_ADI);
            }
        }
        self
    }
}

/// Denetim karakterleri atılmış, en çok `sinir` karakterlik ad.
pub fn temiz_ad(ad: &str, sinir: usize) -> String {
    ad.chars().filter(|c| !c.is_control()).take(sinir).collect()
}

/// Kayıtları süreyle ağırlıklı tek kayda indirir. Boş listede `None`.
pub fn birlestir(kayitlar: &[Kayit]) -> Option<Kayit> {
    let mut k = sayilari_birlestir(kayitlar)?;
    k.programlar = one_cikanlar(k.programlar);
    Some(k)
}

/// `birlestir` gibi, ama görülen bütün programlar kalır.
fn sayilari_birlestir(kayitlar: &[Kayit]) -> Option<Kayit> {
    let son = kayitlar.last()?;
    let al = |f: fn(&Kayit) -> Option<Deger>| agirlikli(kayitlar.iter().map(|k| (k.sure_ms, f(k))));
    Some(Kayit {
        zaman_ms: son.zaman_ms,
        sure_ms: kayitlar.iter().fold(0, |t, k| t.saturating_add(k.sure_ms)),
        cpu: al(|k| k.cpu),
        cpu_sicaklik_c: al(|k| k.cpu_sicaklik_c),
        cpu_guc_w: al(|k| k.cpu_guc_w),
        cpu_isi_kisma_ms: kayitlar.iter().filter_map(|k| k.cpu_isi_kisma_ms).reduce(u64::saturating_add),
        ram: al(|k| k.ram),
        ram_toplam: kayitlar.iter().map(|k| k.ram_toplam).max().unwrap_or(0),
        takas: al(|k| k.takas),
        takas_giris_sn: al(|k| k.takas_giris_sn),
        takas_cikis_sn: al(|k| k.takas_cikis_sn),
        disk_okuma_sn: al(|k| k.disk_okuma_sn),
        disk_yazma_sn: al(|k| k.disk_yazma_sn),
        disk_mesgul: al(|k| k.disk_mesgul),
        cpu_baski: al(|k| k.cpu_baski),
        bellek_baski: al(|k| k.bellek_baski),
        bellek_tam_baski: al(|k| k.bellek_tam_baski),
        disk_baski: al(|k| k.disk_baski),
        disk_tam_baski: al(|k| k.disk_tam_baski),
        ag_indirme_sn: al(|k| k.ag_indirme_sn),
        ag_yukleme_sn: al(|k| k.ag_yukleme_sn),
        fan_devir: al(|k| k.fan_devir),
        gpular: gpulari_birlestir(kayitlar),
        programlar: programlari_birlestir(kayitlar),
        program_sure_ms: kayitlar.iter().fold(0, |t, k| t.saturating_add(k.program_sure_ms)),
        disk_programi: disk_programini_birlestir(kayitlar),
        ros: roslari_birlestir(kayitlar),
    })
}

/// Payı süreyle ağırlıklı en büyük olan program. Bakılmayan süre payı düşürmez.
pub(crate) fn disk_programini_birlestir<'a>(kayitlar: impl IntoIterator<Item = &'a Kayit>) -> Option<DiskProgrami> {
    let mut toplam = 0.0;
    let mut paylar: Vec<(&str, f64)> = Vec::new();
    for (sure, p) in kayitlar.into_iter().filter_map(|k| Some((k.sure_ms.max(1) as f64, k.disk_programi.as_ref()?))) {
        toplam += sure;
        match paylar.iter_mut().find(|(ad, _)| *ad == p.ad) {
            Some((_, t)) => *t += p.pay * sure,
            None => paylar.push((&p.ad, p.pay * sure)),
        }
    }
    let (ad, pay) = paylar.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(DiskProgrami { ad: ad.to_owned(), pay: pay / toplam })
}

/// (süre, değer) çiftlerinin ağırlıklı ortalaması ve tepesi; değeri olmayan kayıt hesaba girmez.
fn agirlikli(degerler: impl Iterator<Item = (u64, Option<Deger>)>) -> Option<Deger> {
    let (mut toplam, mut agirlik, mut tepe) = (0.0, 0.0, f64::MIN);
    for (sure, d) in degerler.filter_map(|(s, d)| Some((s.max(1) as f64, d?))) {
        toplam += d.ort * sure;
        agirlik += sure;
        tepe = tepe.max(d.tepe);
    }
    (agirlik > 0.0).then(|| Deger { ort: toplam / agirlik, tepe })
}

/// GPU'lar sıra ve ada göre eşlenir.
fn gpulari_birlestir(kayitlar: &[Kayit]) -> Vec<GpuKaydi> {
    let mut anahtarlar: Vec<(usize, &str)> = Vec::new();
    for a in kayitlar.iter().flat_map(|k| k.gpular.iter().enumerate()).map(|(i, g)| (i, g.ad.as_str())) {
        if !anahtarlar.contains(&a) && anahtarlar.len() < EN_COK_GPU {
            anahtarlar.push(a);
        }
    }
    anahtarlar
        .into_iter()
        .map(|(i, ad)| {
            let al = |f: fn(&GpuKaydi) -> Option<Deger>| {
                agirlikli(kayitlar.iter().map(|k| (k.sure_ms, k.gpular.get(i).filter(|g| g.ad == ad).and_then(f))))
            };
            GpuKaydi {
                ad: ad.to_owned(),
                kullanim: al(|g| g.kullanim),
                sicaklik_c: al(|g| g.sicaklik_c),
                vram: al(|g| g.vram),
                guc_w: al(|g| g.guc_w),
                guc_siniri_w: al(|g| g.guc_siniri_w),
                sicaklik_kisma: al(|g| g.sicaklik_kisma),
                guc_kisma: al(|g| g.guc_kisma),
            }
        })
        .collect()
}

/// Topic'ler ada göre eşlenir; ölçülmediği süre hızını seyreltmez.
fn roslari_birlestir(kayitlar: &[Kayit]) -> Option<RosKaydi> {
    let mut toplam: Option<RosKaydi> = None;
    let mut gorulen: Vec<(&str, Vec<(u64, &TopicKaydi)>)> = Vec::new();
    for (sure, r) in kayitlar.iter().filter_map(|k| Some((k.sure_ms, k.ros.as_ref()?))) {
        let t = toplam.get_or_insert_default();
        t.kaybolanlar.extend_from_slice(&r.kaybolanlar);
        t.kaybolan_fazla = t.kaybolan_fazla.saturating_add(r.kaybolan_fazla);
        t.sinirla();
        t.domain = r.domain.or(t.domain);
        t.dugum_sayisi = t.dugum_sayisi.max(r.dugum_sayisi);
        for topic in &r.topicler {
            match gorulen.iter().position(|(ad, _)| *ad == topic.ad) {
                Some(i) => gorulen[i].1.push((sure, topic)),
                None if gorulen.len() < EN_COK_TOPIC => gorulen.push((&topic.ad, vec![(sure, topic)])),
                None => {}
            }
        }
    }
    let mut toplam = toplam?;
    toplam.topicler = gorulen
        .into_iter()
        .map(|(ad, liste)| {
            let hz = agirlikli(liste.iter().map(|(s, t)| (*s, t.hz.map(|h| Deger::tek(h.ort)))));
            let en_az = liste.iter().filter_map(|(_, t)| t.hz).map(|h| h.en_az).fold(f64::MAX, f64::min);
            TopicKaydi {
                ad: ad.to_owned(),
                hz: hz.map(|h| Hiz { ort: h.ort, en_az }),
                yas_ms: agirlikli(liste.iter().map(|(s, t)| (*s, t.yas_ms))),
            }
        })
        .collect();
    Some(toplam)
}

/// Program her taramada listeye girmeyebilir. Listede olmadığı sürede CPU'su 0 sayılır: ortalama
/// "en az bu kadar" demektir. RAM ve bekleme yalnız görüldüğü taramaların ortalamasıdır.
fn programlari_birlestir(kayitlar: &[Kayit]) -> Vec<Program> {
    let toplam: f64 = kayitlar.iter().map(|k| k.program_sure_ms as f64).sum();
    let mut gorulen: BTreeMap<&str, Vec<(u64, &Program)>> = BTreeMap::new();
    for k in kayitlar {
        for p in &k.programlar {
            gorulen.entry(&p.ad).or_default().push((k.program_sure_ms, p));
        }
    }
    gorulen
        .into_iter()
        .map(|(ad, liste)| Program {
            ad: ad.to_owned(),
            cpu: Deger {
                ort: liste.iter().map(|(s, p)| *s as f64 * p.cpu.ort).sum::<f64>() / toplam.max(1.0),
                tepe: liste.iter().map(|(_, p)| p.cpu.tepe).fold(0.0, f64::max),
            },
            ram: agirlikli(liste.iter().map(|(s, p)| (*s, Some(p.ram)))).unwrap_or_default(),
            bekleme: agirlikli(liste.iter().map(|(s, p)| (*s, p.bekleme))),
        })
        .collect()
}

/// CPU'da ve RAM'de ilk beşin birleşimi, CPU sırasıyla.
pub fn one_cikanlar(mut programlar: Vec<Program>) -> Vec<Program> {
    programlar.sort_by(|a, b| b.ram.ort.total_cmp(&a.ram.ort));
    // İlk beş RAM'den gelir; kalanların CPU'da ilk beşe girenleri de alınır.
    let mut cpu_sirasi: Vec<usize> = (0..programlar.len()).collect();
    cpu_sirasi.sort_by(|a, b| programlar[*b].cpu.ort.total_cmp(&programlar[*a].cpu.ort));
    let mut kalan: Vec<bool> = (0..programlar.len()).map(|i| i < PROGRAM_SAYISI).collect();
    for i in cpu_sirasi.into_iter().take(PROGRAM_SAYISI) {
        // Hiç CPU harcamayan program CPU listesine girmez.
        kalan[i] |= programlar[i].cpu.ort > 0.0;
    }
    let mut kalan = kalan.into_iter();
    programlar.retain(|_| kalan.next().unwrap_or(false));
    programlar.sort_by(|a, b| b.cpu.ort.total_cmp(&a.cpu.ort));
    programlar
}

/// İki zaman aralığının yan yana özeti.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Karsilastirma {
    /// O aralıkta kayıt yoksa `None`.
    pub birinci: Option<Kayit>,
    pub ikinci: Option<Kayit>,
    /// En az bir aralıkta öne çıkan programlar; önce CPU'su en çok değişen.
    pub programlar: Vec<ProgramFarki>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProgramFarki {
    pub ad: String,
    /// `None`: o aralıkta listeye hiç girmedi (kullanımı sıfır demek değildir).
    pub birinci: Option<Program>,
    pub ikinci: Option<Program>,
}

pub fn karsilastir(birinci: &[Kayit], ikinci: &[Kayit]) -> Karsilastirma {
    let hepsi = [sayilari_birlestir(birinci), sayilari_birlestir(ikinci)];
    let kisa = hepsi.clone().map(|k| {
        k.map(|mut k| {
            k.programlar = one_cikanlar(k.programlar);
            k
        })
    });
    let mut adlar: Vec<&str> = kisa.iter().flatten().flat_map(|k| &k.programlar).map(|p| p.ad.as_str()).collect();
    adlar.sort_unstable();
    adlar.dedup();
    let bul = |k: &Option<Kayit>, ad: &str| k.as_ref()?.programlar.iter().find(|p| p.ad == ad).cloned();
    let mut programlar: Vec<ProgramFarki> = adlar
        .into_iter()
        .map(|ad| ProgramFarki { ad: ad.to_owned(), birinci: bul(&hepsi[0], ad), ikinci: bul(&hepsi[1], ad) })
        .collect();
    let cpu = |p: &Option<Program>| p.as_ref().map_or(0.0, |p| p.cpu.ort);
    let fark = |p: &ProgramFarki| (cpu(&p.ikinci) - cpu(&p.birinci)).abs();
    programlar.sort_by(|a, b| fark(b).total_cmp(&fark(a)));
    let [birinci, ikinci] = kisa;
    Karsilastirma { birinci, ikinci, programlar }
}

/// `$XDG_STATE_HOME/sysblackbox` ya da `~/.local/state/sysblackbox`.
pub fn kayit_klasoru() -> Option<PathBuf> {
    let mutlak = |ad: &str| std::env::var_os(ad).map(PathBuf::from).filter(|p| p.is_absolute());
    let kok = mutlak("XDG_STATE_HOME").or_else(|| Some(mutlak("HOME")?.join(".local/state")))?;
    Some(kok.join("sysblackbox"))
}

fn on_ek(katman: Katman) -> &'static str {
    match katman {
        Katman::Ayrinti => "ayrinti-v1-",
        Katman::Ozet => "ozet-v1-",
    }
}

pub fn dosya_adi(katman: Katman, no: u64) -> String {
    format!("{}{no:08}.jsonl", on_ek(katman))
}

fn dosya_no(katman: Katman, ad: &str) -> Option<u64> {
    let no = ad.strip_prefix(on_ek(katman))?.strip_suffix(".jsonl")?;
    (no.len() == 8 && no.bytes().all(|b| b.is_ascii_digit())).then(|| no.parse().ok())?
}

/// Katmanın dosyaları, yazılış sırasıyla. Klasör yoksa ya da sembolik bağsa boş.
pub fn dosyalar(klasor: &Path, katman: Katman) -> Vec<(u64, PathBuf)> {
    let gercek = std::fs::symlink_metadata(klasor).is_ok_and(|b| b.is_dir());
    let Some(girdiler) = gercek.then(|| std::fs::read_dir(klasor).ok()).flatten() else { return Vec::new() };
    let mut liste: Vec<(u64, PathBuf)> = girdiler
        .flatten()
        .filter_map(|g| Some((dosya_no(katman, g.file_name().to_str()?)?, g.path())))
        .collect();
    liste.sort_unstable();
    liste
}

/// `bas_ms` ile `son_ms` arasında biten kayıtlar, zaman sırasıyla. Asla hata vermez:
/// bozuk ya da yarım satır atlanır, sembolik bağ ve özel dosya açılmaz.
///
/// Ajan diske toplu yazar; en yeni kayıtlar `yazma_araligi_sn` kadar gecikebilir.
/// Uyku boşluğu, bir kaydın `baslangic_ms` değeri ile öncekinin `zaman_ms` değeri arasındaki farktır.
pub fn oku(klasor: &Path, katman: Katman, bas_ms: u64, son_ms: u64) -> Vec<Kayit> {
    let liste = dosyalar(klasor, katman);
    let mut kayitlar = Vec::new();
    for (_, yol) in &liste[liste.len().saturating_sub(EN_COK_DOSYA)..] {
        let Ok(icerik) = sinirli_oku(yol) else { continue };
        let uygun = satirlar(&icerik).filter(|k| (bas_ms..=son_ms).contains(&k.zaman_ms));
        kayitlar.extend(uygun.take(EN_COK_KAYIT - kayitlar.len()));
    }
    // Saat geri alındıysa yazılış sırası zaman sırası değildir.
    kayitlar.sort_by_key(|k| k.zaman_ms);
    kayitlar
}

fn satirlar(icerik: &[u8]) -> impl Iterator<Item = Kayit> + '_ {
    icerik
        .split(|b| *b == b'\n')
        .filter(|s| s.first() == Some(&b'{') && s.len() <= EN_BUYUK_KAYIT_SATIRI)
        .filter_map(|s| serde_json::from_slice::<Kayit>(s).ok())
        .filter(|k| k.zaman_ms > 0)
        .map(Kayit::temizle)
}

/// Dosyadaki ilk sağlam kaydın zamanı.
pub fn ilk_zaman(yol: &Path) -> Option<u64> {
    let icerik = sinirli_oku(yol).ok()?;
    let ilk = satirlar(&icerik).next()?;
    Some(ilk.zaman_ms)
}

fn sinirli_oku(yol: &Path) -> io::Result<Vec<u8>> {
    let bilgi = std::fs::symlink_metadata(yol)?;
    let dosya = bilgi.is_file().then(|| File::open(yol)).ok_or(ErrorKind::InvalidInput)??;
    // Denetim ile açma arasında dosya değiştirilmiş olabilir.
    let acilan = dosya.metadata()?;
    if (acilan.dev(), acilan.ino()) != (bilgi.dev(), bilgi.ino()) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut icerik = Vec::new();
    dosya.take(EN_BUYUK_KAYIT_DOSYASI).read_to_end(&mut icerik)?;
    Ok(icerik)
}

/// Bütün kaydı siler, silinen dosya sayısını verir. Klasöre ve başka dosyalara dokunmaz.
/// Ajan çalışırken de çağrılabilir: henüz yazılmamış kayıtları atar, yeni dosyayla sürdürür.
pub fn sil(klasor: &Path) -> io::Result<usize> {
    let mut sayi = 0;
    for (_, yol) in [Katman::Ayrinti, Katman::Ozet].into_iter().flat_map(|k| dosyalar(klasor, k)) {
        match std::fs::remove_file(yol) {
            Ok(()) => sayi += 1,
            // Ajan eskiyen dosyayı aynı anda silmiş olabilir.
            Err(h) if h.kind() == ErrorKind::NotFound => {}
            Err(h) => return Err(h),
        }
    }
    Ok(sayi)
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::olcum::{AgArayuzu, AgTuru, Bellek, Cekirdek, Cpu, Disk, Fan, Gpu, GpuKisitlama, Olcum, Zorlanma};
    use std::os::unix::fs::symlink;

    struct Gecici(PathBuf);

    impl Gecici {
        fn yeni(ad: &str) -> Self {
            let yol = std::env::temp_dir().join(format!("sysblackbox-kayit-{ad}-{}", std::process::id()));
            std::fs::create_dir(&yol).unwrap();
            Gecici(yol)
        }
    }

    impl Drop for Gecici {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn kayit(zaman_sn: u64, sure_sn: u64, cpu: f64) -> Kayit {
        Kayit { zaman_ms: zaman_sn * 1000, sure_ms: sure_sn * 1000, cpu: Some(Deger::tek(cpu)), ..Default::default() }
    }

    fn program(ad: &str, cpu: f64, ram: f64) -> Program {
        Program { ad: ad.into(), cpu: Deger::tek(cpu), ram: Deger::tek(ram), bekleme: None }
    }

    fn satir(k: &Kayit) -> String {
        serde_json::to_string(k).unwrap() + "\n"
    }

    #[test]
    fn olcum_kayda_cevrilir() {
        let disk = |o, m| Disk { okuma_bayt_sn: o, mesgul_yuzde: m, ..Default::default() };
        let o = AjanOlcumu {
            olcum: Olcum {
                zaman_ms: 5000,
                cpu: Cpu { kullanim_yuzde: 40.0, cekirdekler: vec![Cekirdek::default()], ..Default::default() },
                bellek: Bellek { toplam: 100, kullanilan: 60, ..Default::default() },
                diskler: vec![disk(10, 5.0), disk(20, 70.0)],
                gpular: vec![Gpu { ad: "G".into(), kullanim_yuzde: Some(9), ..Default::default() }],
            },
            zorlanma: Zorlanma {
                bellek_baski: Some(Baski { bir_kismi: 3.0, tamami: Some(1.0) }),
                gpu_kisitlama: vec![Some(GpuKisitlama { sicaklik: false, guc: true })],
                ..Default::default()
            },
        };
        let k = Kayit::olcumden(&o, 1000);
        assert_eq!((k.zaman_ms, k.baslangic_ms(), k.ram_toplam), (5000, 4000, 100));
        assert_eq!((k.cpu, k.ram), (Some(Deger::tek(40.0)), Some(Deger::tek(60.0))));
        assert_eq!((k.disk_okuma_sn, k.disk_mesgul), (Some(Deger::tek(30.0)), Some(Deger::tek(70.0))));
        assert_eq!((k.bellek_baski, k.bellek_tam_baski), (Some(Deger::tek(3.0)), Some(Deger::tek(1.0))));
        assert_eq!((k.cpu_sicaklik_c, k.cpu_isi_kisma_ms, k.disk_baski), (None, None, None));
        let g = &k.gpular[0];
        assert_eq!((g.sicaklik_kisma, g.guc_kisma), (Some(Deger::tek(0.0)), Some(Deger::tek(100.0))));
        // Okunamayan ölçüm sıfır değil, yoktur.
        let bos = Kayit::olcumden(&AjanOlcumu::default(), 1000);
        assert_eq!((bos.cpu, bos.ram, bos.disk_mesgul), (None, None, None));
    }

    #[test]
    fn ag_fan_ve_watt_kayda_girer_eski_satir_okunur() {
        let arayuz = |tur, hiz| AgArayuzu {
            tur,
            indirme_bayt_sn: Some(hiz),
            yukleme_bayt_sn: Some(1),
            ..Default::default()
        };
        let cpu = Cpu { guc_w: Some(42.0), ..Default::default() };
        let s = AjanSatiri {
            ajan: AjanOlcumu { olcum: Olcum { cpu, ..Default::default() }, ..Default::default() },
            ag: vec![arayuz(AgTuru::Kablolu, 100), arayuz(AgTuru::Kablosuz, 50), arayuz(AgTuru::Sanal, 9)],
            fanlar: [1200, 3100].map(|devir| Fan { devir, ..Default::default() }).into(),
            ..Default::default()
        };
        let k = Kayit { zaman_ms: 1000, ..Kayit::satirdan(&s, 1000) };
        assert_eq!((k.ag_indirme_sn, k.ag_yukleme_sn), (Some(Deger::tek(150.0)), Some(Deger::tek(2.0))));
        assert_eq!((k.fan_devir, k.cpu_guc_w), (Some(Deger::tek(3100.0)), Some(Deger::tek(42.0))));
        assert_eq!(serde_json::from_str::<Kayit>(&satir(&k)).unwrap(), k);
        // Önceki sürümün satırı: alanlar yok, birleşince de uydurulmaz ve seyreltilmez.
        let eski: Kayit = serde_json::from_str(r#"{"z":2000,"s":1000,"cpu":[1,2],"ram_t":5}"#).unwrap();
        assert_eq!((eski.ag_indirme_sn, eski.fan_devir, eski.cpu_guc_w), (None, None, None));
        assert!(eski.cpu.is_some());
        let t = birlestir(&[eski.clone(), k.clone()]).unwrap();
        assert_eq!((t.ag_indirme_sn, t.fan_devir, t.cpu_guc_w), (k.ag_indirme_sn, k.fan_devir, k.cpu_guc_w));
        assert!(!satir(&eski).contains("ag_"));
        assert_eq!(Kayit::satirdan(&AjanSatiri::default(), 1000).ag_indirme_sn, None);
    }

    fn ros(hz: f64, en_az: f64, kayip: &[&str]) -> Option<RosKaydi> {
        let kaybolan = |ad: &&str| KaybolanDugum { ad: ad.to_string(), son_gorulme_ms: 5 };
        Some(RosKaydi {
            topicler: vec![TopicKaydi { ad: "/tarama".into(), hz: Some(Hiz { ort: hz, en_az }), yas_ms: None }],
            kaybolanlar: kayip.iter().map(kaybolan).collect(),
            domain: Some(7),
            dugum_sayisi: Some(kayip.len() as u32),
            ..Default::default()
        })
    }

    #[test]
    fn ros_kaydi_yazilir_birlesir_eski_satir_okunur() {
        let a = Kayit { ros: ros(20.0, 19.0, &["/lidar"]), ..kayit(10, 10, 1.0) };
        let s = satir(&a);
        assert!(s.contains(r#""ros":{"t":[{"ad":"/tarama","hz":[20.0,19.0]}],"kayip":[{"ad":"/lidar","z":5}],"d":7,"n":1}"#), "{s}");
        assert_eq!(serde_json::from_str::<Kayit>(&s).unwrap(), a);
        // Önceki sürümün satırı okunur; ROS kaydı kapalıyken satır eskisiyle aynıdır.
        let eski: Kayit = serde_json::from_str(r#"{"z":2000,"s":1000,"cpu":[1,2],"ram_t":5}"#).unwrap();
        assert_eq!(eski.ros, None);
        assert_eq!(satir(&eski), "{\"z\":2000,\"s\":1000,\"cpu\":[1,2],\"ram_t\":5}\n");

        // Süreyle ağırlıklı ortalama, en düşük hız; köprünün kapalı olduğu süre hızı seyreltmez.
        let b = Kayit { ros: ros(5.0, 4.5, &["/kamera"]), ..kayit(50, 30, 1.0) };
        let t = birlestir(&[a, kayit(20, 10, 1.0), b]).unwrap().ros.unwrap();
        assert_eq!(t.topicler[0].hz, Some(Hiz { ort: 8.75, en_az: 4.5 }));
        assert_eq!(t.kaybolanlar.iter().map(|k| k.ad.as_str()).collect::<Vec<_>>(), ["/lidar", "/kamera"]);
        assert_eq!((t.domain, t.dugum_sayisi), (Some(7), Some(1)));
        // Domain eklenmeden önce yazılmış ROS kaydı da okunur; "node yok" ile "bilinmiyor" karışmaz.
        let onceki: RosKaydi = serde_json::from_str(r#"{"t":[{"ad":"/a","hz":[1,1]}]}"#).unwrap();
        assert_eq!((onceki.domain, onceki.dugum_sayisi), (None, None));
        let bos_ag = RosKaydi { domain: Some(0), dugum_sayisi: Some(0), ..Default::default() };
        assert_eq!(serde_json::to_string(&bos_ag).unwrap(), r#"{"d":0,"n":0}"#);
        assert_eq!(birlestir(&[eski]).unwrap().ros, None);
    }

    #[test]
    fn ros_kaydi_sinirli() {
        let adlar: Vec<String> = (0..40).map(|i| format!("/n{i}")).collect();
        let kayip: Vec<&str> = adlar.iter().map(String::as_str).collect();
        let k = Kayit { ros: ros(1.0, 1.0, &kayip), ..kayit(10, 10, 1.0) };
        for r in [k.clone().temizle().ros.unwrap(), birlestir(std::slice::from_ref(&k)).unwrap().ros.unwrap()] {
            assert_eq!((r.kaybolanlar.len(), r.kaybolan_fazla), (EN_COK_KAYBOLAN, 24));
            // En yeniler kalır.
            assert_eq!(r.kaybolanlar.last().unwrap().ad, "/n39");
        }
        let mut kotu = k;
        let r = kotu.ros.as_mut().unwrap();
        r.topicler = (0..99).map(|i| TopicKaydi { ad: format!("/\u{1b}[31m{i}{}", "a".repeat(999)), ..Default::default() }).collect();
        let birlesen = birlestir(std::slice::from_ref(&kotu)).unwrap().ros.unwrap();
        assert_eq!(birlesen.topicler.len(), EN_COK_TOPIC);
        let r = kotu.temizle().ros.unwrap();
        assert_eq!(r.topicler.len(), EN_COK_TOPIC);
        assert!(r.topicler.iter().all(|t| t.ad.len() == EN_UZUN_ROS_ADI && !t.ad.contains('\u{1b}')));
    }

    #[test]
    fn satir_kisa_ve_geri_okunur() {
        let mut k = kayit(10, 10, 12.34);
        k.ram = Some(Deger { ort: 8e9, tepe: 9e9 });
        k.programlar = vec![program("firefox", 2.0, 1e9)];
        let s = satir(&k);
        assert!(s.contains(r#""cpu":[12.3,12.3]"#) && s.contains(r#""ram":[8000000000,9000000000]"#), "{s}");
        assert!(!s.contains("null"));
        let geri: Kayit = serde_json::from_str(&s).unwrap();
        assert_eq!((geri.cpu, geri.ram, &geri.programlar), (Some(Deger::tek(12.3)), k.ram, &k.programlar));
    }

    #[test]
    fn birlestirme_sureyle_agirlikli() {
        let mut a = kayit(10, 10, 10.0);
        a.cpu_isi_kisma_ms = Some(100);
        let mut b = kayit(40, 30, 50.0);
        b.cpu = Some(Deger { ort: 50.0, tepe: 90.0 });
        b.cpu_isi_kisma_ms = Some(50);
        b.disk_mesgul = Some(Deger::tek(7.0));
        let t = birlestir(&[a, b]).unwrap();
        assert_eq!((t.zaman_ms, t.sure_ms, t.cpu_isi_kisma_ms), (40_000, 40_000, Some(150)));
        assert_eq!(t.cpu, Some(Deger { ort: 40.0, tepe: 90.0 }));
        // Yalnız bir kayıtta bulunan değer seyreltilmez.
        assert_eq!((t.disk_mesgul, t.ram), (Some(Deger::tek(7.0)), None));
        assert_eq!(birlestir(&[]), None);
    }

    #[test]
    fn program_ortalamasi_gorulmedigi_sureyi_sifir_sayar() {
        let mut a = kayit(30, 30, 0.0);
        (a.program_sure_ms, a.programlar) = (30_000, vec![program("x", 40.0, 100.0), program("y", 5.0, 10.0)]);
        let mut b = kayit(60, 30, 0.0);
        (b.program_sure_ms, b.programlar) = (30_000, vec![program("y", 7.0, 30.0)]);
        let t = birlestir(&[a, kayit(40, 10, 0.0), b]).unwrap();
        assert_eq!(t.programlar[0].cpu, Deger { ort: 20.0, tepe: 40.0 });
        assert_eq!(t.programlar[0].ram.ort, 100.0);
        assert_eq!((t.programlar[1].cpu.ort, t.programlar[1].ram.ort), (6.0, 20.0));
        assert_eq!(t.program_sure_ms, 60_000);
    }

    #[test]
    fn one_cikanlar_iki_listenin_birlesimi() {
        let mut p: Vec<Program> = (0..20).map(|i| program(&format!("c{i}"), f64::from(i), 1.0)).collect();
        p.extend((0..20).map(|i| program(&format!("r{i}"), 0.0, 100.0 + f64::from(i))));
        let s = one_cikanlar(p);
        assert_eq!(s.len(), 10);
        assert_eq!(s[..5].iter().map(|p| p.ad.as_str()).collect::<Vec<_>>(), ["c19", "c18", "c17", "c16", "c15"]);
        assert!(s[5..].iter().all(|p| p.ad.starts_with("r1")));
        // Boştaki makinede CPU'su sıfır olanlar listeyi doldurmaz.
        assert_eq!(one_cikanlar((0..9).map(|i| program("b", 0.0, f64::from(i))).collect()).len(), 5);
    }

    #[test]
    fn iki_zaman_karsilastirilir() {
        let mut dun = kayit(100, 10, 20.0);
        (dun.program_sure_ms, dun.programlar) = (10_000, vec![program("ortak", 5.0, 1.0), program("eski", 2.0, 1.0)]);
        let mut bugun = kayit(200, 10, 80.0);
        (bugun.program_sure_ms, bugun.programlar) =
            (10_000, vec![program("ortak", 6.0, 1.0), program("yeni", 60.0, 1.0)]);
        let k = karsilastir(&[dun.clone()], &[bugun]);
        assert_eq!(k.birinci.unwrap().cpu.unwrap().ort, 20.0);
        assert_eq!(k.ikinci.unwrap().cpu.unwrap().tepe, 80.0);
        assert_eq!(k.programlar.iter().map(|p| p.ad.as_str()).collect::<Vec<_>>(), ["yeni", "eski", "ortak"]);
        assert!(k.programlar[0].birinci.is_none() && k.programlar[1].ikinci.is_none());
        assert_eq!(k.programlar[2].ikinci.as_ref().unwrap().cpu.ort, 6.0);
        let bos = karsilastir(&[dun], &[]);
        assert!(bos.birinci.is_some() && bos.ikinci.is_none() && bos.programlar.len() == 2);
    }

    #[test]
    fn dosya_adlari() {
        assert_eq!(dosya_adi(Katman::Ayrinti, 12), "ayrinti-v1-00000012.jsonl");
        assert_eq!(dosya_no(Katman::Ayrinti, "ayrinti-v1-00000012.jsonl"), Some(12));
        for ad in ["ozet-v1-00000012.jsonl", "ayrinti-v1-+0000012.jsonl", "ayrinti-v1-12.jsonl", "ayrinti-v2-00000012.jsonl"] {
            assert_eq!(dosya_no(Katman::Ayrinti, ad), None, "{ad}");
        }
    }

    #[test]
    fn yarim_ve_bozuk_satir_atlanir_zaman_siralanir() {
        let g = Gecici::yeni("yarim");
        let (bir, iki) = (satir(&kayit(100, 10, 1.0)), satir(&kayit(110, 10, 2.0)));
        // Yarım satırın ardından ajan yeni satırdan sürdürür.
        let icerik = format!("{bir}{}\nbozuk\n\n[1,2]\n{{}}\n{iki}", &iki[..20]);
        std::fs::write(g.0.join(dosya_adi(Katman::Ayrinti, 1)), icerik).unwrap();
        // Saat geri alınmış: sonraki dosyanın zamanı daha eski, son satırı yarım.
        let geri = satir(&kayit(50, 10, 3.0));
        std::fs::write(g.0.join(dosya_adi(Katman::Ayrinti, 2)), format!("{geri}{}", &bir[..bir.len() - 5])).unwrap();
        let zaman = |b, s| oku(&g.0, Katman::Ayrinti, b, s).iter().map(|k| k.zaman_ms / 1000).collect::<Vec<_>>();
        assert_eq!(zaman(0, u64::MAX), [50, 100, 110]);
        assert_eq!(zaman(100_000, 100_000), [100]);
        assert!(oku(&g.0, Katman::Ozet, 0, u64::MAX).is_empty());
        assert_eq!(ilk_zaman(&g.0.join(dosya_adi(Katman::Ayrinti, 2))), Some(50_000));
    }

    #[test]
    fn dev_dosya_ve_dusmanca_icerik_sinirli_okunur() {
        let g = Gecici::yeni("dev");
        let yol = g.0.join(dosya_adi(Katman::Ayrinti, 1));
        let mut k = kayit(1, 1, 1.0);
        k.programlar = (0..500).map(|_| program("a\u{1b}[31m\nçok uzun bir program adı", 1.0, 1.0)).collect();
        std::fs::write(&yol, satir(&k)).unwrap();
        // Seyrek dosya: 1 TB görünür, diskte yer kaplamaz.
        File::options().append(true).open(&yol).unwrap().set_len(1 << 40).unwrap();
        let okunan = oku(&g.0, Katman::Ayrinti, 0, u64::MAX);
        assert_eq!((okunan.len(), okunan[0].programlar.len()), (1, 2 * PROGRAM_SAYISI));
        let ad = &okunan[0].programlar[0].ad;
        assert!(ad.chars().count() == EN_UZUN_AD && !ad.chars().any(char::is_control), "{ad}");
        std::fs::write(&yol, r#"{"z":1,"s":18446744073709551615,"cpu":[1e999,1]}"#).unwrap();
        assert!(oku(&g.0, Katman::Ayrinti, 0, u64::MAX).is_empty());
    }

    #[test]
    fn baglar_izlenmez_silme_yalniz_kayda_dokunur() {
        let g = Gecici::yeni("sil");
        let (k, dis) = (g.0.join("k"), g.0.join("dis"));
        std::fs::create_dir(&k).unwrap();
        std::fs::write(&dis, satir(&kayit(1, 1, 1.0))).unwrap();
        symlink(&dis, k.join(dosya_adi(Katman::Ayrinti, 1))).unwrap();
        std::fs::write(k.join(dosya_adi(Katman::Ozet, 1)), satir(&kayit(1, 1, 1.0))).unwrap();
        std::fs::write(k.join("not.txt"), "x").unwrap();
        assert!(oku(&k, Katman::Ayrinti, 0, u64::MAX).is_empty());
        assert_eq!(oku(&k, Katman::Ozet, 0, u64::MAX).len(), 1);

        let bag = g.0.join("bag");
        symlink(&k, &bag).unwrap();
        assert!(oku(&bag, Katman::Ozet, 0, u64::MAX).is_empty());
        assert_eq!(sil(&bag).unwrap(), 0);
        assert_eq!(sil(&k).unwrap(), 2);
        assert!(dis.exists() && k.join("not.txt").exists());
        assert_eq!(sil(&g.0.join("yok")).unwrap(), 0);
    }
}
