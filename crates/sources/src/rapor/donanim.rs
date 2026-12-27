//! Ekran kartı ve disklerin türü: `/sys`.

use super::{kisa_metin, DiskTuru, EkranKarti, RaporDiski};
use crate::{metin, sayi};
use std::path::Path;

/// Ubuntu 22.04'te 1,3 MB.
const EN_BUYUK_PCI_LISTESI: usize = 8 * 1024 * 1024;
/// `size` dosyasının birimi her diskte 512 bayttır.
const SEKTOR: u64 = 512;

/// `/sys/devices/system/cpu/online`: "0-11" ya da "0-3,6,8-9".
pub fn islemci_sayisi(kok: &Path) -> Option<usize> {
    let m = metin(&kok.join("sys/devices/system/cpu/online"))?;
    let mut toplam = 0usize;
    for parca in m.split(',') {
        let (bas, son) = parca.split_once('-').unwrap_or((parca, parca));
        let (bas, son): (u32, u32) = (bas.trim().parse().ok()?, son.trim().parse().ok()?);
        toplam = toplam.checked_add(son.checked_sub(bas)? as usize + 1)?;
    }
    Some(toplam)
}

/// PCI adresine göre sıralı; adresin kendisi rapora girmez.
pub fn ekran_kartlari(kok: &Path) -> Vec<EkranKarti> {
    let Ok(girdiler) = std::fs::read_dir(kok.join("sys/bus/pci/devices")) else { return Vec::new() };
    let mut yollar: Vec<_> = girdiler.flatten().map(|g| g.path()).collect();
    yollar.sort();
    // 0x03: görüntü aygıtları sınıfı.
    yollar.retain(|y| metin(&y.join("class")).is_some_and(|s| s.starts_with("0x03")));
    if yollar.is_empty() {
        return Vec::new();
    }
    let liste = pci_listesi(kok);
    yollar.iter().filter_map(|y| kart_oku(kok, y, &liste)).collect()
}

fn kart_oku(kok: &Path, yol: &Path, liste: &str) -> Option<EkranKarti> {
    let numara = |dosya| {
        let m = metin(&yol.join(dosya))?;
        u16::from_str_radix(m.strip_prefix("0x")?, 16).ok()
    };
    let (uretici, model) = (numara("vendor")?, numara("device")?);
    let surucu = std::fs::read_link(yol.join("driver"))
        .ok()
        .and_then(|y| kisa_metin(y.file_name()?.to_str()?));
    let surum = |s: &String| kisa_metin(&metin(&kok.join("sys/module").join(s).join("version"))?);
    Some(EkranKarti {
        ad: pci_adi(liste, uretici, model).unwrap_or_else(|| format!("{uretici:04x}:{model:04x}")),
        surucu_surumu: surucu.as_ref().and_then(surum),
        surucu,
    })
}

fn pci_listesi(kok: &Path) -> String {
    ["usr/share/misc/pci.ids", "usr/share/hwdata/pci.ids"]
        .iter()
        .find_map(|y| ortak::islem::proc::sinirli_metin_oku(&kok.join(y), EN_BUYUK_PCI_LISTESI).ok())
        .unwrap_or_default()
}

/// Listede üretici satır başında, modelleri altında bir sekmeyle durur.
fn pci_adi(liste: &str, uretici: u16, model: u16) -> Option<String> {
    let (uretici, model) = (format!("{uretici:04x}  "), format!("\t{model:04x}  "));
    let mut satirlar = liste.lines().skip_while(|s| !s.starts_with(&uretici));
    let firma = satirlar.next()?.strip_prefix(&uretici)?;
    let ad = satirlar
        .take_while(|s| s.starts_with('\t') || s.starts_with('#') || s.is_empty())
        .find_map(|s| s.strip_prefix(&model))?;
    // "TU117M [GeForce GTX 1650 Mobile]": tanınan ad köşeli parantezdedir.
    let taninan = |s: &str| {
        let ic = s.split_once('[')?.1.rsplit_once(']')?.0;
        Some(ic.to_owned())
    };
    let firma = taninan(firma).unwrap_or_else(|| firma.split(' ').next().unwrap_or(firma).to_owned());
    kisa_metin(&format!("{firma} {}", taninan(ad).unwrap_or_else(|| ad.to_owned())))
}

/// Büyükten küçüğe. Aygıt adı ve model alınmaz.
pub fn diskler(kok: &Path) -> Vec<RaporDiski> {
    let Ok(girdiler) = std::fs::read_dir(kok.join("sys/block")) else { return Vec::new() };
    let mut diskler: Vec<RaporDiski> = girdiler
        .flatten()
        .filter_map(|g| {
            let ad = g.file_name().into_string().ok()?;
            let boyut = sayi::<u64>(&g.path().join("size")).filter(|b| *b > 0)?.checked_mul(SEKTOR)?;
            let evet = |dosya: &str| metin(&g.path().join(dosya)).as_deref() == Some("1");
            Some(RaporDiski { tur: disk_turu(&ad, evet("removable"), evet("queue/rotational"))?, boyut })
        })
        .collect();
    diskler.sort_by_key(|d| std::cmp::Reverse(d.boyut));
    diskler
}

/// Sanal aygıtlar (loop, dm, md, zram), CD sürücüsü, ağ diskleri ve eMMC'nin gizli bölümleri `None`.
fn disk_turu(ad: &str, cikarilabilir: bool, donen: bool) -> Option<DiskTuru> {
    let baslar = |liste: &[&str]| liste.iter().any(|o| ad.starts_with(o));
    if ad.starts_with("mmcblk") {
        return (!ad.contains("boot") && !ad.contains("rpmb")).then_some(DiskTuru::Kart);
    }
    if ad.starts_with("nvme") {
        return Some(DiskTuru::Nvme);
    }
    if !baslar(&["sd", "vd", "xvd", "hd"]) {
        return None;
    }
    Some(match (cikarilabilir, donen) {
        (true, _) => DiskTuru::Cikarilabilir,
        (false, true) => DiskTuru::Hdd,
        (false, false) => DiskTuru::Ssd,
    })
}

#[cfg(test)]
mod testler {
    use super::*;

    const LISTE: &str = "# yorum\n1002  Advanced Micro Devices, Inc. [AMD/ATI]\n\t1f91  Yanlış\n\t1638  Cezanne\n\
        \t\t1043 1234  Alt model\n10de  NVIDIA Corporation\n\t1f91  TU117M [GeForce GTX 1650 Mobile / Max-Q]\n\
        8086  Intel Corporation\n\t3e9b  CoffeeLake-H GT2 [UHD Graphics 630]\nC 03  Display controller\n";

    #[test]
    fn pci_adlari() {
        assert_eq!(pci_adi(LISTE, 0x10de, 0x1f91).unwrap(), "NVIDIA GeForce GTX 1650 Mobile / Max-Q");
        assert_eq!(pci_adi(LISTE, 0x1002, 0x1638).unwrap(), "AMD/ATI Cezanne");
        assert_eq!(pci_adi(LISTE, 0x8086, 0x3e9b).unwrap(), "Intel UHD Graphics 630");
        // Alt model satırı ve başka üreticinin modeli eşleşmez.
        assert_eq!(pci_adi(LISTE, 0x1002, 0x1043), None);
        assert_eq!(pci_adi(LISTE, 0x8086, 0x1f91), None);
        assert_eq!(pci_adi("", 1, 1), None);
        assert_eq!(pci_adi("10de  \n\t0001  ][\n", 0x10de, 1).unwrap(), "][");
    }

    #[test]
    fn disk_turleri() {
        assert_eq!(disk_turu("nvme0n1", false, false), Some(DiskTuru::Nvme));
        assert_eq!(disk_turu("sda", false, true), Some(DiskTuru::Hdd));
        assert_eq!(disk_turu("sdb", true, true), Some(DiskTuru::Cikarilabilir));
        assert_eq!(disk_turu("vda", false, false), Some(DiskTuru::Ssd));
        assert_eq!(disk_turu("mmcblk0", false, false), Some(DiskTuru::Kart));
        for ad in ["loop0", "dm-0", "md0", "zram0", "sr0", "nbd0", "mmcblk0boot0", ""] {
            assert_eq!(disk_turu(ad, false, false), None, "{ad}");
        }
    }
}
