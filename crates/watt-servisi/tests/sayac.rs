mod ortak;

use ortak::Agac;
use std::time::Duration;
use watt_servisi::sayac::{An, Okuma, Sayac};
use Okuma::{Bekle, KaynakYok, Watt};

const P0: &str = "intel-rapl:0";
const P1: &str = "intel-rapl:1";

/// (uyanık ms, askıda geçen ms)
fn an(uyanik: u64, askida: u64) -> An {
    An { uyanik: Duration::from_millis(uyanik), toplam: Duration::from_millis(uyanik + askida) }
}

fn tek_paket(enerji: u64) -> Agac {
    let a = Agac::yeni();
    a.alan(P0, "package-0", enerji);
    a
}

#[test]
fn ortalama_yuvarlanir_ve_sureye_bolunur() {
    let a = tek_paket(0);
    let mut s = Sayac::default();
    assert_eq!(s.oku(a.kok(), an(5000, 0)), Bekle);
    a.enerji(P0, 42_400_000);
    assert_eq!(s.oku(a.kok(), an(6000, 0)), Watt(42));
    a.enerji(P0, 42_400_000 + 85_200_000);
    assert_eq!(s.oku(a.kok(), an(8000, 0)), Watt(43));
}

#[test]
fn bir_saniyeden_kisa_aralik_deger_vermez_ve_baslangici_kaydirmaz() {
    let a = tek_paket(0);
    let mut s = Sayac::default();
    s.oku(a.kok(), an(0, 0));
    for ms in [1, 500, 999] {
        a.enerji(P0, ms * 10_000);
        assert_eq!(s.oku(a.kok(), an(ms, 0)), Bekle);
    }
    a.enerji(P0, 10_000_000);
    assert_eq!(s.oku(a.kok(), an(1000, 0)), Watt(10));
}

#[test]
fn sayac_tasmasi() {
    let a = tek_paket(990_000_000);
    let mut s = Sayac::default();
    s.oku(a.kok(), an(0, 0));
    a.enerji(P0, 5_000_000);
    assert_eq!(s.oku(a.kok(), an(1000, 0)), Watt(15));
    // Tavan bilinmiyorsa taşma hesaplanamaz; sonraki okuma yeniden çalışır.
    a.sil("intel-rapl:0/max_energy_range_uj");
    a.enerji(P0, 1_000_000);
    assert_eq!(s.oku(a.kok(), an(2000, 0)), Bekle);
    a.enerji(P0, 8_000_000);
    assert_eq!(s.oku(a.kok(), an(3000, 0)), Watt(7));
}

#[test]
fn sifirlanan_sayac_dev_watt_vermez() {
    let a = tek_paket(10_000_000);
    let mut s = Sayac::default();
    s.oku(a.kok(), an(0, 0));
    // Gerçek makinelerdeki tavan: taşma sanılırsa yaklaşık 262 kW çıkardı.
    a.yaz(P0, "max_energy_range_uj", 262_143_328_850u64);
    a.enerji(P0, 100);
    assert_eq!(s.oku(a.kok(), an(1000, 0)), Bekle);
}

#[test]
fn ilerlemeyen_sayac_sifir_watt_sayilmaz() {
    let a = tek_paket(7);
    let mut s = Sayac::default();
    s.oku(a.kok(), an(0, 0));
    assert_eq!(s.oku(a.kok(), an(1000, 0)), Bekle);
}

#[test]
fn askidan_donus_ve_saat_atlamasi() {
    let a = tek_paket(0);
    let mut s = Sayac::default();
    s.oku(a.kok(), an(20_000, 0));
    let mut enerji = 0;
    let mut oku = |uyanik, askida| {
        enerji += 20_000_000;
        a.enerji(P0, enerji);
        s.oku(a.kok(), an(uyanik, askida))
    };
    assert_eq!(oku(21_000, 0), Watt(20));
    assert_eq!(oku(22_000, 3_600_000), Bekle, "askı");
    assert_eq!(oku(23_000, 3_600_000), Watt(20), "askıdan sonraki ilk tam aralık");
    assert_eq!(oku(40_000, 3_600_000), Bekle, "çok geç kalan okuma");
    assert_eq!(oku(30_000, 3_600_000), Bekle, "geri giden saat");
    assert_eq!(oku(31_000, 3_600_000), Watt(20));
}

#[test]
fn paketler_toplanir_diger_alanlar_sayilmaz() {
    let a = tek_paket(0);
    let digerleri = [
        ("intel-rapl", "package-9"),
        ("intel-rapl:0:0", "core"),
        ("intel-rapl:2", "psys"),
        ("intel-rapl-mmio:0", "package-0"),
        ("intel-rapl:x", "package-8"),
    ];
    a.alan(P1, "package-1-die-0", 0);
    for (alan, ad) in digerleri {
        a.alan(alan, ad, 0);
    }
    let mut s = Sayac::default();
    s.oku(a.kok(), an(0, 0));
    a.enerji(P0, 30_400_000);
    a.enerji(P1, 20_400_000);
    for (alan, _) in digerleri {
        a.enerji(alan, 500_000_000);
    }
    // Önce toplanır, sonra yuvarlanır.
    assert_eq!(s.oku(a.kok(), an(1000, 0)), Watt(51));
}

#[test]
fn eksik_dosya() {
    let a = Agac::yeni();
    let mut s = Sayac::default();
    assert_eq!(s.oku(&a.kok().join("yok"), an(0, 0)), KaynakYok);
    assert_eq!(s.oku(a.kok(), an(0, 0)), KaynakYok);
    a.alan(P0, "package-0", 0);
    a.alan(P1, "package-1", 0);
    assert_eq!(s.oku(a.kok(), an(1000, 0)), Bekle);
    // Bir paket okunamıyorsa diğerinin değeri toplam diye verilmez.
    a.sil("intel-rapl:1/energy_uj");
    a.enerji(P0, 9_000_000);
    assert_eq!(s.oku(a.kok(), an(2000, 0)), KaynakYok);
    // Paket kümesi değişince eski okumayla karşılaştırılmaz.
    a.sil("intel-rapl:1/name");
    assert_eq!(s.oku(a.kok(), an(3000, 0)), Bekle);
    a.alan(P1, "package-1", 0);
    assert_eq!(s.oku(a.kok(), an(4000, 0)), Bekle);
    a.enerji(P0, 19_000_000);
    a.enerji(P1, 1_000_000);
    assert_eq!(s.oku(a.kok(), an(5000, 0)), Watt(11));
    a.yaz(P0, "energy_uj", "bozuk");
    assert_eq!(s.oku(a.kok(), an(6000, 0)), KaynakYok);
}
