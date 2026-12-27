//! Disk sağlığı: UDisks2'nin kendi aralığıyla okuyup sakladığı SMART sonucu.
//!
//! Yalnız özellik okunur. `SmartUpdate`, `SmartSelftestStart` ve `SmartSetEnabled` hiç çağrılmaz:
//! uyuyan diski uyandırmaz, diskin ayarını değiştirmez.

use crate::dbus::{al, baglan, ozellik, ozellikler, Adres, DbusHatasi, Ozellikler};
use zbus::blocking::Connection;
use zbus::zvariant::OwnedObjectPath;

const SERVIS: &str = "org.freedesktop.UDisks2";
const BLOK_KOKU: &str = "/org/freedesktop/UDisks2/block_devices/";
const KELVIN: f64 = 273.15;

#[derive(Debug, Clone, PartialEq)]
pub enum DiskSagligi {
    /// NVMe, USB bellek, sanal disk ya da SMART desteklemeyen disk. "Sağlam" demek değildir.
    BilgiYok,
    Smart(Smart),
}

/// Disk henüz okunmadıysa `acik` dışındaki alanlar boştur.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Smart {
    pub acik: bool,
    /// Diskin kendi uyarısı: yakında bozulabilir.
    pub bozuluyor: Option<bool>,
    pub bozuk_sektor: Option<u64>,
    pub calisma_sn: Option<u64>,
    pub sicaklik_c: Option<f32>,
    /// Değerlerin okunduğu an, Unix saniyesi.
    pub okunma_sn: Option<u64>,
}

pub struct DiskSagligiOkuyucu {
    baglanti: Connection,
}

impl DiskSagligiOkuyucu {
    pub fn yeni() -> Result<Self, DbusHatasi> {
        Ok(DiskSagligiOkuyucu { baglanti: baglan()? })
    }

    /// `ad`: çekirdeğin verdiği aygıt adı (`sda`), `ortak::olcum::Disk::ad` ile aynı.
    /// UDisks2 bu aygıtı tanımıyorsa `DbusHatasi::Yok`.
    pub fn oku(&self, ad: &str) -> Result<DiskSagligi, DbusHatasi> {
        let yol = blok_yolu(ad);
        let blok = Adres { servis: SERVIS, yol: &yol, arayuz: "org.freedesktop.UDisks2.Block" };
        // Sürücü yolunda diskin seri numarası geçer; bu işlevin dışına çıkmaz.
        let surucu = OwnedObjectPath::try_from(ozellik(&self.baglanti, blok, "Drive")?).map_err(|_| DbusHatasi::Diger)?;
        if surucu.as_str() == "/" {
            return Ok(DiskSagligi::BilgiYok);
        }
        let ata = Adres { servis: SERVIS, yol: surucu.as_str(), arayuz: "org.freedesktop.UDisks2.Drive.Ata" };
        match ozellikler(&self.baglanti, ata) {
            Ok(o) => Ok(smart_ayristir(&o)),
            Err(DbusHatasi::Yok) => Ok(DiskSagligi::BilgiYok),
            Err(h) => Err(h),
        }
    }
}

/// UDisks2 harf, rakam ve alt çizgi dışındaki baytları `_2d` biçiminde yazar.
fn blok_yolu(ad: &str) -> String {
    let mut yol = BLOK_KOKU.to_owned();
    for b in ad.bytes() {
        if b.is_ascii_alphanumeric() || b == b'_' {
            yol.push(b as char);
        } else {
            yol.push_str(&format!("_{b:02x}"));
        }
    }
    yol
}

fn smart_ayristir(o: &Ozellikler) -> DiskSagligi {
    if al(o, "SmartSupported") != Some(true) {
        return DiskSagligi::BilgiYok;
    }
    let acik = al(o, "SmartEnabled").unwrap_or(false);
    // 0: disk hiç okunmamış. O zaman öbür alanlardaki sıfırlar gerçek değer değildir.
    let Some(okunma_sn) = al::<u64>(o, "SmartUpdated").filter(|z| *z > 0) else {
        return DiskSagligi::Smart(Smart { acik, ..Smart::default() });
    };
    DiskSagligi::Smart(Smart {
        acik,
        bozuluyor: al(o, "SmartFailing"),
        // Bilinmiyorsa -1.
        bozuk_sektor: al::<i64>(o, "SmartNumBadSectors").and_then(|n| n.try_into().ok()),
        calisma_sn: al::<u64>(o, "SmartPowerOnSeconds").filter(|s| *s > 0),
        sicaklik_c: al::<f64>(o, "SmartTemperature").and_then(santigrat),
        okunma_sn: Some(okunma_sn),
    })
}

/// UDisks2 kelvin verir; 0 "bilinmiyor" demektir.
fn santigrat(kelvin: f64) -> Option<f32> {
    let c = kelvin - KELVIN;
    (-60.0..=200.0).contains(&c).then_some(c as f32)
}

#[cfg(test)]
mod testler {
    use super::*;
    use zbus::zvariant::{OwnedValue, Value};

    fn ozellik_kur(liste: Vec<(&str, Value<'_>)>) -> Ozellikler {
        liste.into_iter().map(|(a, d)| (a.to_owned(), OwnedValue::try_from(d).unwrap())).collect()
    }

    #[test]
    fn dolu_sonuc() {
        let o = ozellik_kur(vec![
            ("SmartSupported", true.into()),
            ("SmartEnabled", true.into()),
            ("SmartFailing", false.into()),
            ("SmartNumBadSectors", 8i64.into()),
            ("SmartPowerOnSeconds", 7200u64.into()),
            ("SmartTemperature", 308.15f64.into()),
            ("SmartUpdated", 1_700_000_000u64.into()),
        ]);
        let DiskSagligi::Smart(s) = smart_ayristir(&o) else { panic!() };
        assert_eq!((s.acik, s.bozuluyor, s.bozuk_sektor, s.calisma_sn), (true, Some(false), Some(8), Some(7200)));
        assert!((s.sicaklik_c.unwrap() - 35.0).abs() < 0.01);
    }

    #[test]
    fn okunmamis_disk_saglam_gorunmez() {
        let o = ozellik_kur(vec![
            ("SmartSupported", true.into()),
            ("SmartFailing", false.into()),
            ("SmartNumBadSectors", 0i64.into()),
            ("SmartUpdated", 0u64.into()),
        ]);
        assert_eq!(smart_ayristir(&o), DiskSagligi::Smart(Smart::default()));
    }

    #[test]
    fn desteksiz_eksik_ve_yanlis_turler() {
        assert_eq!(smart_ayristir(&Ozellikler::new()), DiskSagligi::BilgiYok);
        assert_eq!(smart_ayristir(&ozellik_kur(vec![("SmartSupported", "evet".into())])), DiskSagligi::BilgiYok);
        let o = ozellik_kur(vec![
            ("SmartSupported", true.into()),
            ("SmartUpdated", 5u64.into()),
            ("SmartNumBadSectors", (-1i64).into()),
            ("SmartPowerOnSeconds", "x".into()),
            ("SmartTemperature", f64::NAN.into()),
        ]);
        assert_eq!(smart_ayristir(&o), DiskSagligi::Smart(Smart { okunma_sn: Some(5), ..Smart::default() }));
        assert_eq!((santigrat(0.0), santigrat(f64::INFINITY)), (None, None));
    }

    #[test]
    fn aygit_adi_yola_cevrilir() {
        assert_eq!(blok_yolu("nvme0n1"), format!("{BLOK_KOKU}nvme0n1"));
        assert_eq!(blok_yolu("dm-0/../x"), format!("{BLOK_KOKU}dm_2d0_2f_2e_2e_2fx"));
    }

    #[test]
    #[ignore = "canlı UDisks2 ister"]
    fn canli_diskler() {
        let o = DiskSagligiOkuyucu::yeni().unwrap();
        for g in std::fs::read_dir("/sys/block").unwrap().flatten() {
            let ad = g.file_name().into_string().unwrap();
            if !ad.starts_with("loop") {
                println!("{ad}: {:?}", o.oku(&ad).unwrap());
            }
        }
        assert_eq!(o.oku("olmayan0"), Err(DbusHatasi::Yok));
    }
}
