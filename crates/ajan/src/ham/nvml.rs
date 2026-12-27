//! NVIDIA kütüphanesine (NVML) çalışma anında bağlanma. Kütüphane yoksa `None`.
//!
//! İmzalar ve sabitler nvml.h dosyasından alındı. Eski sürücüde bulunmayan işlev
//! `None` kalır, ona bağlı alan boş gelir.

use ortak::olcum::{Gpu, GpuIslem, GpuKisitlama};
use std::cell::Cell;
use std::ffi::{c_char, c_int, c_uint, c_ulonglong, c_void, CStr};

type Aygit = *mut c_void;
type Baslat = unsafe extern "C" fn() -> c_int;
type Adet = unsafe extern "C" fn(*mut c_uint) -> c_int;
type TutamacAl = unsafe extern "C" fn(c_uint, *mut Aygit) -> c_int;
type AygitSayi = unsafe extern "C" fn(Aygit, *mut c_uint) -> c_int;
type AygitSecimSayi = unsafe extern "C" fn(Aygit, c_uint, *mut c_uint) -> c_int;
type AygitIkiSayi = unsafe extern "C" fn(Aygit, *mut c_uint, *mut c_uint) -> c_int;
type AygitUzunSayi = unsafe extern "C" fn(Aygit, *mut c_ulonglong) -> c_int;
type AygitMetin = unsafe extern "C" fn(Aygit, *mut c_char, c_uint) -> c_int;
type AygitKullanim = unsafe extern "C" fn(Aygit, *mut Kullanim) -> c_int;
type AygitBellek2 = unsafe extern "C" fn(Aygit, *mut Bellek2) -> c_int;
type AygitBellek1 = unsafe extern "C" fn(Aygit, *mut Bellek1) -> c_int;
type AygitPci = unsafe extern "C" fn(Aygit, *mut Pci) -> c_int;
type AygitIslemler = unsafe extern "C" fn(Aygit, *mut c_uint, *mut Islem) -> c_int;

/// Yol içermez: yalnız sistemin kütüphane yollarında aranır.
const KITAPLIK: &CStr = c"libnvidia-ml.so.1";
const SICAKLIK_GPU: c_uint = 0;
const ESIK_YAVASLAMA: c_uint = 1;
const SAAT_CEKIRDEK: c_uint = 0;
const SAAT_BELLEK: c_uint = 2;
const PCIE_GONDERIM: c_uint = 0;
const PCIE_ALIM: c_uint = 1;
const PERFORMANS_BILINMIYOR: c_uint = 32;
const EN_COK_ISLEM: usize = 128;
const HATA_BASLATILMADI: c_int = 1;
const HATA_SURUCU_YUKLU_DEGIL: c_int = 9;
const HATA_KART_KAYIP: c_int = 15;

#[repr(C)]
#[derive(Default)]
struct Kullanim {
    gpu: c_uint,
    bellek: c_uint,
}

#[repr(C)]
#[derive(Default)]
struct Bellek1 {
    toplam: c_ulonglong,
    bos: c_ulonglong,
    dolu: c_ulonglong,
}

#[repr(C)]
#[derive(Default)]
struct Bellek2 {
    surum: c_uint,
    toplam: c_ulonglong,
    ayrilmis: c_ulonglong,
    bos: c_ulonglong,
    dolu: c_ulonglong,
}

/// nvmlPciInfo_t (v3)
#[repr(C)]
#[derive(Default)]
struct Pci {
    eski_adres: [u8; 16],
    alan: c_uint,
    yol: c_uint,
    aygit: c_uint,
    kimlik: c_uint,
    alt_kimlik: c_uint,
    adres: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Islem {
    pid: c_uint,
    vram: c_ulonglong,
    gpu_parcasi: c_uint,
    hesap_parcasi: c_uint,
}

struct Islevler {
    kullanim: Option<AygitKullanim>,
    kodlayici: Option<AygitIkiSayi>,
    cozucu: Option<AygitIkiSayi>,
    bellek2: Option<AygitBellek2>,
    bellek1: Option<AygitBellek1>,
    sicaklik: Option<AygitSecimSayi>,
    guc: Option<AygitSayi>,
    guc_siniri: Option<AygitSayi>,
    fan: Option<AygitSayi>,
    saat: Option<AygitSecimSayi>,
    performans: Option<AygitSayi>,
    pcie_nesil: Option<AygitSayi>,
    pcie_hat: Option<AygitSayi>,
    pcie_hiz: Option<AygitSecimSayi>,
    kisitlama: Option<AygitUzunSayi>,
    hesap_islemleri: Option<AygitIslemler>,
    cizim_islemleri: Option<AygitIslemler>,
    kapat: Option<unsafe extern "C" fn() -> c_int>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct GucDurumu {
    pub guc_w: Option<f32>,
    pub guc_siniri_w: Option<f32>,
    pub kisitlama: Option<GpuKisitlama>,
}

/// Kütüphaneye bağlanma denemesinin sonucu.
pub enum Yukleme<S> {
    /// `eksik`: kart görünmüyor ya da tutamacı alınamadı; sonra yeniden bakılmalı.
    Tamam { surucu: S, eksik: bool },
    /// Kütüphane yok ya da çok eski; yeniden denemek boşuna.
    Yok,
    /// Kütüphane var ama sürücü yanıt vermedi (ör. modül henüz yüklenmedi).
    Baslamadi,
}

pub struct Nvml {
    f: Islevler,
    /// Kart ya da sürücü gitti; tutamaçlar artık geçersiz.
    kayip: Cell<bool>,
    /// Aygıt ve çalışırken değişmeyen bilgileri (ad, mimari, üst sınırlar).
    aygitlar: Vec<(Aygit, Gpu)>,
    /// `aygitlar` ile aynı sırada, ör. `0000:01:00.0`; sürücü vermiyorsa `None`.
    adresler: Vec<Option<String>>,
}

/// Adı verilen işlevi bulur.
///
/// # Safety
/// `T`, o işlevin nvml.h içindeki imzasıyla aynı olan bir işlev göstergesi olmalı.
unsafe fn sembol<T: Copy>(kitaplik: *mut c_void, ad: &CStr) -> Option<T> {
    const { assert!(size_of::<T>() == size_of::<*mut c_void>()) };
    // SAFETY: kitaplik dlopen'dan geldi, ad sıfırla bitiyor.
    let p = unsafe { libc::dlsym(kitaplik, ad.as_ptr()) };
    // SAFETY: boyut yukarıda denetlendi, imzayı çağıran güvence ediyor.
    (!p.is_null()).then(|| unsafe { std::mem::transmute_copy(&p) })
}

impl Nvml {
    pub fn yukle() -> Yukleme<Self> {
        let Some((k, baslat, adet, tutamac)) = Self::kitapligi_ac() else { return Yukleme::Yok };
        Self::baslat(k, baslat, adet, tutamac)
    }

    /// Zorunlu işlevleriyle birlikte kütüphane. Yol ayardan alınmaz, süreç boyunca açık kalır.
    fn kitapligi_ac() -> Option<(*mut c_void, Baslat, Adet, TutamacAl)> {
        // SAFETY: sabit ad, yol ayardan alınmaz; kütüphane süreç boyunca açık kalır.
        let k = unsafe { libc::dlopen(KITAPLIK.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if k.is_null() {
            return None;
        }
        // SAFETY: bu bloktaki her tür, nvml.h'deki aynı adlı işlevin imzasıdır.
        unsafe {
            Some((k, sembol(k, c"nvmlInit_v2")?, sembol(k, c"nvmlDeviceGetCount_v2")?, sembol(k, c"nvmlDeviceGetHandleByIndex_v2")?))
        }
    }

    fn baslat(k: *mut c_void, baslat: Baslat, adet: Adet, tutamac: TutamacAl) -> Yukleme<Self> {
        // SAFETY: bu bloktaki her tür, nvml.h'deki aynı adlı işlevin imzasıdır.
        let (surucu, ad, pci, mimari, esik, en_cok_saat, f) = unsafe {
            (
                sembol::<unsafe extern "C" fn(*mut c_char, c_uint) -> c_int>(k, c"nvmlSystemGetDriverVersion"),
                sembol::<AygitMetin>(k, c"nvmlDeviceGetName"),
                sembol::<AygitPci>(k, c"nvmlDeviceGetPciInfo_v3"),
                sembol::<AygitSayi>(k, c"nvmlDeviceGetArchitecture"),
                sembol::<AygitSecimSayi>(k, c"nvmlDeviceGetTemperatureThreshold"),
                sembol::<AygitSecimSayi>(k, c"nvmlDeviceGetMaxClockInfo"),
                Islevler {
                    kullanim: sembol(k, c"nvmlDeviceGetUtilizationRates"),
                    kodlayici: sembol(k, c"nvmlDeviceGetEncoderUtilization"),
                    cozucu: sembol(k, c"nvmlDeviceGetDecoderUtilization"),
                    bellek2: sembol(k, c"nvmlDeviceGetMemoryInfo_v2"),
                    bellek1: sembol(k, c"nvmlDeviceGetMemoryInfo"),
                    sicaklik: sembol(k, c"nvmlDeviceGetTemperature"),
                    guc: sembol(k, c"nvmlDeviceGetPowerUsage"),
                    guc_siniri: sembol(k, c"nvmlDeviceGetEnforcedPowerLimit"),
                    fan: sembol(k, c"nvmlDeviceGetFanSpeed"),
                    saat: sembol(k, c"nvmlDeviceGetClockInfo"),
                    performans: sembol(k, c"nvmlDeviceGetPerformanceState"),
                    pcie_nesil: sembol(k, c"nvmlDeviceGetCurrPcieLinkGeneration"),
                    pcie_hat: sembol(k, c"nvmlDeviceGetCurrPcieLinkWidth"),
                    pcie_hiz: sembol(k, c"nvmlDeviceGetPcieThroughput"),
                    // Yeni ad yoksa aynı imzalı eski ad.
                    kisitlama: sembol(k, c"nvmlDeviceGetCurrentClocksEventReasons")
                        .or_else(|| sembol(k, c"nvmlDeviceGetCurrentClocksThrottleReasons")),
                    hesap_islemleri: sembol(k, c"nvmlDeviceGetComputeRunningProcesses_v3"),
                    cizim_islemleri: sembol(k, c"nvmlDeviceGetGraphicsRunningProcesses_v3"),
                    kapat: sembol(k, c"nvmlShutdown"),
                },
            )
        };
        // SAFETY: parametresiz başlatma çağrısı.
        if unsafe { baslat() } != 0 {
            return Yukleme::Baslamadi;
        }
        // SAFETY: tampon ve boyu metin_oku'dan gelir.
        let surucu = surucu.and_then(|f| metin_oku(|p, n| unsafe { f(p, n) }));
        let mut sayi = 0;
        // SAFETY: sayi yazılabilir bir u32.
        if unsafe { adet(&mut sayi) } != 0 {
            sayi = 0;
        }
        let aygitlar: Vec<(Aygit, Gpu)> = (0..sayi)
            .filter_map(|i| {
                let mut a: Aygit = std::ptr::null_mut();
                // SAFETY: a yazılabilir bir gösterge.
                if unsafe { tutamac(i, &mut a) } != 0 {
                    return None;
                }
                let sabit = Gpu {
                    // SAFETY: a geçerli tutamaç; tampon ve boyu metin_oku'dan gelir.
                    ad: ad.and_then(|f| metin_oku(|p, n| unsafe { f(a, p, n) })).unwrap_or_default(),
                    mimari: sayi_oku(mimari, a).and_then(mimari_adi).map(str::to_owned),
                    surucu: surucu.clone(),
                    yavaslama_sicakligi_c: secimli_oku(esik, a, ESIK_YAVASLAMA),
                    cekirdek_en_cok_mhz: secimli_oku(en_cok_saat, a, SAAT_CEKIRDEK),
                    bellek_en_cok_mhz: secimli_oku(en_cok_saat, a, SAAT_BELLEK),
                    ..Gpu::default()
                };
                Some((a, sabit))
            })
            .collect();
        let adresler = aygitlar.iter().map(|(a, _)| adres_oku(pci, *a)).collect();
        let eksik = sayi == 0 || aygitlar.len() < sayi as usize;
        Yukleme::Tamam { surucu: Nvml { f, kayip: Cell::new(false), aygitlar, adresler }, eksik }
    }

    /// Kartların PCI adresleri; öbür okumalar da bu sıradadır.
    pub fn adresler(&self) -> &[Option<String>] {
        &self.adresler
    }

    /// Bütün GPU'ları okur. İşlem adları boş gelir. `uykuda` olan karta sorulmaz: soru onu uyandırır.
    pub fn oku(&self, uykuda: &[bool]) -> Vec<(Gpu, Option<GpuKisitlama>)> {
        self.uyaniklar(uykuda)
            .map(|(a, sabit, uykuda)| if uykuda { (sabit.clone(), None) } else { self.aygit_oku(a, sabit.clone()) })
            .collect()
    }

    fn uyaniklar<'a>(&'a self, uykuda: &'a [bool]) -> impl Iterator<Item = (Aygit, &'a Gpu, bool)> {
        self.aygitlar.iter().enumerate().map(|(i, (a, sabit))| (*a, sabit, uykuda.get(i).copied().unwrap_or(false)))
    }

    /// Üst bar yazısının ve kara kutunun sık kullandığı ucuz alanlar; öbürleri boş kalır.
    pub fn hafif_oku(&self, uykuda: &[bool]) -> Vec<Gpu> {
        self.uyaniklar(uykuda)
            .map(|(a, sabit, uykuda)| {
                if uykuda {
                    return sabit.clone();
                }
                Gpu {
                    kullanim_yuzde: self.kullanim_oku(a).map(|k| k.gpu),
                    sicaklik_c: secimli_oku(self.f.sicaklik, a, SICAKLIK_GPU),
                    vram_kullanilan: self.bellek_oku(a).map(|b| b.1),
                    ..sabit.clone()
                }
            })
            .collect()
    }

    /// Kara kutu için güç ve kısıtlama. Güç sorgusu yaklaşık 6 ms, kısıtlama 25 ms CPU harcar; bu yüzden
    /// seyrek çağrılır. Kısıtlamaya yalnız kart en az `esik_yuzde` doluyken bakılır.
    pub fn guc_oku(&self, esik_yuzde: u32, uykuda: &[bool]) -> Vec<GucDurumu> {
        self.uyaniklar(uykuda)
            .map(|(a, _, uykuda)| {
                if uykuda {
                    return GucDurumu::default();
                }
                let yuklu = self.kullanim_oku(a).is_some_and(|k| k.gpu >= esik_yuzde);
                let watt = |mw: u32| mw as f32 / 1000.0;
                GucDurumu {
                    guc_w: sayi_oku(self.f.guc, a).map(watt),
                    guc_siniri_w: sayi_oku(self.f.guc_siniri, a).map(watt),
                    kisitlama: yuklu.then(|| self.kisitlama_bitleri(a).map(kisitlama_sec)).flatten(),
                }
            })
            .collect()
    }

    fn kullanim_oku(&self, a: Aygit) -> Option<Kullanim> {
        let mut k = Kullanim::default();
        // SAFETY: a geçerli tutamaç, k doğru yapıda.
        let kod = unsafe { self.f.kullanim?(a, &mut k) };
        if kayip_mi(kod) {
            self.kayip.set(true);
        }
        (kod == 0).then_some(k)
    }

    /// Son okumada kart ya da sürücü kayboldu; yeniden `yukle` gerekir.
    pub fn kayip(&self) -> bool {
        self.kayip.get()
    }

    fn aygit_oku(&self, a: Aygit, sabit: Gpu) -> (Gpu, Option<GpuKisitlama>) {
        let f = &self.f;
        let kullanim = self.kullanim_oku(a);
        let bellek = self.bellek_oku(a);
        let watt = |mw: u32| mw as f32 / 1000.0;
        // NVML bu değeri KB/sn verir.
        let bayt = |kb: u32| u64::from(kb) * 1024;
        let bitler = self.kisitlama_bitleri(a);
        let gpu = Gpu {
            kullanim_yuzde: kullanim.as_ref().map(|k| k.gpu),
            bellek_denetleyici_yuzde: kullanim.as_ref().map(|k| k.bellek),
            kodlayici_yuzde: ilk_sayi_oku(f.kodlayici, a),
            cozucu_yuzde: ilk_sayi_oku(f.cozucu, a),
            vram_toplam: bellek.map(|b| b.0),
            vram_kullanilan: bellek.map(|b| b.1),
            sicaklik_c: secimli_oku(f.sicaklik, a, SICAKLIK_GPU),
            guc_w: sayi_oku(f.guc, a).map(watt),
            guc_siniri_w: sayi_oku(f.guc_siniri, a).map(watt),
            fan_yuzde: sayi_oku(f.fan, a),
            cekirdek_mhz: secimli_oku(f.saat, a, SAAT_CEKIRDEK),
            bellek_mhz: secimli_oku(f.saat, a, SAAT_BELLEK),
            performans_durumu: sayi_oku(f.performans, a).filter(|p| *p != PERFORMANS_BILINMIYOR),
            pcie_nesil: sayi_oku(f.pcie_nesil, a),
            pcie_hat: sayi_oku(f.pcie_hat, a),
            pcie_gonderim_bayt_sn: secimli_oku(f.pcie_hiz, a, PCIE_GONDERIM).map(bayt),
            pcie_alim_bayt_sn: secimli_oku(f.pcie_hiz, a, PCIE_ALIM).map(bayt),
            kisitlama_nedenleri: bitler.map(kisitlama_adlari).unwrap_or_default(),
            islemler: self.islemleri_oku(a),
            ..sabit
        };
        (gpu, bitler.map(kisitlama_sec))
    }

    /// (toplam, kullanılan)
    fn bellek_oku(&self, a: Aygit) -> Option<(u64, u64)> {
        if let Some(f) = self.f.bellek2 {
            let mut b = Bellek2 { surum: size_of::<Bellek2>() as c_uint | (2 << 24), ..Default::default() };
            // SAFETY: a geçerli tutamaç; yapı sürümü ve boyu surum alanında bildirildi.
            if unsafe { f(a, &mut b) } == 0 {
                return Some((b.toplam, b.dolu));
            }
        }
        let mut b = Bellek1::default();
        // SAFETY: a geçerli tutamaç, b doğru yapıda.
        (unsafe { self.f.bellek1?(a, &mut b) } == 0).then_some((b.toplam, b.dolu))
    }

    fn kisitlama_bitleri(&self, a: Aygit) -> Option<u64> {
        let mut bitler = 0;
        // SAFETY: a geçerli tutamaç, bitler yazılabilir bir u64.
        (unsafe { self.f.kisitlama?(a, &mut bitler) } == 0).then_some(bitler)
    }

    fn islemleri_oku(&self, a: Aygit) -> Vec<GpuIslem> {
        let mut sonuc: Vec<GpuIslem> = Vec::new();
        for f in [self.f.hesap_islemleri, self.f.cizim_islemleri].into_iter().flatten() {
            let mut liste = [Islem::default(); EN_COK_ISLEM];
            let mut sayi = EN_COK_ISLEM as c_uint;
            // SAFETY: a geçerli tutamaç; dizinin gerçek boyu sayi ile bildirilir.
            if unsafe { f(a, &mut sayi, liste.as_mut_ptr()) } != 0 {
                continue;
            }
            for i in &liste[..(sayi as usize).min(EN_COK_ISLEM)] {
                // Aynı işlem hem hesap hem çizim listesinde olabilir.
                if !sonuc.iter().any(|s| s.pid == i.pid) {
                    let vram = (i.vram != u64::MAX).then_some(i.vram);
                    sonuc.push(GpuIslem { pid: i.pid, ad: String::new(), vram });
                }
            }
        }
        sonuc
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        if let Some(f) = self.f.kapat {
            // SAFETY: başarılı nvmlInit_v2'nin karşılığı; tutamaçlar artık kullanılmaz.
            unsafe { f() };
        }
    }
}

fn kayip_mi(kod: c_int) -> bool {
    matches!(kod, HATA_BASLATILMADI | HATA_SURUCU_YUKLU_DEGIL | HATA_KART_KAYIP)
}

/// `/sys` altındaki adla aynı biçim; ekran kartı işlevi hep `.0`dır.
fn adres_oku(f: Option<AygitPci>, a: Aygit) -> Option<String> {
    let mut p = Pci::default();
    // SAFETY: a geçerli tutamaç, p nvmlPciInfo_t ile aynı yapıda.
    (unsafe { f?(a, &mut p) } == 0).then(|| format!("{:04x}:{:02x}:{:02x}.0", p.alan, p.yol, p.aygit))
}

fn sayi_oku(f: Option<AygitSayi>, a: Aygit) -> Option<u32> {
    let mut d = 0;
    // SAFETY: a geçerli tutamaç, d yazılabilir bir u32.
    (unsafe { f?(a, &mut d) } == 0).then_some(d)
}

fn secimli_oku(f: Option<AygitSecimSayi>, a: Aygit, secim: c_uint) -> Option<u32> {
    let mut d = 0;
    // SAFETY: a geçerli tutamaç, seçim nvml.h sabiti, d yazılabilir bir u32.
    (unsafe { f?(a, secim, &mut d) } == 0).then_some(d)
}

/// İkinci sayı örnekleme süresidir, kullanılmaz.
fn ilk_sayi_oku(f: Option<AygitIkiSayi>, a: Aygit) -> Option<u32> {
    let (mut d, mut sure) = (0, 0);
    // SAFETY: a geçerli tutamaç, iki alan da yazılabilir u32.
    (unsafe { f?(a, &mut d, &mut sure) } == 0).then_some(d)
}

fn metin_oku(f: impl FnOnce(*mut c_char, c_uint) -> c_int) -> Option<String> {
    let mut tampon = [0u8; 96];
    if f(tampon.as_mut_ptr().cast(), tampon.len() as c_uint) != 0 {
        return None;
    }
    Some(CStr::from_bytes_until_nul(&tampon).ok()?.to_string_lossy().into_owned())
}

fn mimari_adi(no: u32) -> Option<&'static str> {
    Some(match no {
        2 => "Kepler",
        3 => "Maxwell",
        4 => "Pascal",
        5 => "Volta",
        6 => "Turing",
        7 => "Ampere",
        8 => "Ada",
        9 => "Hopper",
        10 => "Blackwell",
        11 => "Orin",
        _ => return None,
    })
}

/// "GPU boşta" (bit 0) kısıtlama sayılmaz.
pub fn kisitlama_adlari(bitler: u64) -> Vec<String> {
    [
        (0x2, "Uygulama saat ayarı"),
        (0x4, "Güç sınırı"),
        (0x8, "Donanım yavaşlatması"),
        (0x10, "Eşzamanlı hızlandırma (Sync Boost)"),
        (0x20, "Sıcaklık (sürücü)"),
        (0x40, "Sıcaklık (donanım)"),
        (0x80, "Harici güç freni"),
        (0x100, "Ekran saat ayarı"),
    ]
    .into_iter()
    .filter(|(bit, _)| bitler & bit != 0)
    .map(|(_, ad)| ad.to_owned())
    .collect()
}

/// "Donanım yavaşlatması" (0x8) tek başına sayılmaz: ısıdan da güçten de gelebilir.
fn kisitlama_sec(bitler: u64) -> GpuKisitlama {
    GpuKisitlama { sicaklik: bitler & (0x20 | 0x40) != 0, guc: bitler & (0x4 | 0x80) != 0 }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn yapi_boylari_nvml_h_ile_ayni() {
        assert_eq!(size_of::<Islem>(), 24);
        assert_eq!(size_of::<Bellek1>(), 24);
        assert_eq!(size_of::<Bellek2>(), 40);
        assert_eq!(size_of::<Pci>(), 68);
    }

    #[test]
    fn bosta_olmak_kisitlama_degil() {
        assert!(kisitlama_adlari(0x1).is_empty());
        assert_eq!(kisitlama_adlari(0x25), ["Güç sınırı", "Sıcaklık (sürücü)"]);
    }

    #[test]
    fn kisitlama_turu() {
        let k = |b| (kisitlama_sec(b).sicaklik, kisitlama_sec(b).guc);
        assert_eq!([k(0x1 | 0x8), k(0x4), k(0x80), k(0x20), k(0x40 | 0x4)], [
            (false, false),
            (false, true),
            (false, true),
            (true, false),
            (true, true)
        ]);
    }

    #[test]
    fn yalniz_kayip_kodlari_yeniden_baglatir() {
        // 0 başarı, 3 desteklenmiyor, 4 yetki yok, 999 bilinmiyor.
        assert!([1, 9, 15].into_iter().all(kayip_mi) && ![0, 3, 4, 999].into_iter().any(kayip_mi));
    }
}
