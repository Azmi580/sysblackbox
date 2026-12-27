use super::{metin, sayi, sicaklik};
use crate::ham::sistem;
use ortak::olcum::{Bolum, Disk};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Takılı diskler, doluluk ve disk sıcaklığı yavaş değişir; hızlar her ölçümde okunur.
const TARAMA_ARALIGI: Duration = Duration::from_secs(5);
/// diskstats sektörü, diskin gerçek sektör boyundan bağımsız 512 bayttır.
const SEKTOR: u64 = 512;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Sayac {
    okunan_sektor: u64,
    yazilan_sektor: u64,
    mesgul_ms: u64,
}

pub struct DiskOkuyucu {
    diskler: Vec<Disk>,
    tarama: Instant,
    onceki: HashMap<String, Sayac>,
    onceki_an: Instant,
}

impl DiskOkuyucu {
    pub fn yeni() -> Self {
        let simdi = Instant::now();
        DiskOkuyucu {
            diskler: tara(),
            tarama: simdi,
            onceki: diskstats_ayristir(&metin("/proc/diskstats").unwrap_or_default()),
            onceki_an: simdi,
        }
    }

    pub fn oku(&mut self) -> Vec<Disk> {
        if self.tarama.elapsed() >= TARAMA_ARALIGI {
            self.diskler = tara();
            self.tarama = Instant::now();
        }
        let simdi = diskstats_ayristir(&metin("/proc/diskstats").unwrap_or_default());
        let sure = self.onceki_an.elapsed();
        self.onceki_an = Instant::now();
        let mut diskler = self.diskler.clone();
        for d in &mut diskler {
            if let (Some(eski), Some(yeni)) = (self.onceki.get(&d.ad), simdi.get(&d.ad)) {
                hiz_yaz(d, *eski, *yeni, sure);
            }
        }
        self.onceki = simdi;
        diskler
    }
}

fn hiz_yaz(d: &mut Disk, eski: Sayac, yeni: Sayac, sure: Duration) {
    let sn = sure.as_secs_f64();
    if sn <= 0.0 {
        return;
    }
    let hiz = |e: u64, y: u64| ((y.saturating_sub(e) * SEKTOR) as f64 / sn) as u64;
    d.okuma_bayt_sn = hiz(eski.okunan_sektor, yeni.okunan_sektor);
    d.yazma_bayt_sn = hiz(eski.yazilan_sektor, yeni.yazilan_sektor);
    let mesgul = yeni.mesgul_ms.saturating_sub(eski.mesgul_ms) as f64;
    d.mesgul_yuzde = (mesgul / (sn * 10.0)).min(100.0) as f32;
}

fn diskstats_ayristir(metin: &str) -> HashMap<String, Sayac> {
    metin
        .lines()
        .filter_map(|s| {
            let a: Vec<&str> = s.split_whitespace().collect();
            let al = |i: usize| a.get(i)?.parse().ok();
            let sayac = Sayac { okunan_sektor: al(5)?, yazilan_sektor: al(9)?, mesgul_ms: al(12)? };
            Some((a[2].to_owned(), sayac))
        })
        .collect()
}

/// loop/ram/zram gerçek disk değildir; dm ve md aygıtlarının bölümleri alttaki diske yazılır.
fn gercek_disk(ad: &str) -> bool {
    !["loop", "ram", "zram", "dm-", "md"].iter().any(|o| ad.starts_with(o))
}

fn tara() -> Vec<Disk> {
    let Ok(klasorler) = std::fs::read_dir("/sys/block") else { return Vec::new() };
    let mut diskler: Vec<Disk> = klasorler
        .flatten()
        .filter_map(|g| {
            let ad = g.file_name().into_string().ok().filter(|a| gercek_disk(a))?;
            // Boş kart okuyucu ve CD sürücüsü sıfır boy bildirir.
            let boyut = sayi::<u64>(g.path().join("size")).filter(|b| *b > 0)? * SEKTOR;
            let aygit = g.path().join("device");
            Some(Disk {
                model: metin(aygit.join("model")).unwrap_or_default().trim().to_owned(),
                sicaklik_c: disk_sicakligi(&aygit),
                ad,
                boyut,
                ..Disk::default()
            })
        })
        .collect();
    diskler.sort_by(|a, b| a.ad.cmp(&b.ad));

    let mut gorulen = Vec::new();
    for b in mountinfo_ayristir(&metin("/proc/self/mountinfo").unwrap_or_default()) {
        let Some(aygit) = aygit_adi(&b) else { continue };
        // Aynı aygıtın ikinci bağlaması (bind, btrfs alt birimi) aynı doluluğu tekrarlar.
        if gorulen.contains(&aygit) {
            continue;
        }
        let Some(ust) = ust_disk(&aygit) else { continue };
        let Some(disk) = diskler.iter_mut().find(|d| d.ad == ust) else { continue };
        let Some((toplam, kullanilan)) = sistem::alan(Path::new(&b.nokta)) else { continue };
        disk.bolumler.push(Bolum { baglama_noktasi: b.nokta, dosya_sistemi: b.tur, toplam, kullanilan });
        gorulen.push(aygit);
    }
    diskler
}

/// NVMe ve drivetemp sıcaklığı: aygıtın altında `hwmonN` ya da `hwmon/hwmonN`.
fn disk_sicakligi(aygit: &Path) -> Option<f32> {
    let altlar = |k: &Path| -> Vec<PathBuf> {
        let Ok(d) = std::fs::read_dir(k) else { return Vec::new() };
        d.flatten().filter(|g| g.file_name().to_string_lossy().starts_with("hwmon")).map(|g| g.path()).collect()
    };
    altlar(aygit)
        .into_iter()
        .flat_map(|k| if k.ends_with("hwmon") { altlar(&k) } else { vec![k] })
        .find_map(|k| sicaklik(&k.join("temp1_input")))
}

#[derive(Debug, PartialEq)]
struct Baglama {
    /// "ana:alt" aygıt numarası.
    numara: String,
    nokta: String,
    tur: String,
    kaynak: String,
}

/// Yalnız /dev altındaki aygıtlar alınır; böylece ağ ve sanal dosya sistemleri dışarıda kalır.
fn mountinfo_ayristir(metin: &str) -> Vec<Baglama> {
    metin
        .lines()
        .filter_map(|s| {
            let (sol, sag) = s.split_once(" - ")?;
            let mut sol = sol.split(' ').skip(2);
            let mut sag = sag.split(' ');
            let b = Baglama {
                numara: sol.next()?.to_owned(),
                nokta: kacis_coz(sol.nth(1)?),
                tur: sag.next()?.to_owned(),
                kaynak: kacis_coz(sag.next()?),
            };
            (b.kaynak.starts_with("/dev/") && b.tur != "squashfs" && !b.kaynak.starts_with("/dev/loop")).then_some(b)
        })
        .collect()
}

/// mountinfo boşluk gibi karakterleri `\040` biçiminde yazar.
fn kacis_coz(s: &str) -> String {
    let b = s.as_bytes();
    let mut sonuc = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let sekizlik = (b[i] == b'\\')
            .then(|| s.get(i + 1..i + 4))
            .flatten()
            .and_then(|r| u8::from_str_radix(r, 8).ok());
        sonuc.push(sekizlik.unwrap_or(b[i]));
        i += if sekizlik.is_some() { 4 } else { 1 };
    }
    String::from_utf8_lossy(&sonuc).into_owned()
}

/// Çekirdeğin verdiği ad, ör. `nvme0n1p8`. btrfs ve FUSE sanal numara kullandığından kaynağa da bakılır.
fn aygit_adi(b: &Baglama) -> Option<String> {
    let yol = std::fs::read_link(format!("/sys/dev/block/{}", b.numara))
        .or_else(|_| std::fs::canonicalize(&b.kaynak))
        .ok()?;
    Some(yol.file_name()?.to_str()?.to_owned())
}

/// Bölümün ya da dm/md aygıtının üzerinde durduğu fiziksel disk.
fn ust_disk(aygit: &str) -> Option<String> {
    let mut ad = aygit.to_owned();
    // Şifreli LVM üstünde RAID gibi iç içe yapılar için; sınır sonsuz döngüyü önler.
    for _ in 0..8 {
        let yol = std::fs::canonicalize(Path::new("/sys/class/block").join(&ad)).ok()?;
        if yol.join("partition").exists() {
            ad = yol.parent()?.file_name()?.to_str()?.to_owned();
        } else if gercek_disk(&ad) {
            return Some(ad);
        } else {
            ad = std::fs::read_dir(yol.join("slaves")).ok()?.flatten().next()?.file_name().into_string().ok()?;
        }
    }
    None
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn diskstats_ve_hiz() {
        let a = diskstats_ayristir("   8       0 sda 158 0 8624 1071 5 0 100 0 0 913 1071 0 0 0 0 0 0\nbozuk\n");
        let eski = a["sda"];
        assert_eq!(eski, Sayac { okunan_sektor: 8624, yazilan_sektor: 100, mesgul_ms: 913 });
        let yeni = Sayac { okunan_sektor: 8624 + 4096, yazilan_sektor: 90, mesgul_ms: 1913 };
        let mut d = Disk::default();
        hiz_yaz(&mut d, eski, yeni, Duration::from_secs(2));
        assert_eq!((d.okuma_bayt_sn, d.yazma_bayt_sn, d.mesgul_yuzde), (1024 * 1024, 0, 50.0));
    }

    #[test]
    fn mountinfo_ag_ve_snap_atlanir() {
        let m = "30 1 259:8 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p8 rw\n\
                 31 30 7:3 / /snap/x/1 ro - squashfs /dev/loop3 ro\n\
                 32 30 0:50 / /mnt/ag rw - nfs4 sunucu:/x rw\n\
                 33 30 0:51 / /mnt/w rw - cifs //sunucu/x rw\n\
                 34 30 8:1 / /media/USB\\040Disk\\134a rw - vfat /dev/sda1 rw\n";
        let b = mountinfo_ayristir(m);
        assert_eq!(b.iter().map(|b| b.nokta.as_str()).collect::<Vec<_>>(), ["/", "/media/USB Disk\\a"]);
        assert_eq!((b[0].numara.as_str(), b[0].tur.as_str()), ("259:8", "ext4"));
    }

    #[test]
    fn sanal_aygitlar_disk_degil() {
        assert!(gercek_disk("nvme0n1") && gercek_disk("sda") && gercek_disk("mmcblk0"));
        assert!(!["loop1", "ram0", "zram0", "dm-0", "md127"].iter().any(|a| gercek_disk(a)));
    }
}

#[cfg(test)]
#[path = "../../../common/tests/rastgele.rs"]
mod rastgele;

#[cfg(test)]
mod bozuk_girdi {
    use super::*;

    #[test]
    fn bozuk_mountinfo_ve_diskstats() {
        rastgele::dene("disk", 9, |r| {
            let m = r.boz_metin(&[
                "34 30 8:1 / /media/USB\\040Disk\\134a rw - vfat /dev/sda1 rw\n",
                "   8       0 sda 158 0 8624 1071 5 0 100 0 0 913 1071 0 0 0 0 0 0\n",
            ]);
            let _ = (mountinfo_ayristir(&m), diskstats_ayristir(&m), kacis_coz(&m));
        });
    }
}
