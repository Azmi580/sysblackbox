//! Arayüz başına ağ hızı. Yalnız /proc/net/dev sayaçları ve arayüzün türü okunur; IP, MAC ve Wi-Fi adı okunmaz.

use super::{metin, sayi};
use ortak::kayit::temiz_ad;
use ortak::olcum::{AgArayuzu, AgTuru};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const ARAYUZLER: &str = "/sys/class/net";
/// Çok konteynerli makinede her konteyner bir arayüz ekler; fiziksel olanlar başta olduğundan kesilmez.
const EN_COK_ARAYUZ: usize = 64;
/// Çekirdekte arayüz adının üst boyu.
const EN_UZUN_AD: usize = 15;
/// Ayardaki en uzun yenileme aralığı 10 saniyedir. Daha uzun arada (pencere kapalıydı) hız anlık değildir.
const EN_UZUN_ARA: Duration = Duration::from_secs(15);
/// Çekirdeğin arayüz tür numaraları (`ARPHRD_*`).
const TUR_LOOPBACK: u32 = 772;
/// Dinleme kipindeki Wi-Fi arayüzleri; trafiği asıl arayüzünkini tekrarlar.
const TUR_WIFI_DINLEME: std::ops::RangeInclusive<u32> = 801..=803;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Sayac {
    inen: u64,
    giden: u64,
}

struct Arayuz {
    /// `None`: loopback, gösterilmez.
    tur: Option<AgTuru>,
    sayac: Sayac,
}

pub struct AgOkuyucu {
    kok: PathBuf,
    onceki: HashMap<String, Arayuz>,
    onceki_an: Instant,
}

impl AgOkuyucu {
    pub fn yeni() -> Self {
        let mut o = AgOkuyucu { kok: ARAYUZLER.into(), onceki: HashMap::new(), onceki_an: Instant::now() };
        o.oku();
        o
    }

    pub fn oku(&mut self) -> Vec<AgArayuzu> {
        // Arayüz adı geçerli UTF-8 olmayabilir.
        let icerik = std::fs::read("/proc/net/dev").unwrap_or_default();
        let sure = self.onceki_an.elapsed();
        self.onceki_an = Instant::now();
        self.isle(&String::from_utf8_lossy(&icerik), sure)
    }

    /// Tür yalnız yeni görülen arayüzde okunur; giden arayüz unutulur, dönünce yeniden tanınır.
    fn isle(&mut self, icerik: &str, sure: Duration) -> Vec<AgArayuzu> {
        let mut eskiler = std::mem::take(&mut self.onceki);
        let mut liste = Vec::new();
        for (ad, sayac) in ayristir(icerik) {
            let eski = eskiler.remove(&ad);
            let tur = eski.as_ref().map_or_else(|| tur_bul(&self.kok.join(&ad)), |e| e.tur);
            if let Some(tur) = tur {
                let (indirme_bayt_sn, yukleme_bayt_sn) = eski.and_then(|e| hiz(e.sayac, sayac, sure)).unzip();
                liste.push(AgArayuzu { ad: ad.clone(), tur, indirme_bayt_sn, yukleme_bayt_sn });
            }
            self.onceki.insert(ad, Arayuz { tur, sayac });
        }
        liste.sort_by(|a, b| (a.tur == AgTuru::Sanal, &a.ad).cmp(&(b.tur == AgTuru::Sanal, &b.ad)));
        liste.truncate(EN_COK_ARAYUZ);
        adlari_gizle(&mut liste);
        liste
    }
}

/// Sayaç geri gittiyse arayüz yeniden kurulmuştur: hız bir ölçüm boyunca bilinmez.
fn hiz(eski: Sayac, yeni: Sayac, sure: Duration) -> Option<(u64, u64)> {
    let gecerli = !sure.is_zero() && sure <= EN_UZUN_ARA;
    let bayt_sn = |e: u64, y: u64| Some((y.checked_sub(e)? as f64 / sure.as_secs_f64()) as u64);
    Some((bayt_sn(eski.inen, yeni.inen)?, bayt_sn(eski.giden, yeni.giden)?)).filter(|_| gecerli)
}

/// /proc/net/dev metni. Başlık satırlarında `:` yoktur.
fn ayristir(metin: &str) -> Vec<(String, Sayac)> {
    metin
        .lines()
        .filter_map(|s| {
            let (ad, sayilar) = s.split_once(':')?;
            // İlk alan inen bayt, dokuzuncu alan giden bayttır.
            let mut d = sayilar.split_whitespace();
            let sayac = Sayac { inen: d.next()?.parse().ok()?, giden: d.nth(7)?.parse().ok()? };
            Some((ad.trim().to_owned(), sayac))
        })
        .collect()
}

/// Gerçek donanımın `device` bağı vardır; köprü, veth, VPN, VLAN ve bond arayüzünün yoktur.
fn tur_bul(klasor: &Path) -> Option<AgTuru> {
    let tur: u32 = sayi(klasor.join("type")).unwrap_or(0);
    if tur == TUR_LOOPBACK {
        return None;
    }
    if !klasor.join("device").exists() || TUR_WIFI_DINLEME.contains(&tur) {
        return Some(AgTuru::Sanal);
    }
    // wwan: hücresel modem.
    let uevent = metin(klasor.join("uevent")).unwrap_or_default();
    let kablosuz = uevent.lines().any(|s| matches!(s, "DEVTYPE=wlan" | "DEVTYPE=wwan"));
    Some(if kablosuz { AgTuru::Kablosuz } else { AgTuru::Kablolu })
}

/// systemd, USB ağ kartına `enx` + MAC adını verir. MAC kısmı atılır; aynı adlılar numaralanır.
fn adlari_gizle(liste: &mut [AgArayuzu]) {
    let mut sayilar: HashMap<String, u32> = HashMap::new();
    for a in liste {
        let mac_var = a.ad.len() == 15
            && a.ad.as_bytes()[2] == b'x'
            && a.ad.as_bytes()[3..].iter().all(u8::is_ascii_hexdigit);
        if mac_var {
            let on_ek = a.ad[..3].to_owned();
            let no = sayilar.entry(on_ek.clone()).or_default();
            *no += 1;
            a.ad = if *no == 1 { on_ek } else { format!("{on_ek}-{no}") };
        } else {
            a.ad = temiz_ad(&a.ad, EN_UZUN_AD);
        }
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::gecici::GeciciKlasor;

    const SN: Duration = Duration::from_secs(1);

    fn okuyucu(g: &GeciciKlasor) -> AgOkuyucu {
        AgOkuyucu { kok: g.yol().into(), onceki: HashMap::new(), onceki_an: Instant::now() }
    }

    fn arayuz_kur(g: &GeciciKlasor, ad: &str, tur: u32, fiziksel: bool, uevent: &str) {
        let k = g.yol().join(ad);
        std::fs::create_dir_all(&k).unwrap();
        std::fs::write(k.join("type"), format!("{tur}\n")).unwrap();
        std::fs::write(k.join("uevent"), uevent).unwrap();
        if fiziksel {
            std::fs::create_dir_all(k.join("device")).unwrap();
        }
    }

    fn dev(arayuzler: &[(&str, u64, u64)]) -> String {
        let baslik = "Inter-|   Receive      |  Transmit\n face |bytes    packets errs|bytes    packets\n";
        let satir = |(ad, i, g): &(&str, u64, u64)| format!("{ad:>6}: {i} 2 3 4 5 6 7 8 {g} 10 0 0 0 0 0 0\n");
        baslik.to_owned() + &arayuzler.iter().map(satir).collect::<String>()
    }

    fn ozet(l: &[AgArayuzu]) -> Vec<(&str, AgTuru, Option<u64>, Option<u64>)> {
        l.iter().map(|a| (a.ad.as_str(), a.tur, a.indirme_bayt_sn, a.yukleme_bayt_sn)).collect()
    }

    #[test]
    fn turler_ayrilir_loopback_gizlenir() {
        let g = GeciciKlasor::yeni();
        arayuz_kur(&g, "lo", 772, false, "");
        arayuz_kur(&g, "enp1s0", 1, true, "INTERFACE=enp1s0\n");
        arayuz_kur(&g, "wlp2s0", 1, true, "DEVTYPE=wlan\nINTERFACE=wlp2s0\n");
        arayuz_kur(&g, "wwan0", 65534, true, "DEVTYPE=wwan\n");
        arayuz_kur(&g, "mon0", 803, true, "DEVTYPE=wlan\n");
        arayuz_kur(&g, "docker0", 1, false, "DEVTYPE=bridge\n");
        arayuz_kur(&g, "tun0", 65534, false, "");
        let adlar = ["tun0", "lo", "wwan0", "docker0", "wlp2s0", "mon0", "enp1s0", "sysfs_yok"];
        let mut o = okuyucu(&g);
        let ilk = o.isle(&dev(&adlar.map(|a| (a, 100, 10))), SN);
        assert!(ilk.iter().all(|a| a.indirme_bayt_sn.is_none() && a.yukleme_bayt_sn.is_none()));
        let l = o.isle(&dev(&adlar.map(|a| (a, 300, 50))), SN * 2);
        let bekle = |ad, tur| (ad, tur, Some(100), Some(20));
        assert_eq!(
            ozet(&l),
            [
                bekle("enp1s0", AgTuru::Kablolu),
                bekle("wlp2s0", AgTuru::Kablosuz),
                bekle("wwan0", AgTuru::Kablosuz),
                bekle("docker0", AgTuru::Sanal),
                bekle("mon0", AgTuru::Sanal),
                bekle("sysfs_yok", AgTuru::Sanal),
                bekle("tun0", AgTuru::Sanal),
            ]
        );
    }

    #[test]
    fn sayac_sifirlanir_arayuz_gidip_gelir() {
        let g = GeciciKlasor::yeni();
        arayuz_kur(&g, "usb0", 1, false, "");
        let mut o = okuyucu(&g);
        let mut hiz = |arayuzler: &[(&str, u64, u64)], sure| {
            o.isle(&dev(arayuzler), sure).first().map(|a| (a.tur, a.indirme_bayt_sn.zip(a.yukleme_bayt_sn)))
        };
        use AgTuru::{Kablolu, Sanal};
        assert_eq!(hiz(&[("usb0", 1000, 1000)], SN), Some((Sanal, None)));
        assert_eq!(hiz(&[("usb0", 1500, 1001)], SN), Some((Sanal, Some((500, 1)))));
        // Yalnız biri geri gitse de ikisi birden bilinmez.
        assert_eq!(hiz(&[("usb0", 5, 1002)], SN), Some((Sanal, None)));
        assert_eq!(hiz(&[("usb0", 15, 1002)], SN), Some((Sanal, Some((10, 0)))));
        // Uzun ara ve sıfır süre anlık hız vermez.
        assert_eq!(hiz(&[("usb0", 9000, 2000)], SN * 60), Some((Sanal, None)));
        assert_eq!(hiz(&[("usb0", 9001, 2000)], Duration::ZERO), Some((Sanal, None)));
        assert_eq!(hiz(&[], SN), None);
        // Aynı adla dönen başka arayüzün türü yeniden okunur, eski sayaçla karşılaştırılmaz.
        arayuz_kur(&g, "usb0", 1, true, "");
        assert_eq!(hiz(&[("usb0", 90_000, 90_000)], SN), Some((Kablolu, None)));
        assert_eq!(hiz(&[("usb0", 90_010, 90_020)], SN), Some((Kablolu, Some((10, 20)))));
    }

    #[test]
    fn addaki_mac_atilir() {
        let g = GeciciKlasor::yeni();
        let l = okuyucu(&g).isle(
            &dev(&[("enx0011223344ff", 1, 1), ("enx001122334455", 1, 1), ("br-0011223344ff", 1, 1), ("a\u{1b}b", 1, 1)]),
            SN,
        );
        assert_eq!(l.iter().map(|a| a.ad.as_str()).collect::<Vec<_>>(), ["ab", "br-0011223344ff", "enx", "enx-2"]);
    }

    #[test]
    fn bozuk_satir_atlanir_liste_sinirli() {
        assert!(ayristir("").is_empty() && ayristir("a: 1 2 3\nb: x 2 3 4 5 6 7 8 9\nc 1 2").is_empty());
        let g = GeciciKlasor::yeni();
        arayuz_kur(&g, "zz0", 1, true, "");
        let adlar: Vec<String> = (0..200).map(|i| format!("veth{i}")).chain(["zz0".into()]).collect();
        let l = okuyucu(&g).isle(&dev(&adlar.iter().map(|a| (a.as_str(), 1, 1)).collect::<Vec<_>>()), SN);
        assert_eq!((l.len(), l[0].ad.as_str()), (EN_COK_ARAYUZ, "zz0"));
    }

    #[test]
    fn gercek_sistemde_okunur() {
        let mut o = AgOkuyucu::yeni();
        let var = !o.onceki.is_empty();
        std::thread::sleep(Duration::from_millis(20));
        let l = o.oku();
        assert!(!var || l.iter().all(|a| a.ad != "lo"));
    }
}
