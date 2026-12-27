//! Geçmiş sayfası: "Zaman çizgisi" (1 saat / 24 saat / 30 gün) ve "Karşılaştır"
//! (iki zaman aralığının karşılaştırması) kiplerini bir arada sunar.

mod arka_plan;
pub(crate) use arka_plan::silme_onayi_goster;
mod bicimle;
mod grafikler;
mod kars_bicim;
mod karsilastirma;
mod onbellek;
mod secilen_an;
mod zaman;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::glib;

use ortak::ayar::Ayar;
use ortak::metin::{doldur, metin, Dil};

use crate::kara_kutu::karsilastirma::{
    demo_karsilastirma_uret, KarsilastirmaAraligi, KarsilastirmaSonucu,
};
use crate::kara_kutu::{
    demo_verisi_uret, yuklenen_veri_hazirla, Aralik, ArkaPlanIstek, GecmisDurumu, KlavyeKomutu,
};
use crate::sayfalar::gecmis::arka_plan::{
    baslat as arka_plan_baslat, simdiki_zaman_ms, ArkaPlanYanit,
};
use crate::sayfalar::gecmis::bicimle::{bagli_secim_cubugu, sil_karti_kur};
use crate::sayfalar::gecmis::karsilastirma::KarsilastirmaGorunumu;
use crate::sayfalar::gecmis::zaman::ZamanGorunumu;
use crate::sayfalar::{sayfa_sarici, CizimBaglami, KenarGorsel, KenarOzet, Sayfa, SayfaGrubu};
use crate::veri::DemoKipi;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GecmisKipi {
    ZamanCizgisi,
    Karsilastir,
}

struct SayfaIci {
    ayar: Ayar,
    dil: Dil,
    demo: DemoKipi,
    demo_silindi: bool,
    gorunur: bool,
    kip: GecmisKipi,
    aralik: Aralik,
    istek_sayaci: u64,
    aktif_yukleme_no: u64,
    aktif_karsilastir_no: u64,
    silme_suruyor: bool,
    son_yenileme: Option<Instant>,
    zaman_sil_gorunur: bool,
    kars_sil_gorunur: bool,
    durdur: Arc<AtomicBool>,
    istek_tx: Option<SyncSender<ArkaPlanIstek>>,
    yanit_rx: Option<Receiver<ArkaPlanYanit>>,
    arka_plan_hata: Option<String>,
    bekleyen_yukle: Option<ArkaPlanIstek>,
    bekleyen_karsilastir: Option<ArkaPlanIstek>,
    bekleyen_sil: Option<ArkaPlanIstek>,
    kaydirma: gtk::ScrolledWindow,
    zaman: ZamanGorunumu,
    karsilastirma: KarsilastirmaGorunumu,
    sil_kart: gtk::Box,
    sil_dugme: gtk::Button,
    pencere: adw::ApplicationWindow,
    bildir: Rc<dyn Fn(&str)>,
}

pub struct GecmisSayfasi {
    kok: gtk::ScrolledWindow,
    ic: Rc<RefCell<SayfaIci>>,
    dil: Dil,
}

impl GecmisSayfasi {
    pub fn yeni(
        pencere: &adw::ApplicationWindow,
        baglam: CizimBaglami,
        ayar: &Ayar,
        demo: DemoKipi,
        bildir: Rc<dyn Fn(&str)>,
        git: Rc<dyn Fn(&str)>,
    ) -> Self {
        let dil = baglam.dil;
        let m = metin(dil);
        let icerik = gtk::Box::new(gtk::Orientation::Vertical, 16);

        let (kip_kutu, kip_dugmeleri) = bagli_secim_cubugu(
            &[
                (GecmisKipi::ZamanCizgisi, m.gecmis_kip_zaman),
                (GecmisKipi::Karsilastir, m.gecmis_kip_karsilastir),
            ],
            GecmisKipi::ZamanCizgisi,
        );
        icerik.append(&kip_kutu);

        // Gecikmeli self referansı: her geri çağrıda önce Rc klonlanır, geçici ödünç bırakılır.
        let gec_ic: Rc<RefCell<Option<Rc<RefCell<SayfaIci>>>>> = Rc::new(RefCell::new(None));

        let aralik_degisti: Rc<dyn Fn(Aralik)> = {
            let g = gec_ic.clone();
            Rc::new(move |aralik| {
                let rc = g.try_borrow().ok().and_then(|o| o.clone());
                if let Some(rc) = rc {
                    if let Ok(mut ic) = rc.try_borrow_mut() {
                        if ic.aralik != aralik {
                            ic.aralik = aralik;
                            ic.zaman.secimi_sifirla();
                            ic.yukleme_baslat(true);
                        }
                    }
                }
            })
        };

        let secim_degisti: Rc<dyn Fn(Option<u64>)> = {
            let g = gec_ic.clone();
            Rc::new(move |hedef_ms| {
                let rc = g.try_borrow().ok().and_then(|o| o.clone());
                if let Some(rc) = rc {
                    if let Ok(ic) = rc.try_borrow() {
                        ic.zaman.secimi_uygula(hedef_ms, &ic.ayar);
                    }
                }
            })
        };

        let klavye_adim: Rc<dyn Fn(KlavyeKomutu, i32)> = {
            let g = gec_ic.clone();
            Rc::new(move |komut, genislik| {
                let rc = g.try_borrow().ok().and_then(|o| o.clone());
                if let Some(rc) = rc {
                    if let Ok(ic) = rc.try_borrow() {
                        ic.zaman.klavye_isle(komut, genislik, &ic.ayar);
                    }
                }
            })
        };

        let en_yogun_tiklandi: Rc<dyn Fn()> = {
            let g = gec_ic.clone();
            Rc::new(move || {
                let rc = g.try_borrow().ok().and_then(|o| o.clone());
                if let Some(rc) = rc {
                    if let Ok(ic) = rc.try_borrow() {
                        if let Some(ms) = ic.zaman.en_yogun_zaman_ms() {
                            ic.zaman.secimi_uygula(Some(ms), &ic.ayar);
                        }
                    }
                }
            })
        };

        let zaman = ZamanGorunumu::yeni(
            &baglam,
            ayar,
            git,
            aralik_degisti,
            secim_degisti,
            klavye_adim,
            en_yogun_tiklandi,
        );
        icerik.append(&zaman.kok);

        let kars_tetikle: Rc<dyn Fn(KarsilastirmaAraligi)> = {
            let g = gec_ic.clone();
            Rc::new(move |aralik| {
                let rc = g.try_borrow().ok().and_then(|o| o.clone());
                if let Some(rc) = rc {
                    if let Ok(mut ic) = rc.try_borrow_mut() {
                        ic.karsilastirma_aralikla_baslat(aralik, true);
                    }
                }
            })
        };
        let karsilastirma = KarsilastirmaGorunumu::yeni(dil, kars_tetikle);
        icerik.append(&karsilastirma.kok);

        let (sil_kart, sil_dugme) = sil_karti_kur(m);
        icerik.append(&sil_kart);

        let kaydirma = sayfa_sarici(&icerik);

        let durdur = Arc::new(AtomicBool::new(false));
        let (istek_tx, yanit_rx, arka_plan_hata) = if demo.etkin() {
            (None, None, None)
        } else {
            match arka_plan_baslat(m, durdur.clone()) {
                Ok((tx, rx)) => (Some(tx), Some(rx), None),
                Err(hata) => (None, None, Some(hata)),
            }
        };

        let ic = Rc::new(RefCell::new(SayfaIci {
            ayar: ayar.clone(),
            dil,
            demo,
            demo_silindi: false,
            gorunur: false,
            kip: GecmisKipi::ZamanCizgisi,
            aralik: Aralik::Saat24,
            istek_sayaci: 0,
            aktif_yukleme_no: 0,
            aktif_karsilastir_no: 0,
            silme_suruyor: false,
            son_yenileme: None,
            zaman_sil_gorunur: false,
            kars_sil_gorunur: false,
            durdur,
            istek_tx,
            yanit_rx,
            arka_plan_hata,
            bekleyen_yukle: None,
            bekleyen_karsilastir: None,
            bekleyen_sil: None,
            kaydirma: kaydirma.clone(),
            zaman,
            karsilastirma,
            sil_kart,
            sil_dugme: sil_dugme.clone(),
            pencere: pencere.clone(),
            bildir,
        }));
        if let Ok(mut g) = gec_ic.try_borrow_mut() {
            *g = Some(ic.clone());
        }

        for (yeni_kip, dugme) in kip_dugmeleri {
            let ic_k = ic.clone();
            dugme.connect_toggled(move |d| {
                if !d.is_active() {
                    return;
                }
                if let Ok(mut durum) = ic_k.try_borrow_mut() {
                    durum.kip_degistir(yeni_kip);
                }
            });
        }

        {
            let ic_k = ic.clone();
            sil_dugme.connect_clicked(move |_| {
                silme_onayi_ac(ic_k.clone());
            });
        }

        Self {
            kok: kaydirma,
            ic,
            dil,
        }
    }
}

impl Sayfa for GecmisSayfasi {
    fn kimlik(&self) -> &'static str {
        "gecmis"
    }

    fn baslik(&self) -> &'static str {
        metin(self.dil).sayfa_gecmis
    }

    fn grup(&self) -> SayfaGrubu {
        SayfaGrubu::Genel
    }

    fn kok(&self) -> gtk::Widget {
        self.kok.clone().upcast()
    }

    fn kenar_gorseli(&self) -> KenarGorsel {
        KenarGorsel::Simge("document-open-recent-symbolic")
    }

    fn baslangic_ozeti(&self) -> &'static str {
        metin(self.dil).gecmis_kenar_ozet
    }

    fn olcum_bagimli(&self) -> bool {
        false
    }

    fn goster(&mut self) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.gorunur = true;
            ic.aktif_kipi_yukle(true);
        }
    }

    fn gizle(&mut self) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.gorunur = false;
            ic.bekleyen_yukle = None;
            ic.bekleyen_karsilastir = None;
            ic.zaman.bellegi_bosalt();
            ic.son_yenileme = None;
        }
    }

    fn ciz(&self) {
        if let Ok(ic) = self.ic.try_borrow() {
            if ic.kip == GecmisKipi::ZamanCizgisi {
                ic.zaman.ciz();
            }
        }
    }

    fn periyodik_isle(&mut self) -> Option<KenarOzet> {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.bekleyen_istekleri_dene();
            ic.yanitlari_isle();
            if ic.gorunur
                && ic.kip == GecmisKipi::ZamanCizgisi
                && !ic.silme_suruyor
                && ic.arka_plan_hata.is_none()
            {
                let yenile_sure = Duration::from_secs(ic.ayar.kara_kutu.yazma_araligi_sn.max(10));
                if ic
                    .son_yenileme
                    .is_some_and(|t| t.elapsed() >= yenile_sure)
                {
                    ic.yukleme_baslat(false);
                }
            }
        }
        None
    }

    fn kapat(&mut self) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.gorunur = false;
            ic.durdur.store(true, Ordering::Relaxed);
            ic.bekleyen_yukle = None;
            ic.bekleyen_karsilastir = None;
            ic.bekleyen_sil = None;
            if let Some(tx) = ic.istek_tx.take() {
                let _ = tx.try_send(ArkaPlanIstek::Kapat);
            }
            ic.zaman.bellegi_bosalt();
            ic.son_yenileme = None;
        }
    }
}

impl SayfaIci {
    fn kip_degistir(&mut self, yeni_kip: GecmisKipi) {
        if self.kip == yeni_kip {
            return;
        }
        self.kip = yeni_kip;
        let zaman_mi = yeni_kip == GecmisKipi::ZamanCizgisi;
        self.zaman.kok.set_visible(zaman_mi);
        self.karsilastirma.kok.set_visible(!zaman_mi);
        self.sil_kart.set_visible(if zaman_mi {
            self.zaman_sil_gorunur
        } else {
            self.kars_sil_gorunur
        });
        if self.gorunur {
            self.aktif_kipi_yukle(true);
        }
    }

    fn aktif_kipi_yukle(&mut self, ilk_yukleme: bool) {
        match self.kip {
            GecmisKipi::ZamanCizgisi => self.yukleme_baslat(ilk_yukleme),
            GecmisKipi::Karsilastir => self.karsilastirma_baslat(ilk_yukleme),
        }
    }

    fn karsilastirma_baslat(&mut self, ilk_yukleme: bool) {
        if let Ok(aralik) = self.karsilastirma.aralik_hesapla() {
            self.karsilastirma_aralikla_baslat(aralik, ilk_yukleme);
        }
    }

    fn karsilastirma_aralikla_baslat(&mut self, aralik: KarsilastirmaAraligi, ilk_yukleme: bool) {
        if self.demo.etkin() {
            let sonuc = demo_karsilastirma_uret(aralik, self.demo_silindi);
            self.karsilastirma_yansit(&sonuc);
            return;
        }
        if let Some(hata) = self.arka_plan_hata.clone() {
            self.kars_sil_gorunur = false;
            if self.kip == GecmisKipi::Karsilastir {
                self.sil_kart.set_visible(false);
            }
            self.karsilastirma.okuyucu_hatasi_goster(&hata);
            return;
        }
        if ilk_yukleme {
            self.karsilastirma.yukleniyor_goster();
        }
        self.istek_sayaci = self.istek_sayaci.wrapping_add(1);
        self.aktif_karsilastir_no = self.istek_sayaci;
        self.bekleyen_karsilastir = Some(ArkaPlanIstek::Karsilastir {
            istek_no: self.aktif_karsilastir_no,
            aralik,
            ayar: self.ayar.clone(),
        });
        self.bekleyen_istekleri_dene();
    }

    fn karsilastirma_yansit(&mut self, sonuc: &KarsilastirmaSonucu) {
        self.kars_sil_gorunur = !sonuc.hic_dosya_yok;
        if self.kip == GecmisKipi::Karsilastir {
            self.sil_kart.set_visible(self.kars_sil_gorunur);
        }
        self.karsilastirma.sonucu_goster(sonuc);
    }

    fn okuyucu_hatasi_goster(&mut self, hata: &str) {
        let baslik = metin(self.dil).gecmis_okuyucu_hata_baslik;
        self.zaman.durum_ekrani_goster(baslik, Some(hata), false);
        self.son_yenileme = None;
        self.zaman_sil_gorunur = false;
        self.kars_sil_gorunur = false;
        self.sil_kart.set_visible(false);
        self.karsilastirma.okuyucu_hatasi_goster(hata);
    }

    fn bekleyen_istekleri_dene(&mut self) {
        if let Some(sil_istek) = self.bekleyen_sil.take() {
            let sonuc = match self.istek_tx.as_ref() {
                Some(tx) => tx.try_send(sil_istek),
                None => Err(TrySendError::Disconnected(sil_istek)),
            };
            match sonuc {
                Ok(()) => {}
                Err(TrySendError::Full(geri)) => self.bekleyen_sil = Some(geri),
                Err(TrySendError::Disconnected(_)) => {
                    let m = metin(self.dil);
                    self.silme_suruyor = false;
                    self.sil_dugme.set_sensitive(true);
                    let mesaj = self
                        .arka_plan_hata
                        .as_deref()
                        .unwrap_or(m.gecmis_okuyucu_hata_baslik);
                    (self.bildir)(&doldur(m.gecmis_sil_hata, &[("hata", mesaj)]));
                }
            }
        }

        if let Some(yukle_istek) = self.bekleyen_yukle.take() {
            if !self.gorunur {
                return;
            }
            let sonuc = match self.istek_tx.as_ref() {
                Some(tx) => tx.try_send(yukle_istek),
                None => Err(TrySendError::Disconnected(yukle_istek)),
            };
            match sonuc {
                Ok(()) => {}
                Err(TrySendError::Full(geri)) => self.bekleyen_yukle = Some(geri),
                Err(TrySendError::Disconnected(_)) => {
                    let hata = self
                        .arka_plan_hata
                        .clone()
                        .unwrap_or_else(|| metin(self.dil).gecmis_okuyucu_hata_baslik.to_owned());
                    self.arka_plan_hata = Some(hata.clone());
                    self.okuyucu_hatasi_goster(&hata);
                }
            }
        }

        if let Some(kars_istek) = self.bekleyen_karsilastir.take() {
            if !self.gorunur {
                return;
            }
            let sonuc = match self.istek_tx.as_ref() {
                Some(tx) => tx.try_send(kars_istek),
                None => Err(TrySendError::Disconnected(kars_istek)),
            };
            match sonuc {
                Ok(()) => {}
                Err(TrySendError::Full(geri)) => self.bekleyen_karsilastir = Some(geri),
                Err(TrySendError::Disconnected(_)) => {
                    let hata = self
                        .arka_plan_hata
                        .clone()
                        .unwrap_or_else(|| metin(self.dil).gecmis_okuyucu_hata_baslik.to_owned());
                    self.arka_plan_hata = Some(hata.clone());
                    self.okuyucu_hatasi_goster(&hata);
                }
            }
        }
    }

    fn yukleme_baslat(&mut self, ilk_yukleme: bool) {
        self.son_yenileme = Some(Instant::now());
        if self.demo.etkin() {
            let simdi = simdiki_zaman_ms();
            let durum = if self.demo_silindi {
                GecmisDurumu::HicKayitYok
            } else {
                let kayitlar =
                    demo_verisi_uret(self.aralik, simdi, matches!(self.demo, DemoKipi::Sorun));
                GecmisDurumu::Veri(yuklenen_veri_hazirla(kayitlar, false, &self.ayar.teshis))
            };
            self.durumu_yansit(self.aralik, simdi, durum);
            return;
        }

        if let Some(hata) = self.arka_plan_hata.clone() {
            self.okuyucu_hatasi_goster(&hata);
            return;
        }

        if ilk_yukleme {
            self.zaman.yukleniyor_goster();
            if self.kip == GecmisKipi::ZamanCizgisi {
                self.sil_kart.set_visible(false);
            }
        }

        self.istek_sayaci = self.istek_sayaci.wrapping_add(1);
        self.aktif_yukleme_no = self.istek_sayaci;
        self.bekleyen_yukle = Some(ArkaPlanIstek::Yukle {
            istek_no: self.aktif_yukleme_no,
            aralik: self.aralik,
            ayar: self.ayar.clone(),
        });
        self.bekleyen_istekleri_dene();
    }

    fn yanitlari_isle(&mut self) {
        let mut gelenler = Vec::new();
        if let Some(ref rx) = self.yanit_rx {
            while let Ok(y) = rx.try_recv() {
                gelenler.push(y);
            }
        }
        for yanit in gelenler {
            match yanit {
                ArkaPlanYanit::Yuklendi {
                    istek_no,
                    aralik,
                    simdi_ms,
                    durum,
                } => {
                    if !self.gorunur || istek_no != self.aktif_yukleme_no || aralik != self.aralik {
                        continue;
                    }
                    self.durumu_yansit(aralik, simdi_ms, durum);
                }
                ArkaPlanYanit::Karsilastirildi { istek_no, sonuc } => {
                    if !self.gorunur || istek_no != self.aktif_karsilastir_no {
                        continue;
                    }
                    self.karsilastirma_yansit(&sonuc);
                }
                ArkaPlanYanit::Silindi { istek_no, sonuc } => {
                    if istek_no != self.istek_sayaci && !self.silme_suruyor {
                        continue;
                    }
                    self.silme_suruyor = false;
                    self.sil_dugme.set_sensitive(true);
                    let m = metin(self.dil);
                    match sonuc {
                        Ok(_) => {
                            (self.bildir)(m.gecmis_sil_basarili);
                            self.zaman.secimi_sifirla();
                            if self.gorunur {
                                self.aktif_kipi_yukle(true);
                            }
                        }
                        Err(hata) => {
                            (self.bildir)(&doldur(m.gecmis_sil_hata, &[("hata", &hata)]));
                        }
                    }
                }
            }
        }
    }

    fn durumu_yansit(&mut self, aralik: Aralik, simdi_ms: u64, durum: GecmisDurumu) {
        let kaydirma_konumu = self.kaydirma.vadjustment().value();
        let sil_gorunur = self.zaman.durumu_yansit(aralik, simdi_ms, durum, &self.ayar);
        self.zaman_sil_gorunur = sil_gorunur;
        if self.kip == GecmisKipi::ZamanCizgisi {
            self.sil_kart.set_visible(sil_gorunur);
        }

        let vadj = self.kaydirma.vadjustment();
        glib::idle_add_local_once(move || {
            let sinir = (vadj.upper() - vadj.page_size()).max(0.0);
            vadj.set_value(kaydirma_konumu.min(sinir));
        });
    }

    fn silme_baslat(&mut self) {
        let m = metin(self.dil);
        if self.demo.etkin() {
            self.demo_silindi = true;
            self.zaman.secimi_sifirla();
            (self.bildir)(m.gecmis_sil_demo_basarili);
            self.aktif_kipi_yukle(true);
            return;
        }
        if self.silme_suruyor {
            return;
        }
        if let Some(ref hata) = self.arka_plan_hata {
            (self.bildir)(&doldur(m.gecmis_sil_hata, &[("hata", hata)]));
            return;
        }
        self.silme_suruyor = true;
        self.sil_dugme.set_sensitive(false);
        self.istek_sayaci = self.istek_sayaci.wrapping_add(1);
        self.bekleyen_sil = Some(ArkaPlanIstek::Sil {
            istek_no: self.istek_sayaci,
        });
        self.bekleyen_istekleri_dene();
    }
}

fn silme_onayi_ac(ic: Rc<RefCell<SayfaIci>>) {
    let (pencere, m) = {
        let durum = match ic.try_borrow() {
            Ok(d) => d,
            Err(_) => return,
        };
        if durum.silme_suruyor {
            return;
        }
        (durum.pencere.clone(), metin(durum.dil))
    };

    silme_onayi_goster(&pencere, m, move || {
        if let Ok(mut durum) = ic.try_borrow_mut() {
            durum.silme_baslat();
        }
    });
}
