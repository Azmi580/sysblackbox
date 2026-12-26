use super::{metin, sayi};
use crate::ham::sistem;
use ortak::olcum::{Baski, Zorlanma};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const ISLEMCILER: &str = "/sys/devices/system/cpu";

pub struct ZorlanmaOkuyucu {
    kisma: KismaSayaci,
    sayfa_boyu: u64,
    /// Takasa giren ve çıkan sayfa sayısı.
    takas: Option<(u64, u64)>,
    onceki_an: Instant,
}

impl ZorlanmaOkuyucu {
    pub fn yeni() -> Self {
        ZorlanmaOkuyucu {
            kisma: KismaSayaci::bul(Path::new(ISLEMCILER)),
            sayfa_boyu: sistem::sayfa_boyu(),
            takas: takas_ayristir(&metin("/proc/vmstat").unwrap_or_default()),
            onceki_an: Instant::now(),
        }
    }

    pub fn oku(&mut self) -> Zorlanma {
        let sure = self.onceki_an.elapsed();
        self.onceki_an = Instant::now();
        let fark = self.kisma.fark();
        let takas = takas_ayristir(&metin("/proc/vmstat").unwrap_or_default());
        let hiz = |al: fn((u64, u64)) -> u64| {
            let sayfa = al(takas?).saturating_sub(al(self.takas?));
            bayt_sn(sayfa.saturating_mul(self.sayfa_boyu), sure)
        };
        let (giris, cikis) = (hiz(|t| t.0), hiz(|t| t.1));
        self.takas = takas;
        let baski = |ad: &str| baski_ayristir(&metin(format!("/proc/pressure/{ad}"))?);
        Zorlanma {
            // Çekirdek süreyi kısma bitince ekler; ölçüm aralığından uzun olabilir.
            cpu_isi_kisma_ms: fark.filter(|_| self.kisma.sure_mi).map(|f| f.min(sure.as_millis() as u64)),
            cpu_isi_kisma_sayisi: fark.filter(|_| !self.kisma.sure_mi),
            cpu_baski: baski("cpu"),
            bellek_baski: baski("memory"),
            disk_baski: baski("io"),
            takas_giris_bayt_sn: giris,
            takas_cikis_bayt_sn: cikis,
            gpu_kisitlama: Vec::new(),
        }
    }
}

fn bayt_sn(bayt: u64, sure: Duration) -> Option<u64> {
    (!sure.is_zero()).then(|| (bayt as f64 / sure.as_secs_f64()) as u64)
}

/// Çekirdek ve paket sayaçları. Aynı kısma birçok işlemcide birden sayıldığı için toplanmaz, en büyüğü alınır.
struct KismaSayaci {
    /// `true`: milisaniye, `false`: olay sayısı.
    sure_mi: bool,
    sayaclar: Vec<(PathBuf, Option<u64>)>,
}

impl KismaSayaci {
    /// Süre yoksa (çekirdek 5.5 öncesi) olay sayısına düşer; o da yoksa liste boş kalır.
    fn bul(kok: &Path) -> Self {
        let sureler = Self::dosyalar(kok, ["core_throttle_total_time_ms", "package_throttle_total_time_ms"]);
        let sure_mi = !sureler.is_empty();
        let yollar =
            if sure_mi { sureler } else { Self::dosyalar(kok, ["core_throttle_count", "package_throttle_count"]) };
        let sayaclar = yollar.into_iter().map(|y| (y.clone(), sayi(y))).collect();
        KismaSayaci { sure_mi, sayaclar }
    }

    fn dosyalar(kok: &Path, adlar: [&str; 2]) -> Vec<PathBuf> {
        let Ok(klasorler) = std::fs::read_dir(kok) else { return Vec::new() };
        klasorler
            .flatten()
            .filter(|g| {
                let ad = g.file_name();
                let no = ad.to_str().and_then(|a| a.strip_prefix("cpu"));
                no.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            })
            .flat_map(|g| adlar.map(|ad| g.path().join("thermal_throttle").join(ad)))
            .filter(|y| y.exists())
            .collect()
    }

    /// Önceki okumadan beri en çok artan sayacın farkı. Hiç sayaç okunamadıysa `None`.
    fn fark(&mut self) -> Option<u64> {
        self.sayaclar
            .iter_mut()
            .filter_map(|(yol, eski)| {
                let yeni: u64 = sayi(yol)?;
                let fark = eski.map_or(0, |e| yeni.saturating_sub(e));
                *eski = Some(yeni);
                Some(fark)
            })
            .max()
    }
}

/// /proc/pressure/* metni. `full` satırı eski çekirdekte işlemci için yoktur.
fn baski_ayristir(metin: &str) -> Option<Baski> {
    let al = |tur: &str| {
        let satir = metin.lines().find_map(|s| s.strip_prefix(tur)?.strip_prefix(' '))?;
        let deger: f32 = satir.split_whitespace().find_map(|a| a.strip_prefix("avg10="))?.parse().ok()?;
        (0.0..=100.0).contains(&deger).then_some(deger)
    };
    Some(Baski { bir_kismi: al("some")?, tamami: al("full") })
}

/// /proc/vmstat metni: takastan okunan ve takasa yazılan sayfa.
fn takas_ayristir(metin: &str) -> Option<(u64, u64)> {
    let al = |ad: &str| metin.lines().find_map(|s| s.strip_prefix(ad)?.strip_prefix(' ')?.trim().parse().ok());
    Some((al("pswpin")?, al("pswpout")?))
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::gecici::GeciciKlasor;

    fn sayac_yaz(kok: &Path, islemci: &str, ad: &str, deger: &str) {
        let k = kok.join(islemci).join("thermal_throttle");
        std::fs::create_dir_all(&k).unwrap();
        std::fs::write(k.join(ad), format!("{deger}\n")).unwrap();
    }

    #[test]
    fn baski_metni() {
        let m = "some avg10=1.53 avg60=0.87 avg300=0.10 total=1\nfull avg10=0.50 avg60=0.00 avg300=0.00 total=1\n";
        assert_eq!(baski_ayristir(m), Some(Baski { bir_kismi: 1.53, tamami: Some(0.5) }));
        let yalniz_some = baski_ayristir("some avg10=2.00 avg60=0.00\n");
        assert_eq!(yalniz_some, Some(Baski { bir_kismi: 2.0, tamami: None }));
        for bozuk in ["", "some avg60=1.00", "some avg10=NaN", "some avg10=900.0"] {
            assert_eq!(baski_ayristir(bozuk), None, "{bozuk}");
        }
    }

    #[test]
    fn takas_sayfalari() {
        assert_eq!(takas_ayristir("pgpgin 5\npswpin 12\npswpout 30\n"), Some((12, 30)));
        assert_eq!(takas_ayristir("pswpin 12\n"), None);
        assert_eq!(bayt_sn(8192, Duration::from_secs(2)), Some(4096));
        assert_eq!(bayt_sn(8192, Duration::ZERO), None);
    }

    #[test]
    fn kisma_en_buyuk_fark() {
        let g = GeciciKlasor::yeni();
        sayac_yaz(g.yol(), "cpu0", "package_throttle_total_time_ms", "1000");
        sayac_yaz(g.yol(), "cpu1", "package_throttle_total_time_ms", "2000");
        sayac_yaz(g.yol(), "cpufreq", "package_throttle_total_time_ms", "5");
        let mut k = KismaSayaci::bul(g.yol());
        assert_eq!((k.sure_mi, k.sayaclar.len(), k.fark()), (true, 2, Some(0)));
        sayac_yaz(g.yol(), "cpu0", "package_throttle_total_time_ms", "1040");
        sayac_yaz(g.yol(), "cpu1", "package_throttle_total_time_ms", "2030");
        assert_eq!((k.fark(), k.fark()), (Some(40), Some(0)));
        // Geri giden sayaç (işlemci kapanıp açıldı).
        sayac_yaz(g.yol(), "cpu1", "package_throttle_total_time_ms", "3");
        assert_eq!(k.fark(), Some(0));
    }

    #[test]
    fn kisma_suresi_yoksa_sayi_o_da_yoksa_bos() {
        let g = GeciciKlasor::yeni();
        assert_eq!(KismaSayaci::bul(g.yol()).fark(), None);
        sayac_yaz(g.yol(), "cpu0", "core_throttle_count", "7");
        let mut k = KismaSayaci::bul(g.yol());
        sayac_yaz(g.yol(), "cpu0", "core_throttle_count", "9");
        assert_eq!((k.sure_mi, k.fark()), (false, Some(2)));
    }
}
