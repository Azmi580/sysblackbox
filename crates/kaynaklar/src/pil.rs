//! Pil durumu ve yıpranması: `/sys/class/power_supply`.

use crate::{metin, sayi};
use std::path::Path;

pub const PIL_KOKU: &str = "/sys/class/power_supply";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PilDurumu {
    SarjOluyor,
    Bosaliyor,
    /// Takılı ama şarj edilmiyor (ör. şarj sınırı ayarlı).
    SarjOlmuyor,
    Dolu,
    Bilinmiyor,
}

/// Üretici ya enerji ya da yük bildirir; gerilim değiştiğinden biri öbürüne çevrilmez.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Birim {
    MikroWattSaat,
    MikroAmperSaat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kapasite {
    pub birim: Birim,
    pub simdi: Option<u64>,
    /// Bugün tam dolunca.
    pub tam: Option<u64>,
    /// Fabrika değeri.
    pub tasarim: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pil {
    /// Çekirdeğin verdiği ad, ör. `BAT0`.
    pub ad: String,
    pub durum: PilDurumu,
    pub doluluk_yuzde: Option<u8>,
    pub kapasite: Option<Kapasite>,
    /// Bugünkü tam kapasite / fabrika kapasitesi. Yeni pilde 100'ü biraz aşabilir.
    pub saglik_yuzde: Option<f32>,
    pub dongu: Option<u32>,
    /// Şarj ya da boşalma gücü, her zaman artı; yönünü `durum` söyler.
    pub guc_w: Option<f32>,
}

/// Bilgisayarın pilleri, ada göre sıralı. Fare ve kulaklık pilleri alınmaz; pil yoksa liste boştur.
pub fn pilleri_oku(kok: &Path) -> Vec<Pil> {
    let Ok(girdiler) = std::fs::read_dir(kok) else { return Vec::new() };
    let mut piller: Vec<Pil> = girdiler
        .flatten()
        .filter_map(|g| pil_oku(&g.path(), g.file_name().into_string().ok()?))
        .collect();
    piller.sort_by(|a, b| a.ad.cmp(&b.ad));
    piller
}

fn pil_oku(yol: &Path, ad: String) -> Option<Pil> {
    let oku = |dosya: &str| metin(&yol.join(dosya));
    let bilgisayarin = oku("type")? == "Battery" && oku("scope").as_deref() != Some("Device");
    if !bilgisayarin || oku("present").as_deref() == Some("0") {
        return None;
    }
    let kapasite = kapasite_oku(yol);
    Some(Pil {
        ad,
        durum: durum_coz(oku("status").as_deref()),
        doluluk_yuzde: sayi(&yol.join("capacity")).filter(|y| *y <= 100),
        saglik_yuzde: kapasite.and_then(saglik),
        kapasite,
        // Döngü saymayan piller 0 bildirir.
        dongu: sayi(&yol.join("cycle_count")).filter(|d| *d > 0),
        guc_w: guc_oku(yol),
    })
}

fn durum_coz(s: Option<&str>) -> PilDurumu {
    match s {
        Some("Charging") => PilDurumu::SarjOluyor,
        Some("Discharging") => PilDurumu::Bosaliyor,
        Some("Not charging") => PilDurumu::SarjOlmuyor,
        Some("Full") => PilDurumu::Dolu,
        _ => PilDurumu::Bilinmiyor,
    }
}

/// Sağlığı hesaplatabilen birim seçilir; ikisi de yetmiyorsa bir değeri olan ilk birim.
fn kapasite_oku(yol: &Path) -> Option<Kapasite> {
    let oku = |onek: &str, birim| {
        let al = |son: &str| sayi::<u64>(&yol.join(format!("{onek}_{son}")));
        let arti = |son: &str| al(son).filter(|d| *d > 0);
        Kapasite { birim, simdi: al("now"), tam: arti("full"), tasarim: arti("full_design") }
    };
    let adaylar = [oku("energy", Birim::MikroWattSaat), oku("charge", Birim::MikroAmperSaat)];
    let dolu = |k: &&Kapasite| k.simdi.or(k.tam).or(k.tasarim).is_some();
    adaylar.iter().find(|k| saglik(**k).is_some()).or_else(|| adaylar.iter().find(dolu)).copied()
}

/// İki katı aşan oran bozuk bildirimdir.
fn saglik(k: Kapasite) -> Option<f32> {
    let oran = k.tam? as f64 / k.tasarim? as f64 * 100.0;
    (oran <= 200.0).then_some(oran as f32)
}

/// Bazı sürücüler boşalırken eksi akım verir.
fn guc_oku(yol: &Path) -> Option<f32> {
    let oku = |dosya: &str| sayi::<i64>(&yol.join(dosya)).map(|d| d.unsigned_abs() as f64);
    let watt = match oku("power_now") {
        Some(p) => p / 1e6,
        None => oku("current_now")? * oku("voltage_now")? / 1e12,
    };
    // Dizüstü pilinin veremeyeceği güç, sürücünün "bilmiyorum" değeridir.
    (watt < 1000.0).then_some(watt as f32)
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::sahte::SahteAgac;

    #[test]
    fn iki_pil_iki_birim_ve_pil_olmayanlar() {
        let a = SahteAgac::yeni();
        a.yaz("AC/type", "Mains\n");
        a.yaz("fare/type", "Battery\n").yaz("fare/scope", "Device\n");
        a.yaz("BAT2/type", "Battery\n").yaz("BAT2/present", "0\n");
        a.yaz("BAT1/type", "Battery\n")
            .yaz("BAT1/status", "Discharging\n")
            .yaz("BAT1/capacity", "55\n")
            .yaz("BAT1/charge_full", "3000000\n")
            .yaz("BAT1/charge_full_design", "4000000\n")
            .yaz("BAT1/charge_now", "1650000\n")
            .yaz("BAT1/current_now", "-2000000\n")
            .yaz("BAT1/voltage_now", "12000000\n")
            .yaz("BAT1/cycle_count", "0\n");
        a.yaz("BAT0/type", "Battery\n")
            .yaz("BAT0/status", "Charging\n")
            .yaz("BAT0/energy_full", "51000000\n")
            .yaz("BAT0/energy_full_design", "50000000\n")
            .yaz("BAT0/power_now", "30500000\n")
            .yaz("BAT0/cycle_count", "321\n");
        let p = pilleri_oku(a.kok());
        assert_eq!(p.iter().map(|p| p.ad.as_str()).collect::<Vec<_>>(), ["BAT0", "BAT1"]);
        assert_eq!((p[0].saglik_yuzde, p[0].dongu, p[0].guc_w), (Some(102.0), Some(321), Some(30.5)));
        assert_eq!((p[1].saglik_yuzde, p[1].dongu, p[1].guc_w), (Some(75.0), None, Some(24.0)));
        assert_eq!((p[1].durum, p[1].doluluk_yuzde), (PilDurumu::Bosaliyor, Some(55)));
        assert_eq!(p[1].kapasite.unwrap().birim, Birim::MikroAmperSaat);
    }

    #[test]
    fn bozuk_degerler_none_olur() {
        let a = SahteAgac::yeni();
        a.yaz("BAT0/type", "Battery")
            .yaz("BAT0/capacity", "250")
            .yaz("BAT0/energy_full", "5")
            .yaz("BAT0/energy_full_design", "0")
            .yaz("BAT0/charge_full", u64::MAX.to_string())
            .yaz("BAT0/charge_full_design", "1")
            .yaz("BAT0/current_now", i64::MIN.to_string())
            .yaz("BAT0/voltage_now", i64::MAX.to_string())
            .yaz("BAT0/status", [0xff, 0x00]);
        a.yaz("BAT1/type", "Battery");
        let p = pilleri_oku(a.kok());
        let bos = (None, None, None, PilDurumu::Bilinmiyor);
        assert_eq!((p[0].doluluk_yuzde, p[0].saglik_yuzde, p[0].guc_w, p[0].durum), bos);
        assert_eq!((p[1].doluluk_yuzde, p[1].saglik_yuzde, p[1].guc_w, p[1].durum), bos);
        assert_eq!(p[1].kapasite, None);
    }

    #[test]
    fn enerji_eksikse_yuk_birimi_secilir() {
        let a = SahteAgac::yeni();
        a.yaz("B/type", "Battery")
            .yaz("B/energy_now", "7")
            .yaz("B/charge_full", "90")
            .yaz("B/charge_full_design", "100");
        assert_eq!(pilleri_oku(a.kok())[0].saglik_yuzde, Some(90.0));
    }

    #[test]
    fn pilsiz_makine() {
        let a = SahteAgac::yeni();
        assert!(pilleri_oku(a.kok()).is_empty());
        assert!(pilleri_oku(Path::new("/olmayan/yol")).is_empty());
    }

    #[test]
    fn gercek_piller() {
        println!("{:#?}", pilleri_oku(Path::new(PIL_KOKU)));
    }
}
