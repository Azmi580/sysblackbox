//! Fan devirleri (hwmon). Algılayıcı yoksa liste boştur; sürücü yüklenmez, önerilmez.

use super::{metin, sayi};
use ortak::kayit::temiz_ad;
use ortak::olcum::Fan;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const HWMON: &str = "/sys/class/hwmon";
/// Sürücü sonradan yüklenirse hwmon numaraları değişebilir.
const TARAMA_ARALIGI: Duration = Duration::from_secs(60);
/// Bozuk algılayıcı 65535 gibi uç değer verir; en hızlı sunucu fanı bunun altındadır.
const EN_YUKSEK_DEVIR: u32 = 50_000;
const EN_COK_FAN: usize = 32;
const EN_UZUN_AD: usize = 32;

pub struct FanOkuyucu {
    /// Devri okunacak dosya ve değişmeyen alanlar.
    fanlar: Vec<(PathBuf, Fan)>,
    tarama: Instant,
}

impl FanOkuyucu {
    pub fn yeni() -> Self {
        FanOkuyucu { fanlar: bul(Path::new(HWMON)), tarama: Instant::now() }
    }

    pub fn oku(&mut self) -> Vec<Fan> {
        if self.tarama.elapsed() >= TARAMA_ARALIGI {
            *self = Self::yeni();
        }
        devirler(&self.fanlar)
    }
}

/// Okunamayan fan listeye girmez.
fn devirler(fanlar: &[(PathBuf, Fan)]) -> Vec<Fan> {
    fanlar
        .iter()
        .filter_map(|(yol, f)| {
            let devir = sayi(yol).filter(|d| *d <= EN_YUKSEK_DEVIR)?;
            Some(Fan { devir, ..f.clone() })
        })
        .collect()
}

/// Boşta uyuyabilen ekran kartının fanını sık okumak kartı uyanık tutar; onu ekran kartı okuması verir.
fn uyuyabilen_kart(aygit: &Path) -> bool {
    metin(aygit.join("class")).is_some_and(|s| s.starts_with("0x03"))
        && metin(aygit.join("power/control")).is_some_and(|k| k.trim() == "auto")
}

fn bul(kok: &Path) -> Vec<(PathBuf, Fan)> {
    let klasor = |k: &Path| std::fs::read_dir(k).into_iter().flatten().flatten();
    let ad = |yol: PathBuf| metin(yol).map(|m| temiz_ad(m.trim(), EN_UZUN_AD)).filter(|a| !a.is_empty());
    let mut fanlar: Vec<(PathBuf, Fan)> = klasor(kok)
        .filter(|h| !uyuyabilen_kart(&h.path().join("device")))
        .flat_map(|h| klasor(&h.path()).map(move |d| (h.path(), d)))
        .filter_map(|(h, d)| {
            let dosya = d.file_name();
            let no = dosya.to_str()?.strip_prefix("fan")?.strip_suffix("_input")?.parse().ok()?;
            let fan = Fan {
                aygit: ad(h.join("name")).unwrap_or_default(),
                no,
                etiket: ad(h.join(format!("fan{no}_label"))),
                devir: 0,
            };
            Some((d.path(), fan))
        })
        .collect();
    fanlar.sort_by(|(y, a), (z, b)| (&a.aygit, y.parent(), a.no).cmp(&(&b.aygit, z.parent(), b.no)));
    fanlar.truncate(EN_COK_FAN);
    fanlar
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::gecici::GeciciKlasor;

    #[test]
    fn fanlar_ve_etiketleri() {
        let g = GeciciKlasor::yeni();
        let yaz = |yonga: &str, dosya: &str, icerik: &str| {
            std::fs::create_dir_all(g.yol().join(yonga)).unwrap();
            std::fs::write(g.yol().join(yonga).join(dosya), icerik).unwrap();
        };
        yaz("hwmon3", "name", "thinkpad\n");
        yaz("hwmon3", "fan10_input", "0\n");
        yaz("hwmon3", "fan2_input", "2411\n");
        yaz("hwmon3", "fan2_label", "CPU Fan\n");
        yaz("hwmon3", "fan3_input", "65535\n");
        yaz("hwmon3", "fan4_input", "bozuk\n");
        yaz("hwmon3", "fan2_min", "100\n");
        yaz("hwmon3", "temp1_input", "40000\n");
        yaz("hwmon1", "name", "coretemp\n");
        yaz("hwmon1", "temp1_input", "40000\n");
        // Uyuyabilen ekran kartı burada okunmaz.
        yaz("hwmon5", "name", "amdgpu\n");
        yaz("hwmon5", "fan1_input", "900\n");
        std::fs::create_dir_all(g.yol().join("hwmon5/device/power")).unwrap();
        yaz("hwmon5", "device/class", "0x030000\n");
        yaz("hwmon5", "device/power/control", "auto\n");
        let fanlar = bul(g.yol());
        let fan = |no, etiket: Option<&str>, devir| Fan {
            aygit: "thinkpad".into(),
            no,
            etiket: etiket.map(Into::into),
            devir,
        };
        // Duran fan 0 devirle görünür.
        assert_eq!(devirler(&fanlar), [fan(2, Some("CPU Fan"), 2411), fan(10, None, 0)]);
        std::fs::remove_file(g.yol().join("hwmon3/fan2_input")).unwrap();
        assert_eq!(devirler(&fanlar), [fan(10, None, 0)]);
    }

    #[test]
    fn algilayici_yoksa_bos() {
        let g = GeciciKlasor::yeni();
        assert!(bul(g.yol()).is_empty() && bul(&g.yol().join("yok")).is_empty());
        FanOkuyucu::yeni().oku();
    }
}
