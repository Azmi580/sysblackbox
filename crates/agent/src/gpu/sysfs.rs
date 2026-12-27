//! AMD, Intel ve nouveau kartlarının `/sys` değerleri. Kart uyanıkken çağrılmalı: okumak onu uyandırabilir.
//!
//! Dosyaların anlamı çekirdek belgelerinden alındı (gpu/amdgpu/thermal, driver-misc; gpu/xe/xe_gt_freq).
//! AMD ve Intel Arc (xe) yolları gerçek donanımda denenmedi, yalnız sahte dosya ağacıyla.
//! Intel'in güç sayacı root ister; `guc_w` boş kalır.

use super::kart::Kart;
use crate::ham::nvml::kisitlama_adlari;
use crate::toplayici::{metin, sayi, sicaklik};
use ortak::olcum::{Gpu, GpuEki, GpuKisitlama, GpuSatici};
use std::path::Path;

/// `kisitlama_adlari` bitleri: güç sınırı ve sıcaklık (donanım).
const GUC_BITI: u64 = 0x4;
const SICAKLIK_BITI: u64 = 0x40;

pub struct Deger {
    pub gpu: Gpu,
    pub ek: GpuEki,
    pub kisitlama: Option<GpuKisitlama>,
}

/// `tam` değilse saat, PCIe ve ayrıntılı bellek atlanır.
pub fn oku(k: &Kart, tam: bool) -> Deger {
    let (mut gpu, mut ek) = k.bos(false);
    if let Some(h) = &k.hwmon {
        algilayicilar(h, k, &mut gpu, &mut ek);
    }
    if k.satici == GpuSatici::Amd {
        gpu.kullanim_yuzde = yuzde(&k.aygit.join("gpu_busy_percent"));
        gpu.vram_kullanilan = sayi(k.aygit.join("mem_info_vram_used"));
        gpu.vram_toplam = sayi(k.aygit.join("mem_info_vram_total"));
        ek.paylasimli_kullanilan = sayi(k.aygit.join("mem_info_gtt_used"));
        ek.paylasimli_toplam = sayi(k.aygit.join("mem_info_gtt_total"));
        if tam {
            gpu.bellek_denetleyici_yuzde = yuzde(&k.aygit.join("mem_busy_percent"));
            (gpu.cekirdek_mhz, gpu.cekirdek_en_cok_mhz) = basamaklar(&k.aygit.join("pp_dpm_sclk"));
            (gpu.bellek_mhz, gpu.bellek_en_cok_mhz) = basamaklar(&k.aygit.join("pp_dpm_mclk"));
            if !k.paylasimli {
                (gpu.pcie_nesil, gpu.pcie_hat) = pcie(&k.aygit);
            }
        }
    }
    let mut kisitlama = None;
    if k.satici == GpuSatici::Intel {
        // xe: PCI klasöründe tile/gt; i915: cardN klasöründe.
        let xe = k.aygit.join("tile0/gt0/freq0");
        kisitlama = kisitlama_oku(&xe.join("throttle"), "reason_")
            .or_else(|| kisitlama_oku(&k.drm.join("gt/gt0"), "throttle_reason_"));
        if tam {
            let mhz = |yeni: &str, eski: &str| sayi(xe.join(yeni)).or_else(|| sayi(k.drm.join(eski)));
            gpu.cekirdek_mhz =
                mhz("act_freq", "gt_act_freq_mhz").or_else(|| mhz("cur_freq", "gt_cur_freq_mhz"));
            gpu.cekirdek_en_cok_mhz = mhz("max_freq", "gt_max_freq_mhz");
            if !k.paylasimli {
                gpu.vram_toplam = sayi(k.drm.join("lmem_total_bytes"));
            }
        }
    }
    if let Some(g) = kisitlama {
        let bitler = if g.guc { GUC_BITI } else { 0 } | if g.sicaklik { SICAKLIK_BITI } else { 0 };
        gpu.kisitlama_nedenleri = kisitlama_adlari(bitler);
    }
    Deger { gpu, ek, kisitlama }
}

fn yuzde(yol: &Path) -> Option<u32> {
    sayi(yol).filter(|y| *y <= 100)
}

fn algilayicilar(h: &Path, k: &Kart, gpu: &mut Gpu, ek: &mut GpuEki) {
    let derece = |no: u32, tur: &str| {
        sicaklik(&h.join(format!("temp{no}_{tur}"))).filter(|c| *c >= 0.0).map(|c| c.round() as u32)
    };
    for no in 1..=4 {
        let etiket = metin(h.join(format!("temp{no}_label")));
        let hedef = match (etiket.as_deref().map(str::trim), no) {
            (Some("edge" | "pkg"), _) | (None, 1) => &mut gpu.sicaklik_c,
            (Some("junction"), _) => &mut ek.sicaklik_nokta_c,
            (Some("mem" | "vram"), _) => &mut ek.sicaklik_bellek_c,
            _ => continue,
        };
        *hedef = derece(no, "input");
        if no == 1 {
            gpu.yavaslama_sicakligi_c = derece(1, "crit").filter(|c| *c > 0);
        }
    }
    gpu.sicaklik_c = gpu.sicaklik_c.or(ek.sicaklik_nokta_c);
    ek.fan_devir = sayi(h.join("fan1_input"));
    gpu.fan_yuzde = sayi::<u32>(h.join("pwm1")).filter(|p| *p <= 255).map(|p| (p * 100 + 127) / 255);
    if k.satici != GpuSatici::Intel {
        // Dosyalar mikrowatt verir. Yeni kartlarda yalnız anlık değer (`input`) olabilir.
        let watt = |ad: &str| sayi::<u64>(h.join(ad)).map(|w| (w as f64 / 1e6) as f32);
        gpu.guc_w = watt("power1_average").or_else(|| watt("power1_input"));
        gpu.guc_siniri_w = watt("power1_cap").filter(|w| *w > 0.0);
        ek.guc_cpu_dahil = k.paylasimli && gpu.guc_w.is_some();
    }
}

/// `1: 800Mhz *` satırları: (yıldızlı, en yüksek). Derin uykudaki saat `S: 19Mhz *` diye gelir.
fn basamaklar(yol: &Path) -> (Option<u32>, Option<u32>) {
    let Some(m) = metin(yol) else { return (None, None) };
    let mhz = |s: &str| {
        let deger = s.split_once(':')?.1.trim_start();
        deger[..deger.find(|c: char| !c.is_ascii_digit())?].parse::<u32>().ok()
    };
    (m.lines().find(|s| s.contains('*')).and_then(mhz), m.lines().filter_map(mhz).max())
}

/// (nesil, hat). Yeni AMD kartlarda PCI klasörü kartın iç köprüsünü gösterir; gerçek bağlantı `pp_dpm_pcie`dedir.
fn pcie(aygit: &Path) -> (Option<u32>, Option<u32>) {
    if let Some(m) = metin(aygit.join("pp_dpm_pcie")) {
        // `1: 8.0GT/s, x16 619Mhz *`
        if let Some(s) = m.lines().find(|s| s.contains('*')).and_then(|s| s.split_once(':')) {
            let hat = s.1.split_whitespace().find_map(|p| p.strip_prefix('x')?.parse().ok());
            return (pcie_nesli(s.1), hat);
        }
    }
    let hiz = metin(aygit.join("current_link_speed"));
    (hiz.as_deref().and_then(pcie_nesli), sayi(aygit.join("current_link_width")).filter(|h| *h > 0))
}

fn pcie_nesli(metin: &str) -> Option<u32> {
    let hiz: f32 = metin.split("GT/s").next()?.trim().parse().ok()?;
    [2.5, 5.0, 8.0, 16.0, 32.0, 64.0].iter().position(|h| *h == hiz).map(|i| i as u32 + 1)
}

/// i915 ve xe her nedeni ayrı dosyada 0/1 olarak verir. Eski kuşaklarda dosyalar yoktur.
fn kisitlama_oku(klasor: &Path, on_ek: &str) -> Option<GpuKisitlama> {
    let mut sonuc = None;
    for g in super::kart::klasor(klasor) {
        let ad = g.file_name();
        let Some(neden) = ad.to_str().and_then(|a| a.strip_prefix(on_ek)) else { continue };
        let Some(var) = sayi::<u32>(g.path()).map(|d| d != 0) else { continue };
        let s: &mut GpuKisitlama = sonuc.get_or_insert_default();
        if neden.contains("thermal") || matches!(neden, "prochot" | "ratl" | "soc_avg_thermal") {
            s.sicaklik |= var;
        } else if neden.contains("pl1") || neden.contains("pl2") || matches!(neden, "pl4" | "vr_tdc" | "iccmax") {
            s.guc |= var;
        }
    }
    sonuc
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn pcie_nesilleri() {
        assert_eq!(pcie_nesli(" 8.0GT/s, x16 619Mhz *"), Some(3));
        assert_eq!(pcie_nesli("16.0 GT/s PCIe\n"), Some(4));
        assert_eq!((pcie_nesli("Unknown"), pcie_nesli("")), (None, None));
    }
}
