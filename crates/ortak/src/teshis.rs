//! "Neden yavaşladı?": kayıtlardan sonuç çıkaran saf kurallar.
//!
//! Cümle üretmez; tür, önem ve dayandığı sayıları verir. Metin dil tablosundan gelir.
//! Kanıt yetersizse liste boştur: "belirgin bir neden yok".
//!
//! Süre koşulu: bir neden, son `pencere_sn` içinde toplam en az `en_az_sn` sürmelidir. Her kaydın
//! ortalamasına bakılır, tepesine bakılmaz; anlık sıçrama bu yüzden sonuç üretmez.
//!
//! Aynı yavaşlığı iki kez söylememek için kök neden sonucu yutar:
//! - Bellek baskısı, disk beklemesini yutar: bellek yetmeyince disk takas ve yeniden okumayla dolar.
//! - GPU ısınması, aynı kartın güç sınırını ve GPU sınırını yutar: ısınan kartın gücü de kısılır.
//! - Güç sınırı, aynı kartın GPU sınırını yutar: kart dolu, çünkü gücü yetmiyor.
//!
//! İşlemci ısınması ile işlemci doygunluğu birlikte söylenir: biri hızı düşüreni, öbürü yükü anlatır.
//! Sıra: önce önem, eşitse `Tur` sırası.

pub mod ros;

use crate::ayar::TeshisAyari;
use crate::kayit::{birlestir, disk_programini_birlestir, Deger, GpuKaydi, Kayit, Program};
use crate::olcum::AjanOlcumu;

/// Sıra, eşit önemde hangisinin önce söyleneceğini belirler.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tur {
    BellekBaskisi,
    CpuIsinma,
    GpuIsinma,
    DiskBekleme,
    CpuDoygun,
    GpuGucSiniri,
    GpuSiniri,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Onem {
    /// Arıza değil, sınırlayan parça: ör. oyunu ekran kartı belirliyor.
    Bilgi,
    Uyari,
    /// Bekleme eşiğin iki katı ya da kısma sürenin en az yarısı.
    Kritik,
}

/// Kanıtın neyi ölçtüğü. Yüzde, °C, watt ya da bayt/sn; birim adın sonunda.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Olcu {
    IsiKismaYuzde,
    CpuSicaklikC,
    CpuKullanimYuzde,
    CpuBeklemeYuzde,
    /// Programın bütün işlemciler içindeki payı.
    ProgramCpuYuzde,
    BellekBeklemeYuzde,
    BosBellekYuzde,
    TakasBaytSn,
    DiskBeklemeYuzde,
    DiskMesgulYuzde,
    DiskHiziBaytSn,
    GpuSicaklikC,
    GpuKullanimYuzde,
    GucKismaYuzde,
    GpuGucW,
    GpuGucSiniriW,
}

/// Bakılan pencerenin ortalaması; `CpuSicaklikC` ve `GpuSicaklikC` tepe değerdir.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kanit {
    pub olcu: Olcu,
    pub deger: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sonuc {
    pub tur: Tur,
    pub onem: Onem,
    /// Nedenin pencere içinde sürdüğü toplam süre.
    pub sure_sn: f64,
    /// En önemlisi başta; okunamayan ölçü listede yoktur.
    pub kanit: Vec<Kanit>,
    /// `CpuDoygun` ve `DiskBekleme`: yükün çoğunu yapan program. Belirgin değilse `None`.
    pub program: Option<String>,
    /// GPU sonuçlarında kartın `Olcum::gpular` içindeki sırası.
    pub gpu: Option<usize>,
}

/// Kayıtların sonundaki pencereye bakar. Liste yazılış ya da zaman sırasında olmalı; geçmişteki bir an
/// için o anda biten dilim verilir.
pub fn teshis(kayitlar: &[Kayit], a: &TeshisAyari) -> Vec<Sonuc> {
    let p = son_pencere(kayitlar, a.pencere_sn.saturating_mul(1000));
    let Some(ozet) = birlestir(p) else { return Vec::new() };
    let gereken_ms = a.en_az_sn.min(a.pencere_sn).saturating_mul(1000);
    let b = Bakis { kayitlar: p, ozet: &ozet, gereken_ms, a };

    let bellek = b.bellek();
    let disk = if bellek.is_none() { b.disk() } else { None };
    let mut sonuclar: Vec<Sonuc> = [bellek, disk, b.cpu_isinma(), b.cpu_doygun()].into_iter().flatten().collect();
    sonuclar.extend((0..ozet.gpular.len()).filter_map(|i| b.gpu(i)));
    sonuclar.sort_by_key(|s| (std::cmp::Reverse(s.onem), s.tur));
    sonuclar
}

/// Soketten gelen canlı ölçümlerden teşhis. `programlar` boş olabilir; o zaman program adı söylenmez.
pub fn olcumlerden(olcumler: &[AjanOlcumu], programlar: &[Program], a: &TeshisAyari) -> Vec<Sonuc> {
    let mut kayitlar: Vec<Kayit> = olcumler
        .windows(2)
        .filter_map(|c| {
            let sure = c[1].olcum.zaman_ms.checked_sub(c[0].olcum.zaman_ms)?;
            // Uyku ya da kopan bağlantı: aradaki süre ölçülmemiştir.
            (sure > 0 && sure <= EN_UZUN_ARA_MS).then(|| Kayit::olcumden(&c[1], sure))
        })
        .collect();
    if let Some(son) = kayitlar.last_mut() {
        son.programlar = programlar.to_vec();
        son.program_sure_ms = son.sure_ms;
    }
    teshis(&kayitlar, a)
}

/// Ayardaki en uzun yenileme aralığı 10 saniyedir.
const EN_UZUN_ARA_MS: u64 = 15_000;

/// Sondan geriye, toplam `pencere_ms` ölçülmüş süre. Uyku boşluğunda ve geri alınan saatte durur.
fn son_pencere(kayitlar: &[Kayit], pencere_ms: u64) -> &[Kayit] {
    let mut bas = kayitlar.len();
    let mut sure = 0u64;
    while bas > 0 && sure < pencere_ms {
        if let Some(sonraki) = kayitlar.get(bas) {
            let onceki = kayitlar[bas - 1].zaman_ms;
            if onceki > sonraki.zaman_ms || sonraki.baslangic_ms().saturating_sub(onceki) > pencere_ms {
                break;
            }
        }
        bas -= 1;
        sure = sure.saturating_add(kayitlar[bas].sure_ms);
    }
    &kayitlar[bas..]
}

struct Bakis<'a> {
    kayitlar: &'a [Kayit],
    ozet: &'a Kayit,
    gereken_ms: u64,
    a: &'a TeshisAyari,
}

fn en_az(d: Option<Deger>, esik: u64) -> bool {
    d.is_some_and(|d| d.ort >= esik as f64)
}

/// Bu kayıtta programlar diski bekliyor mu? Bekleme ölçülemiyorsa diskin meşguliyetine bakılır.
pub fn disk_bekliyor(k: &Kayit, a: &TeshisAyari) -> bool {
    match k.disk_baski {
        Some(_) => en_az(k.disk_baski, a.disk_bekleme_yuzde),
        None => en_az(k.disk_mesgul, a.disk_mesgul_yuzde),
    }
}

fn kanit(liste: impl IntoIterator<Item = (Olcu, Option<f64>)>) -> Vec<Kanit> {
    liste.into_iter().filter_map(|(olcu, d)| Some(Kanit { olcu, deger: d? })).collect()
}

fn ort(d: Option<Deger>) -> Option<f64> {
    d.map(|d| d.ort)
}

fn tepe(d: Option<Deger>) -> Option<f64> {
    d.map(|d| d.tepe)
}

/// Biri bile okunduysa toplam.
fn topla(a: Option<Deger>, b: Option<Deger>) -> Option<f64> {
    (a.is_some() || b.is_some()).then(|| ort(a).unwrap_or(0.0) + ort(b).unwrap_or(0.0))
}

fn bos_bellek_yuzde(k: &Kayit) -> Option<f64> {
    let toplam = (k.ram_toplam > 0).then_some(k.ram_toplam as f64)?;
    Some((100.0 - k.ram?.ort * 100.0 / toplam).max(0.0))
}

impl Bakis<'_> {
    /// Koşulun sağlandığı toplam süre; yeterince sürmediyse `None`.
    fn suren(&self, kosul: impl Fn(&Kayit) -> bool) -> Option<f64> {
        let ms: u64 = self.kayitlar.iter().filter(|k| kosul(k)).fold(0, |t, k| t.saturating_add(k.sure_ms));
        (ms > 0 && ms >= self.gereken_ms).then_some(ms as f64 / 1000.0)
    }

    fn sonuc(&self, tur: Tur, onem: Onem, sure_sn: f64, kanit: Vec<Kanit>) -> Sonuc {
        Sonuc { tur, onem, sure_sn, kanit, program: None, gpu: None }
    }

    fn bekleme_onemi(&self, d: Option<Deger>, esik: u64) -> Onem {
        if en_az(d, esik.saturating_mul(2)) { Onem::Kritik } else { Onem::Uyari }
    }

    /// Bekleme ölçülemiyorsa (PSI kapalı) iki kanıt birden aranır: az boş bellek ve yoğun takas.
    fn bellek(&self) -> Option<Sonuc> {
        let a = self.a;
        let takas_esigi = a.takas_mb_sn as f64 * 1e6;
        let sure = self.suren(|k| match k.bellek_baski {
            Some(_) => en_az(k.bellek_baski, a.bellek_bekleme_yuzde),
            None => {
                bos_bellek_yuzde(k).is_some_and(|b| b < a.bellek_az_yuzde as f64)
                    && topla(k.takas_giris_sn, k.takas_cikis_sn).is_some_and(|t| t >= takas_esigi)
            }
        })?;
        let o = self.ozet;
        let onem = self.bekleme_onemi(o.bellek_baski, a.bellek_bekleme_yuzde);
        let kanit = kanit([
            (Olcu::BellekBeklemeYuzde, ort(o.bellek_baski)),
            (Olcu::BosBellekYuzde, bos_bellek_yuzde(o)),
            (Olcu::TakasBaytSn, topla(o.takas_giris_sn, o.takas_cikis_sn)),
        ]);
        Some(self.sonuc(Tur::BellekBaskisi, onem, sure, kanit))
    }

    fn disk(&self) -> Option<Sonuc> {
        let a = self.a;
        let bekliyor = |k: &Kayit| disk_bekliyor(k, a);
        let sure = self.suren(bekliyor)?;
        let suclu = disk_programini_birlestir(self.kayitlar.iter().filter(|k| bekliyor(k)))
            .filter(|p| p.pay >= a.disk_program_payi_yuzde as f64);
        let o = self.ozet;
        let onem = self.bekleme_onemi(o.disk_baski, a.disk_bekleme_yuzde);
        let kanit = kanit([
            (Olcu::DiskBeklemeYuzde, ort(o.disk_baski)),
            (Olcu::DiskMesgulYuzde, ort(o.disk_mesgul)),
            (Olcu::DiskHiziBaytSn, topla(o.disk_okuma_sn, o.disk_yazma_sn)),
        ]);
        let program = suclu.map(|p| p.ad);
        Some(Sonuc { program, ..self.sonuc(Tur::DiskBekleme, onem, sure, kanit) })
    }

    /// Kısma kısa aralıklarla gelir; süre koşulu, payı eşiği aşan kayıtların süresine uygulanır.
    fn cpu_isinma(&self) -> Option<Sonuc> {
        let pay = |k: &Kayit| Some(k.cpu_isi_kisma_ms? as f64 * 100.0 / k.sure_ms.max(1) as f64);
        let sure = self.suren(|k| pay(k).is_some_and(|p| p >= self.a.isi_kisma_yuzde as f64))?;
        let o = self.ozet;
        let yuzde = pay(o)?.min(100.0);
        let kanit = kanit([
            (Olcu::IsiKismaYuzde, Some(yuzde)),
            (Olcu::CpuSicaklikC, tepe(o.cpu_sicaklik_c)),
            (Olcu::CpuKullanimYuzde, ort(o.cpu)),
        ]);
        Some(self.sonuc(Tur::CpuIsinma, kisma_onemi(yuzde), sure, kanit))
    }

    /// Dolu işlemci tek başına yavaşlık değildir; ölçülebiliyorsa programların sıra beklemesi de aranır.
    fn cpu_doygun(&self) -> Option<Sonuc> {
        let a = self.a;
        let sure = self.suren(|k| {
            en_az(k.cpu, a.cpu_doygun_yuzde) && (k.cpu_baski.is_none() || en_az(k.cpu_baski, a.cpu_bekleme_yuzde))
        })?;
        let o = self.ozet;
        let kullanim = ort(o.cpu)?;
        let suclu = o.programlar.first().filter(|p| p.cpu.ort >= kullanim * a.program_payi_yuzde as f64 / 100.0);
        let kanit = kanit([
            (Olcu::CpuKullanimYuzde, Some(kullanim)),
            (Olcu::CpuBeklemeYuzde, ort(o.cpu_baski)),
            (Olcu::ProgramCpuYuzde, suclu.map(|p| p.cpu.ort)),
        ]);
        let program = suclu.map(|p| p.ad.clone());
        Some(Sonuc { program, ..self.sonuc(Tur::CpuDoygun, Onem::Uyari, sure, kanit) })
    }

    /// Bir kart için en çok bir sonuç: önce ısınma, sonra güç sınırı, sonra doluluk.
    fn gpu(&self, no: usize) -> Option<Sonuc> {
        let a = self.a;
        let o = &self.ozet.gpular[no];
        let suren = |kosul: &dyn Fn(&GpuKaydi) -> bool| {
            self.suren(|k| k.gpular.get(no).is_some_and(|g| g.ad == o.ad && kosul(g)))
        };
        let yarisi = |d: Option<Deger>| en_az(d, 50);
        let (tur, onem, sure) = if let Some(s) = suren(&|g| yarisi(g.sicaklik_kisma)) {
            (Tur::GpuIsinma, kisma_onemi(ort(o.sicaklik_kisma)?), s)
        } else if let Some(s) = suren(&|g| yarisi(g.guc_kisma) && en_az(g.kullanim, a.gpu_guc_kullanim_yuzde)) {
            (Tur::GpuGucSiniri, Onem::Bilgi, s)
        } else {
            (Tur::GpuSiniri, Onem::Bilgi, suren(&|g| en_az(g.kullanim, a.gpu_doygun_yuzde))?)
        };
        let kullanim = (Olcu::GpuKullanimYuzde, ort(o.kullanim));
        let sicaklik = (Olcu::GpuSicaklikC, tepe(o.sicaklik_c));
        let guc = [(Olcu::GpuGucW, ort(o.guc_w)), (Olcu::GpuGucSiniriW, ort(o.guc_siniri_w))];
        let kanit = match tur {
            Tur::GpuIsinma => kanit([(Olcu::IsiKismaYuzde, ort(o.sicaklik_kisma)), sicaklik, kullanim]),
            Tur::GpuGucSiniri => kanit([(Olcu::GucKismaYuzde, ort(o.guc_kisma)), guc[0], guc[1], kullanim]),
            _ => kanit([kullanim, sicaklik]),
        };
        Some(Sonuc { gpu: Some(no), ..self.sonuc(tur, onem, sure, kanit) })
    }
}

fn kisma_onemi(yuzde: f64) -> Onem {
    if yuzde >= 50.0 { Onem::Kritik } else { Onem::Uyari }
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::ayar::Ayar;
    use crate::olcum::{Baski, Cekirdek, Cpu, Olcum, Zorlanma};

    fn ayar() -> TeshisAyari {
        Ayar::metinden("").teshis
    }

    /// 10 saniyelik ardışık kayıtlar; `f` sıra numarasına göre doldurur.
    fn dizi(adet: u64, f: impl Fn(u64, &mut Kayit)) -> Vec<Kayit> {
        (0..adet)
            .map(|i| {
                let mut k = Kayit { zaman_ms: (100 + i * 10) * 1000, sure_ms: 10_000, ..Default::default() };
                f(i, &mut k);
                k
            })
            .collect()
    }

    fn turler(k: &[Kayit]) -> Vec<Tur> {
        teshis(k, &ayar()).into_iter().map(|s| s.tur).collect()
    }

    fn d(x: f64) -> Option<Deger> {
        Some(Deger::tek(x))
    }

    fn deger(s: &Sonuc, olcu: Olcu) -> Option<f64> {
        s.kanit.iter().find(|k| k.olcu == olcu).map(|k| k.deger)
    }

    fn gpu(f: impl Fn(&mut GpuKaydi)) -> Vec<GpuKaydi> {
        let mut g = GpuKaydi { ad: "G".into(), ..Default::default() };
        f(&mut g);
        vec![g]
    }

    /// Koşul 6 kaydın ilk `n` tanesinde sağlanır: 10 sn yetmez, 20 sn (sınır) yeter.
    fn sure_sinirini_dene(tur: Tur, f: impl Fn(&mut Kayit)) {
        let sonuc = |n| turler(&dizi(6, |i, k| if i < n { f(k) }));
        assert!(!sonuc(1).contains(&tur), "{tur:?}: 10 saniye yetmemeli");
        assert_eq!(sonuc(2), [tur], "{tur:?}: 20 saniye yetmeli");
    }

    #[test]
    fn veri_yoksa_sonuc_yok() {
        assert!(teshis(&[], &ayar()).is_empty());
        assert!(turler(&dizi(6, |_, _| {})).is_empty());
        assert!(olcumlerden(&[], &[], &ayar()).is_empty());
    }

    #[test]
    fn cpu_isinma() {
        let kisma = |ms| move |k: &mut Kayit| k.cpu_isi_kisma_ms = Some(ms);
        sure_sinirini_dene(Tur::CpuIsinma, kisma(500));
        // Eşik %5: 10 saniyede 499 ms yetmez.
        assert!(turler(&dizi(6, |_, k| kisma(499)(k))).is_empty());
        let s = &teshis(&dizi(6, |_, k| (k.cpu_isi_kisma_ms, k.cpu_sicaklik_c) = (Some(6000), d(98.0))), &ayar())[0];
        assert_eq!((s.onem, s.sure_sn), (Onem::Kritik, 60.0));
        assert_eq!((deger(s, Olcu::IsiKismaYuzde), deger(s, Olcu::CpuSicaklikC)), (Some(60.0), Some(98.0)));
        // Yalnız sıcak olmak kısma değildir.
        assert!(turler(&dizi(6, |_, k| k.cpu_sicaklik_c = d(99.0))).is_empty());
    }

    #[test]
    fn bellek_baskisi() {
        sure_sinirini_dene(Tur::BellekBaskisi, |k| k.bellek_baski = d(10.0));
        assert!(turler(&dizi(6, |_, k| k.bellek_baski = d(9.9))).is_empty());
        let s = &teshis(&dizi(6, |_, k| k.bellek_baski = d(20.0)), &ayar())[0];
        assert_eq!((s.onem, s.kanit.len()), (Onem::Kritik, 1));
    }

    #[test]
    fn bekleme_olculemiyorsa_bos_bellek_ve_takas_birlikte_aranir() {
        let k = |bos: f64, takas: f64| {
            turler(&dizi(6, |_, k| {
                (k.ram_toplam, k.ram, k.takas_giris_sn) = (1000, d(1000.0 - bos * 10.0), d(takas));
            }))
        };
        assert_eq!(k(9.0, 5e6), [Tur::BellekBaskisi]);
        assert!(k(10.0, 5e6).is_empty() && k(9.0, 4.9e6).is_empty());
        // Ölçülebiliyorsa ve bekleme yoksa takas trafiği tek başına neden sayılmaz.
        let olculen = dizi(6, |_, k| {
            (k.ram_toplam, k.ram, k.takas_giris_sn, k.bellek_baski) = (1000, d(990.0), d(9e6), d(0.0));
        });
        assert!(turler(&olculen).is_empty());
    }

    #[test]
    fn disk_beklemesi() {
        sure_sinirini_dene(Tur::DiskBekleme, |k| k.disk_baski = d(20.0));
        assert!(turler(&dizi(6, |_, k| (k.disk_baski, k.disk_mesgul) = (d(19.0), d(100.0)))).is_empty());
        // PSI yoksa meşguliyet.
        assert_eq!(turler(&dizi(6, |_, k| k.disk_mesgul = d(90.0))), [Tur::DiskBekleme]);
        assert!(turler(&dizi(6, |_, k| k.disk_mesgul = d(89.0))).is_empty());
    }

    #[test]
    fn cpu_doygunlugu_ve_program() {
        sure_sinirini_dene(Tur::CpuDoygun, |k| (k.cpu, k.cpu_baski) = (d(90.0), d(5.0)));
        assert!(turler(&dizi(6, |_, k| (k.cpu, k.cpu_baski) = (d(89.0), d(50.0)))).is_empty());
        // Dolu ama kimse beklemiyor.
        assert!(turler(&dizi(6, |_, k| (k.cpu, k.cpu_baski) = (d(100.0), d(4.9)))).is_empty());
        let suclu = |pay: f64| {
            let k = dizi(6, |i, k| {
                k.cpu = d(100.0);
                if i == 3 {
                    k.program_sure_ms = 30_000;
                    k.programlar = vec![Program { ad: "derleyici".into(), cpu: Deger::tek(pay), ..Default::default() }];
                }
            });
            teshis(&k, &ayar()).remove(0)
        };
        assert_eq!(suclu(25.0).program.as_deref(), Some("derleyici"));
        assert_eq!(deger(&suclu(60.0), Olcu::ProgramCpuYuzde), Some(60.0));
        // Yük dağınıksa kimse suçlanmaz.
        assert_eq!(suclu(24.0).program, None);
    }

    #[test]
    fn diski_yoran_programin_adi() {
        use crate::kayit::DiskProgrami;
        let ad = |paylar: [Option<(&str, f64)>; 6]| {
            let k = dizi(6, |i, k| {
                k.disk_baski = d(40.0);
                k.disk_programi = paylar[i as usize].map(|(ad, pay)| DiskProgrami { ad: ad.into(), pay });
            });
            let s = teshis(&k, &ayar());
            assert_eq!((s.len(), s[0].tur), (1, Tur::DiskBekleme));
            s[0].program.clone()
        };
        // Bakılmayan kayıt payı düşürmez; belirsizse ad verilmez.
        assert_eq!(ad([None, Some(("rsync", 60.0)), Some(("rsync", 40.0)), None, None, None]).as_deref(), Some("rsync"));
        assert_eq!(ad([None, Some(("rsync", 49.0)), None, None, None, None]), None);
        assert_eq!(ad([None, Some(("a", 80.0)), Some(("b", 80.0)), None, None, None]), None);
        assert_eq!(ad([None; 6]), None);
        // Disk beklemezken görülen program sayılmaz.
        let k = dizi(6, |i, k| {
            k.disk_baski = d(if i < 3 { 0.0 } else { 40.0 });
            k.disk_programi = (i == 0).then(|| DiskProgrami { ad: "eski".into(), pay: 99.0 });
        });
        assert_eq!(teshis(&k, &ayar())[0].program, None);
    }

    #[test]
    fn gpu_isinma() {
        sure_sinirini_dene(Tur::GpuIsinma, |k| k.gpular = gpu(|g| g.sicaklik_kisma = d(50.0)));
        assert!(turler(&dizi(6, |_, k| k.gpular = gpu(|g| g.sicaklik_kisma = d(49.0)))).is_empty());
        assert!(turler(&dizi(6, |_, k| k.gpular = gpu(|g| g.sicaklik_c = d(99.0)))).is_empty());
    }

    #[test]
    fn gpu_guc_siniri() {
        let g = |guc, kul| move |k: &mut Kayit| k.gpular = gpu(|g| (g.guc_kisma, g.kullanim) = (d(guc), d(kul)));
        sure_sinirini_dene(Tur::GpuGucSiniri, g(50.0, 80.0));
        assert!(turler(&dizi(6, |_, k| g(49.0, 80.0)(k))).is_empty());
        // Boştaki kartın güç sınırı bildirmesi yavaşlık değildir.
        assert!(turler(&dizi(6, |_, k| g(100.0, 79.0)(k))).is_empty());
    }

    #[test]
    fn gpu_siniri() {
        sure_sinirini_dene(Tur::GpuSiniri, |k| k.gpular = gpu(|g| g.kullanim = d(95.0)));
        assert!(turler(&dizi(6, |_, k| k.gpular = gpu(|g| g.kullanim = d(94.0)))).is_empty());
    }

    #[test]
    fn kok_neden_sonucu_yutar() {
        let bellek = dizi(6, |_, k| (k.bellek_baski, k.disk_baski) = (d(15.0), d(90.0)));
        assert_eq!(turler(&bellek), [Tur::BellekBaskisi]);
        let gpu_k = |isi| dizi(6, |_, k| {
            k.gpular = gpu(|g| (g.sicaklik_kisma, g.guc_kisma, g.kullanim) = (d(isi), d(100.0), d(100.0)));
        });
        assert_eq!(turler(&gpu_k(100.0)), [Tur::GpuIsinma]);
        assert_eq!(turler(&gpu_k(0.0)), [Tur::GpuGucSiniri]);
    }

    #[test]
    fn sira_once_onem_sonra_tur() {
        let k = dizi(6, |_, k| {
            (k.cpu, k.cpu_isi_kisma_ms, k.disk_baski) = (d(100.0), Some(1000), d(80.0));
            k.gpular = gpu(|g| g.kullanim = d(100.0));
        });
        assert_eq!(turler(&k), [Tur::DiskBekleme, Tur::CpuIsinma, Tur::CpuDoygun, Tur::GpuSiniri]);
    }

    #[test]
    fn iki_kart_ayri_degerlendirilir() {
        let k = dizi(6, |_, k| {
            k.gpular = gpu(|g| g.kullanim = d(3.0));
            k.gpular.extend(gpu(|g| (g.ad, g.kullanim) = ("H".into(), d(99.0))));
        });
        let s = teshis(&k, &ayar());
        assert_eq!((s.len(), s[0].tur, s[0].gpu), (1, Tur::GpuSiniri, Some(1)));
    }

    #[test]
    fn anlik_sicrama_teshis_degil() {
        let k = dizi(6, |i, k| {
            k.cpu = Some(Deger { ort: if i == 2 { 95.0 } else { 20.0 }, tepe: 100.0 });
            k.disk_baski = Some(Deger { ort: 2.0, tepe: 100.0 });
        });
        assert!(turler(&k).is_empty());
    }

    #[test]
    fn pencere_eski_sorunu_uykuyu_ve_geri_alinan_saati_almaz() {
        let kotu = |k: &mut Kayit| k.disk_baski = d(90.0);
        // Sorun pencereden önce bitmiş.
        assert!(turler(&dizi(12, |i, k| if i < 6 { kotu(k) })).is_empty());
        // Uykudan önceki sorun şimdiki yavaşlığın nedeni değil.
        assert!(turler(&dizi(6, |i, k| if i < 4 { kotu(k) } else { k.zaman_ms += 3_600_000 })).is_empty());
        assert!(turler(&dizi(6, |i, k| if i < 4 { kotu(k) } else { k.zaman_ms -= 90_000 })).is_empty());
        // Tek uzun özet kaydı da değerlendirilir.
        let ozet = Kayit { zaman_ms: 900_000, sure_ms: 300_000, disk_baski: d(30.0), ..Default::default() };
        assert_eq!(turler(&[ozet]), [Tur::DiskBekleme]);
    }

    #[test]
    fn canli_olcumlerden() {
        let olcum = |sn: u64| AjanOlcumu {
            olcum: Olcum {
                zaman_ms: sn * 1000,
                cpu: Cpu { kullanim_yuzde: 99.0, cekirdekler: vec![Cekirdek::default()], ..Default::default() },
                ..Default::default()
            },
            zorlanma: Zorlanma { cpu_baski: Some(Baski { bir_kismi: 60.0, tamami: None }), ..Default::default() },
        };
        let p = [Program { ad: "x".into(), cpu: Deger::tek(90.0), ..Default::default() }];
        let sonuc = |son| olcumlerden(&(1..=son).map(olcum).collect::<Vec<_>>(), &p, &ayar());
        assert!(sonuc(20).is_empty());
        let s = sonuc(21);
        assert_eq!((s.len(), s[0].tur, s[0].program.as_deref()), (1, Tur::CpuDoygun, Some("x")));
        // Bir saatlik boşluk ölçülmüş süre sayılmaz.
        assert!(olcumlerden(&[olcum(1), olcum(3600)], &p, &ayar()).is_empty());
    }
}
