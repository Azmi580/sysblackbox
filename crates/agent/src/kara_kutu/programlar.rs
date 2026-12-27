//! En çok CPU ve RAM kullanan programlar. Komut satırı ve yol okunmaz, yalnız çekirdeğin verdiği kısa ad.

use crate::ham::sistem;
use ortak::islem::proc::{cpu_yuzdesi_hesapla, stat_ayristir, ProcTarayici};
use ortak::islem::uygulama::UygulamaDizini;
use ortak::islem::IslemBilgisi;
use ortak::kayit::{one_cikanlar, temiz_ad, Deger, Program};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub trait ProgramKaynagi {
    /// Önceki çağrıdan beri öne çıkanlar. İlk çağrıda CPU ve bekleme bilinmez.
    fn tara(&mut self) -> Vec<Program>;
}

pub struct Programlar {
    tarayici: ProcTarayici,
    /// Boş dizin: uygulama adı ve simgesi aranmaz.
    uygulamalar: UygulamaDizini,
    /// (pid, başlangıç zamanı) -> toplam bekleme, ns.
    bekleme: HashMap<(u32, u64), u64>,
    onceki_an: Instant,
}

impl Programlar {
    pub fn yeni() -> Self {
        Programlar {
            tarayici: ProcTarayici::yalin(),
            uygulamalar: UygulamaDizini::default(),
            bekleme: HashMap::new(),
            onceki_an: Instant::now(),
        }
    }
}

impl ProgramKaynagi for Programlar {
    fn tara(&mut self) -> Vec<Program> {
        let mut islemler = self.tarayici.tara(&self.uygulamalar);
        let gecen = self.onceki_an.elapsed();
        let gecen_ns = gecen.as_nanos() as f64;
        self.onceki_an = Instant::now();
        // İki tarama arasında doğan işlemin farkı yoktur, tarayıcı 0 verir. Sıçramayı çoğunlukla o yapar;
        // doğduğundan beri harcadığı süre sayılır. İlk taramada herkes yenidir, kimse sayılmaz.
        if !self.bekleme.is_empty() {
            for i in islemler.iter_mut().filter(|i| !self.bekleme.contains_key(&(i.pid, i.baslangic_zamani))) {
                i.cpu_yuzde = i.cpu_yuzde.max(dogdugundan_beri(i, gecen).unwrap_or(0.0));
            }
        }
        // Listeye yeni giren programın da farkı bilinsin diye bütün işlemlerin sayacı tutulur.
        let yeni: HashMap<(u32, u64), u64> = islemler
            .iter()
            .filter_map(|i| {
                let metin = std::fs::read_to_string(format!("/proc/{}/schedstat", i.pid)).ok()?;
                Some(((i.pid, i.baslangic_zamani), bekleme_ayristir(&metin)?))
            })
            .collect();
        let yuzde = |i: &IslemBilgisi| {
            let anahtar = (i.pid, i.baslangic_zamani);
            let fark = yeni.get(&anahtar)?.saturating_sub(*self.bekleme.get(&anahtar)?);
            Some((fark as f64 * 100.0 / gecen_ns.max(1.0)).min(100.0))
        };
        let programlar = grupla(&islemler, yuzde);
        self.bekleme = yeni;
        one_cikanlar(programlar)
    }
}

fn dogdugundan_beri(i: &IslemBilgisi, gecen: Duration) -> Option<f32> {
    let stat = stat_ayristir(&std::fs::read_to_string(format!("/proc/{}/stat", i.pid)).ok()?)?;
    let islemciler = std::thread::available_parallelism().map_or(1, |n| n.get());
    // Numara bu arada başka işleme geçmiş olabilir.
    (stat.baslangic_zamani == i.baslangic_zamani).then(|| {
        cpu_yuzdesi_hesapla(0, stat.utime + stat.stime, gecen.as_secs_f64(), sistem::saat_tiki(), islemciler)
    })
}

/// /proc/PID/schedstat: çalışma ns, bekleme ns, dilim sayısı.
fn bekleme_ayristir(metin: &str) -> Option<u64> {
    metin.split_whitespace().nth(1)?.parse().ok()
}

/// Aynı adlı işlemler toplanır; beklemede en çok bekleyen alınır.
fn grupla(islemler: &[IslemBilgisi], bekleme: impl Fn(&IslemBilgisi) -> Option<f64>) -> Vec<Program> {
    let mut gruplar: HashMap<&str, (f64, f64, Option<f64>)> = HashMap::new();
    for i in islemler {
        let g = gruplar.entry(&i.comm).or_default();
        g.0 += f64::from(i.cpu_yuzde);
        g.1 += i.ram_bayt as f64;
        g.2 = g.2.into_iter().chain(bekleme(i)).reduce(f64::max);
    }
    gruplar
        .into_iter()
        .map(|(ad, (cpu, ram, bekleme))| Program {
            ad: temiz_ad(ad, usize::MAX),
            cpu: Deger::tek(cpu),
            ram: Deger::tek(ram),
            bekleme: bekleme.map(Deger::tek),
        })
        .collect()
}

#[cfg(test)]
mod testler {
    use super::*;

    fn islem(pid: u32, comm: &str, cpu: f32, ram: u64) -> IslemBilgisi {
        IslemBilgisi {
            pid,
            baslangic_zamani: 1,
            uid: 0,
            kullanici: String::new(),
            comm: comm.into(),
            ad: "gösterilen ad".into(),
            simge: None,
            uygulama_mi: false,
            cpu_yuzde: cpu,
            ram_bayt: ram,
            disk_okuma_bayt_sn: None,
            disk_yazma_bayt_sn: None,
        }
    }

    #[test]
    fn ayni_adlilar_toplanir() {
        let i = [islem(1, "tarayici", 10.0, 100), islem(2, "tarayici", 5.0, 50), islem(3, "a\nb", 1.0, 1)];
        let bekleme = |i: &IslemBilgisi| [None, Some(2.0), Some(7.0), None][i.pid as usize];
        let mut p = grupla(&i, bekleme);
        p.sort_by(|a, b| b.ad.cmp(&a.ad));
        assert_eq!((p[0].ad.as_str(), p[0].cpu.ort, p[0].ram.ort), ("tarayici", 15.0, 150.0));
        assert_eq!((p[0].bekleme, p[1].bekleme), (Some(Deger::tek(7.0)), None));
        assert_eq!(p[1].ad, "ab");
    }

    #[test]
    fn schedstat_metni() {
        assert_eq!(bekleme_ayristir("1105823 42 1\n"), Some(42));
        assert_eq!(bekleme_ayristir(""), None);
    }

    #[test]
    fn taramalar_arasinda_dogan_islem_sayilir() {
        let mut p = Programlar::yeni();
        p.tara();
        let mut c = std::process::Command::new("sh").args(["-c", "while :; do :; done"]).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let islemler = p.tarayici.tara(&p.uygulamalar);
        let i = islemler.iter().find(|i| i.pid == c.id());
        let yuzde = i.and_then(|i| dogdugundan_beri(i, Duration::from_millis(500)));
        c.kill().unwrap();
        c.wait().unwrap();
        assert_eq!(i.map(|i| i.cpu_yuzde), Some(0.0));
        assert!(yuzde.is_some_and(|y| y > 0.0 && y <= 100.0), "{yuzde:?}");
    }

    #[test]
    fn gercek_sistemde_taranir() {
        let mut p = Programlar::yeni();
        p.tara();
        let liste = p.tara();
        assert!(!liste.is_empty() && liste.len() <= 10);
        assert!(liste.iter().any(|p| p.ram.ort > 0.0 && p.bekleme.is_some()));
    }
}
