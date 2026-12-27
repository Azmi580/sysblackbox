//! `--demo` ve `--demo-sorun` kipleri için belirlenimli, boşluklu ve teşhis üreten
//! kara kutu geçmiş verisi üreteci. Gerçek dosya veya sokete dokunmaz.

use ortak::kayit::{Deger, GpuKaydi, Hiz, Katman, KaybolanDugum, Kayit, Program, RosKaydi, TopicKaydi};

use super::{Aralik, ZamanKaydi};

#[derive(Clone, Copy)]
enum DemoOlay {
    Normal,
    Yogun,
    Isinma,
    BellekBaskisi,
}

/// `--demo` ve `--demo-sorun` için belirlenimli, boşluklu ve teşhis üreten geçmiş verisi.
///
/// - 30 gün: gündüz çalışma + gece kapalı boşlukları, arada yoğun saatler, ısınma
///   ve bellek baskısı olayları, son 2 saat ayrıntı katmanıyla tamamlanır.
/// - 1 saat ve 24 saat: 10 saniyelik ayrıntı kayıtları.
/// - `simdi_ms` asla boşluğa denk gelmez.
pub fn demo_verisi_uret(aralik: Aralik, simdi_ms: u64, sorun_kipi: bool) -> Vec<ZamanKaydi> {
    let gib = 1024.0 * 1024.0 * 1024.0;
    let ram_toplam = (32.0 * gib) as u64;

    let uret = |zaman_ms: u64, sure_ms: u64, katman: Katman, faz: u64, olay: DemoOlay| -> ZamanKaydi {
        let f = faz as f64 * 0.17;
        let dalga = (f.sin() * 0.5 + 0.5) * 18.0 + ((f * 0.37).cos() * 0.5 + 0.5) * 12.0;

        let (cpu_ort, cpu_tepe, cpu_c, kisma_ms, ram_orani, takas_gb, b_ram, d_o, d_y, gpu_k, gpu_c) =
            match olay {
                DemoOlay::Normal => (
                    (20.0 + dalga).clamp(8.0, 62.0),
                    (32.0 + dalga * 1.3).clamp(15.0, 78.0),
                    52.0 + dalga * 0.5,
                    0_u64,
                    0.36 + (f.sin() * 0.04),
                    0.4,
                    0.1,
                    12_000_000.0 + dalga * 800_000.0,
                    5_000_000.0 + dalga * 350_000.0,
                    (24.0 + dalga * 0.9).clamp(10.0, 65.0),
                    56.0 + dalga * 0.3,
                ),
                DemoOlay::Yogun => (
                    (66.0 + dalga * 0.6).clamp(58.0, 84.0),
                    (82.0 + dalga * 0.5).clamp(72.0, 96.0),
                    74.0 + dalga * 0.3,
                    0_u64,
                    0.62 + (f.cos() * 0.05),
                    0.9,
                    0.8,
                    48_000_000.0 + dalga * 2_000_000.0,
                    22_000_000.0 + dalga * 1_100_000.0,
                    (68.0 + dalga * 0.6).clamp(55.0, 88.0),
                    73.0 + dalga * 0.25,
                ),
                DemoOlay::Isinma => (
                    78.0 + (f.sin() * 4.0),
                    92.0,
                    96.2 + (f.sin() * 1.1),
                    (sure_ms * 62) / 100,
                    0.55,
                    0.7,
                    0.4,
                    28_000_000.0,
                    14_000_000.0,
                    60.0,
                    75.0,
                ),
                DemoOlay::BellekBaskisi => (
                    52.0 + (f.sin() * 6.0),
                    74.0,
                    69.0,
                    0_u64,
                    0.955,
                    5.4,
                    28.0 + (f.sin() * 3.0),
                    64_000_000.0,
                    46_000_000.0,
                    34.0,
                    61.0,
                ),
            };

        let program_var = katman == Katman::Ozet || faz % 6 == 0;
        let programlar = if program_var {
            demo_programlar(olay, gib)
        } else {
            Vec::new()
        };

        let ros_kaydi = {
            let lidar_hz = if matches!(olay, DemoOlay::Isinma) {
                Hiz {
                    ort: 5.5 + (f.sin() * 0.2),
                    en_az: 4.9,
                }
            } else {
                Hiz {
                    ort: 10.0 + (f.sin() * 0.12),
                    en_az: 9.7,
                }
            };
            let odom_hz = Hiz {
                ort: 50.0 + (f.cos() * 0.4),
                en_az: 49.2,
            };
            let kaybolanlar = if matches!(olay, DemoOlay::Isinma) && faz % 12 == 0 {
                vec![KaybolanDugum {
                    ad: "/robot/batarya_izleyici".to_owned(),
                    son_gorulme_ms: zaman_ms.saturating_sub(sure_ms / 2),
                }]
            } else {
                Vec::new()
            };
            Some(RosKaydi {
                topicler: vec![
                    TopicKaydi {
                        ad: "/robot/tarama".to_owned(),
                        hz: Some(lidar_hz),
                        yas_ms: Some(Deger::tek(if matches!(olay, DemoOlay::Isinma) {
                            38.0
                        } else {
                            4.2
                        })),
                    },
                    TopicKaydi {
                        ad: "/robot/odom".to_owned(),
                        hz: Some(odom_hz),
                        yas_ms: Some(Deger::tek(1.3)),
                    },
                ],
                kaybolanlar,
                kaybolan_fazla: 0,
                ..Default::default()
            })
        };

        let kayit = Kayit {
            zaman_ms,
            sure_ms,
            cpu: Some(Deger {
                ort: cpu_ort,
                tepe: cpu_tepe.max(cpu_ort),
            }),
            cpu_sicaklik_c: Some(Deger {
                ort: cpu_c,
                tepe: cpu_c + 1.8,
            }),
            cpu_isi_kisma_ms: Some(kisma_ms),
            ram: Some(Deger {
                ort: ram_orani * 32.0 * gib,
                tepe: (ram_orani + 0.015).min(0.99) * 32.0 * gib,
            }),
            ram_toplam,
            takas: Some(Deger::tek(takas_gb * gib)),
            takas_giris_sn: Some(Deger::tek(if matches!(olay, DemoOlay::BellekBaskisi) {
                14_500_000.0
            } else {
                0.0
            })),
            takas_cikis_sn: Some(Deger::tek(if matches!(olay, DemoOlay::BellekBaskisi) {
                11_200_000.0
            } else {
                0.0
            })),
            disk_okuma_sn: Some(Deger {
                ort: d_o,
                tepe: d_o * 1.4,
            }),
            disk_yazma_sn: Some(Deger {
                ort: d_y,
                tepe: d_y * 1.35,
            }),
            disk_mesgul: Some(Deger::tek(if matches!(olay, DemoOlay::BellekBaskisi) {
                68.0
            } else {
                18.0 + dalga * 0.6
            })),
            cpu_baski: Some(Deger::tek(if matches!(olay, DemoOlay::Normal) {
                0.5
            } else {
                4.2
            })),
            bellek_baski: Some(Deger::tek(b_ram)),
            disk_baski: Some(Deger::tek(if matches!(olay, DemoOlay::BellekBaskisi) {
                18.0
            } else {
                0.6
            })),
            ag_indirme_sn: Some(Deger {
                ort: 1_200_000.0 + dalga * 140_000.0,
                tepe: 2_800_000.0 + dalga * 240_000.0,
            }),
            ag_yukleme_sn: Some(Deger {
                ort: 280_000.0 + dalga * 35_000.0,
                tepe: 640_000.0 + dalga * 70_000.0,
            }),
            fan_devir: Some(Deger {
                ort: if matches!(olay, DemoOlay::Isinma) {
                    2_900.0
                } else {
                    1_450.0 + dalga * 45.0
                },
                tepe: if matches!(olay, DemoOlay::Isinma) {
                    3_150.0
                } else {
                    1_700.0 + dalga * 55.0
                },
            }),
            gpular: vec![GpuKaydi {
                ad: "NVIDIA GeForce RTX 3060 Ti".to_owned(),
                kullanim: Some(Deger {
                    ort: gpu_k,
                    tepe: (gpu_k + 9.0).min(100.0),
                }),
                sicaklik_c: Some(Deger {
                    ort: gpu_c,
                    tepe: gpu_c + 2.0,
                }),
                vram: Some(Deger::tek(3.6 * gib)),
                guc_w: Some(Deger::tek(55.0 + gpu_k * 1.3)),
                guc_siniri_w: Some(Deger::tek(200.0)),
                sicaklik_kisma: Some(Deger::tek(0.0)),
                guc_kisma: Some(Deger::tek(0.0)),
            }],
            programlar,
            program_sure_ms: if program_var { sure_ms } else { 0 },
            ros: ros_kaydi,
            ..Default::default()
        };

        ZamanKaydi { kayit, katman }
    };

    let bas_ms = simdi_ms.saturating_sub(aralik.sure_ms());
    let mut liste = Vec::new();

    match aralik {
        Aralik::Saat1 => {
            let adim = 10_000_u64;
            let mut z = bas_ms + adim;
            let mut i = 0_u64;
            while z <= simdi_ms {
                let gecen_dk = (z - bas_ms) / 60_000;
                if (26..32).contains(&gecen_dk) {
                    z += adim;
                    i += 1;
                    continue;
                }
                let olay = if sorun_kipi && gecen_dk >= 50 {
                    DemoOlay::Isinma
                } else if (16..20).contains(&gecen_dk) {
                    DemoOlay::Isinma
                } else if (40..44).contains(&gecen_dk) {
                    DemoOlay::BellekBaskisi
                } else if (8..14).contains(&gecen_dk) {
                    DemoOlay::Yogun
                } else {
                    DemoOlay::Normal
                };
                liste.push(uret(z, adim, Katman::Ayrinti, i, olay));
                z += adim;
                i += 1;
            }
        }
        Aralik::Saat24 => {
            let adim = 10_000_u64;
            let mut z = bas_ms + adim;
            let mut i = 0_u64;
            while z <= simdi_ms {
                let gecen_dk = (z - bas_ms) / 60_000;
                if (120..540).contains(&gecen_dk) {
                    z += adim;
                    i += 1;
                    continue;
                }
                let olay = if sorun_kipi && gecen_dk >= 1_410 {
                    DemoOlay::Isinma
                } else if (660..690).contains(&gecen_dk) {
                    DemoOlay::Isinma
                } else if (1_050..1_080).contains(&gecen_dk) {
                    DemoOlay::BellekBaskisi
                } else if (820..900).contains(&gecen_dk) {
                    DemoOlay::Yogun
                } else {
                    DemoOlay::Normal
                };
                liste.push(uret(z, adim, Katman::Ayrinti, i, olay));
                z += adim;
                i += 1;
            }
        }
        Aralik::Gun30 => {
            let ayrinti_bas = simdi_ms.saturating_sub(2 * 3_600_000);
            let ozet_adim = 300_000_u64;
            let mut z = bas_ms + ozet_adim;
            let mut i = 0_u64;
            while z <= ayrinti_bas {
                let gun = (z - bas_ms) / 86_400_000;
                let gun_ici_saat = ((z - bas_ms) % 86_400_000) / 3_600_000;
                if (2..12).contains(&gun_ici_saat) {
                    z += ozet_adim;
                    i += 1;
                    continue;
                }
                let olay = if gun == 21 && (15..17).contains(&gun_ici_saat) {
                    DemoOlay::Isinma
                } else if gun == 27 && (18..20).contains(&gun_ici_saat) {
                    DemoOlay::BellekBaskisi
                } else if (gun % 4 == 1) && (14..16).contains(&gun_ici_saat) {
                    DemoOlay::Yogun
                } else {
                    DemoOlay::Normal
                };
                liste.push(uret(z, ozet_adim, Katman::Ozet, i, olay));
                z += ozet_adim;
                i += 1;
            }

            let ayrinti_adim = 10_000_u64;
            let mut za = ayrinti_bas + ayrinti_adim;
            while za <= simdi_ms {
                let olay = if sorun_kipi && za + 600_000 >= simdi_ms {
                    DemoOlay::Isinma
                } else {
                    DemoOlay::Normal
                };
                liste.push(uret(za, ayrinti_adim, Katman::Ayrinti, i, olay));
                za += ayrinti_adim;
                i += 1;
            }
        }
    }

    liste
}

fn demo_programlar(olay: DemoOlay, gib: f64) -> Vec<Program> {
    let p = |ad: &str, cpu: f64, ram_gb: f64| Program {
        ad: ad.to_owned(),
        cpu: Deger::tek(cpu),
        ram: Deger::tek(ram_gb * gib),
        bekleme: None,
    };
    match olay {
        DemoOlay::Normal => vec![
            p("firefox", 6.5, 2.4),
            p("code", 4.2, 1.8),
            p("gnome-shell", 2.1, 0.5),
            p("pipewire", 0.6, 0.08),
        ],
        DemoOlay::Yogun => vec![
            p("rustc", 46.0, 4.1),
            p("firefox", 11.0, 3.2),
            p("code", 6.5, 2.2),
            p("gnome-shell", 2.8, 0.6),
        ],
        DemoOlay::Isinma => vec![
            p("blender", 58.0, 5.4),
            p("rustc", 14.0, 2.8),
            p("firefox", 5.2, 2.6),
            p("gnome-shell", 2.0, 0.5),
        ],
        DemoOlay::BellekBaskisi => vec![
            p("firefox", 18.0, 12.6),
            p("code", 14.0, 8.9),
            p("blender", 12.0, 6.8),
            p("gnome-shell", 3.1, 0.9),
        ],
    }
}
