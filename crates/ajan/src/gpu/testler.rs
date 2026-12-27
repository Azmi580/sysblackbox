//! Sahte `/sys` ve `/proc` ağaçlarıyla satıcı denemeleri. AMD ve xe değerleri çekirdek belgelerindeki örneklerdir.

use super::*;
use crate::gecici::GeciciKlasor;
use std::path::PathBuf;

struct Agac(GeciciKlasor);

impl Agac {
    fn yeni() -> Self {
        let a = Agac(GeciciKlasor::yeni());
        a.yaz(
            "usr/share/misc/pci.ids",
            "# liste\n1002  AMD\n\t1638  Cezanne [Radeon Vega Series]\n\t73ff  Navi 23 [Radeon RX 6600]\n\
             10de  NVIDIA\n\t1f91  TU117M [GeForce GTX 1650 Mobile]\n8086  Intel\n\t3e9b  CoffeeLake-H GT2 [UHD Graphics 630]\n\
             \t\t1028 0001  alt [YANLIS]\n\t56a0  DG2 [Arc A770]\n",
        );
        a
    }

    fn yaz(&self, yol: &str, icerik: &str) {
        let tam = self.0.yol().join(yol);
        std::fs::create_dir_all(tam.parent().unwrap()).unwrap();
        std::fs::write(tam, icerik).unwrap();
    }

    fn sil(&self, yol: &str) {
        std::fs::remove_file(self.0.yol().join(yol)).unwrap();
    }

    fn bagla(&self, yol: &str, hedef: impl Into<PathBuf>) {
        let tam = self.0.yol().join(yol);
        std::fs::create_dir_all(tam.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(hedef.into(), tam).unwrap();
    }

    /// PCI klasörünü ve `cardN` bağını kurar; PCI klasörünün yolunu verir.
    fn kart(&self, no: u32, pci: &str, kimlik: &str, surucu: &str) -> String {
        let aygit = format!("sys/bus/pci/devices/{pci}");
        self.yaz(&format!("{aygit}/uevent"), &format!("DRIVER={surucu}\nPCI_ID={kimlik}\nPCI_SLOT_NAME={pci}\n"));
        self.yaz(&format!("{aygit}/power/runtime_status"), "active\n");
        for dugum in [format!("card{no}"), format!("renderD{}", 128 + no)] {
            self.yaz(&format!("{aygit}/drm/{dugum}/dev"), "");
        }
        self.bagla(&format!("sys/class/drm/card{no}/device"), self.0.yol().join(&aygit));
        aygit
    }

    fn yazilar(&self, klasor: &str, dosyalar: &[(&str, &str)]) {
        dosyalar.iter().for_each(|(ad, icerik)| self.yaz(&format!("{klasor}/{ad}"), icerik));
    }

    fn fd(&self, pid: u32, fd: u32, dugum: &str, metin: &str) {
        let bag = self.0.yol().join(format!("proc/{pid}/fd/{fd}"));
        if !bag.is_symlink() {
            self.bagla(&format!("proc/{pid}/fd/{fd}"), format!("/dev/dri/{dugum}"));
        }
        self.yaz(&format!("proc/{pid}/fdinfo/{fd}"), metin);
    }

    fn kartlar(&self) -> Kartlar {
        self.ayarla("")
    }

    fn ayarla(&self, metin: &str) -> Kartlar {
        Kartlar::yeni(self.0.yol(), OkumaAyari::yeni(&Ayar::metinden(metin)))
    }

    fn intel(&self) -> String {
        let aygit = self.kart(1, "0000:00:02.0", "8086:3E9B", "i915");
        self.yazilar(
            "sys/class/drm/card1",
            &[("gt_act_freq_mhz", "350\n"), ("gt_cur_freq_mhz", "1000\n"), ("gt_max_freq_mhz", "1050\n")],
        );
        aygit
    }

    fn harici_amd(&self) -> String {
        let aygit = self.kart(0, "0000:03:00.0", "1002:73FF", "amdgpu");
        self.yazilar(
            &aygit,
            &[
                ("gpu_busy_percent", "87\n"),
                ("mem_busy_percent", "42\n"),
                ("mem_info_vram_total", "8573157376\n"),
                ("mem_info_vram_used", "2147483648\n"),
                ("mem_info_gtt_total", "16000000000\n"),
                ("mem_info_gtt_used", "50000000\n"),
                ("pp_dpm_sclk", "0: 500Mhz \n1: 2100Mhz *\n2: 2750Mhz \n"),
                ("pp_dpm_mclk", "0: 96Mhz *\n1: 875Mhz \n"),
                ("pp_dpm_pcie", "0: 2.5GT/s, x8 310Mhz \n1: 16.0GT/s, x8 619Mhz *\n"),
                ("current_link_speed", "2.5 GT/s PCIe\n"),
                ("hwmon/hwmon4/temp1_input", "61000\n"),
                ("hwmon/hwmon4/temp1_label", "edge\n"),
                ("hwmon/hwmon4/temp1_crit", "100000\n"),
                ("hwmon/hwmon4/temp2_input", "74000\n"),
                ("hwmon/hwmon4/temp2_label", "junction\n"),
                ("hwmon/hwmon4/temp3_input", "66000\n"),
                ("hwmon/hwmon4/temp3_label", "mem\n"),
                ("hwmon/hwmon4/power1_average", "98000000\n"),
                ("hwmon/hwmon4/power1_cap", "100000000\n"),
                ("hwmon/hwmon4/fan1_input", "1450\n"),
                ("hwmon/hwmon4/pwm1", "102\n"),
            ],
        );
        aygit
    }
}

fn i915(istemci: u64, render_ns: u64, video_ns: u64) -> String {
    format!(
        "pos:\t0\ndrm-driver:\ti915\ndrm-client-id:\t{istemci}\ndrm-pdev:\t0000:00:02.0\n\
         drm-total-system0:\t98624 KiB\ndrm-shared-system0:\t9 KiB\ndrm-resident-system0:\t2 MiB\n\
         drm-total-stolen-system0:\t7 MiB\ndrm-resident-stolen-system0:\t7 MiB\n\
         drm-engine-render:\t{render_ns} ns\ndrm-engine-video:\t{video_ns} ns\ndrm-engine-capacity-video:\t2\n"
    )
}

fn saniye(t: Instant, sn: u64) -> Instant {
    t + Duration::from_secs(sn)
}

const SN: u64 = 1_000_000_000;

#[test]
fn amd_harici_kart() {
    let a = Agac::yeni();
    a.harici_amd();
    let o = a.kartlar().oku(Derinlik::Tam, Instant::now());
    let (g, e) = (&o.gpular[0], &o.ekler[0]);
    assert_eq!((g.ad.as_str(), g.mimari.as_deref()), ("AMD Radeon RX 6600", Some("Navi 23")));
    assert_eq!((e.satici, e.paylasimli, e.cekirdek_surucusu.as_deref()), (GpuSatici::Amd, false, Some("amdgpu")));
    assert_eq!((g.kullanim_yuzde, g.bellek_denetleyici_yuzde), (Some(87), Some(42)));
    assert_eq!((g.vram_toplam, g.vram_kullanilan), (Some(8573157376), Some(2147483648)));
    assert_eq!((g.sicaklik_c, e.sicaklik_nokta_c, e.sicaklik_bellek_c), (Some(61), Some(74), Some(66)));
    assert_eq!((g.yavaslama_sicakligi_c, e.fan_devir, g.fan_yuzde), (Some(100), Some(1450), Some(40)));
    assert_eq!((g.guc_w, g.guc_siniri_w, e.guc_cpu_dahil), (Some(98.0), Some(100.0), false));
    assert_eq!((g.cekirdek_mhz, g.cekirdek_en_cok_mhz), (Some(2100), Some(2750)));
    assert_eq!((g.bellek_mhz, g.bellek_en_cok_mhz), (Some(96), Some(875)));
    // Kartın iç köprüsü değil gerçek bağlantı.
    assert_eq!((g.pcie_nesil, g.pcie_hat), (Some(4), Some(8)));
    assert_eq!((e.kullanim_kapsami, o.kisitlama[0]), (KullanimKapsami::Tam, None));
}

#[test]
fn amd_apu() {
    let a = Agac::yeni();
    let k = a.kart(0, "0000:05:00.0", "1002:1638", "amdgpu");
    a.yazilar(
        &k,
        &[
            ("gpu_busy_percent", "12\n"),
            ("mem_info_vram_total", "536870912\n"),
            ("mem_info_vram_used", "400000000\n"),
            ("mem_info_gtt_total", "8000000000\n"),
            ("mem_info_gtt_used", "300000000\n"),
            ("pp_dpm_sclk", "S: 19Mhz *\n0: 200Mhz \n1: 2000Mhz \n"),
            ("current_link_speed", "8.0 GT/s PCIe\n"),
            ("hwmon/hwmon3/in1_input", "900\n"),
            ("hwmon/hwmon3/temp1_input", "48000\n"),
            ("hwmon/hwmon3/temp1_label", "edge\n"),
            ("hwmon/hwmon3/power1_input", "15500000\n"),
        ],
    );
    let o = a.kartlar().oku(Derinlik::Tam, Instant::now());
    let (g, e) = (&o.gpular[0], &o.ekler[0]);
    assert!(e.paylasimli && e.guc_cpu_dahil);
    // Ayrılmış bölüm ve üstüne kullanılan RAM ayrı verilir.
    assert_eq!((g.vram_toplam, g.vram_kullanilan), (Some(536870912), Some(400000000)));
    assert_eq!((e.paylasimli_toplam, e.paylasimli_kullanilan), (Some(8000000000), Some(300000000)));
    assert_eq!((g.kullanim_yuzde, g.sicaklik_c, g.guc_w), (Some(12), Some(48), Some(15.5)));
    assert_eq!((g.cekirdek_mhz, g.cekirdek_en_cok_mhz), (Some(19), Some(2000)));
    assert_eq!((g.pcie_nesil, g.fan_yuzde, e.fan_devir, g.guc_siniri_w), (None, None, None, None));
}

#[test]
fn intel_i915_kullanimi_sureclerden() {
    let a = Agac::yeni();
    a.intel();
    a.fd(100, 5, "renderD129", &i915(7, 10 * SN, 0));
    // Aynı istemci başka dosyada ve başka süreçte: bir kez sayılır.
    a.fd(100, 6, "card1", &i915(7, 10 * SN, 0));
    a.fd(200, 9, "renderD129", &i915(8, 5 * SN, 0));
    a.fd(300, 1, "renderD128", &i915(9, 0, 0));
    a.bagla("proc/100/fd/7", "/dev/null");
    let (mut k, t) = (a.kartlar(), Instant::now());
    let o = k.oku(Derinlik::Tam, t);
    let (g, e) = (&o.gpular[0], &o.ekler[0]);
    assert_eq!((g.ad.as_str(), g.mimari.as_deref()), ("Intel UHD Graphics 630", Some("CoffeeLake-H GT2")));
    assert_eq!((g.cekirdek_mhz, g.cekirdek_en_cok_mhz), (Some(350), Some(1050)));
    // İlk okumada fark yoktur: 0 uydurulmaz. Paylaşımlı bellek VRAM sayılmaz.
    assert_eq!((g.kullanim_yuzde, g.vram_kullanilan, g.vram_toplam, g.guc_w), (None, None, None, None));
    assert!(e.paylasimli);
    assert_eq!(e.paylasimli_kullanilan, Some(4 << 20));

    a.fd(100, 5, "renderD129", &i915(7, 10 * SN + SN / 2, SN));
    a.fd(100, 6, "card1", &i915(7, 10 * SN + SN / 2, SN));
    // Geri giden sayaç eksi kullanım vermez.
    a.fd(200, 9, "renderD129", &i915(8, 4 * SN, 0));
    let o = k.oku(Derinlik::Tam, saniye(t, 2));
    let (g, e) = (&o.gpular[0], &o.ekler[0]);
    assert_eq!((g.kullanim_yuzde, e.kullanim_kapsami), (Some(25), KullanimKapsami::KendiSurecleri));
    // İki video motorundan biri yarım doluysa birim dörtte bir doludur.
    assert_eq!(e.video_yuzde, Some(25));
    assert_eq!(g.islemler.iter().map(|i| (i.pid, i.vram)).collect::<Vec<_>>(), [(100, None), (200, None)]);
    assert_eq!(e.islemler[0], GpuIslemEki { pid: 100, kullanim_yuzde: Some(25), paylasimli_bellek: Some(2 << 20) });

    // Geri gitmiş sayaç eski büyük değerini aşana kadar beklenir.
    a.fd(200, 9, "renderD129", &i915(8, 6 * SN, 0));
    let o = k.oku(Derinlik::Tam, saniye(t, 4));
    assert_eq!(o.gpular[0].kullanim_yuzde, Some(50));
}

#[test]
fn pencere_kapaliyken_surecler_seyrek_taranir() {
    let a = Agac::yeni();
    a.intel();
    a.fd(100, 5, "card1", &i915(7, 0, 0));
    let (mut k, t) = (a.kartlar(), Instant::now());
    let mut oku = |sn, ns| {
        a.fd(100, 5, "card1", &i915(7, ns, 0));
        let o = k.oku(Derinlik::Kayit, saniye(t, sn));
        (o.gpular[0].kullanim_yuzde, o.gpular[0].islemler.len())
    };
    assert_eq!(oku(0, 0), (None, 0));
    assert_eq!(oku(2, 2 * SN), (None, 0));
    // 10 saniyede 5 saniye dolu; arada son değer yinelenir.
    assert_eq!(oku(10, 5 * SN), (Some(50), 0));
    assert_eq!(oku(12, 7 * SN), (Some(50), 0));
    assert_eq!(oku(20, 6 * SN), (Some(10), 0));
}

#[test]
fn sonradan_acilan_kart_dosyasi_bulunur() {
    let a = Agac::yeni();
    a.intel();
    a.fd(100, 5, "card1", &i915(1, 0, 0));
    a.bagla("proc/200/fd/1", "/dev/null");
    let (mut k, t) = (a.kartlar(), Instant::now());
    let mut surecler = |tur: u64| {
        let o = k.oku(Derinlik::Tam, saniye(t, tur * 10));
        let mut p: Vec<u32> = o.gpular[0].islemler.iter().map(|i| i.pid).collect();
        p.sort();
        p
    };
    assert_eq!([surecler(0), surecler(1)], [[100], [100]]);
    // Yeni süreç hemen, eski sürecin sonradan açtığı dosya en geç altıncı aramada görülür.
    a.fd(300, 1, "card1", &i915(3, 0, 0));
    a.fd(200, 2, "card1", &i915(2, 0, 0));
    assert_eq!(surecler(2), [100, 300]);
    assert_eq!(surecler(5), [100, 300]);
    assert_eq!([surecler(6), surecler(7), surecler(8)].last().unwrap(), &[100, 200, 300]);
    std::fs::remove_dir_all(a.0.yol().join("proc/100")).unwrap();
    assert_eq!(surecler(9), [200, 300]);
}

#[test]
fn intel_xe_cevrim_sayaclari() {
    let a = Agac::yeni();
    let k = a.kart(0, "0000:03:00.0", "8086:56A0", "xe");
    a.yazilar(
        &k,
        &[
            ("tile0/gt0/freq0/act_freq", "2100\n"),
            ("tile0/gt0/freq0/max_freq", "2400\n"),
            ("tile0/gt0/freq0/throttle/status", "1\n"),
            ("tile0/gt0/freq0/throttle/reason_pl1", "1\n"),
            ("tile0/gt0/freq0/throttle/reason_thermal", "0\n"),
            ("hwmon/hwmon2/temp2_label", "pkg\n"),
            ("hwmon/hwmon2/temp2_input", "55000\n"),
            ("hwmon/hwmon2/temp3_label", "vram\n"),
            ("hwmon/hwmon2/temp3_input", "60000\n"),
            ("hwmon/hwmon2/power1_max", "190000000\n"),
        ],
    );
    let metin = |mesgul: u64, toplam: u64| {
        format!(
            "drm-driver:\txe\ndrm-client-id:\t3\ndrm-resident-gtt:\t192 KiB\ndrm-total-vram0:\t30 MiB\n\
             drm-resident-vram0:\t23992 KiB\ndrm-cycles-rcs:\t{mesgul}\ndrm-total-cycles-rcs:\t{toplam}\n\
             drm-cycles-ccs:\t{mesgul}\ndrm-total-cycles-ccs:\t{toplam}\ndrm-engine-capacity-ccs:\t4\n"
        )
    };
    a.fd(1, 3, "renderD128", &metin(100, 1000));
    let (mut k, t) = (a.kartlar(), Instant::now());
    k.oku(Derinlik::Tam, t);
    a.fd(1, 3, "renderD128", &metin(400, 2000));
    let o = k.oku(Derinlik::Tam, saniye(t, 2));
    let (g, e) = (&o.gpular[0], &o.ekler[0]);
    assert_eq!((g.ad.as_str(), e.paylasimli, g.kullanim_yuzde), ("Intel Arc A770", false, Some(30)));
    assert_eq!((g.cekirdek_mhz, g.cekirdek_en_cok_mhz), (Some(2100), Some(2400)));
    assert_eq!((g.sicaklik_c, e.sicaklik_bellek_c, g.guc_w), (Some(55), Some(60), None));
    assert_eq!((g.islemler[0].vram, e.islemler[0].paylasimli_bellek), (Some(23992 << 10), Some(192 << 10)));
    assert_eq!(o.kisitlama[0], Some(GpuKisitlama { sicaklik: false, guc: true }));
    assert_eq!(g.kisitlama_nedenleri, ["Güç sınırı"]);
}

#[test]
fn iki_kartli_dizustunde_uyuyan_kart_okunmaz() {
    let a = Agac::yeni();
    a.intel();
    let amd = a.harici_amd();
    let (mut k, t) = (a.kartlar(), Instant::now());
    let adlar = |o: &Okuma| o.gpular.iter().map(|g| g.ad.clone()).collect::<Vec<_>>();
    let uyanik = k.oku(Derinlik::Kayit, t);
    // Harici önce gelir; `cardN` sırası önemsizdir.
    assert_eq!(adlar(&uyanik), ["AMD Radeon RX 6600", "Intel UHD Graphics 630"]);
    assert_eq!((uyanik.ekler.len(), uyanik.kisitlama.len()), (2, 2));

    a.yaz(&format!("{amd}/power/runtime_status"), "suspended\n");
    a.fd(1, 3, "renderD128", &i915(1, 0, 0));
    for (i, derinlik) in [Derinlik::Kayit, Derinlik::Tam].into_iter().enumerate() {
        let o = k.oku(derinlik, saniye(t, 2 * i as u64 + 2));
        assert_eq!(adlar(&o), adlar(&uyanik));
        assert!(o.ekler[0].uykuda && !o.ekler[1].uykuda);
        // Ad ve mimari dışında hiçbir değer yoktur.
        let bos = Gpu { ad: o.gpular[0].ad.clone(), mimari: o.gpular[0].mimari.clone(), ..Default::default() };
        assert_eq!(o.gpular[0], bos);
    }
}

#[test]
fn bostaki_harici_kart_uyuyabilsin_diye_seyrek_okunur() {
    let a = Agac::yeni();
    let amd = a.harici_amd();
    a.yazilar(&amd, &[("power/control", "auto\n"), ("gpu_busy_percent", "0\n")]);
    let (mut k, t) = (a.kartlar(), Instant::now());
    let mut oku = |derinlik, sn| k.oku(derinlik, saniye(t, sn)).gpular[0].kullanim_yuzde;
    assert_eq!(oku(Derinlik::Kayit, 0), Some(0));
    a.yaz(&format!("{amd}/gpu_busy_percent"), "50\n");
    assert_eq!([oku(Derinlik::Kayit, 19), oku(Derinlik::Kayit, 20)], [Some(0), Some(50)]);
    // Yüklüyken her seferinde okunur.
    a.yaz(&format!("{amd}/gpu_busy_percent"), "0\n");
    assert_eq!(oku(Derinlik::Kayit, 22), Some(0));
    a.yaz(&format!("{amd}/gpu_busy_percent"), "9\n");
    assert_eq!([oku(Derinlik::Kayit, 24), oku(Derinlik::Tam, 26)], [Some(0), Some(9)]);
    // Ekranı besleyen kart zaten uyuyamaz.
    a.yaz(&format!("{amd}/gpu_busy_percent"), "0\n");
    a.yaz("sys/class/drm/card0/card0-DP-1/enabled", "enabled\n");
    oku(Derinlik::Kayit, 28);
    a.yaz(&format!("{amd}/gpu_busy_percent"), "33\n");
    assert_eq!(oku(Derinlik::Kayit, 30), Some(33));
}

#[test]
fn eksik_dosya_ve_yabanci_kart() {
    let a = Agac::yeni();
    // Sanal makine kartı atlanır; dosyası olmayan ve listede bulunmayan AMD yine görünür.
    a.kart(0, "0000:00:01.0", "1AF4:1050", "virtio-pci");
    a.kart(1, "0000:07:00.0", "1002:FFFF", "amdgpu");
    a.kart(2, "0000:08:00.0", "10DE:1F91", "nouveau");
    a.yaz("sys/class/drm/card2-eDP-1/enabled", "enabled");
    a.yaz("sys/class/drm/card9/device/uevent", "bozuk\n");
    let o = a.kartlar().oku(Derinlik::Tam, Instant::now());
    let adlar: Vec<_> = o.gpular.iter().map(|g| g.ad.as_str()).collect();
    assert_eq!(adlar, ["AMD [1002:ffff]", "NVIDIA GeForce GTX 1650 Mobile"]);
    assert_eq!(o.gpular[0], Gpu { ad: "AMD [1002:ffff]".into(), ..Default::default() });
    assert_eq!((o.ekler[1].satici, o.ekler[1].cekirdek_surucusu.as_deref()), (GpuSatici::Nvidia, Some("nouveau")));
    a.sil("usr/share/misc/pci.ids");
    assert_eq!(a.kartlar().oku(Derinlik::Kayit, Instant::now()).gpular[1].ad, "NVIDIA [10de:1f91]");
    let bos = GeciciKlasor::yeni();
    let ayar = OkumaAyari::yeni(&Ayar::metinden(""));
    assert!(Kartlar::yeni(bos.yol(), ayar).oku(Derinlik::Tam, Instant::now()).gpular.is_empty());
}

#[test]
fn uyuyan_nvidia_icin_nvml_acilmaz() {
    let a = Agac::yeni();
    a.intel();
    let nv = a.kart(0, "0000:01:00.0", "10DE:1F91", "nvidia");
    a.bagla("sys/bus/pci/drivers/nvidia/0000:01:00.0", a.0.yol().join(&nv));
    a.yaz(&format!("{nv}/power/runtime_status"), "suspended\n");
    let dene = |ayar: &str, derinlik| {
        let mut k = a.ayarla(ayar);
        k.nvml.yukle = || panic!("NVML açılmamalı");
        let o = k.oku(derinlik, Instant::now());
        assert_eq!((o.gpular.len(), o.gpular[0].ad.as_str()), (2, "NVIDIA GeForce GTX 1650 Mobile"));
        o.ekler[0].uykuda
    };
    assert!(dene("", Derinlik::Tam) && dene("", Derinlik::Kayit));
    // Üst barda Intel seçiliyse uyanık NVIDIA da pencere kapalıyken rahat bırakılır.
    a.yaz(&format!("{nv}/power/runtime_status"), "active\n");
    assert!(!dene("ust_bar: {gpu_secimi: intel}", Derinlik::Kayit));
}

#[test]
fn intel_ve_amd_kara_kutuya_girer_eksik_deger_kural_susturur() {
    use ortak::kayit::Kayit;
    use ortak::olcum::{AjanOlcumu, Olcum, Zorlanma};
    use ortak::teshis::{teshis, Tur};
    let a = Agac::yeni();
    a.intel();
    let amd = a.harici_amd();
    a.yaz(&format!("{amd}/gpu_busy_percent"), "99\n");
    let (mut k, t) = (a.kartlar(), Instant::now());
    let kayitlar: Vec<Kayit> = (0..6)
        .map(|i| {
            let o = k.oku(Derinlik::Kayit, saniye(t, i * 10));
            let olcum = Olcum { zaman_ms: (i + 1) * 10_000, gpular: o.gpular, ..Default::default() };
            let zorlanma = Zorlanma { gpu_kisitlama: o.kisitlama, ..Default::default() };
            Kayit::olcumden(&AjanOlcumu { olcum, zorlanma }, 10_000)
        })
        .collect();
    let son = kayitlar.last().unwrap();
    assert_eq!((son.gpular[0].kullanim.unwrap().ort, son.gpular[0].guc_w.unwrap().ort), (99.0, 98.0));
    assert_eq!((son.gpular[0].sicaklik_kisma, son.gpular[1].kullanim, son.gpular[1].vram), (None, None, None));
    let s = teshis(&kayitlar, &Ayar::metinden("").teshis);
    assert_eq!(s.iter().map(|s| (s.tur, s.gpu)).collect::<Vec<_>>(), [(Tur::GpuSiniri, Some(0))]);
}
