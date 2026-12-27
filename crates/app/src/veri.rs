//! Ajan soketinden sınırlı ve engellemesiz veri okuma ile `--demo` üreteci.
//!
//! Bütün ağ/soket ve uyku işlemleri arka plan iş parçacığında çalışır;
//! GTK arayüzüne sınırlı bir `sync_channel` üzerinden olay gönderilir.

use std::io::{self, BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ortak::metin::{metin, Dil};
use ortak::olcum::{
    AgArayuzu, AgTuru, AjanOlcumu, AjanSatiri, Baski, Bellek, Bolum, Cekirdek, Cpu, Disk, Fan,
    Gpu, GpuEki, GpuIslem, GpuIslemEki, GpuKisitlama, GpuSatici, KullanimKapsami, Olcum, TamSatir,
    Zorlanma,
};

/// Pencerenin veri kaynağı kipi (`--demo` / `--demo-sorun` / `--demo-amd`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DemoKipi {
    #[default]
    Yok,
    Normal,
    Sorun,
    Amd,
}

impl DemoKipi {
    pub fn etkin(self) -> bool {
        !matches!(self, DemoKipi::Yok)
    }
}

/// Eski ajan (yalnız NVIDIA) için varsayılan GPU eki.
pub fn eski_ajan_gpu_eki() -> GpuEki {
    GpuEki {
        satici: GpuSatici::Nvidia,
        paylasimli: false,
        ..Default::default()
    }
}

/// `Olcum::gpular` ile `TamSatir::gpu_ekleri` listelerini birebir hizalar.
///
/// Eski ajanda `gpu_ekleri` boş gelir ya da boy tutmazsa eksik öğeler için
/// eski ajan kuralı uygulanır (`satici: Nvidia`, `paylasimli: false`).
pub fn gpu_eklerini_esle(gpular: &[Gpu], ekler: &[GpuEki]) -> Vec<GpuEki> {
    (0..gpular.len())
        .map(|i| ekler.get(i).cloned().unwrap_or_else(eski_ajan_gpu_eki))
        .collect()
}

/// Kartın grafik ve görünüm eşlemesi için değişmeyen kimliği.
///
/// PCI adresi varsa onu, yoksa `sıra:ad` biçimini kullanır.
pub fn gpu_kimligi(indeks: usize, gpu: &Gpu, ek: &GpuEki) -> String {
    let pci = ek.pci.trim();
    if !pci.is_empty() {
        pci.to_owned()
    } else {
        format!("{indeks}:{}", gpu.ad)
    }
}

/// Arka plan iş parçacığından GTK ana döngüsüne aktarılan olaylar.
#[derive(Debug, Clone)]
pub enum VeriOlayi {
    Baglaniliyor,
    /// Demo açılışında geçmiş zaman damgalı ölçümleri kanal sınırına takılmadan iletir.
    TopluOlcum(Vec<TamSatir>),
    Olcum(TamSatir),
    Koptu,
}

/// Sınırlı satır okuma sonucu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SatirDurumu {
    /// Geçerli satır `tampon` içine okundu (sonundaki `\n` / `\r` temizlenmiş).
    Satir,
    /// Satır izin verilen üst sınırı aştı; satırın geri kalanı atlandı.
    Asildi,
    /// Akış sonuna (EOF) ulaşıldı.
    Son,
}

/// Akıştan en fazla `sinir` baytlık bir satır okur.
///
/// `BufRead::read_line` gibi sınırsız bellek ayırmaz: satır `sinir` baytı
/// aşarsa biriktirmeyi durdurur ve sonraki `\n` karakterine kadar kalan
/// baytları sessizce atar.
pub fn sinirli_satir_oku<R: BufRead>(
    okuyucu: &mut R,
    sinir: usize,
    tampon: &mut Vec<u8>,
) -> io::Result<SatirDurumu> {
    tampon.clear();
    let mut asildi = false;
    let mut okundu_mu = false;

    loop {
        let dilim = match okuyucu.fill_buf() {
            Ok(d) => d,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };

        if dilim.is_empty() {
            if !okundu_mu {
                return Ok(SatirDurumu::Son);
            }
            if asildi {
                tampon.clear();
                return Ok(SatirDurumu::Asildi);
            }
            if tampon.last() == Some(&b'\r') {
                tampon.pop();
            }
            return Ok(SatirDurumu::Satir);
        }

        okundu_mu = true;
        let satir_sonu = dilim.iter().position(|&b| b == b'\n');
        let (parca, bitti) = match satir_sonu {
            Some(i) => (&dilim[..i], true),
            None => (dilim, false),
        };

        if !asildi {
            if tampon.len().saturating_add(parca.len()) > sinir {
                asildi = true;
                tampon.clear();
            } else {
                tampon.extend_from_slice(parca);
            }
        }

        let tuketilen = match satir_sonu {
            Some(i) => i + 1,
            None => dilim.len(),
        };
        okuyucu.consume(tuketilen);

        if bitti {
            if asildi {
                return Ok(SatirDurumu::Asildi);
            }
            if tampon.last() == Some(&b'\r') {
                tampon.pop();
            }
            return Ok(SatirDurumu::Satir);
        }
    }
}

/// Arka plan veri okuyucusunu başlatır ve sınırlı alıcı kanalını döndürür.
pub fn baslat(
    demo: DemoKipi,
    dil: Dil,
    yenileme_ms: u64,
    durdur: Arc<AtomicBool>,
) -> Receiver<VeriOlayi> {
    let (tx, rx) = mpsc::sync_channel::<VeriOlayi>(8);
    let _ = thread::Builder::new()
        .name("veri-okuyucu".to_owned())
        .spawn(move || {
            let aralik = yenileme_ms.max(250);
            if demo.etkin() {
                demo_dongusu(tx, demo, dil, aralik, durdur);
            } else {
                soket_dongusu(tx, aralik, durdur);
            }
        });
    rx
}

fn soket_okuma_zaman_asimi(yenileme_ms: u64) -> Duration {
    Duration::from_millis(yenileme_ms.max(250).saturating_mul(3)).max(Duration::from_secs(5))
}

fn olay_gonder(tx: &SyncSender<VeriOlayi>, mut olay: VeriOlayi, durdur: &AtomicBool) -> bool {
    let kritik_durum = !matches!(olay, VeriOlayi::Olcum(_));
    let mut deneme = 0_u32;

    loop {
        match tx.try_send(olay) {
            Ok(()) => return true,
            Err(TrySendError::Disconnected(_)) => return false,
            Err(TrySendError::Full(geri)) => {
                if !kritik_durum {
                    // Kanal doluysa yalnız ölçüm örneği düşürülür.
                    return true;
                }
                // Baglaniliyor / Koptu olayları için durdurma bayrağına saygılı kısa bekleme.
                if durdur.load(Ordering::Relaxed) || deneme >= 100 {
                    return !durdur.load(Ordering::Relaxed);
                }
                deneme += 1;
                olay = geri;
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

fn kesilebilir_uyku(sure: Duration, durdur: &AtomicBool) {
    let adim = Duration::from_millis(100);
    let mut kalan = sure;
    while !kalan.is_zero() && !durdur.load(Ordering::Relaxed) {
        let bekle = kalan.min(adim);
        thread::sleep(bekle);
        kalan = kalan.saturating_sub(bekle);
    }
}

fn soket_dongusu(tx: SyncSender<VeriOlayi>, yenileme_ms: u64, durdur: Arc<AtomicBool>) {
    let mut tampon = Vec::with_capacity(8192);
    let mut daha_once_baglandi = false;
    let okuma_zaman_asimi = soket_okuma_zaman_asimi(yenileme_ms);

    while !durdur.load(Ordering::Relaxed) {
        let Some(yol) = ortak::soket_yolu() else {
            if !olay_gonder(&tx, VeriOlayi::Baglaniliyor, &durdur) {
                return;
            }
            kesilebilir_uyku(Duration::from_secs(2), &durdur);
            continue;
        };

        if !daha_once_baglandi && !olay_gonder(&tx, VeriOlayi::Baglaniliyor, &durdur) {
            return;
        }

        match UnixStream::connect(&yol) {
            Ok(akis) => {
                let _ = akis.set_read_timeout(Some(okuma_zaman_asimi));
                let mut okuyucu = BufReader::new(akis);
                daha_once_baglandi = true;

                while !durdur.load(Ordering::Relaxed) {
                    match sinirli_satir_oku(&mut okuyucu, ortak::EN_BUYUK_SATIR, &mut tampon) {
                        Ok(SatirDurumu::Satir) => {
                            if tampon.is_empty() {
                                continue;
                            }
                            if let Ok(satir) = serde_json::from_slice::<TamSatir>(&tampon) {
                                if !olay_gonder(&tx, VeriOlayi::Olcum(satir), &durdur) {
                                    return;
                                }
                            }
                            // Bozuk JSON satırı sessizce atlanır.
                        }
                        Ok(SatirDurumu::Asildi) => {
                            // Aşırı uzun satır atlandı, akışa devam.
                        }
                        Ok(SatirDurumu::Son) => {
                            break;
                        }
                        Err(_) => {
                            break;
                        }
                    }
                }

                if !durdur.load(Ordering::Relaxed) && !olay_gonder(&tx, VeriOlayi::Koptu, &durdur) {
                    return;
                }
                kesilebilir_uyku(Duration::from_secs(1), &durdur);
            }
            Err(_) => {
                if daha_once_baglandi {
                    daha_once_baglandi = false;
                    if !olay_gonder(&tx, VeriOlayi::Koptu, &durdur) {
                        return;
                    }
                }
                kesilebilir_uyku(Duration::from_secs(1), &durdur);
            }
        }
    }
}

const DEMO_BASLANGIC_ORNEK: usize = 35;

fn simdiki_zaman_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(1_700_000_000_000)
}

fn demo_dongusu(
    tx: SyncSender<VeriOlayi>,
    kip: DemoKipi,
    dil: Dil,
    yenileme_ms: u64,
    durdur: Arc<AtomicBool>,
) {
    let adim_suresi = Duration::from_millis(yenileme_ms);
    let baslangic_bitis_ms = simdiki_zaman_ms();
    let yigin = demo_baslangic_yigini(kip, dil, baslangic_bitis_ms, DEMO_BASLANGIC_ORNEK, 1000);
    let mut son_zaman_ms = yigin
        .last()
        .map(|s| s.satir.ajan.olcum.zaman_ms)
        .unwrap_or(baslangic_bitis_ms);

    if !olay_gonder(&tx, VeriOlayi::TopluOlcum(yigin), &durdur) {
        return;
    }

    let mut adim = DEMO_BASLANGIC_ORNEK as u64;
    kesilebilir_uyku(adim_suresi, &durdur);

    while !durdur.load(Ordering::Relaxed) {
        let simdi = simdiki_zaman_ms().max(son_zaman_ms.saturating_add(yenileme_ms));
        son_zaman_ms = simdi;
        let olcum = demo_olcum_uret(adim, simdi, kip, dil);
        if !olay_gonder(&tx, VeriOlayi::Olcum(olcum), &durdur) {
            return;
        }
        adim = adim.wrapping_add(1);
        kesilebilir_uyku(adim_suresi, &durdur);
    }
}

/// Açılışta teşhis penceresini hemen doldurmak için geçmiş zaman damgalı örnek yığını üretir.
pub fn demo_baslangic_yigini(
    kip: DemoKipi,
    dil: Dil,
    bitis_zaman_ms: u64,
    adet: usize,
    adim_ms: u64,
) -> Vec<TamSatir> {
    let gercek_adet = adet.max(1);
    let baslangic_ms =
        bitis_zaman_ms.saturating_sub((gercek_adet.saturating_sub(1) as u64).saturating_mul(adim_ms));
    (0..gercek_adet)
        .map(|i| {
            let z = baslangic_ms.saturating_add((i as u64).saturating_mul(adim_ms));
            demo_olcum_uret(i as u64, z, kip, dil)
        })
        .collect()
}

/// `--demo-amd` kipinde harici AMD kartın uyku döngüsü: 20 adım aktif, 10 adım uykuda.
pub fn demo_amd_harici_uykuda_mi(adim: u64) -> bool {
    (adim % 30) >= 20
}

pub fn demo_olcum_uret(adim: u64, zaman_ms: u64, kip: DemoKipi, dil: Dil) -> TamSatir {
    let sorun = matches!(kip, DemoKipi::Sorun);
    let amd_kipi = matches!(kip, DemoKipi::Amd);
    let t = adim as f32 * 0.25;

    // 8 mantıksal çekirdek (4 fiziksel x 2 iş parçacığı)
    let mut cekirdekler = Vec::with_capacity(8);
    let mut toplam_cpu = 0.0_f32;
    for no in 0..8_u32 {
        let faz = no as f32 * 0.65;
        let yuzde = if sorun {
            // Isı kısması altında yoğun ama %90'ın altında kalarak CPU ısınma teşhisini net gösterir.
            (74.0 + ((t + faz).sin() * 0.5 + 0.5) * 12.0).clamp(62.0, 86.0)
        } else {
            let dalga = ((t + faz).sin() * 0.5 + 0.5) * 34.0
                + ((t * 0.37 + faz * 1.3).cos() * 0.5 + 0.5) * 18.0;
            (12.0 + dalga).clamp(3.0, 74.0)
        };
        toplam_cpu += yuzde;
        let frekans = if sorun {
            (1_750.0 + ((t + faz).cos() * 0.5 + 0.5) * 380.0) as u32
        } else {
            (2_400.0 + (yuzde / 100.0) * 2_200.0) as u32
        };
        let sicaklik = if sorun {
            94.5 + ((t * 0.3 + faz).sin() * 0.5 + 0.5) * 3.0 + (no % 4) as f32 * 0.4
        } else {
            49.0 + (yuzde * 0.32) + (no % 4) as f32 * 1.0
        };
        cekirdekler.push(Cekirdek {
            no,
            fiziksel_no: Some(no / 2),
            kullanim_yuzde: yuzde,
            frekans_mhz: Some(frekans),
            sicaklik_c: Some(sicaklik),
        });
    }
    let ort_cpu = toplam_cpu / 8.0;
    let cpu_sicaklik = if sorun {
        95.6 + ((t * 0.25).sin() * 0.5 + 0.5) * 1.6
    } else {
        53.0 + ort_cpu * 0.34
    };
    let cpu_guc = if sorun {
        42.0 + ((t * 0.4).sin() * 0.5 + 0.5) * 8.0
    } else {
        18.0 + ort_cpu * 0.62
    };

    // Bellek (32 GiB RAM, 8 GiB takas)
    let gib = 1024_u64 * 1024 * 1024;
    let mib = 1024_u64 * 1024;
    let ram_toplam = 32 * gib;
    let (ram_kullanilan, ram_onbellek, takas_kullanilan) = if sorun {
        let dalga = (((t * 0.2).sin() * 0.5 + 0.5) as f64 * (480 * mib) as f64) as u64;
        let kul = (30 * gib) + (620 * mib) + dalga;
        let onb = (1 * gib) + (128 * mib);
        let takas = (4 * gib) + (380 * mib) + (dalga / 2);
        (kul.min(ram_toplam - 512 * mib), onb, takas)
    } else {
        let ram_dalga = ((t * 0.15).sin() * 0.5 + 0.5) * (2.4 * gib as f32);
        let kul = (11 * gib) + ram_dalga as u64;
        let onb = (5 * gib) + (((t * 0.1).cos() * 0.5 + 0.5) as f64 * (512 * mib) as f64) as u64;
        (kul, onb, 640 * mib)
    };
    let ram_kullanilabilir = ram_toplam.saturating_sub(ram_kullanilan);

    // 2 disk (NVMe + SATA)
    let nvme_okuma = if sorun {
        (42_000_000.0 + ((t * 0.8).sin() * 0.5 + 0.5) * 65_000_000.0) as u64
    } else {
        (18_000_000.0 + ((t * 0.8).sin() * 0.5 + 0.5) * 95_000_000.0) as u64
    };
    let nvme_yazma = if sorun {
        (28_000_000.0 + ((t * 0.55 + 1.0).cos() * 0.5 + 0.5) * 48_000_000.0) as u64
    } else {
        (6_000_000.0 + ((t * 0.55 + 1.0).cos() * 0.5 + 0.5) * 42_000_000.0) as u64
    };
    let sata_okuma = (1_200_000.0 + ((t * 0.4).sin() * 0.5 + 0.5) * 14_000_000.0) as u64;
    let sata_yazma = (800_000.0 + ((t * 0.3 + 2.0).cos() * 0.5 + 0.5) * 9_000_000.0) as u64;

    let diskler = vec![
        Disk {
            ad: "nvme0n1".to_owned(),
            model: "Samsung SSD 980 PRO 1TB".to_owned(),
            boyut: 1_000_204_886_016,
            okuma_bayt_sn: nvme_okuma,
            yazma_bayt_sn: nvme_yazma,
            mesgul_yuzde: if sorun {
                (52.0 + ((t * 0.8).sin() * 0.5 + 0.5) * 26.0).clamp(1.0, 88.0)
            } else {
                (8.0 + ((t * 0.8).sin() * 0.5 + 0.5) * 32.0).clamp(1.0, 60.0)
            },
            sicaklik_c: Some(43.0 + ((t * 0.2).sin() * 0.5 + 0.5) * 6.0),
            bolumler: vec![
                Bolum {
                    baglama_noktasi: "/".to_owned(),
                    dosya_sistemi: "ext4".to_owned(),
                    toplam: 240 * gib,
                    kullanilan: 118 * gib,
                },
                Bolum {
                    baglama_noktasi: "/home".to_owned(),
                    dosya_sistemi: "ext4".to_owned(),
                    toplam: 680 * gib,
                    kullanilan: 412 * gib,
                },
            ],
        },
        Disk {
            ad: "sda".to_owned(),
            model: "Crucial MX500 500GB".to_owned(),
            boyut: 500_107_862_016,
            okuma_bayt_sn: sata_okuma,
            yazma_bayt_sn: sata_yazma,
            mesgul_yuzde: (2.0 + ((t * 0.4).sin() * 0.5 + 0.5) * 16.0).clamp(0.0, 40.0),
            sicaklik_c: Some(36.0 + ((t * 0.15).cos() * 0.5 + 0.5) * 4.0),
            bolumler: vec![Bolum {
                baglama_noktasi: "/mnt/arsiv".to_owned(),
                dosya_sistemi: "ext4".to_owned(),
                toplam: 465 * gib,
                kullanilan: 398 * gib,
            }],
        },
    ];

    // Ekran kartları ve ek alanları
    let (gpular, gpu_ekleri) = if amd_kipi {
        let harici_uykuda = demo_amd_harici_uykuda_mi(adim);
        let (harici_gpu, harici_ek) = if harici_uykuda {
            (
                Gpu {
                    ad: "AMD Radeon RX 6700 XT".to_owned(),
                    ..Default::default()
                },
                GpuEki {
                    satici: GpuSatici::Amd,
                    paylasimli: false,
                    uykuda: true,
                    pci: "0000:03:00.0".to_owned(),
                    cekirdek_surucusu: Some("amdgpu".to_owned()),
                    ..Default::default()
                },
            )
        } else {
            let amd_kullanim = (34.0 + ((t * 0.45).sin() * 0.5 + 0.5) * 44.0).round() as u32;
            let amd_kenar_c = 58 + (amd_kullanim / 4);
            let amd_guc = 52.0 + amd_kullanim as f32 * 1.55;
            (
                Gpu {
                    ad: "AMD Radeon RX 6700 XT".to_owned(),
                    mimari: Some("RDNA 2".to_owned()),
                    surucu: None,
                    kullanim_yuzde: Some(amd_kullanim),
                    bellek_denetleyici_yuzde: None,
                    kodlayici_yuzde: None,
                    cozucu_yuzde: None,
                    vram_toplam: Some(12 * gib),
                    vram_kullanilan: Some((3_200 + amd_kullanim as u64 * 24) * mib),
                    sicaklik_c: Some(amd_kenar_c),
                    yavaslama_sicakligi_c: Some(100),
                    guc_w: Some(amd_guc),
                    guc_siniri_w: Some(230.0),
                    fan_yuzde: Some((35 + amd_kullanim / 2).min(92)),
                    cekirdek_mhz: Some(1_680 + amd_kullanim * 9),
                    cekirdek_en_cok_mhz: Some(2_581),
                    bellek_mhz: Some(2_000),
                    bellek_en_cok_mhz: Some(2_000),
                    performans_durumu: None,
                    pcie_nesil: Some(4),
                    pcie_hat: Some(16),
                    pcie_gonderim_bayt_sn: None,
                    pcie_alim_bayt_sn: None,
                    kisitlama_nedenleri: Vec::new(),
                    islemler: vec![GpuIslem {
                        pid: 9312,
                        ad: "blender".to_owned(),
                        vram: Some(2_240 * mib),
                    }],
                },
                GpuEki {
                    satici: GpuSatici::Amd,
                    paylasimli: false,
                    uykuda: false,
                    pci: "0000:03:00.0".to_owned(),
                    cekirdek_surucusu: Some("amdgpu".to_owned()),
                    kullanim_kapsami: KullanimKapsami::Tam,
                    paylasimli_kullanilan: Some(640 * mib),
                    paylasimli_toplam: Some(16 * gib),
                    sicaklik_nokta_c: Some(amd_kenar_c + 14),
                    sicaklik_bellek_c: Some(amd_kenar_c + 8),
                    fan_devir: Some(1_320 + amd_kullanim * 14),
                    video_yuzde: None,
                    guc_cpu_dahil: false,
                    islemler: vec![GpuIslemEki {
                        pid: 9312,
                        kullanim_yuzde: Some(amd_kullanim.saturating_sub(3)),
                        paylasimli_bellek: Some(320 * mib),
                    }],
                },
            )
        };

        let apu_kullanim = (10.0 + ((t * 0.35).cos() * 0.5 + 0.5) * 24.0).round() as u32;
        let apu_gpu = Gpu {
            ad: "AMD Radeon 780M Graphics".to_owned(),
            mimari: None,
            surucu: None,
            kullanim_yuzde: Some(apu_kullanim),
            bellek_denetleyici_yuzde: None,
            kodlayici_yuzde: None,
            cozucu_yuzde: None,
            vram_toplam: Some(512 * mib),
            vram_kullanilan: Some((210 + apu_kullanim as u64 * 4) * mib),
            sicaklik_c: Some(46 + apu_kullanim / 5),
            yavaslama_sicakligi_c: None,
            guc_w: Some(16.5 + apu_kullanim as f32 * 0.42),
            guc_siniri_w: None,
            fan_yuzde: None,
            cekirdek_mhz: Some(640 + apu_kullanim * 22),
            cekirdek_en_cok_mhz: Some(2_700),
            bellek_mhz: None,
            bellek_en_cok_mhz: None,
            performans_durumu: None,
            pcie_nesil: None,
            pcie_hat: None,
            pcie_gonderim_bayt_sn: None,
            pcie_alim_bayt_sn: None,
            kisitlama_nedenleri: Vec::new(),
            islemler: vec![
                GpuIslem {
                    pid: 2140,
                    ad: "gnome-shell".to_owned(),
                    vram: Some(96 * mib),
                },
                GpuIslem {
                    pid: 4821,
                    ad: "firefox".to_owned(),
                    vram: Some(128 * mib),
                },
            ],
        };
        let apu_ek = GpuEki {
            satici: GpuSatici::Amd,
            paylasimli: true,
            uykuda: false,
            pci: "0000:07:00.0".to_owned(),
            cekirdek_surucusu: Some("amdgpu".to_owned()),
            kullanim_kapsami: KullanimKapsami::Tam,
            paylasimli_kullanilan: Some((960 + apu_kullanim as u64 * 16) * mib),
            paylasimli_toplam: Some(16 * gib),
            sicaklik_nokta_c: Some(50 + apu_kullanim / 4),
            sicaklik_bellek_c: None,
            fan_devir: None,
            video_yuzde: None,
            guc_cpu_dahil: true,
            islemler: vec![
                GpuIslemEki {
                    pid: 2140,
                    kullanim_yuzde: Some((apu_kullanim / 3).max(2)),
                    paylasimli_bellek: Some(290 * mib),
                },
                GpuIslemEki {
                    pid: 4821,
                    kullanim_yuzde: Some((apu_kullanim * 2 / 3).max(4)),
                    paylasimli_bellek: Some(540 * mib),
                },
            ],
        };

        (vec![harici_gpu, apu_gpu], vec![harici_ek, apu_ek])
    } else {
        // NVIDIA harici + Intel paylaşımlı
        let gpu_kullanim = (28.0 + ((t * 0.45).sin() * 0.5 + 0.5) * 46.0).round() as u32;
        let gpu_sicaklik = 56 + (gpu_kullanim / 4);
        let gpu_guc = 45.0 + gpu_kullanim as f32 * 1.45;
        let vram_toplam = 8 * gib;
        let vram_kullanilan = (2_800 + (gpu_kullanim as u64 * 18)) * mib;

        let kisitlama = if gpu_sicaklik >= 76 {
            vec![metin(dil).gpu_demo_kisitlama.to_owned()]
        } else {
            Vec::new()
        };

        let nvidia_gpu = Gpu {
            ad: "NVIDIA GeForce RTX 3060 Ti".to_owned(),
            mimari: Some("Ampere".to_owned()),
            surucu: Some("535.183.01".to_owned()),
            kullanim_yuzde: Some(gpu_kullanim),
            bellek_denetleyici_yuzde: Some((gpu_kullanim / 2).max(8)),
            kodlayici_yuzde: Some((((t * 0.6).sin() * 0.5 + 0.5) * 18.0).round() as u32 + 4),
            cozucu_yuzde: Some(12),
            vram_toplam: Some(vram_toplam),
            vram_kullanilan: Some(vram_kullanilan),
            sicaklik_c: Some(gpu_sicaklik),
            yavaslama_sicakligi_c: Some(93),
            guc_w: Some(gpu_guc),
            guc_siniri_w: Some(200.0),
            fan_yuzde: Some((38 + gpu_kullanim / 2).min(95)),
            cekirdek_mhz: Some(1_260 + gpu_kullanim * 6),
            cekirdek_en_cok_mhz: Some(2_100),
            bellek_mhz: Some(7_000),
            bellek_en_cok_mhz: Some(7_000),
            performans_durumu: Some(if gpu_kullanim > 40 { 0 } else { 2 }),
            pcie_nesil: Some(4),
            pcie_hat: Some(16),
            pcie_gonderim_bayt_sn: Some(48_000_000 + gpu_kullanim as u64 * 1_200_000),
            pcie_alim_bayt_sn: Some(125_000_000 + gpu_kullanim as u64 * 2_400_000),
            kisitlama_nedenleri: kisitlama,
            islemler: vec![
                GpuIslem {
                    pid: 2140,
                    ad: "gnome-shell".to_owned(),
                    vram: Some(412 * mib),
                },
                GpuIslem {
                    pid: 4821,
                    ad: "firefox".to_owned(),
                    vram: Some(685 * mib),
                },
                GpuIslem {
                    pid: 9312,
                    ad: "blender".to_owned(),
                    vram: Some(1_840 * mib),
                },
            ],
        };
        let nvidia_ek = GpuEki {
            satici: GpuSatici::Nvidia,
            paylasimli: false,
            uykuda: false,
            pci: "0000:01:00.0".to_owned(),
            cekirdek_surucusu: Some("nvidia".to_owned()),
            kullanim_kapsami: KullanimKapsami::Tam,
            ..Default::default()
        };

        let intel_kullanim = (8.0 + ((t * 0.35).cos() * 0.5 + 0.5) * 18.0).round() as u32;
        let intel_gpu = Gpu {
            ad: "Intel UHD Graphics 630".to_owned(),
            mimari: None,
            surucu: None,
            kullanim_yuzde: Some(intel_kullanim),
            bellek_denetleyici_yuzde: None,
            kodlayici_yuzde: None,
            cozucu_yuzde: None,
            vram_toplam: None,
            vram_kullanilan: None,
            sicaklik_c: None,
            yavaslama_sicakligi_c: None,
            guc_w: None,
            guc_siniri_w: None,
            fan_yuzde: None,
            cekirdek_mhz: Some(450 + intel_kullanim * 18),
            cekirdek_en_cok_mhz: Some(1_150),
            bellek_mhz: None,
            bellek_en_cok_mhz: None,
            performans_durumu: None,
            pcie_nesil: None,
            pcie_hat: None,
            pcie_gonderim_bayt_sn: None,
            pcie_alim_bayt_sn: None,
            kisitlama_nedenleri: Vec::new(),
            islemler: vec![
                GpuIslem {
                    pid: 2140,
                    ad: "gnome-shell".to_owned(),
                    vram: None,
                },
                GpuIslem {
                    pid: 4821,
                    ad: "firefox".to_owned(),
                    vram: None,
                },
            ],
        };
        let intel_ek = GpuEki {
            satici: GpuSatici::Intel,
            paylasimli: true,
            uykuda: false,
            pci: "0000:00:02.0".to_owned(),
            cekirdek_surucusu: Some("i915".to_owned()),
            kullanim_kapsami: KullanimKapsami::KendiSurecleri,
            paylasimli_kullanilan: Some((520 + intel_kullanim as u64 * 14) * mib),
            paylasimli_toplam: None,
            sicaklik_nokta_c: None,
            sicaklik_bellek_c: None,
            fan_devir: None,
            video_yuzde: Some((((t * 0.5).cos() * 0.5 + 0.5) * 22.0).round() as u32 + 4),
            guc_cpu_dahil: false,
            islemler: vec![
                GpuIslemEki {
                    pid: 2140,
                    kullanim_yuzde: Some((intel_kullanim / 3).max(2)),
                    paylasimli_bellek: Some(210 * mib),
                },
                GpuIslemEki {
                    pid: 4821,
                    kullanim_yuzde: Some((intel_kullanim * 2 / 3).max(4)),
                    paylasimli_bellek: Some(340 * mib),
                },
            ],
        };

        (vec![nvidia_gpu, intel_gpu], vec![nvidia_ek, intel_ek])
    };

    let zorlanma = if sorun {
        Zorlanma {
            cpu_isi_kisma_ms: Some(620),
            cpu_isi_kisma_sayisi: None,
            cpu_baski: Some(Baski {
                bir_kismi: 4.5,
                tamami: None,
            }),
            bellek_baski: Some(Baski {
                bir_kismi: 26.0 + ((t * 0.3).sin() * 0.5 + 0.5) * 6.0,
                tamami: Some(8.5),
            }),
            disk_baski: Some(Baski {
                bir_kismi: 22.0,
                tamami: Some(5.0),
            }),
            takas_giris_bayt_sn: Some(14_500_000),
            takas_cikis_bayt_sn: Some(11_200_000),
            gpu_kisitlama: vec![
                Some(GpuKisitlama {
                    sicaklik: false,
                    guc: false,
                }),
                None,
            ],
        }
    } else {
        Zorlanma {
            cpu_isi_kisma_ms: Some(0),
            cpu_isi_kisma_sayisi: None,
            cpu_baski: Some(Baski {
                bir_kismi: 0.4,
                tamami: None,
            }),
            bellek_baski: Some(Baski {
                bir_kismi: 0.1,
                tamami: Some(0.0),
            }),
            disk_baski: Some(Baski {
                bir_kismi: 0.5,
                tamami: Some(0.1),
            }),
            takas_giris_bayt_sn: Some(0),
            takas_cikis_bayt_sn: Some(0),
            gpu_kisitlama: vec![
                Some(GpuKisitlama {
                    sicaklik: false,
                    guc: false,
                }),
                None,
            ],
        }
    };

    let wifi_indirme = (1_800_000.0 + ((t * 0.55).sin() * 0.5 + 0.5) * 4_600_000.0) as u64;
    let wifi_yukleme = (320_000.0 + ((t * 0.4).cos() * 0.5 + 0.5) * 980_000.0) as u64;
    let kablolu_indirme = (260_000.0 + ((t * 0.3).cos() * 0.5 + 0.5) * 420_000.0) as u64;
    let kablolu_yukleme = (65_000.0 + ((t * 0.5).sin() * 0.5 + 0.5) * 110_000.0) as u64;

    let ag = vec![
        AgArayuzu {
            ad: "wlp3s0".to_owned(),
            tur: AgTuru::Kablosuz,
            indirme_bayt_sn: Some(wifi_indirme),
            yukleme_bayt_sn: Some(wifi_yukleme),
        },
        AgArayuzu {
            ad: "enp4s0".to_owned(),
            tur: AgTuru::Kablolu,
            indirme_bayt_sn: Some(kablolu_indirme),
            yukleme_bayt_sn: Some(kablolu_yukleme),
        },
        AgArayuzu {
            ad: "docker0".to_owned(),
            tur: AgTuru::Sanal,
            indirme_bayt_sn: Some(310_000 + ((adim % 5) * 45_000)),
            yukleme_bayt_sn: Some(125_000 + ((adim % 4) * 22_000)),
        },
        AgArayuzu {
            ad: "wg0".to_owned(),
            tur: AgTuru::Sanal,
            indirme_bayt_sn: Some(540_000 + ((adim % 6) * 60_000)),
            yukleme_bayt_sn: Some(190_000 + ((adim % 3) * 35_000)),
        },
    ];

    let fanlar = vec![
        Fan {
            aygit: "nct6775".to_owned(),
            no: 1,
            etiket: Some("CPU Fan".to_owned()),
            devir: if sorun {
                2_840 + ((adim as u32 % 5) * 20)
            } else {
                1_460 + ((adim as u32 % 4) * 15)
            },
        },
        Fan {
            aygit: "nct6775".to_owned(),
            no: 2,
            etiket: None,
            devir: if sorun {
                1_640 + ((adim as u32 % 3) * 25)
            } else {
                0
            },
        },
    ];

    let cpu_model = if amd_kipi {
        "AMD Ryzen 7 7840U w/ Radeon 780M Graphics".to_owned()
    } else {
        "Intel Core i7-11700K @ 3.60GHz".to_owned()
    };

    TamSatir {
        satir: AjanSatiri {
            ajan: AjanOlcumu {
                olcum: Olcum {
                    zaman_ms,
                    cpu: Cpu {
                        model: cpu_model,
                        kullanim_yuzde: ort_cpu,
                        sicaklik_c: Some(cpu_sicaklik),
                        guc_w: Some(cpu_guc),
                        yuk_ortalamasi: if sorun {
                            [5.85, 5.12, 4.40]
                        } else {
                            [1.15 + (ort_cpu / 40.0), 1.05 + (ort_cpu / 60.0), 0.92]
                        },
                        acik_kalma_sn: 185_400 + adim,
                        cekirdekler,
                    },
                    bellek: Bellek {
                        toplam: ram_toplam,
                        kullanilan: ram_kullanilan,
                        kullanilabilir: ram_kullanilabilir,
                        onbellek: ram_onbellek,
                        takas_toplam: 8 * gib,
                        takas_kullanilan,
                    },
                    diskler,
                    gpular,
                },
                zorlanma,
            },
            ag,
            fanlar,
        },
        gpu_ekleri,
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn sinirli_satir_normal_ve_crlf() {
        let mut r = BufReader::new(Cursor::new(b"birinci\r\nikinci\nucuncu"));
        let mut buf = Vec::new();

        assert_eq!(sinirli_satir_oku(&mut r, 32, &mut buf).unwrap(), SatirDurumu::Satir);
        assert_eq!(buf, b"birinci");

        assert_eq!(sinirli_satir_oku(&mut r, 32, &mut buf).unwrap(), SatirDurumu::Satir);
        assert_eq!(buf, b"ikinci");

        assert_eq!(sinirli_satir_oku(&mut r, 32, &mut buf).unwrap(), SatirDurumu::Satir);
        assert_eq!(buf, b"ucuncu");

        assert_eq!(sinirli_satir_oku(&mut r, 32, &mut buf).unwrap(), SatirDurumu::Son);
    }

    #[test]
    fn sinirli_satir_asimi_sonraki_satiri_bozmaz() {
        let mut veri = vec![b'a'; 100];
        veri.push(b'\n');
        veri.extend_from_slice(b"gecerli\n");

        let mut r = BufReader::with_capacity(16, Cursor::new(veri));
        let mut buf = Vec::new();

        assert_eq!(sinirli_satir_oku(&mut r, 20, &mut buf).unwrap(), SatirDurumu::Asildi);
        assert!(buf.is_empty());

        assert_eq!(sinirli_satir_oku(&mut r, 20, &mut buf).unwrap(), SatirDurumu::Satir);
        assert_eq!(buf, b"gecerli");

        assert_eq!(sinirli_satir_oku(&mut r, 20, &mut buf).unwrap(), SatirDurumu::Son);
    }

    #[test]
    fn demo_olcum_gecerli_json_donusumu() {
        let s = demo_olcum_uret(3, 1_700_000_003_000, DemoKipi::Normal, Dil::Tr);
        assert_eq!(s.satir.ajan.olcum.cpu.cekirdekler.len(), 8);
        assert_eq!(s.satir.ajan.olcum.diskler.len(), 2);
        assert_eq!(s.satir.ajan.olcum.gpular.len(), 2);
        assert_eq!(s.gpu_ekleri.len(), 2);
        assert_eq!(s.gpu_ekleri[0].satici, GpuSatici::Nvidia);
        assert!(!s.gpu_ekleri[0].paylasimli);
        assert_eq!(s.gpu_ekleri[1].satici, GpuSatici::Intel);
        assert!(s.gpu_ekleri[1].paylasimli);
        assert_eq!(s.gpu_ekleri[1].kullanim_kapsami, KullanimKapsami::KendiSurecleri);
        assert_eq!(s.satir.ag.len(), 4);
        assert_eq!(s.satir.fanlar.len(), 2);
        let json = serde_json::to_string(&s).unwrap();
        let geri: TamSatir = serde_json::from_str(&json).unwrap();
        assert_eq!(geri.satir.ajan.olcum.cpu.cekirdekler.len(), 8);
        assert_eq!(geri.gpu_ekleri.len(), 2);
        assert_eq!(geri.satir.ag.len(), 4);
        assert_eq!(geri.satir.fanlar.len(), 2);

        // Sanal arayüzler toplama dahil edilmez.
        let (fiz_i, fiz_y) = s.satir.ag_toplami().unwrap();
        let beklenen_i =
            s.satir.ag[0].indirme_bayt_sn.unwrap() + s.satir.ag[1].indirme_bayt_sn.unwrap();
        let beklenen_y =
            s.satir.ag[0].yukleme_bayt_sn.unwrap() + s.satir.ag[1].yukleme_bayt_sn.unwrap();
        assert_eq!((fiz_i, fiz_y), (beklenen_i, beklenen_y));
    }

    #[test]
    fn eski_ajan_satiri_tam_satir_olarak_ayristirilir_ve_gpu_eki_varsayilan_eslenir() {
        let eski_json = r#"{"zaman_ms":1700000000000,"cpu":{"kullanim_yuzde":12.5},"gpular":[{"ad":"RTX 3060"}]}"#;
        let tam: TamSatir = serde_json::from_str(eski_json).unwrap();
        assert_eq!(tam.satir.ajan.olcum.zaman_ms, 1_700_000_000_000);
        assert!((tam.satir.ajan.olcum.cpu.kullanim_yuzde - 12.5).abs() < 0.01);
        assert!(tam.satir.ag.is_empty());
        assert!(tam.satir.fanlar.is_empty());
        assert_eq!(tam.satir.ag_toplami(), None);
        assert!(tam.gpu_ekleri.is_empty());

        let eslenmis = gpu_eklerini_esle(&tam.satir.ajan.olcum.gpular, &tam.gpu_ekleri);
        assert_eq!(eslenmis.len(), 1);
        assert_eq!(eslenmis[0].satici, GpuSatici::Nvidia);
        assert!(!eslenmis[0].paylasimli);
        assert!(!eslenmis[0].uykuda);
    }

    #[test]
    fn gpu_ekleri_eksik_veya_fazla_olursa_guvenle_eslenir() {
        let gpular = vec![
            Gpu {
                ad: "Kart A".to_owned(),
                ..Default::default()
            },
            Gpu {
                ad: "Kart B".to_owned(),
                ..Default::default()
            },
        ];
        let tek_ek = vec![GpuEki {
            satici: GpuSatici::Intel,
            paylasimli: true,
            pci: "0000:00:02.0".to_owned(),
            ..Default::default()
        }];
        let eslenmis = gpu_eklerini_esle(&gpular, &tek_ek);
        assert_eq!(eslenmis.len(), 2);
        assert_eq!(eslenmis[0].satici, GpuSatici::Intel);
        assert!(eslenmis[0].paylasimli);
        assert_eq!(eslenmis[1].satici, GpuSatici::Nvidia);
        assert!(!eslenmis[1].paylasimli);

        // Fazla ek gelirse kart sayısında kesilir.
        let uc_ek = vec![
            GpuEki {
                satici: GpuSatici::Amd,
                ..Default::default()
            },
            GpuEki {
                satici: GpuSatici::Intel,
                paylasimli: true,
                ..Default::default()
            },
            GpuEki {
                satici: GpuSatici::Bilinmiyor,
                ..Default::default()
            },
        ];
        let kesilmis = gpu_eklerini_esle(&gpular, &uc_ek);
        assert_eq!(kesilmis.len(), 2);
        assert_eq!(kesilmis[0].satici, GpuSatici::Amd);
        assert_eq!(kesilmis[1].satici, GpuSatici::Intel);
    }

    #[test]
    fn demo_amd_harici_uykuya_gecer_ve_apu_paylasimlidir() {
        let aktif = demo_olcum_uret(5, 1_700_000_005_000, DemoKipi::Amd, Dil::Tr);
        assert_eq!(aktif.satir.ajan.olcum.gpular.len(), 2);
        assert_eq!(aktif.gpu_ekleri.len(), 2);
        assert_eq!(aktif.gpu_ekleri[0].satici, GpuSatici::Amd);
        assert!(!aktif.gpu_ekleri[0].paylasimli);
        assert!(!aktif.gpu_ekleri[0].uykuda);
        assert!(aktif.satir.ajan.olcum.gpular[0].kullanim_yuzde.is_some());
        assert!(aktif.gpu_ekleri[0].sicaklik_nokta_c.is_some());
        assert!(aktif.gpu_ekleri[0].sicaklik_bellek_c.is_some());
        assert!(aktif.gpu_ekleri[0].fan_devir.is_some());

        // APU her zaman uyanık ve paylaşımlı, BIOS RAM + RAM'den kullanıyor + işlemci dahil güç.
        assert_eq!(aktif.gpu_ekleri[1].satici, GpuSatici::Amd);
        assert!(aktif.gpu_ekleri[1].paylasimli);
        assert!(!aktif.gpu_ekleri[1].uykuda);
        assert!(aktif.gpu_ekleri[1].guc_cpu_dahil);
        assert!(aktif.satir.ajan.olcum.gpular[1].vram_toplam.is_some());
        assert!(aktif.gpu_ekleri[1].paylasimli_kullanilan.is_some());

        // 20..29 adımlarında harici kart uyur ve ölçüm alanları boş kalır.
        let uykuda = demo_olcum_uret(24, 1_700_000_024_000, DemoKipi::Amd, Dil::Tr);
        assert!(uykuda.gpu_ekleri[0].uykuda);
        assert!(uykuda.satir.ajan.olcum.gpular[0].kullanim_yuzde.is_none());
        assert!(uykuda.satir.ajan.olcum.gpular[0].sicaklik_c.is_none());
        assert!(!uykuda.gpu_ekleri[1].uykuda);
    }

    #[test]
    fn demo_sorun_cpu_isinma_ve_bellek_baskisi_verir() {
        let ayar = ortak::ayar::Ayar::metinden("").teshis;
        let yigin: Vec<AjanOlcumu> = demo_baslangic_yigini(
            DemoKipi::Sorun,
            Dil::Tr,
            1_700_000_050_000,
            DEMO_BASLANGIC_ORNEK,
            1000,
        )
        .into_iter()
        .map(|s| s.satir.ajan)
        .collect();
        let durum = crate::teshis_durum::ozet_durumunu_sec(&yigin, &[], &ayar);
        match durum {
            crate::teshis_durum::OzetDurumu::Sorun(sonuclar) => {
                let turler: Vec<_> = sonuclar.iter().map(|s| s.tur).collect();
                assert!(
                    turler.contains(&ortak::teshis::Tur::CpuIsinma),
                    "CpuIsinma bekleniyordu: {turler:?}"
                );
                assert!(
                    turler.contains(&ortak::teshis::Tur::BellekBaskisi),
                    "BellekBaskisi bekleniyordu: {turler:?}"
                );
            }
            diger => panic!("DemoKipi::Sorun için Sorun bekleniyordu, gelen: {diger:?}"),
        }
    }

    #[test]
    fn demo_normal_sorun_vermez() {
        let ayar = ortak::ayar::Ayar::metinden("").teshis;
        let yigin: Vec<AjanOlcumu> = demo_baslangic_yigini(
            DemoKipi::Normal,
            Dil::Tr,
            1_700_000_050_000,
            DEMO_BASLANGIC_ORNEK,
            1000,
        )
        .into_iter()
        .map(|s| s.satir.ajan)
        .collect();
        let durum = crate::teshis_durum::ozet_durumunu_sec(&yigin, &[], &ayar);
        assert_eq!(
            durum,
            crate::teshis_durum::OzetDurumu::Yolunda {
                bilgiler: Vec::new(),
            }
        );
    }

    #[test]
    fn soket_zaman_asimi_yenileme_araligina_uyarlanir() {
        assert_eq!(soket_okuma_zaman_asimi(1000), Duration::from_secs(5));
        assert_eq!(soket_okuma_zaman_asimi(10_000), Duration::from_secs(30));
    }

    #[test]
    fn olay_gonder_dolu_kanalda_olcum_duser_kopma_bekler() {
        let (tx, rx) = mpsc::sync_channel::<VeriOlayi>(1);
        let durdur = AtomicBool::new(false);

        assert!(olay_gonder(
            &tx,
            VeriOlayi::Olcum(TamSatir::default()),
            &durdur
        ));
        // İkinci ölçüm kanal doluyken bloklanmadan düşer
        assert!(olay_gonder(
            &tx,
            VeriOlayi::Olcum(TamSatir::default()),
            &durdur
        ));

        // Durdur bayrağı aktifse Koptu olayı sonsuza dek bloklanmaz
        durdur.store(true, Ordering::Relaxed);
        assert!(!olay_gonder(&tx, VeriOlayi::Koptu, &durdur));

        // Kanal boşalınca Koptu olayı iletilir
        let _ = rx.recv().unwrap();
        durdur.store(false, Ordering::Relaxed);
        assert!(olay_gonder(&tx, VeriOlayi::Koptu, &durdur));
        assert!(matches!(rx.recv().unwrap(), VeriOlayi::Koptu));
    }
}

#[cfg(test)]
#[path = "../../common/tests/rastgele.rs"]
mod rastgele;

#[cfg(test)]
mod bozuk_girdi {
    use super::*;
    use crate::baslangic::autostart_anahtarini_duzenle_bayt;
    use crate::gecmis::Gecmis;
    use crate::teshis_durum::TeshisTamponu;

    /// Demo satırı bütünüyle sığsın, bozulup uzayan satır da sınırı denesin.
    const SINIR: usize = 16 * 1024;

    #[test]
    fn bozuk_ajan_akisi() {
        let ornek = serde_json::to_string(&demo_olcum_uret(3, 1_800_000_000_000, DemoKipi::Sorun, Dil::Tr)).unwrap() + "\n";
        let ayar = ortak::ayar::Ayar::metinden("");
        let (mut g, mut t) = (Gecmis::ayardan(&ayar), TeshisTamponu::ayardan(&ayar));
        rastgele::dene("ajan akışı", 12, |r| {
            let ham = r.boz(&[&ornek]);
            let (mut okur, mut tampon) = (&ham[..], Vec::new());
            while sinirli_satir_oku(&mut okur, SINIR, &mut tampon).unwrap() != SatirDurumu::Son {
                assert!(tampon.len() <= SINIR);
                if let Ok(s) = serde_json::from_slice::<TamSatir>(&tampon) {
                    g.kaydet_tam_satir(&s, ayar.gpu_secimi);
                    t.ekle(s.satir.ajan);
                }
            }
        });
    }

    #[test]
    fn bozuk_autostart_kaydi() {
        rastgele::dene("başlangıç kaydı", 13, |r| {
            let m = r.boz(&["[Desktop Entry]\r\nName=a\nX-GNOME-Autostart-enabled=true\n[X]\nExec=b\n"]);
            let yeni = autostart_anahtarini_duzenle_bayt(&m, false);
            assert!(yeni.len() <= m.len() + 128);
        });
    }
}
