//! Kara kutu: ölçümleri özetleyip diske yazar. Biçim ve okuma `ortak::kayit` içindedir.
//!
//! Her ölçüm önce ayrıntılı kayda (10 sn), ayrıntılı kayıtlar da özete (5 dk) toplanır. Kayıtlar
//! bellekte birikir, yaklaşık dakikada bir yazılır. Saat değişirse ya da bilgisayar uyuyup
//! uyanırsa açık kayıtlar kapatılır; hiçbir kayıt boşluğun iki yanını birleştirmez.

mod disk_programlari;
mod programlar;
mod yazici;

use disk_programlari::{DiskKaynagi, DiskProgramlari};
use ortak::ayar::{Ayar, KaraKutuAyari, TeshisAyari};
use ortak::kayit::{birlestir, kayit_klasoru, DiskProgrami, Katman, Kayit, RosKaydi};
use ortak::olcum::AjanSatiri;
use ortak::teshis::disk_bekliyor;
use programlar::{ProgramKaynagi, Programlar};
use std::path::PathBuf;
use std::time::Duration;
use yazici::{Yazici, Yazma};

/// Duvar saati ile geçen süre bundan çok ayrılırsa saat değişmiş ya da bilgisayar uyumuştur.
const SAAT_SAPMASI_MS: u64 = 2000;
/// Disk doluyken bellekte en çok bu kadar kayıt bekler; eskisi atılır.
const EN_COK_BEKLEYEN: usize = 400;

pub struct KaraKutu {
    ayar: KaraKutuAyari,
    /// Yalnız disk beklemesinin eşikleri için.
    teshis: TeshisAyari,
    yazici: Yazici,
    kaynak: Box<dyn ProgramKaynagi>,
    disk_kaynagi: Box<dyn DiskKaynagi>,
    onceki: Option<An>,
    /// Henüz ayrıntılı kayda dönmemiş ölçümler.
    ornekler: Vec<Kayit>,
    /// Henüz özete dönmemiş ayrıntılı kayıtlar.
    ayrintilar: Vec<Kayit>,
    /// Yazılmayı bekleyenler.
    ayrinti_bekleyen: Vec<Kayit>,
    ozet_bekleyen: Vec<Kayit>,
    son_tarama: Duration,
    son_yazma: Duration,
    /// Sıçramayı anlamak için önceki kaydın CPU ve RAM yüzdesi.
    onceki_yuzde: Option<(f64, f64)>,
    hata_bildirildi: bool,
}

/// Aynı anın iki saati.
#[derive(Clone, Copy)]
struct An {
    /// Uykuda ilerlemeyen, geri gitmeyen saat.
    gecen: Duration,
    duvar_ms: u64,
}

impl KaraKutu {
    /// Ayardan kapalıysa ya da kayıt yeri yoksa `None`; o zaman hiçbir şey yazılmaz ve taranmaz.
    pub fn ac(ayar: &Ayar) -> Option<Self> {
        if !ayar.kara_kutu.acik {
            return None;
        }
        let Some(klasor) = kayit_klasoru() else {
            eprintln!("HOME ve XDG_STATE_HOME yok: kara kutu kapalı");
            return None;
        };
        Some(Self::yeni(ayar, klasor, Box::new(Programlar::yeni()), Box::new(DiskProgramlari::yeni())))
    }

    fn yeni(
        ayar: &Ayar,
        klasor: PathBuf,
        kaynak: Box<dyn ProgramKaynagi>,
        disk_kaynagi: Box<dyn DiskKaynagi>,
    ) -> Self {
        KaraKutu {
            ayar: ayar.kara_kutu.clone(),
            teshis: ayar.teshis.clone(),
            yazici: Yazici::yeni(klasor, &ayar.kara_kutu),
            kaynak,
            disk_kaynagi,
            onceki: None,
            ornekler: Vec::new(),
            ayrintilar: Vec::new(),
            ayrinti_bekleyen: Vec::new(),
            ozet_bekleyen: Vec::new(),
            son_tarama: Duration::ZERO,
            son_yazma: Duration::ZERO,
            onceki_yuzde: None,
            hata_bildirildi: false,
        }
    }

    /// `gecen`: ajan başlayalı geçen süre (uyku sayılmaz). Ayrıntılı kayıt tamamlandıysa onu verir.
    /// `ros`: önceki ölçümden beri gelen ROS verisi.
    pub fn ekle(&mut self, s: &AjanSatiri, ros: Option<RosKaydi>, gecen: Duration) -> Option<Kayit> {
        let simdi = An { gecen, duvar_ms: s.ajan.olcum.zaman_ms };
        let Some(once) = self.onceki.replace(simdi) else {
            // İlk ölçümün süresi belli değildir. Program kullanımı da iki tarama arasındaki farktır.
            self.kaynak.tara();
            (self.son_tarama, self.son_yazma) = (gecen, gecen);
            return None;
        };
        let sure_ms = gecen.saturating_sub(once.gecen).as_millis() as u64;
        if simdi.duvar_ms.abs_diff(once.duvar_ms.saturating_add(sure_ms)) > SAAT_SAPMASI_MS {
            self.ayrintiyi_kapat(None);
            self.ozeti_kapat();
            self.onceki_yuzde = None;
        }
        self.ornekler.push(Kayit { ros, ..Kayit::satirdan(s, sure_ms) });

        // Yarım ölçüm payı: aralık tam bölünmese de kayıt en yakın ölçümde kapanır.
        let mut tamamlanan = None;
        if toplam_ms(&self.ornekler) + sure_ms / 2 >= self.ayar.ayrinti_araligi_sn * 1000 {
            self.ayrintiyi_kapat(Some(gecen));
            tamamlanan = self.ayrintilar.last().cloned();
        }
        let yarim_ayrinti = self.ayar.ayrinti_araligi_sn * 500;
        if toplam_ms(&self.ayrintilar) + yarim_ayrinti >= self.ayar.ozet_araligi_dk * 60_000 {
            self.ozeti_kapat();
        }
        if gecen.saturating_sub(self.son_yazma) >= Duration::from_secs(self.ayar.yazma_araligi_sn) {
            self.son_yazma = gecen;
            self.yaz();
        }
        tamamlanan
    }

    /// `tarama_ani` verilirse gerekiyorsa programlara da bakılır.
    fn ayrintiyi_kapat(&mut self, tarama_ani: Option<Duration>) {
        let Some(mut k) = birlestir(&self.ornekler) else { return };
        self.ornekler.clear();
        if let Some(gecen) = tarama_ani {
            let gecen_ms = gecen.saturating_sub(self.son_tarama).as_millis() as u64;
            let yarim_ayrinti = self.ayar.ayrinti_araligi_sn * 500;
            // Sıçramaya da en çok ayrıntılı kayıt başına bir kez bakılır.
            if self.sicradi(&k) || gecen_ms + yarim_ayrinti >= self.ayar.program_araligi_sn * 1000 {
                k.programlar = self.kaynak.tara();
                k.program_sure_ms = gecen_ms;
                self.son_tarama = gecen;
            }
        }
        k.disk_programi = self.diski_yoran(&k, tarama_ani.is_some());
        self.ayrintilar.push(k.clone());
        sinirli_ekle(&mut self.ayrinti_bekleyen, k);
    }

    /// Süreçlere yalnız disk beklenirken, ayrıntılı kayıt başına bir kez bakılır. İlk bakış başlangıçtır;
    /// sonuç sonraki kayıtta çıkar. Görülen trafik azsa pay da düşük kalır.
    fn diski_yoran(&mut self, k: &Kayit, taranabilir: bool) -> Option<DiskProgrami> {
        if !taranabilir || !disk_bekliyor(k, &self.teshis) {
            self.disk_kaynagi.birak();
            return None;
        }
        let programlar = self.disk_kaynagi.tara()?;
        let hiz = [k.disk_okuma_sn, k.disk_yazma_sn].into_iter().flatten().map(|d| d.ort).sum::<f64>();
        let toplam = hiz * k.sure_ms as f64 / 1000.0;
        if toplam <= 0.0 {
            return None;
        }
        let (ad, bayt) = programlar.into_iter().max_by_key(|(_, b)| *b).unwrap_or_default();
        Some(DiskProgrami { ad, pay: (bayt as f64 * 100.0 / toplam).min(100.0) })
    }

    fn sicradi(&mut self, k: &Kayit) -> bool {
        let ram = k.ram.map_or(0.0, |r| r.ort * 100.0 / k.ram_toplam.max(1) as f64);
        let yeni = (k.cpu.map_or(0.0, |c| c.ort), ram);
        let eski = self.onceki_yuzde.replace(yeni);
        eski.is_some_and(|e| {
            yeni.0 - e.0 >= self.ayar.cpu_sicrama_yuzde as f64 || yeni.1 - e.1 >= self.ayar.ram_sicrama_yuzde as f64
        })
    }

    fn ozeti_kapat(&mut self) {
        if let Some(o) = birlestir(&self.ayrintilar) {
            self.ayrintilar.clear();
            sinirli_ekle(&mut self.ozet_bekleyen, o);
        }
    }

    fn yaz(&mut self) {
        if self.yazici.silinmis() {
            return self.unut();
        }
        let duvar_ms = self.onceki.map_or(0, |a| a.duvar_ms);
        let mut silinmis = false;
        for (katman, liste) in
            [(Katman::Ayrinti, &mut self.ayrinti_bekleyen), (Katman::Ozet, &mut self.ozet_bekleyen)]
        {
            if liste.is_empty() {
                continue;
            }
            match self.yazici.ekle(katman, liste, duvar_ms) {
                Ok(Yazma::Silinmis) => {
                    silinmis = true;
                    break;
                }
                Ok(Yazma::Yazildi) => {
                    liste.clear();
                    self.hata_bildirildi = false;
                }
                // Kayıtlar bellekte kalır, sonraki yazmada yeniden denenir.
                Err(h) if !self.hata_bildirildi => {
                    eprintln!("kara kutu yazılamadı, yeniden denenecek: {h}");
                    self.hata_bildirildi = true;
                }
                Err(_) => {}
            }
        }
        if silinmis {
            self.unut();
        }
    }

    /// Kullanıcı kaydı sildi: bellekte bekleyen eski kayıtlar da atılır.
    fn unut(&mut self) {
        self.yazici.unut();
        for liste in [&mut self.ornekler, &mut self.ayrintilar, &mut self.ayrinti_bekleyen, &mut self.ozet_bekleyen] {
            liste.clear();
        }
    }
}

impl Drop for KaraKutu {
    fn drop(&mut self) {
        self.ayrintiyi_kapat(None);
        self.ozeti_kapat();
        self.yaz();
    }
}

fn toplam_ms(kayitlar: &[Kayit]) -> u64 {
    kayitlar.iter().map(|k| k.sure_ms).sum()
}

fn sinirli_ekle(liste: &mut Vec<Kayit>, k: Kayit) {
    if liste.len() >= EN_COK_BEKLEYEN {
        liste.remove(0);
    }
    liste.push(k);
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::gecici::GeciciKlasor;
    use ortak::kayit::{oku, sil, Deger, Hiz, KaybolanDugum, Program, TopicKaydi};
    use ortak::olcum::{AjanOlcumu, Cekirdek, Cpu, Olcum};
    use std::cell::Cell;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::rc::Rc;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct SahteKaynak(Rc<Cell<u32>>);

    impl ProgramKaynagi for SahteKaynak {
        fn tara(&mut self) -> Vec<Program> {
            self.0.set(self.0.get() + 1);
            vec![Program { ad: "sahte".into(), cpu: Deger::tek(f64::from(self.0.get())), ..Default::default() }]
        }
    }

    /// Her taramada aynı programı verir; ilki başlangıçtır.
    #[derive(Default)]
    struct SahteDisk {
        basladi: bool,
        tarama: Rc<Cell<u32>>,
    }

    impl DiskKaynagi for SahteDisk {
        fn tara(&mut self) -> Option<Vec<(String, u64)>> {
            self.tarama.set(self.tarama.get() + 1);
            std::mem::replace(&mut self.basladi, true).then(|| vec![("az".into(), 10), ("rsync".into(), 600_000)])
        }

        fn birak(&mut self) {
            self.basladi = false;
        }
    }

    /// Duvar saati ile geçen süreyi ayrı ayrı ilerleten deneme düzeneği.
    struct Deneme {
        kutu: Option<KaraKutu>,
        tarama: Rc<Cell<u32>>,
        klasor: PathBuf,
        gecen: u64,
        duvar: u64,
        /// Her ölçümle birlikte verilen ROS verisi.
        ros: Option<RosKaydi>,
        /// `ekle` çağrılarının verdiği kayıtlar.
        tamamlanan: Vec<Kayit>,
    }

    impl Deneme {
        fn yeni(g: &GeciciKlasor) -> Self {
            let klasor = g.yol().join("durum/sysblackbox");
            let tarama = Rc::new(Cell::new(0));
            let ayar = Ayar::metinden("");
            let kaynak = Box::new(SahteKaynak(tarama.clone()));
            let kutu = KaraKutu::yeni(&ayar, klasor.clone(), kaynak, Box::new(SahteDisk::default()));
            // Dosyaların yazılış zamanı gerçek saatten gelir; deneme de şimdiden başlar.
            let duvar = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
            Deneme { kutu: Some(kutu), tarama, klasor, gecen: 0, duvar, ros: None, tamamlanan: Vec::new() }
        }

        fn ilerle(&mut self, sn: u64, cpu: f32) {
            for _ in 0..sn {
                let cpu = Cpu { kullanim_yuzde: cpu, cekirdekler: vec![Cekirdek::default()], ..Default::default() };
                let olcum = Olcum { zaman_ms: self.duvar * 1000, cpu, ..Default::default() };
                let ajan = AjanOlcumu { olcum, ..Default::default() };
                let s = AjanSatiri { ajan, ..Default::default() };
                self.tamamlanan.extend(self.kutu.as_mut().unwrap().ekle(&s, self.ros.clone(), Duration::from_secs(self.gecen)));
                self.gecen += 1;
                self.duvar += 1;
            }
        }

        fn oku(&self, katman: Katman) -> Vec<Kayit> {
            oku(&self.klasor, katman, 0, u64::MAX)
        }
    }

    fn dosya_sayisi(klasor: &Path) -> usize {
        std::fs::read_dir(klasor).map_or(0, |d| d.count())
    }

    #[test]
    fn on_saniyelik_kayit_dakikada_bir_yazilir() {
        let g = GeciciKlasor::yeni();
        let mut d = Deneme::yeni(&g);
        d.ilerle(60, 10.0);
        assert_eq!(dosya_sayisi(&d.klasor), 0);
        d.ilerle(1, 10.0);
        let k = d.oku(Katman::Ayrinti);
        assert_eq!(k.len(), 6);
        assert!(k.iter().all(|k| k.sure_ms == 10_000 && k.cpu == Some(Deger::tek(10.0))));
        assert!(k.windows(2).all(|c| c[1].baslangic_ms() == c[0].zaman_ms));
        // Bildirimler diske yazılan kayıtların aynısını görür.
        assert_eq!(d.tamamlanan, k);
        assert!(d.oku(Katman::Ozet).is_empty());
    }

    #[test]
    fn ozet_bes_dakikada_bir_ve_kapanista_yazilir() {
        let g = GeciciKlasor::yeni();
        let mut d = Deneme::yeni(&g);
        d.ilerle(301, 10.0);
        d.ilerle(35, 60.0);
        d.kutu = None;
        let o = d.oku(Katman::Ozet);
        assert_eq!(o.iter().map(|k| k.sure_ms).collect::<Vec<_>>(), [300_000, 35_000]);
        assert_eq!(o[1].cpu, Some(Deger::tek(60.0)));
        // Yarım kalan son ayrıntılı kayıt da kaybolmaz.
        let a = d.oku(Katman::Ayrinti);
        assert_eq!((a.len(), a.last().unwrap().sure_ms), (34, 5000));
    }

    #[test]
    fn programlara_seyrek_ve_sicramada_bakilir() {
        let g = GeciciKlasor::yeni();
        let mut d = Deneme::yeni(&g);
        // Başlangıç taraması ve 30, 60, 90. saniyeler.
        d.ilerle(91, 10.0);
        assert_eq!(d.tarama.get(), 4);
        // Sıçrama hemen taranır, yüksek kalan kullanım yeniden taratmaz.
        d.ilerle(10, 60.0);
        assert_eq!(d.tarama.get(), 5);
        d.ilerle(20, 60.0);
        assert_eq!(d.tarama.get(), 5);
        d.ilerle(10, 60.0);
        assert_eq!(d.tarama.get(), 6);
        d.kutu = None;
        let sureler: Vec<u64> = d.oku(Katman::Ayrinti).iter().map(|k| k.program_sure_ms).filter(|s| *s > 0).collect();
        assert_eq!(sureler, [30_000, 30_000, 30_000, 10_000, 30_000]);
    }

    #[test]
    fn diski_yoran_program_yalniz_baskida_aranir() {
        use ortak::olcum::{Baski, Disk, Zorlanma};
        let g = GeciciKlasor::yeni();
        let tarama = Rc::new(Cell::new(0));
        let disk = Box::new(SahteDisk { tarama: tarama.clone(), ..Default::default() });
        let ayar = Ayar::metinden("");
        let mut kutu = KaraKutu::yeni(&ayar, g.yol().join("d"), Box::new(SahteKaynak(Rc::default())), disk);
        let (mut sn, mut kayitlar) = (0, Vec::new());
        let mut ilerle = |sure: u64, baski: f32| {
            for _ in 0..sure {
                let diskler = vec![Disk { yazma_bayt_sn: 100_000, ..Default::default() }];
                let olcum = Olcum { zaman_ms: (1_000_000 + sn) * 1000, diskler, ..Default::default() };
                let disk_baski = Some(Baski { bir_kismi: baski, tamami: None });
                let ajan = AjanOlcumu { olcum, zorlanma: Zorlanma { disk_baski, ..Default::default() } };
                kayitlar.extend(kutu.ekle(&AjanSatiri { ajan, ..Default::default() }, None, Duration::from_secs(sn)));
                sn += 1;
            }
        };
        ilerle(31, 0.0);
        assert_eq!(tarama.get(), 0);
        ilerle(30, 50.0);
        assert_eq!(tarama.get(), 3);
        ilerle(10, 0.0);
        ilerle(10, 50.0);
        assert_eq!(tarama.get(), 4);
        // Baskının ilk kaydı başlangıçtır. Pay bütün disk trafiğine göredir: 600 KB / 1 MB.
        let paylar: Vec<_> = kayitlar.iter().map(|k| k.disk_programi.as_ref().map(|p| (p.ad.as_str(), p.pay))).collect();
        let r = Some(("rsync", 60.0));
        assert_eq!(paylar, [None, None, None, None, r, r, None, None]);
    }

    #[test]
    fn uyku_kayitlari_boler_ve_sureye_girmez() {
        let g = GeciciKlasor::yeni();
        let mut d = Deneme::yeni(&g);
        d.ilerle(16, 10.0);
        d.duvar += 3600;
        d.ilerle(10, 10.0);
        d.kutu = None;
        let k = d.oku(Katman::Ayrinti);
        assert_eq!(k.iter().map(|k| k.sure_ms / 1000).collect::<Vec<_>>(), [10, 5, 10]);
        assert_eq!(k[2].baslangic_ms() - k[1].zaman_ms, 3_600_000);
        assert_eq!(d.oku(Katman::Ozet).len(), 2);
    }

    #[test]
    fn saat_geri_alininca_kayit_surer() {
        let g = GeciciKlasor::yeni();
        let mut d = Deneme::yeni(&g);
        d.ilerle(61, 10.0);
        d.duvar -= 7200;
        d.ilerle(60, 20.0);
        d.kutu = None;
        let k = d.oku(Katman::Ayrinti);
        assert_eq!(k.len(), 12);
        assert!(k.windows(2).all(|c| c[0].zaman_ms < c[1].zaman_ms));
        // Eski saatli kayıtlar önce gelir; ikisi aynı kayıtta karışmaz.
        assert_eq!(k.iter().map(|k| k.cpu.unwrap().ort).collect::<Vec<_>>(), [vec![20.0; 6], vec![10.0; 6]].concat());
        // Küçük düzeltme (NTP) kaydı bölmez.
        let g = GeciciKlasor::yeni();
        let mut d = Deneme::yeni(&g);
        d.ilerle(5, 10.0);
        d.duvar -= 1;
        d.ilerle(6, 10.0);
        d.kutu = None;
        assert_eq!(d.oku(Katman::Ayrinti).len(), 1);
    }

    #[test]
    fn silinen_kayit_geri_gelmez_yeni_dosyayla_surer() {
        let g = GeciciKlasor::yeni();
        let mut d = Deneme::yeni(&g);
        d.ilerle(100, 10.0);
        assert_eq!(sil(&d.klasor).unwrap(), 1);
        d.ilerle(200, 50.0);
        d.kutu = None;
        let k = d.oku(Katman::Ayrinti);
        assert!(!k.is_empty() && k.iter().all(|k| k.cpu == Some(Deger::tek(50.0))));
        assert_eq!(d.oku(Katman::Ozet).len(), 1);
    }

    /// Önceki oturumdan kalan `n` kayıtla başlayan ajan.
    fn eski_kayitla(g: &GeciciKlasor) -> Deneme {
        let mut d = Deneme::yeni(g);
        d.ilerle(61, 5.0);
        d.kutu = None;
        let (duvar, klasor) = (d.duvar, d.klasor.clone());
        let mut d = Deneme::yeni(g);
        assert_eq!(d.klasor, klasor);
        d.duvar = duvar;
        d
    }

    #[test]
    fn ilk_yazmadan_once_silinen_kayit_geri_gelmez() {
        let g = GeciciKlasor::yeni();
        let mut d = eski_kayitla(&g);
        d.ilerle(40, 10.0);
        assert!(sil(&d.klasor).unwrap() > 0);
        d.ilerle(200, 50.0);
        d.kutu = None;
        let k = [d.oku(Katman::Ayrinti), d.oku(Katman::Ozet)].concat();
        assert!(k.len() > 5 && k.iter().all(|k| k.cpu == Some(Deger::tek(50.0))), "{k:?}");
    }

    #[test]
    fn basarisiz_yazmadan_sonra_silinen_kayit_geri_gelmez() {
        let g = GeciciKlasor::yeni();
        let mut d = Deneme::yeni(&g);
        d.ilerle(61, 10.0);
        let (_, yol) = ortak::kayit::dosyalar(&d.klasor, Katman::Ayrinti).pop().unwrap();
        std::fs::set_permissions(yol, std::fs::Permissions::from_mode(0o400)).unwrap();
        d.ilerle(60, 10.0);
        assert!(d.kutu.as_ref().unwrap().hata_bildirildi);
        sil(&d.klasor).unwrap();
        d.ilerle(200, 50.0);
        d.kutu = None;
        let k = [d.oku(Katman::Ayrinti), d.oku(Katman::Ozet)].concat();
        assert!(k.len() > 5 && k.iter().all(|k| k.cpu == Some(Deger::tek(50.0))), "{k:?}");
    }

    #[test]
    fn yazilamayan_kayit_bellekte_bekler() {
        let g = GeciciKlasor::yeni();
        let mut d = Deneme::yeni(&g);
        // Klasörün yerinde dosya var.
        std::fs::create_dir(g.yol().join("durum")).unwrap();
        std::fs::write(&d.klasor, "").unwrap();
        d.ilerle(61, 10.0);
        assert!(d.kutu.as_ref().unwrap().hata_bildirildi);
        std::fs::remove_file(&d.klasor).unwrap();
        d.ilerle(60, 10.0);
        assert_eq!(d.oku(Katman::Ayrinti).len(), 12);
        let mut liste = Vec::new();
        (0..EN_COK_BEKLEYEN as u64 + 3).for_each(|i| sinirli_ekle(&mut liste, Kayit { zaman_ms: i, ..Default::default() }));
        assert_eq!((liste.len(), liste[0].zaman_ms), (EN_COK_BEKLEYEN, 3));
    }

    #[test]
    fn ros_verisi_kayda_ve_ozete_girer() {
        let g = GeciciKlasor::yeni();
        let mut d = Deneme::yeni(&g);
        let veri = |hz, kayip: &[&str]| {
            let kaybolanlar = kayip.iter().map(|a| KaybolanDugum { ad: a.to_string(), son_gorulme_ms: 1 }).collect();
            let topic = TopicKaydi { ad: "/t".into(), hz: Some(Hiz { ort: hz, en_az: hz }), yas_ms: None };
            Some(RosKaydi { topicler: vec![topic], kaybolanlar, ..Default::default() })
        };
        d.ros = veri(20.0, &[]);
        d.ilerle(11, 10.0);
        // Köprü durdu: kayıt sürer, ROS alanı boş kalır.
        d.ros = None;
        d.ilerle(10, 10.0);
        d.ros = veri(5.0, &["/lidar"]);
        d.ilerle(1, 10.0);
        d.ros = veri(5.0, &[]);
        d.ilerle(9, 10.0);
        d.kutu = None;
        let k = d.oku(Katman::Ayrinti);
        let hz = |k: &Kayit| k.ros.as_ref().map(|r| r.topicler[0].hz.unwrap().ort);
        assert_eq!(k.iter().map(hz).collect::<Vec<_>>(), [Some(20.0), None, Some(5.0)]);
        assert_eq!(k[2].ros.as_ref().unwrap().kaybolanlar.len(), 1);
        let o = d.oku(Katman::Ozet).remove(0).ros.unwrap();
        assert_eq!(o.topicler[0].hz, Some(Hiz { ort: 12.5, en_az: 5.0 }));
        assert_eq!(o.kaybolanlar[0].ad, "/lidar");
    }

    #[test]
    fn kapaliyken_acilmaz() {
        assert!(KaraKutu::ac(&Ayar::metinden("kara_kutu: {acik: false}")).is_none());
    }
}
