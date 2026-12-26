use super::{metin, sayi, sicaklik};
use ortak::olcum::{Cekirdek, Cpu};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use watt_servisi::Istemci;

const HWMON: &str = "/sys/class/hwmon";
/// Çok yuvalı makinede çekirdek numaraları çakışmasın diye yuva başına eklenen pay.
const YUVA_PAYI: u32 = 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Sayac {
    toplam: u64,
    bos: u64,
}

pub struct CpuOkuyucu {
    model: String,
    /// İşlemci no -> (yuva, çekirdek).
    yerlesim: HashMap<u32, (u32, u32)>,
    algilayici: Algilayici,
    onceki: HashMap<Option<u32>, Sayac>,
    /// İsteğe bağlı servis. Kurulu değilse dakikada bir bağlanmayı dener.
    guc: Istemci,
}

impl CpuOkuyucu {
    pub fn yeni() -> Self {
        CpuOkuyucu {
            model: model_adi(&metin("/proc/cpuinfo").unwrap_or_default()),
            yerlesim: HashMap::new(),
            algilayici: Algilayici::bul(Path::new(HWMON)),
            onceki: stat_ayristir(&metin("/proc/stat").unwrap_or_default()).into_iter().collect(),
            guc: Istemci::yeni(),
        }
    }

    pub fn oku(&mut self) -> Cpu {
        let simdi = stat_ayristir(&metin("/proc/stat").unwrap_or_default());
        let mut cpu = Cpu {
            model: self.model.clone(),
            yuk_ortalamasi: yuk_ayristir(&metin("/proc/loadavg").unwrap_or_default()),
            acik_kalma_sn: metin("/proc/uptime").and_then(|m| m.split('.').next()?.parse().ok()).unwrap_or(0),
            guc_w: self.guc.oku().map(f32::from),
            ..Cpu::default()
        };
        let (paket, cekirdek_c) = self.algilayici.oku();
        cpu.sicaklik_c = paket;
        for (no, sayac) in &simdi {
            let yuzde = self.onceki.get(no).map_or(0.0, |eski| kullanim(*eski, *sayac));
            let Some(no) = *no else {
                cpu.kullanim_yuzde = yuzde;
                continue;
            };
            let yer = self.yer(no);
            cpu.cekirdekler.push(Cekirdek {
                no,
                fiziksel_no: yer.map(|(yuva, c)| yuva * YUVA_PAYI + c),
                kullanim_yuzde: yuzde,
                frekans_mhz: sayi::<u32>(format!("/sys/devices/system/cpu/cpu{no}/cpufreq/scaling_cur_freq"))
                    .map(|khz| khz / 1000),
                sicaklik_c: yer.and_then(|y| cekirdek_c.get(&y).copied()),
            });
        }
        self.onceki = simdi.into_iter().collect();
        cpu
    }

    /// Yerleşim değişmez; işlemci ilk görüldüğünde bir kez okunur.
    fn yer(&mut self, no: u32) -> Option<(u32, u32)> {
        if let Some(y) = self.yerlesim.get(&no) {
            return Some(*y);
        }
        let k = format!("/sys/devices/system/cpu/cpu{no}/topology");
        let y = (sayi(format!("{k}/physical_package_id")).unwrap_or(0), sayi(format!("{k}/core_id"))?);
        self.yerlesim.insert(no, y);
        Some(y)
    }
}

/// /proc/stat metni. `None` anahtarı bütün işlemcilerin toplamıdır.
fn stat_ayristir(metin: &str) -> Vec<(Option<u32>, Sayac)> {
    metin
        .lines()
        .map_while(|s| s.strip_prefix("cpu"))
        .filter_map(|s| {
            let (no, kalan) = s.split_once(' ')?;
            let no = if no.is_empty() { None } else { Some(no.parse().ok()?) };
            // İlk sekiz alan: user nice system idle iowait irq softirq steal.
            // Sonraki guest alanları user ve nice içinde zaten sayılmıştır.
            let d: Vec<u64> = kalan.split_whitespace().take(8).map(|a| a.parse().unwrap_or(0)).collect();
            let bos = d.get(3)? + d.get(4).unwrap_or(&0);
            Some((no, Sayac { toplam: d.iter().sum(), bos }))
        })
        .collect()
}

fn kullanim(eski: Sayac, yeni: Sayac) -> f32 {
    let toplam = yeni.toplam.saturating_sub(eski.toplam);
    if toplam == 0 {
        return 0.0;
    }
    // iowait geri gidebildiği için fark taşabilir.
    let bos = yeni.bos.saturating_sub(eski.bos).min(toplam);
    (toplam - bos) as f32 * 100.0 / toplam as f32
}

fn model_adi(cpuinfo: &str) -> String {
    cpuinfo
        .lines()
        .find_map(|s| s.strip_prefix("model name")?.split_once(':'))
        .map_or_else(String::new, |(_, ad)| ad.trim().to_owned())
}

fn yuk_ayristir(metin: &str) -> [f32; 3] {
    let mut d = metin.split_whitespace().map(|s| s.parse().unwrap_or(0.0));
    std::array::from_fn(|_| d.next().unwrap_or(0.0))
}

/// Sıcaklık dosyalarının yolları. hwmon numarası her açılışta değişebildiği için ada göre aranır.
#[derive(Debug, Default, PartialEq)]
struct Algilayici {
    paketler: Vec<PathBuf>,
    cekirdekler: HashMap<(u32, u32), PathBuf>,
}

impl Algilayici {
    fn bul(kok: &Path) -> Self {
        let mut a = Algilayici::default();
        let Ok(klasorler) = std::fs::read_dir(kok) else { return a };
        for k in klasorler.flatten().map(|g| g.path()) {
            match metin(k.join("name")).as_deref().map(str::trim) {
                Some("coretemp") => a.intel_ekle(&k),
                Some("k10temp" | "zenpower") => a.paketler.extend(amd_sec(&etiketler(&k), &k)),
                _ => {}
            }
        }
        a
    }

    fn intel_ekle(&mut self, klasor: &Path) {
        let liste = etiketler(klasor);
        let paket = liste.iter().find_map(|(e, y)| Some((etiket_no(e, "Package id ")?, y)));
        let yuva = paket.map_or(0, |(no, _)| no);
        self.paketler.extend(paket.map(|(_, y)| y.clone()));
        for (etiket, yol) in &liste {
            if let Some(no) = etiket_no(etiket, "Core ") {
                self.cekirdekler.insert((yuva, no), yol.clone());
            }
        }
    }

    /// Paket sıcaklığı (birden çok yuvada en sıcağı) ve çekirdek sıcaklıkları.
    fn oku(&mut self) -> (Option<f32>, HashMap<(u32, u32), f32>) {
        let paket = self.paketler.iter().filter_map(|y| sicaklik(y)).reduce(f32::max);
        if paket.is_none() {
            // Sürücü sonradan yüklenmiş ya da numarası değişmiş olabilir.
            *self = Self::bul(Path::new(HWMON));
        }
        let cekirdek = self.cekirdekler.iter().filter_map(|(k, y)| Some((*k, sicaklik(y)?))).collect();
        (paket, cekirdek)
    }
}

/// Klasördeki (etiket, ölçüm dosyası) çiftleri.
fn etiketler(klasor: &Path) -> Vec<(String, PathBuf)> {
    let Ok(dosyalar) = std::fs::read_dir(klasor) else { return Vec::new() };
    dosyalar
        .flatten()
        .filter_map(|d| {
            let ad = d.file_name().into_string().ok()?;
            let temp = ad.strip_suffix("_label").filter(|a| a.starts_with("temp"))?;
            Some((metin(d.path())?.trim().to_owned(), klasor.join(format!("{temp}_input"))))
        })
        .collect()
}

fn etiket_no(etiket: &str, on_ek: &str) -> Option<u32> {
    etiket.strip_prefix(on_ek)?.parse().ok()
}

/// Tdie gerçek sıcaklıktır; Tctl bazı modellerde kaydırılmış olabilir. Eski çekirdekte etiket yoktur.
fn amd_sec(liste: &[(String, PathBuf)], klasor: &Path) -> Option<PathBuf> {
    ["Tdie", "Tctl"]
        .iter()
        .find_map(|ad| liste.iter().find(|(e, _)| e == ad))
        .map(|(_, y)| y.clone())
        .or_else(|| Some(klasor.join("temp1_input")).filter(|y| y.exists()))
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::gecici::GeciciKlasor;

    #[test]
    fn stat_farkindan_kullanim() {
        let a = stat_ayristir("cpu  100 0 100 700 100 0 0 0 50 0\ncpu3 10 0 10 80 0 0 0 0 0 0\nintr 5 cpu\n");
        let b = stat_ayristir("cpu  150 0 100 740 110 0 0 0 90 0\ncpu3 20 0 10 80 0 0 0 0 0 0\n");
        assert_eq!(a.len(), 2);
        assert_eq!(a[0], (None, Sayac { toplam: 1000, bos: 800 }));
        assert_eq!(kullanim(a[0].1, b[0].1), 50.0);
        assert_eq!((b[1].0, kullanim(a[1].1, b[1].1)), (Some(3), 100.0));
    }

    #[test]
    fn geri_giden_ve_duran_sayac() {
        let s = |toplam, bos| Sayac { toplam, bos };
        assert_eq!(kullanim(s(10, 5), s(10, 5)), 0.0);
        assert_eq!(kullanim(s(10, 5), s(20, 4)), 100.0);
        assert_eq!(kullanim(s(20, 5), s(10, 5)), 0.0);
        assert!(stat_ayristir("cpu bozuk\ncpux 1 2\n").is_empty());
    }

    fn hwmon(kok: &Path, no: u32, ad: &str, olcumler: &[(&str, &str)]) {
        let k = kok.join(format!("hwmon{no}"));
        std::fs::create_dir(&k).unwrap();
        std::fs::write(k.join("name"), format!("{ad}\n")).unwrap();
        for (i, (etiket, deger)) in olcumler.iter().enumerate() {
            std::fs::write(k.join(format!("temp{}_label", i + 1)), format!("{etiket}\n")).unwrap();
            std::fs::write(k.join(format!("temp{}_input", i + 1)), format!("{deger}\n")).unwrap();
        }
    }

    #[test]
    fn intel_etiketle_eslesir() {
        let g = GeciciKlasor::yeni();
        hwmon(g.yol(), 0, "nvme", &[("Core 0", "1000")]);
        hwmon(g.yol(), 7, "coretemp", &[("Core 4", "61000"), ("Package id 1", "70500"), ("Core 0", "bozuk")]);
        let (paket, c) = Algilayici::bul(g.yol()).oku();
        assert_eq!(paket, Some(70.5));
        assert_eq!(c, HashMap::from([((1, 4), 61.0)]));
    }

    #[test]
    fn amd_tdie_once_gelir() {
        let g = GeciciKlasor::yeni();
        hwmon(g.yol(), 2, "k10temp", &[("Tctl", "90000"), ("Tdie", "63000"), ("Tccd1", "50000")]);
        assert_eq!(Algilayici::bul(g.yol()).oku().0, Some(63.0));
    }

    #[test]
    fn watt_servisten_gelir_servis_yoksa_bos() {
        use std::io::Write;
        let g = GeciciKlasor::yeni();
        let yol = g.yol().join("watt.sock");
        let mut o = CpuOkuyucu { guc: Istemci::adresle(&yol), ..CpuOkuyucu::yeni() };
        assert_eq!(o.oku().guc_w, None);

        let servis = std::os::unix::net::UnixListener::bind(&yol).unwrap();
        o.guc = Istemci::adresle(&yol);
        // Bağlandı, servis henüz değer yollamadı.
        assert_eq!(o.oku().guc_w, None);
        servis.accept().unwrap().0.write_all(b"42\n").unwrap();
        assert_eq!(o.oku().guc_w, Some(42.0));
    }

    #[test]
    fn model_ve_yuk() {
        assert_eq!(model_adi("processor : 0\nmodel name\t: Örnek CPU @ 2GHz\n"), "Örnek CPU @ 2GHz");
        assert_eq!(yuk_ayristir("1.50 2.00 0.25 1/99 1234\n"), [1.5, 2.0, 0.25]);
    }
}
