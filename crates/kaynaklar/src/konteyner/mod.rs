//! Konteynerlerin kaynak kullanımı: cgroup v2 ağacından, soketsiz ve root'suz okunur.
//!
//! Ad, imaj ve durum burada yoktur; onlar isteğe bağlı `soket` modülünden gelir.

mod http;
pub mod soket;

use crate::{metin, sayi};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const CGROUP_KOKU: &str = "/sys/fs/cgroup";

/// Kullanıcı kendi altında çok sayıda grup açabilir; tarama bu sınırlarda durur.
const EN_COK_KLASOR: usize = 8192;
const EN_DERIN: usize = 12;
const EN_COK_KONTEYNER: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Motor {
    Docker,
    Podman,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Konteyner {
    pub motor: Motor,
    /// 64 karakterlik tam kimlik.
    pub kimlik: String,
    /// %100 = bütün işlemciler dolu. İlk okumada `None`.
    pub cpu_yuzde: Option<f32>,
    /// Çekirdeğin saydığı bütün bellek; dosya önbelleği dahildir.
    pub bellek: Option<u64>,
    /// Sınır konmamışsa `None`.
    pub bellek_siniri: Option<u64>,
    /// Sistem konteyner başına disk sayacı tutmuyorsa `None`.
    pub okuma_bayt_sn: Option<u64>,
    pub yazma_bayt_sn: Option<u64>,
}

impl Konteyner {
    /// `docker ps` çıktısındaki 12 karakterlik kısa kimlik.
    pub fn kisa_kimlik(&self) -> &str {
        self.kimlik.get(..12).unwrap_or(&self.kimlik)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Sayac {
    cpu_us: Option<u64>,
    /// (okunan, yazılan) bayt
    disk: Option<(u64, u64)>,
}

#[derive(Debug, PartialEq)]
struct Grup {
    motor: Motor,
    kimlik: String,
    yol: PathBuf,
}

pub struct KonteynerOkuyucu {
    kok: PathBuf,
    islemci_sayisi: usize,
    onceki: HashMap<String, Sayac>,
    onceki_an: Option<Instant>,
}

impl KonteynerOkuyucu {
    /// Gerçek sistemde `kok`, `CGROUP_KOKU` olur.
    pub fn yeni(kok: impl Into<PathBuf>) -> Self {
        let islemci_sayisi = std::thread::available_parallelism().map_or(1, |n| n.get());
        KonteynerOkuyucu { kok: kok.into(), islemci_sayisi, onceki: HashMap::new(), onceki_an: None }
    }

    /// Kimliğe göre sıralı liste. cgroup v1 sisteminde ve konteyner yokken boştur.
    pub fn oku(&mut self) -> Vec<Konteyner> {
        self.oku_anda(Instant::now())
    }

    fn oku_anda(&mut self, simdi: Instant) -> Vec<Konteyner> {
        let sure = self.onceki_an.map_or(Duration::ZERO, |o| simdi.saturating_duration_since(o));
        let mut sayaclar = HashMap::new();
        let liste = gruplari_bul(&self.kok)
            .into_iter()
            .map(|g| {
                let yeni = sayac_oku(&g.yol);
                let eski = self.onceki.get(&g.kimlik).copied().unwrap_or_default();
                sayaclar.insert(g.kimlik.clone(), yeni);
                let disk = disk_hizi(eski.disk, yeni.disk, sure);
                Konteyner {
                    motor: g.motor,
                    cpu_yuzde: cpu_yuzdesi(eski.cpu_us, yeni.cpu_us, sure, self.islemci_sayisi),
                    bellek: sayi(&g.yol.join("memory.current")),
                    // Sınırsızken dosyada "max" yazar, sayıya çevrilemez.
                    // Rootless Podman sınırı alt gruba yazar.
            bellek_siniri: sayi(&g.yol.join("memory.max"))
                .or_else(|| sayi(&g.yol.join("container/memory.max"))),
                    okuma_bayt_sn: disk.map(|d| d.0),
                    yazma_bayt_sn: disk.map(|d| d.1),
                    kimlik: g.kimlik,
                }
            })
            .collect();
        self.onceki = sayaclar;
        self.onceki_an = Some(simdi);
        liste
    }
}

fn gruplari_bul(kok: &Path) -> Vec<Grup> {
    let mut gruplar = Vec::new();
    // Bu dosya yalnız cgroup v2 kökünde bulunur.
    if !kok.join("cgroup.controllers").exists() {
        return gruplar;
    }
    let mut sira = VecDeque::from([(kok.to_path_buf(), String::new(), 0)]);
    let mut gezilen = 0;
    'tarama: while let Some((klasor, ust_ad, derinlik)) = sira.pop_front() {
        let Ok(girdiler) = std::fs::read_dir(&klasor) else { continue };
        for g in girdiler.flatten() {
            if !g.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            gezilen += 1;
            if gezilen > EN_COK_KLASOR || gruplar.len() >= EN_COK_KONTEYNER {
                break 'tarama;
            }
            let Ok(ad) = g.file_name().into_string() else { continue };
            // Konteynerin altına inilmez: iç gruplar onun toplamına zaten dahil.
            if let Some((motor, kimlik)) = grup_tani(&ust_ad, &ad) {
                gruplar.push(Grup { motor, kimlik: kimlik.to_owned(), yol: g.path() });
            } else if derinlik < EN_DERIN {
                sira.push_back((g.path(), ad, derinlik + 1));
            }
        }
    }
    gruplar.sort_by(|a, b| a.kimlik.cmp(&b.kimlik));
    gruplar.dedup_by(|a, b| a.kimlik == b.kimlik);
    gruplar
}

/// Klasör adından konteyneri tanır. `libpod-conmon-<id>` gibi yardımcı gruplar kimlik denetiminden geçemez.
fn grup_tani<'a>(ust_ad: &str, ad: &'a str) -> Option<(Motor, &'a str)> {
    let (motor, kimlik) = if let Some(k) = ad.strip_prefix("docker-") {
        (Motor::Docker, k.strip_suffix(".scope")?)
    } else if let Some(k) = ad.strip_prefix("libpod-") {
        let k = k.strip_suffix(".scope").unwrap_or(k);
        // systemd servisi olarak çalışan Podman: libpod-payload-<id>
        (Motor::Podman, k.strip_prefix("payload-").unwrap_or(k))
    } else if ust_ad == "docker" {
        (Motor::Docker, ad)
    } else {
        return None;
    };
    kimlik_mi(kimlik).then_some((motor, kimlik))
}

fn kimlik_mi(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn sayac_oku(yol: &Path) -> Sayac {
    Sayac {
        cpu_us: metin(&yol.join("cpu.stat")).and_then(|m| cpu_stat_ayristir(&m)),
        disk: metin(&yol.join("io.stat")).map(|m| io_stat_ayristir(&m, ust_aygit_mi)),
    }
}

fn cpu_stat_ayristir(metin: &str) -> Option<u64> {
    metin.lines().find_map(|s| s.strip_prefix("usage_usec "))?.trim().parse().ok()
}

/// Satır: `259:0 rbytes=1 wbytes=2 rios=3 ...`. Henüz disk kullanılmadıysa dosya boştur.
fn io_stat_ayristir(metin: &str, atla: impl Fn(&str) -> bool) -> (u64, u64) {
    let mut toplam = (0u64, 0u64);
    for satir in metin.lines() {
        let mut alanlar = satir.split_whitespace();
        if alanlar.next().is_none_or(&atla) {
            continue;
        }
        for alan in alanlar {
            let deger = |onek| alan.strip_prefix(onek).and_then(|d: &str| d.parse::<u64>().ok()).unwrap_or(0);
            toplam.0 = toplam.0.saturating_add(deger("rbytes="));
            toplam.1 = toplam.1.saturating_add(deger("wbytes="));
        }
    }
    toplam
}

/// Şifreli disk, LVM ve RAID: aynı bayt alttaki gerçek diskte ikinci kez sayılır.
fn ust_aygit_mi(numara: &str) -> bool {
    std::fs::read_link(Path::new("/sys/dev/block").join(numara)).is_ok_and(|y| {
        let ad = y.file_name().unwrap_or_default().to_string_lossy();
        ["dm-", "md", "loop"].iter().any(|o| ad.starts_with(o))
    })
}

/// Sayaç geri gittiyse (konteyner yeniden başladı) `None`.
fn cpu_yuzdesi(eski: Option<u64>, yeni: Option<u64>, sure: Duration, islemci: usize) -> Option<f32> {
    let fark = yeni?.checked_sub(eski?)? as f64;
    let en_cok = sure.as_micros() as f64 * islemci as f64;
    (en_cok > 0.0).then(|| (fark / en_cok * 100.0).min(100.0) as f32)
}

fn disk_hizi(eski: Option<(u64, u64)>, yeni: Option<(u64, u64)>, sure: Duration) -> Option<(u64, u64)> {
    let (eski, yeni, sn) = (eski?, yeni?, sure.as_secs_f64());
    let hiz = |e: u64, y: u64| Some((y.checked_sub(e)? as f64 / sn) as u64);
    if sn > 0.0 { Some((hiz(eski.0, yeni.0)?, hiz(eski.1, yeni.1)?)) } else { None }
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::sahte::SahteAgac;

    fn kimlik(c: char) -> String {
        c.to_string().repeat(64)
    }

    fn agac() -> SahteAgac {
        let a = SahteAgac::yeni();
        a.yaz("cgroup.controllers", "cpu io memory\n");
        a
    }

    #[test]
    fn butun_duzenler_taninir_yardimci_gruplar_atlanir() {
        let a = agac();
        let rootless = "user.slice/user-1000.slice/user@1000.service/user.slice";
        for yol in [
            format!("system.slice/docker-{}.scope", kimlik('a')),
            format!("docker/{}", kimlik('b')),
            format!("machine.slice/libpod-{}.scope/container", kimlik('c')),
            format!("{rootless}/libpod-{}.scope", kimlik('d')),
            format!("libpod_parent/libpod-{}", kimlik('e')),
            format!("system.slice/web.service/libpod-payload-{}", kimlik('f')),
            // Bunlar konteyner değil:
            format!("machine.slice/libpod-conmon-{}.scope", kimlik('1')),
            format!("system.slice/{}", kimlik('2')),
            format!("docker/{}", "Z".repeat(64)),
            "system.slice/docker-abc.scope".into(),
            "system.slice/docker.service".into(),
            // Konteyner içindeki konteyner üsttekinin toplamına dahildir.
            format!("docker/{}/docker/{}", kimlik('b'), kimlik('3')),
        ] {
            a.yaz(&format!("{yol}/cpu.stat"), "usage_usec 0\n");
        }
        let bulunan = gruplari_bul(a.kok());
        let ozet: Vec<_> = bulunan.iter().map(|g| (g.motor, g.kimlik.chars().next().unwrap())).collect();
        use Motor::{Docker, Podman};
        assert_eq!(ozet, [(Docker, 'a'), (Docker, 'b'), (Podman, 'c'), (Podman, 'd'), (Podman, 'e'), (Podman, 'f')]);
    }

    #[test]
    fn iki_okuma_arasindaki_fark() {
        let a = agac();
        let k = format!("system.slice/docker-{}.scope", kimlik('a'));
        a.yaz(&format!("{k}/cpu.stat"), "usage_usec 1000000\nuser_usec 5\n")
            .yaz(&format!("{k}/memory.current"), "1048576\n")
            .yaz(&format!("{k}/memory.max"), "max\n")
            .yaz(&format!("{k}/io.stat"), "");
        let mut o = KonteynerOkuyucu::yeni(a.kok());
        o.islemci_sayisi = 4;
        let t = Instant::now();
        let ilk = &o.oku_anda(t)[0];
        assert_eq!((ilk.cpu_yuzde, ilk.bellek, ilk.bellek_siniri), (None, Some(1048576), None));
        assert_eq!(ilk.kisa_kimlik(), "aaaaaaaaaaaa");

        // 2 saniyede 4 saniyelik işlemci süresi: 4 işlemcinin yarısı.
        a.yaz(&format!("{k}/cpu.stat"), "usage_usec 5000000\n")
            .yaz(&format!("{k}/memory.max"), "2097152\n")
            .yaz(&format!("{k}/io.stat"), "999:1 rbytes=4096 wbytes=2048 rios=1\n999:2 rbytes=4096\n");
        let iki = &o.oku_anda(t + Duration::from_secs(2))[0];
        assert_eq!((iki.cpu_yuzde, iki.bellek_siniri), (Some(50.0), Some(2097152)));
        assert_eq!((iki.okuma_bayt_sn, iki.yazma_bayt_sn), (Some(4096), Some(1024)));

        // Yeniden başlayan konteynerin sayacı sıfırlanır; eksi ya da dev değer çıkmaz.
        a.yaz(&format!("{k}/cpu.stat"), "usage_usec 10\n").yaz(&format!("{k}/io.stat"), "");
        let uc = &o.oku_anda(t + Duration::from_secs(4))[0];
        assert_eq!((uc.cpu_yuzde, uc.okuma_bayt_sn), (None, None));
        // Aynı anda ikinci okuma sıfıra bölmez.
        assert_eq!(o.oku_anda(t + Duration::from_secs(4))[0].cpu_yuzde, None);
    }

    #[test]
    fn eksik_ve_bozuk_dosyalar() {
        let a = agac();
        let k = format!("docker/{}", kimlik('a'));
        a.yaz(&format!("{k}/cpu.stat"), [0xff, 0xfe, b'\n']).yaz(&format!("{k}/memory.current"), "-5");
        let mut o = KonteynerOkuyucu::yeni(a.kok());
        let t = Instant::now();
        o.oku_anda(t);
        let k = &o.oku_anda(t + Duration::from_secs(1))[0];
        assert_eq!((k.cpu_yuzde, k.bellek, k.bellek_siniri, k.okuma_bayt_sn), (None, None, None, None));
    }

    #[test]
    fn v1_ve_olmayan_kok_bos_doner() {
        let a = SahteAgac::yeni();
        a.yaz(&format!("docker/{}/cpu.stat", kimlik('a')), "usage_usec 1\n");
        assert!(KonteynerOkuyucu::yeni(a.kok()).oku().is_empty());
        assert!(KonteynerOkuyucu::yeni("/olmayan/yol").oku().is_empty());
    }

    #[test]
    fn asiri_derin_ve_kalabalik_agac_sinirda_durur() {
        let a = agac();
        let derin = "x/".repeat(EN_DERIN + 3);
        a.yaz(&format!("{derin}docker-{}.scope/cpu.stat", kimlik('a')), "");
        assert!(gruplari_bul(a.kok()).is_empty());
        for i in 0..EN_COK_KONTEYNER + 20 {
            std::fs::create_dir_all(a.kok().join(format!("docker/{i:064x}"))).unwrap();
        }
        assert_eq!(gruplari_bul(a.kok()).len(), EN_COK_KONTEYNER);
    }

    #[test]
    fn io_stat_ust_aygiti_ve_bozuk_alani_atlar() {
        let m = "253:0 rbytes=100 wbytes=100\n8:0 rbytes=7 wbytes=x dios=3\n\n8:16\n";
        assert_eq!(io_stat_ayristir(m, |a| a == "253:0"), (7, 0));
        let dev = format!("8:0 rbytes={0}\n8:1 rbytes={0}\n", u64::MAX);
        assert_eq!(io_stat_ayristir(&dev, |_| false).0, u64::MAX);
    }

    /// Bu makinenin gerçek ağacı: konteyner olsa da olmasa da hata vermeden biter.
    #[test]
    fn gercek_agac_okunur() {
        let mut o = KonteynerOkuyucu::yeni(CGROUP_KOKU);
        let bas = Instant::now();
        let liste = o.oku();
        println!("gerçek ağaç: {} konteyner, {:?}", liste.len(), bas.elapsed());
    }
}
