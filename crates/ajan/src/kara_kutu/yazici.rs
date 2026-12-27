//! Kayıt dosyaları: güvenli açma, numaralı dosyalara bölme, eskiyi silme.
//!
//! Dosya açık tutulmaz; her yazmada yeniden açılır. Böylece pencere kaydı sildiğinde yeni dosya oluşur.

use crate::ham::sistem;
use crate::soket::klasor_hazirla;
use ortak::ayar::KaraKutuAyari;
use ortak::kayit::{dosya_adi, dosyalar, ilk_zaman, Katman, Kayit, EN_BUYUK_KAYIT_DOSYASI};
use std::fs::{DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const SAAT_MS: u64 = 3_600_000;
const GUN_MS: u64 = 24 * SAAT_MS;

pub struct Yazici {
    klasor: PathBuf,
    /// Bütün dosyaların toplam üst boyu.
    toplam_sinir: u64,
    ayrinti: Bolum,
    ozet: Bolum,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Yazma {
    Yazildi,
    /// Kullanıcı kaydı silmiş: hiçbir şey yazılmadı, bekleyen kayıtlar da atılmalı.
    Silinmis,
}

/// Bir katmanın yazılmakta olan dosyası.
struct Bolum {
    katman: Katman,
    /// Tek dosyanın kapsadığı süre.
    boy_ms: u64,
    /// Bundan eski dosya silinir.
    saklama_ms: u64,
    /// Katmanın son dosyasının numarası ve ilk kaydının zamanı. Dosya artık yoksa kayıt silinmiştir.
    acik: Option<(u64, u64)>,
    en_kucuk_no: u64,
}

impl Bolum {
    fn yeni(katman: Katman, boy_ms: u64, saklama_ms: u64) -> Self {
        Bolum { katman, boy_ms, saklama_ms, acik: None, en_kucuk_no: 1 }
    }

    /// Diskteki son dosya. Okunamayanın üstüne yazılmaz: çok eski sayılır, sonraki yazmada yenisine geçilir.
    fn son_dosya(&self, klasor: &Path) -> Option<(u64, u64)> {
        let (no, yol) = dosyalar(klasor, self.katman).pop()?;
        Some((no, ilk_zaman(&yol).unwrap_or(0)))
    }

    /// Saklama süresini doldurmaya yeten dosya sayısı. Yanlış saatle yazılmış dosyalar yaşlarına göre
    /// silinemeyebilir; sayı sınırı onları da eskitir.
    fn en_cok_dosya(&self) -> usize {
        (self.saklama_ms / self.boy_ms) as usize + 2
    }
}

impl Yazici {
    /// Diske yazmaz; klasör ilk yazmada oluşur. Var olan son dosyalara şimdiden bakılır: ilk yazmadan önceki
    /// silme de anlaşılsın.
    pub fn yeni(klasor: PathBuf, ayar: &KaraKutuAyari) -> Self {
        let mut y = Yazici {
            klasor,
            toplam_sinir: ayar.en_cok_mb * 1024 * 1024,
            ayrinti: Bolum::yeni(Katman::Ayrinti, SAAT_MS, ayar.ayrinti_saat * SAAT_MS),
            ozet: Bolum::yeni(Katman::Ozet, GUN_MS, ayar.ozet_gun * GUN_MS),
        };
        for b in [&mut y.ayrinti, &mut y.ozet] {
            b.acik = b.son_dosya(&y.klasor);
        }
        y
    }

    /// Bildiğimiz son dosya artık yoksa kullanıcı kaydı silmiştir.
    pub fn silinmis(&self) -> bool {
        [&self.ayrinti, &self.ozet].into_iter().any(|b| {
            b.acik.is_some_and(|(no, _)| {
                let bilgi = std::fs::symlink_metadata(self.klasor.join(dosya_adi(b.katman, no)));
                bilgi.is_err_and(|h| h.kind() == ErrorKind::NotFound)
            })
        })
    }

    /// Silinen dosyaların yerine yeni numarayla başlanır; duran dosya sürer.
    pub fn unut(&mut self) {
        for b in [&mut self.ayrinti, &mut self.ozet] {
            let eski = b.acik.take();
            b.acik = b.son_dosya(&self.klasor);
            if let (None, Some((no, _))) = (b.acik, eski) {
                b.en_kucuk_no = no + 1;
            }
        }
    }

    /// Kayıtları katmanın son dosyasına ekler; gerekirse yeni dosyaya geçer ve eskileri siler.
    pub fn ekle(&mut self, katman: Katman, kayitlar: &[Kayit], simdi_ms: u64) -> io::Result<Yazma> {
        let mut metin = Vec::new();
        for k in kayitlar {
            serde_json::to_writer(&mut metin, k)?;
            metin.push(b'\n');
        }
        if let Some(ust) = self.klasor.parent() {
            DirBuilder::new().recursive(true).mode(0o700).create(ust)?;
        }
        klasor_hazirla(&self.klasor)?;

        let dosya_siniri = EN_BUYUK_KAYIT_DOSYASI.min(self.toplam_sinir / 4);
        let b = match katman {
            Katman::Ayrinti => &self.ayrinti,
            Katman::Ozet => &self.ozet,
        };
        let (no, ilk_ms) = match b.acik {
            None => (b.en_kucuk_no, simdi_ms),
            Some((no, ilk)) => {
                let boyut = std::fs::symlink_metadata(self.klasor.join(dosya_adi(katman, no))).map_or(0, |m| m.len());
                let surer = simdi_ms.abs_diff(ilk) < b.boy_ms && boyut + (metin.len() as u64) < dosya_siniri;
                if surer { (no, ilk) } else { (no + 1, simdi_ms) }
            }
        };
        let yeni_dosya = b.acik.map(|(eski, _)| eski) != Some(no);
        let yol = self.klasor.join(dosya_adi(katman, no));
        let sonuc = dosyaya_ekle(&yol, &metin, yeni_dosya);
        // Silme, çağıranın `silinmis` denetiminden sonra da gelmiş olabilir.
        if self.silinmis() {
            if yeni_dosya && sonuc.is_ok() {
                std::fs::remove_file(&yol)?;
            }
            return Ok(Yazma::Silinmis);
        }
        let b = match katman {
            Katman::Ayrinti => &mut self.ayrinti,
            Katman::Ozet => &mut self.ozet,
        };
        if let Err(h) = sonuc {
            // Hangi dosyadan sürüleceğine yeniden bakılır. Dosya kalmadıysa eskisi unutulmaz: silindiği anlaşılsın.
            b.acik = b.son_dosya(&self.klasor).or(b.acik);
            return Err(h);
        }
        b.acik = Some((no, ilk_ms));
        if yeni_dosya {
            self.eskileri_sil(simdi_ms);
        }
        Ok(Yazma::Yazildi)
    }

    /// Önce süresi geçen ve sayıca fazla olanlar, sonra toplam boy sınıra inene kadar en eskiler
    /// (önce ayrıntılı katman: özet çok daha uzun süreyi az yerle anlatır).
    fn eskileri_sil(&self, simdi_ms: u64) {
        let mut kalan: Vec<(PathBuf, u64)> = Vec::new();
        for b in [&self.ayrinti, &self.ozet] {
            let liste = dosyalar(&self.klasor, b.katman);
            let fazla = liste.len().saturating_sub(b.en_cok_dosya());
            // Son dosyaya yazılıyor; hiçbir zaman silinmez.
            let bitenler = liste.len().saturating_sub(1);
            for (i, (_, yol)) in liste.into_iter().take(bitenler).enumerate() {
                let Ok(bilgi) = std::fs::symlink_metadata(&yol) else { continue };
                let yazilis = bilgi.modified().ok().and_then(|z| z.duration_since(UNIX_EPOCH).ok());
                let yas_ms = simdi_ms.saturating_sub(yazilis.map_or(0, |y| y.as_millis() as u64));
                if i < fazla || yas_ms > b.saklama_ms {
                    let _ = std::fs::remove_file(&yol);
                } else {
                    kalan.push((yol, bilgi.len()));
                }
            }
        }
        let aciklar: u64 = [&self.ayrinti, &self.ozet]
            .into_iter()
            .filter_map(|b| dosyalar(&self.klasor, b.katman).pop())
            .filter_map(|(_, yol)| Some(std::fs::symlink_metadata(yol).ok()?.len()))
            .sum();
        // Kalan çeyrek, yeni dosyanın büyüme payıdır (`dosya_siniri`).
        let hedef = self.toplam_sinir / 4 * 3;
        let mut toplam = aciklar + kalan.iter().map(|(_, boy)| boy).sum::<u64>();
        for (yol, boy) in kalan {
            if toplam <= hedef {
                break;
            }
            if std::fs::remove_file(yol).is_ok() {
                toplam -= boy;
            }
        }
    }
}

/// Satırları dosyanın sonuna ekler. `yeni` değilse dosya var olmalı: silinmiş dosya geri gelmez. Sembolik bağ, boru ve başkasının dosyası açılmaz.
fn dosyaya_ekle(yol: &Path, metin: &[u8], yeni: bool) -> io::Result<()> {
    let mut dosya: File = OpenOptions::new()
        .read(true)
        .append(true)
        .create_new(yeni)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(yol)?;
    let bilgi = dosya.metadata()?;
    if !bilgi.is_file() || bilgi.uid() != sistem::kullanici_no() {
        return Err(io::Error::new(ErrorKind::PermissionDenied, "kayıt dosyası bu kullanıcının değil"));
    }
    if bilgi.mode() & 0o777 != 0o600 {
        dosya.set_permissions(Permissions::from_mode(0o600))?;
    }
    // Ani kapanma son satırı yarım bırakmışsa yeni satır ona yapışmasın.
    let mut son = [b'\n'];
    if bilgi.len() > 0 {
        dosya.read_exact_at(&mut son, bilgi.len() - 1)?;
    }
    let sonuc = if son == *b"\n" { Ok(()) } else { dosya.write_all(b"\n") }.and_then(|()| dosya.write_all(metin));
    if sonuc.is_err() {
        // Disk dolduysa yarım yazılan geri alınır; aynı kayıtlar sonra yeniden denenecek.
        let _ = if yeni { std::fs::remove_file(yol) } else { dosya.set_len(bilgi.len()) };
    }
    sonuc
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::gecici::GeciciKlasor;
    use ortak::ayar::Ayar;
    use ortak::kayit::{oku, Deger, Hiz, KaybolanDugum, RosKaydi, TopicKaydi};
    use std::os::unix::fs::symlink;
    use std::time::{Duration, SystemTime};

    /// Dosyaların yazılış zamanı gerçek saatten gelir; deneme de şimdiden başlar.
    fn bas() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
    }

    fn yazici(g: &GeciciKlasor, ayar: &str) -> Yazici {
        Yazici::yeni(g.yol().join("k"), &Ayar::metinden(ayar).kara_kutu)
    }

    fn kayit(zaman_ms: u64) -> Kayit {
        Kayit { zaman_ms, sure_ms: 10_000, ..Default::default() }
    }

    fn yaz(y: &mut Yazici, katman: Katman, zaman_ms: u64) {
        y.ekle(katman, &[kayit(zaman_ms)], zaman_ms).unwrap();
    }

    fn numaralar(y: &Yazici, katman: Katman) -> Vec<u64> {
        dosyalar(&y.klasor, katman).into_iter().map(|(no, _)| no).collect()
    }

    /// Dosyanın yazılış zamanını deneme saatine çeker.
    fn yaslandir(y: &Yazici, katman: Katman, no: u64, zaman_ms: u64) {
        let d = File::options().append(true).open(y.klasor.join(dosya_adi(katman, no))).unwrap();
        d.set_modified(UNIX_EPOCH + Duration::from_millis(zaman_ms)).unwrap();
    }

    #[test]
    fn izinler_ve_baglar() {
        let bas = bas();
        let g = GeciciKlasor::yeni();
        let mut y = yazici(&g, "");
        yaz(&mut y, Katman::Ayrinti, bas);
        let izin = |p: &Path| std::fs::metadata(p).unwrap().mode() & 0o777;
        let dosya = y.klasor.join(dosya_adi(Katman::Ayrinti, 1));
        assert_eq!((izin(&y.klasor), izin(&dosya)), (0o700, 0o600));
        // Gevşetilmiş izin geri alınır.
        std::fs::set_permissions(&dosya, Permissions::from_mode(0o644)).unwrap();
        yaz(&mut y, Katman::Ayrinti, bas + 1);
        assert_eq!(izin(&dosya), 0o600);

        // Dosyanın yerine konan bağın hedefine yazılmaz; yeni dosyayla sürer.
        let hedef = g.yol().join("hedef");
        std::fs::write(&hedef, "belge").unwrap();
        std::fs::remove_file(&dosya).unwrap();
        symlink(&hedef, &dosya).unwrap();
        assert!(y.ekle(Katman::Ayrinti, &[kayit(bas)], bas).is_err());
        yaz(&mut y, Katman::Ayrinti, bas);
        assert_eq!(std::fs::read(&hedef).unwrap(), b"belge");
        assert_eq!(numaralar(&y, Katman::Ayrinti), [1, 2]);

        // Klasörün kendisi bağ ise hiç yazılmaz.
        let mut b = Yazici::yeni(g.yol().join("bag"), &Ayar::metinden("").kara_kutu);
        symlink(g.yol(), g.yol().join("bag")).unwrap();
        assert!(b.ekle(Katman::Ayrinti, &[kayit(bas)], bas).is_err());
    }

    #[test]
    fn yarim_satirin_ardindan_surer() {
        let bas = bas();
        let g = GeciciKlasor::yeni();
        yaz(&mut yazici(&g, ""), Katman::Ayrinti, bas);
        let mut y = yazici(&g, "");
        let dosya = y.klasor.join(dosya_adi(Katman::Ayrinti, 1));
        File::options().append(true).open(&dosya).unwrap().write_all(br#"{"z":18000"#).unwrap();
        // Yeniden başlayan ajan aynı dosyayı sürdürür.
        yaz(&mut y, Katman::Ayrinti, bas + 60_000);
        assert_eq!(numaralar(&y, Katman::Ayrinti), [1]);
        let zamanlar: Vec<u64> = oku(&y.klasor, Katman::Ayrinti, 0, u64::MAX).iter().map(|k| k.zaman_ms).collect();
        assert_eq!(zamanlar, [bas, bas + 60_000]);
    }

    #[test]
    fn saatlik_dosyalar_suresi_dolunca_silinir() {
        let bas = bas();
        let g = GeciciKlasor::yeni();
        let mut y = yazici(&g, "kara_kutu: {ayrinti_saat: 3}");
        for saat in 0..10 {
            let an = bas + saat * SAAT_MS;
            yaz(&mut y, Katman::Ayrinti, an);
            yaz(&mut y, Katman::Ayrinti, an + SAAT_MS / 2);
            yaz(&mut y, Katman::Ozet, an);
            yaslandir(&y, Katman::Ayrinti, saat + 1, an + SAAT_MS / 2);
        }
        // 10. dosya açık; 7, 8 ve 9 son üç saatin içinde.
        assert_eq!(numaralar(&y, Katman::Ayrinti), [7, 8, 9, 10]);
        assert_eq!(numaralar(&y, Katman::Ozet), [1]);
        // Uzun aradan sonra eskilerin hepsi gider.
        yaz(&mut y, Katman::Ayrinti, bas + 100 * SAAT_MS);
        assert_eq!(numaralar(&y, Katman::Ayrinti), [11]);
    }

    #[test]
    fn gelecek_tarihli_dosyalar_sayi_siniriyla_eskir() {
        let g = GeciciKlasor::yeni();
        let mut y = yazici(&g, "kara_kutu: {ayrinti_saat: 1}");
        // Dosyaların yazılış zamanı deneme saatinden ileride: yaşları hep 0.
        for i in 0..8 {
            yaz(&mut y, Katman::Ayrinti, SAAT_MS * (100 - 2 * i));
        }
        assert_eq!(numaralar(&y, Katman::Ayrinti), [6, 7, 8]);
    }

    #[test]
    fn toplam_boy_siniri_once_ayrintiyi_siler() {
        let bas = bas();
        let g = GeciciKlasor::yeni();
        let mut y = yazici(&g, "kara_kutu: {en_cok_mb: 4, ayrinti_saat: 168}");
        yaz(&mut y, Katman::Ozet, bas);
        yaz(&mut y, Katman::Ozet, bas + GUN_MS);
        let boy = |y: &Yazici| -> u64 {
            let hepsi = [Katman::Ayrinti, Katman::Ozet].map(|k| dosyalar(&y.klasor, k)).concat();
            hepsi.iter().map(|(_, yol)| std::fs::metadata(yol).unwrap().len()).sum()
        };
        let yigin: Vec<Kayit> = (0..3000).map(|i| kayit(bas + i)).collect();
        for _ in 0..80 {
            y.ekle(Katman::Ayrinti, &yigin, bas).unwrap();
            assert!(boy(&y) <= 4 * 1024 * 1024);
        }
        assert!(numaralar(&y, Katman::Ayrinti)[0] > 1);
        assert_eq!(numaralar(&y, Katman::Ozet), [1, 2]);
    }

    /// En uzun adlarla dolu ROS kaydı, en küçük boy sınırında bile sınırı aştırmaz ve geri okunur.
    #[test]
    fn dolu_ros_kaydinda_boy_siniri_korunur() {
        let bas = bas();
        let g = GeciciKlasor::yeni();
        let mut y = yazici(&g, "kara_kutu: {en_cok_mb: 4, ayrinti_saat: 168}");
        let ad = |i: usize| format!("/{i:0>255}");
        let hz = Some(Hiz { ort: 12345.67, en_az: 12345.67 });
        let yas_ms = Some(Deger::tek(12345.6));
        let ros = RosKaydi {
            topicler: (0..8).map(|i| TopicKaydi { ad: ad(i), hz, yas_ms }).collect(),
            kaybolanlar: (0..16).map(|i| KaybolanDugum { ad: ad(i), son_gorulme_ms: bas }).collect(),
            kaybolan_fazla: 9,
            domain: Some(232),
            dugum_sayisi: Some(500),
        };
        // Bir yazmada birikebilecek en çok kayıt: 5 saniyede bir kayıt, 10 dakikada bir yazma.
        for tur in 0..30 {
            let k: Vec<Kayit> =
                (0..120).map(|i| Kayit { ros: Some(ros.clone()), ..kayit(bas + tur * 120 + i) }).collect();
            y.ekle(Katman::Ayrinti, &k, bas).unwrap();
            let boy: u64 = dosyalar(&y.klasor, Katman::Ayrinti)
                .iter()
                .map(|(_, yol)| std::fs::metadata(yol).unwrap().len())
                .sum();
            assert!(boy <= 4 * 1024 * 1024, "{boy}");
        }
        assert!(numaralar(&y, Katman::Ayrinti)[0] > 1);
        let okunan = oku(&y.klasor, Katman::Ayrinti, 0, u64::MAX);
        assert!(okunan.len() >= 120 && okunan.iter().all(|k| k.ros.as_ref() == Some(&ros)));
    }

    /// Silme, `silinmis` denetiminden hemen sonra gelmiş: denetim yapılmadan doğrudan eklenir.
    #[test]
    fn denetimden_sonra_silinen_dosya_geri_gelmez() {
        let bas = bas();
        // Aynı dosyaya ekleme, saat dolunca yeni dosyaya geçiş, öbür katmanın ilk dosyası.
        for (katman, an) in
            [(Katman::Ayrinti, bas + 1), (Katman::Ayrinti, bas + SAAT_MS), (Katman::Ozet, bas + 1)]
        {
            let g = GeciciKlasor::yeni();
            let mut y = yazici(&g, "");
            yaz(&mut y, Katman::Ayrinti, bas);
            ortak::kayit::sil(&y.klasor).unwrap();
            assert_eq!(y.ekle(katman, &[kayit(an)], an).unwrap(), Yazma::Silinmis);
            assert_eq!(std::fs::read_dir(&y.klasor).unwrap().count(), 0, "{katman:?} {an}");
            assert!(y.silinmis());
        }
    }

    #[test]
    fn silinen_kayit_anlasilir() {
        let bas = bas();
        let g = GeciciKlasor::yeni();
        let mut y = yazici(&g, "");
        assert!(!y.silinmis());
        yaz(&mut y, Katman::Ayrinti, bas);
        assert!(!y.silinmis());
        std::fs::remove_dir_all(&y.klasor).unwrap();
        assert!(y.silinmis());
        y.unut();
        assert!(!y.silinmis());
        yaz(&mut y, Katman::Ayrinti, bas);
        assert_eq!(numaralar(&y, Katman::Ayrinti), [2]);
    }
}
