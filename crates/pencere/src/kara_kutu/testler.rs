use super::*;
use ortak::kayit::dosya_adi;
use ortak::teshis::Tur;

fn ayar() -> Ayar {
    Ayar::metinden("")
}

fn zk(zaman_sn: u64, sure_sn: u64, katman: Katman, cpu: Option<f64>) -> ZamanKaydi {
    ZamanKaydi {
        kayit: Kayit {
            zaman_ms: zaman_sn * 1_000,
            sure_ms: sure_sn * 1_000,
            cpu: cpu.map(Deger::tek),
            ..Default::default()
        },
        katman,
    }
}

#[test]
fn katman_birlestirme_cift_saymaz() {
    let ozet = vec![
        Kayit {
            zaman_ms: 300_000,
            sure_ms: 300_000,
            ..Default::default()
        },
        Kayit {
            zaman_ms: 600_000,
            sure_ms: 300_000,
            ..Default::default()
        },
        Kayit {
            zaman_ms: 900_000,
            sure_ms: 300_000,
            ..Default::default()
        },
    ];
    let ayrinti = vec![
        Kayit {
            zaman_ms: 610_000,
            sure_ms: 10_000,
            ..Default::default()
        },
        Kayit {
            zaman_ms: 910_000,
            sure_ms: 10_000,
            ..Default::default()
        },
    ];

    let s24 = katmanlari_birlestir(Aralik::Saat24, ayrinti.clone(), ozet.clone());
    let zamanlar_24: Vec<(u64, Katman)> =
        s24.iter().map(|z| (z.kayit.zaman_ms, z.katman)).collect();
    assert_eq!(
        zamanlar_24,
        vec![
            (300_000, Katman::Ozet),
            (600_000, Katman::Ozet),
            (610_000, Katman::Ayrinti),
            (910_000, Katman::Ayrinti),
        ]
    );

    let g30 = katmanlari_birlestir(Aralik::Gun30, ayrinti, ozet);
    let zamanlar_30: Vec<(u64, Katman)> =
        g30.iter().map(|z| (z.kayit.zaman_ms, z.katman)).collect();
    assert_eq!(
        zamanlar_30,
        vec![
            (300_000, Katman::Ozet),
            (600_000, Katman::Ozet),
            (900_000, Katman::Ozet),
            (910_000, Katman::Ayrinti),
        ]
    );
}

#[test]
fn bosluk_bolme_uyku_ozet_none_ve_geri_saat() {
    let a = ayar().kara_kutu;
    assert!(!bosluk_var_mi(
        &zk(100, 10, Katman::Ayrinti, Some(10.0)),
        &zk(104, 4, Katman::Ayrinti, Some(80.0)),
        &a
    ));
    assert!(bosluk_var_mi(
        &zk(100, 10, Katman::Ayrinti, Some(10.0)),
        &zk(230, 10, Katman::Ayrinti, Some(10.0)),
        &a
    ));
    assert!(!bosluk_var_mi(
        &zk(300, 240, Katman::Ozet, Some(20.0)),
        &zk(600, 240, Katman::Ozet, Some(25.0)),
        &a
    ));
    assert!(bosluk_var_mi(
        &zk(300, 300, Katman::Ozet, Some(20.0)),
        &zk(4_200, 300, Katman::Ozet, Some(25.0)),
        &a
    ));
    assert!(bosluk_var_mi(
        &zk(500, 10, Katman::Ayrinti, Some(10.0)),
        &zk(400, 10, Katman::Ayrinti, Some(10.0)),
        &a
    ));

    let dizi = vec![
        zk(10, 10, Katman::Ayrinti, Some(15.0)),
        zk(20, 10, Katman::Ayrinti, None),
        zk(30, 10, Katman::Ayrinti, Some(25.0)),
    ];
    let parcalar = seriyi_parcala(&dizi, &a, |k| k.cpu);
    assert_eq!(parcalar.len(), 2);
    assert_eq!(parcalar[0].len(), 1);
    assert_eq!(parcalar[1].len(), 1);
}

#[test]
fn en_yakin_kayit_ve_boslukta_yok() {
    let a = ayar().kara_kutu;
    let dizi = vec![
        zk(100, 10, Katman::Ayrinti, Some(10.0)),
        zk(110, 10, Katman::Ayrinti, Some(20.0)),
        zk(500, 10, Katman::Ayrinti, Some(30.0)),
    ];
    assert_eq!(en_yakin_kayit(&dizi, 105_000, &a), SecimSonucu::Kayit(1));
    assert_eq!(en_yakin_kayit(&dizi, 300_000, &a), SecimSonucu::Bosluk);
    assert_eq!(en_yakin_kayit(&dizi, 495_000, &a), SecimSonucu::Kayit(2));
}

#[test]
fn seyreltme_tepeyi_korur_ve_boslugu_kapatmaz() {
    let parcalar = vec![
        vec![
            ZamanNoktasi {
                zaman_ms: 10,
                ort: 10.0,
                tepe: 10.0,
            },
            ZamanNoktasi {
                zaman_ms: 15,
                ort: 20.0,
                tepe: 95.0,
            },
            ZamanNoktasi {
                zaman_ms: 20,
                ort: 30.0,
                tepe: 30.0,
            },
        ],
        vec![ZamanNoktasi {
            zaman_ms: 25,
            ort: 40.0,
            tepe: 40.0,
        }],
    ];
    let (seyrek, tepe_ayri) = parcalari_seyrelt(&parcalar, 0, 100, 4);
    assert_eq!(seyrek.len(), 2);
    assert!(tepe_ayri);
    let en_tepe = seyrek[0].iter().map(|n| n.tepe).fold(0.0_f64, f64::max);
    assert_eq!(en_tepe, 95.0);
}

#[test]
fn eksen_etiketleri_dar_ve_geniste_duzgun() {
    let dar = eksen_etiket_zamanlari(0, 3_600_000, 180);
    let genis = eksen_etiket_zamanlari(0, 3_600_000, 720);
    assert_eq!(dar.len(), 2);
    assert!(genis.len() > dar.len());
    assert_eq!(*genis.first().unwrap(), 0);
    assert_eq!(*genis.last().unwrap(), 3_600_000);
    assert!(genis.windows(2).all(|c| c[0] < c[1]));
}

#[test]
fn program_yakinligi_boslugu_asmaz_ve_ozette_kendini_kullanir() {
    let a = ayar().kara_kutu;
    let prog = vec![Program {
        ad: "rustc".to_owned(),
        cpu: Deger::tek(40.0),
        ram: Deger::tek(1e9),
        bekleme: None,
    }];
    let mut p_kayit = zk(100, 10, Katman::Ayrinti, Some(40.0));
    p_kayit.kayit.program_sure_ms = 10_000;
    p_kayit.kayit.programlar = prog.clone();

    let dizi = vec![
        p_kayit,
        zk(120, 10, Katman::Ayrinti, Some(40.0)),
        zk(500, 10, Katman::Ayrinti, Some(40.0)),
    ];
    assert_eq!(
        yakin_programlar(&dizi, 1, &a).map(|y| y.zaman_ms),
        Some(100_000)
    );
    assert_eq!(yakin_programlar(&dizi, 2, &a), None);

    let mut ozet_dolu = zk(300, 300, Katman::Ozet, Some(20.0));
    ozet_dolu.kayit.program_sure_ms = 300_000;
    ozet_dolu.kayit.programlar = prog;
    let ozet_bos = zk(600, 300, Katman::Ozet, Some(20.0));
    assert_eq!(yakin_programlar(&[ozet_dolu, ozet_bos], 1, &a), None);
}

#[test]
fn durum_secimi_ve_gercek_dosya_okuma() {
    let mut a = ayar();
    let kok = std::env::temp_dir().join(format!("sp-gecmis-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&kok);
    std::fs::create_dir_all(&kok).unwrap();

    assert_eq!(
        klasorden_yukle(&kok, Aralik::Saat24, 1_000_000, &a),
        GecmisDurumu::HicKayitYok
    );
    a.kara_kutu.acik = false;
    assert_eq!(
        klasorden_yukle(&kok, Aralik::Saat24, 1_000_000, &a),
        GecmisDurumu::KayitKapaliBos
    );
    a.kara_kutu.acik = true;

    let yol = kok.join(dosya_adi(Katman::Ayrinti, 1));
    std::fs::write(&yol, "bozuk satir\n{yarim\n").unwrap();
    assert_eq!(
        klasorden_yukle(&kok, Aralik::Saat24, 1_000_000, &a),
        GecmisDurumu::DosyalarBozuk
    );

    let k1 = Kayit {
        zaman_ms: 900_000,
        sure_ms: 10_000,
        cpu: Some(Deger::tek(35.0)),
        ..Default::default()
    };
    let icerik = format!("{}\nbozuk_satir\n", serde_json::to_string(&k1).unwrap());
    std::fs::write(&yol, icerik).unwrap();

    assert_eq!(
        klasorden_yukle(&kok, Aralik::Saat1, 50_000_000, &a),
        GecmisDurumu::AralikBos {
            kayit_kapali_notu: false
        }
    );

    a.kara_kutu.acik = false;
    match klasorden_yukle(&kok, Aralik::Saat1, 1_000_000, &a) {
        GecmisDurumu::Veri(veri) => {
            assert!(veri.kayit_kapali_notu);
            assert_eq!(veri.kayitlar.len(), 1);
            assert_eq!(veri.kayitlar[0].kayit.zaman_ms, 900_000);
            assert_eq!(veri.ozet.kaydedilen_ms, 10_000);
            assert!(veri.birlesik.is_some());
        }
        diger => panic!("Veri bekleniyordu, gelen: {diger:?}"),
    }

    let _ = std::fs::remove_dir_all(&kok);
}

#[test]
fn ayni_adli_iki_gpu_ayri_seri_ve_ozet_verir() {
    use ortak::kayit::GpuKaydi;

    let a = ayar().kara_kutu;
    let kayit_uret = |sn: u64, g0: f64, g1: f64| ZamanKaydi {
        kayit: Kayit {
            zaman_ms: sn * 1_000,
            sure_ms: 10_000,
            gpular: vec![
                GpuKaydi {
                    ad: "NVIDIA RTX 4090".to_owned(),
                    kullanim: Some(Deger::tek(g0)),
                    sicaklik_c: Some(Deger::tek(55.0)),
                    ..Default::default()
                },
                GpuKaydi {
                    ad: "NVIDIA RTX 4090".to_owned(),
                    kullanim: Some(Deger::tek(g1)),
                    sicaklik_c: Some(Deger::tek(78.0)),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        katman: Katman::Ayrinti,
    };

    let dizi = vec![kayit_uret(10, 20.0, 80.0), kayit_uret(20, 30.0, 90.0)];
    let veri = yuklenen_veri_hazirla(dizi, false, &ortak::ayar::Ayar::metinden("").teshis);

    assert_eq!(
        veri.gpu_anahtarlari,
        vec![
            (0, "NVIDIA RTX 4090".to_owned()),
            (1, "NVIDIA RTX 4090".to_owned()),
        ]
    );
    let seriler: Vec<_> = veri
        .gpu_anahtarlari
        .iter()
        .map(|(sira, ad)| {
            seriyi_parcala(&veri.kayitlar, &a, |r| {
                r.gpular
                    .get(*sira)
                    .filter(|g| g.ad == *ad)
                    .and_then(|g| g.kullanim)
            })
        })
        .collect();
    assert_eq!(seriler.len(), 2);
    assert_eq!(seriler[0][0][0].ort, 20.0);
    assert_eq!(seriler[1][0][0].ort, 80.0);

    let birlesik = veri.birlesik.unwrap();
    assert_eq!(birlesik.gpular.len(), 2);
    assert_eq!(birlesik.gpular[0].kullanim.unwrap().ort, 25.0);
    assert_eq!(birlesik.gpular[1].kullanim.unwrap().ort, 85.0);
}

#[test]
fn gpu_sirasi_degisince_ve_uykuda_seri_karismaz_bosluk_olur() {
    use ortak::kayit::GpuKaydi;

    let a = ayar().kara_kutu;
    let k1 = ZamanKaydi {
        kayit: Kayit {
            zaman_ms: 10_000,
            sure_ms: 10_000,
            gpular: vec![
                GpuKaydi {
                    ad: "AMD RX 6700 XT".to_owned(),
                    kullanim: Some(Deger::tek(60.0)),
                    sicaklik_c: Some(Deger::tek(70.0)),
                    ..Default::default()
                },
                GpuKaydi {
                    ad: "AMD Radeon 780M".to_owned(),
                    kullanim: Some(Deger::tek(15.0)),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        katman: Katman::Ayrinti,
    };
    // 2. kayıtta harici kart uykuda (kullanim: None) ve sıra değişmiş
    let k2 = ZamanKaydi {
        kayit: Kayit {
            zaman_ms: 20_000,
            sure_ms: 10_000,
            gpular: vec![
                GpuKaydi {
                    ad: "AMD Radeon 780M".to_owned(),
                    kullanim: Some(Deger::tek(20.0)),
                    ..Default::default()
                },
                GpuKaydi {
                    ad: "AMD RX 6700 XT".to_owned(),
                    kullanim: None,
                    sicaklik_c: None,
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        katman: Katman::Ayrinti,
    };
    // 3. kayıtta harici kart uyandı
    let k3 = ZamanKaydi {
        kayit: Kayit {
            zaman_ms: 30_000,
            sure_ms: 10_000,
            gpular: vec![
                GpuKaydi {
                    ad: "AMD Radeon 780M".to_owned(),
                    kullanim: Some(Deger::tek(25.0)),
                    ..Default::default()
                },
                GpuKaydi {
                    ad: "AMD RX 6700 XT".to_owned(),
                    kullanim: Some(Deger::tek(55.0)),
                    sicaklik_c: Some(Deger::tek(66.0)),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        katman: Katman::Ayrinti,
    };

    let dizi = vec![k1, k2, k3];
    let veri = yuklenen_veri_hazirla(dizi, false, &ortak::ayar::Ayar::metinden("").teshis);
    assert_eq!(
        veri.gpu_anahtarlari,
        vec![
            (0, "AMD RX 6700 XT".to_owned()),
            (0, "AMD Radeon 780M".to_owned()),
        ]
    );

    // Harici kart uykuda (None) bölünerek 2 parça oluşturur; 0 çizilmez.
    let rx_seri = seriyi_parcala(&veri.kayitlar, &a, |r| {
        gpu_kaydi_bul(&r.gpular, 0, "AMD RX 6700 XT").and_then(|g| g.kullanim)
    });
    assert_eq!(rx_seri.len(), 2);
    assert_eq!(rx_seri[0][0].ort, 60.0);
    assert_eq!(rx_seri[1][0].ort, 55.0);

    // APU sıra değişmesine rağmen tek kesintisiz seri olarak kalır.
    let apu_seri = seriyi_parcala(&veri.kayitlar, &a, |r| {
        gpu_kaydi_bul(&r.gpular, 0, "AMD Radeon 780M").and_then(|g| g.kullanim)
    });
    assert_eq!(apu_seri.len(), 1);
    assert_eq!(apu_seri[0].len(), 3);
    assert_eq!(apu_seri[0][1].ort, 20.0);
}

#[test]
fn istek_birlestirme_son_yuklemeyi_tutar_silmeyi_atlamaz() {
    let a = ayar();
    let yukle = |no, aralik| ArkaPlanIstek::Yukle {
        istek_no: no,
        aralik,
        ayar: a.clone(),
    };

    // Ardışık yüklemelerden yalnız sonuncusu kalır
    let s1 = istekleri_birlestir(
        yukle(1, Aralik::Saat1),
        [yukle(2, Aralik::Saat24), yukle(3, Aralik::Gun30)],
    );
    assert_eq!(s1, vec![yukle(3, Aralik::Gun30)]);

    // Silme aradaki önceki yüklemeyi düşürür ama silme kendisi ve sonrasındaki son yükleme kalır
    let s2 = istekleri_birlestir(
        yukle(1, Aralik::Saat1),
        [
            ArkaPlanIstek::Sil { istek_no: 2 },
            yukle(3, Aralik::Saat24),
            yukle(4, Aralik::Saat24),
        ],
    );
    assert_eq!(
        s2,
        vec![
            ArkaPlanIstek::Sil { istek_no: 2 },
            yukle(4, Aralik::Saat24),
        ]
    );

    // Kapat her şeyi keser
    let s3 = istekleri_birlestir(
        ArkaPlanIstek::Sil { istek_no: 5 },
        [yukle(6, Aralik::Saat1), ArkaPlanIstek::Kapat],
    );
    assert_eq!(s3, vec![ArkaPlanIstek::Kapat]);
}

#[test]
fn demo_verisi_teshis_uretir_bosluk_icerir_ve_simdi_dolu() {
    let a = ayar();
    let simdi = 1_735_000_000_000_u64;

    for aralik in [Aralik::Saat1, Aralik::Saat24, Aralik::Gun30] {
        let liste = demo_verisi_uret(aralik, simdi, false);
        assert!(!liste.is_empty());
        assert!(matches!(
            en_yakin_kayit(&liste, simdi, &a.kara_kutu),
            SecimSonucu::Kayit(_)
        ));
        assert!(
            liste
                .windows(2)
                .any(|c| bosluk_var_mi(&c[0], &c[1], &a.kara_kutu)),
            "{aralik:?} demo verisinde boşluk bulunamadı"
        );
    }

    let s24 = demo_verisi_uret(Aralik::Saat24, simdi, false);
    let mut isinma_bulundu = false;
    let mut bellek_bulundu = false;
    for (i, z) in s24.iter().enumerate() {
        if z.kayit.cpu_isi_kisma_ms.unwrap_or(0) > 0 && !isinma_bulundu {
            if let AnTeshisi::Sonuclar(s) = secilen_an_teshisi(&s24, i, &a) {
                if s.iter().any(|r| r.tur == Tur::CpuIsinma) {
                    isinma_bulundu = true;
                }
            }
        }
        if z.kayit.bellek_baski.is_some_and(|b| b.ort >= 20.0) && !bellek_bulundu {
            if let AnTeshisi::Sonuclar(s) = secilen_an_teshisi(&s24, i, &a) {
                if s.iter().any(|r| r.tur == Tur::BellekBaskisi) {
                    bellek_bulundu = true;
                }
            }
        }
    }
    assert!(isinma_bulundu, "Demo verisinde CpuIsinma teşhisi bulunamadı");
    assert!(
        bellek_bulundu,
        "Demo verisinde BellekBaskisi teşhisi bulunamadı"
    );

    // Demo verisi ısınma olayıyla aynı anda ROS hız düşüşü ve eşlik eden ısı kısması üretir.
    let yuklenen = yuklenen_veri_hazirla(s24, false, &a.teshis);
    assert!(yuklenen.ros_var);
    assert!(
        yuklenen.ros_olaylari.iter().any(|o| {
            o.dusus.topic == "/robot/tarama"
                && o.eslik_edenler
                    .iter()
                    .any(|e| e.tur == ortak::teshis::ros::EslikTuru::IsiKismasi)
        }),
        "Demo verisinde ısınma ile aynı anda ROS düşüşü bulunamadı: {:?}",
        yuklenen.ros_olaylari
    );
}
