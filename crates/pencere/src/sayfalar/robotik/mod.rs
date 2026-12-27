//! Robotik sayfası (`kimlik "robotik"`, `SayfaGrubu::Ozel`):
//! ROS 1 / ROS 2 köprüsü yaşam döngüsü, durum kartı, izlenen topic'ler,
//! topic listesi ve node listesi.

mod durum_karti;
mod izlenenler;
mod listeler;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use adw::prelude::*;

use ortak::ayar::Ayar;
use ortak::metin::{doldur, metin, Dil};
use ortak::olcum::Olcum;
use robotik::{ros_var_mi, Ayar as KopruAyari, Durum as KopruDurumu, Goruntu, Kopru};

use crate::renk::Durum;
use crate::robotik_durum::{
    demo_surec_kaynaklari, dusuk_hizli_sayisi, gorunur_node_sayisi, kapanis_gorevi_ekle,
    proc_tarayici_baslat, simdi_ms, ProcOkuyucuKolu, SurecKaynak,
};
use crate::sayfalar::robotik::durum_karti::DurumKarti;
use crate::sayfalar::robotik::izlenenler::IzlenenlerBolumu;
use crate::sayfalar::robotik::listeler::{KaybolanlarKarti, NodeListesiKarti, TopicListesiKarti};
use crate::sayfalar::{sayfa_sarici, CizimBaglami, KenarGorsel, KenarOzet, Sayfa, SayfaGrubu};

struct SayfaIci {
    dil: Dil,
    demo: bool,
    ros_mevcut: bool,
    gorunur: bool,
    ayar: Ayar,
    kopru: Option<Kopru>,
    son_goruntu: Option<Arc<Goruntu>>,
    son_degisim_no: u64,
    son_geri_sayim_sn: Option<u64>,
    filtre_degisti: bool,
    proc_kol: Option<ProcOkuyucuKolu>,
    proc_rx: Option<Receiver<HashMap<(u32, u64), SurecKaynak>>>,
    surecler: HashMap<(u32, u64), SurecKaynak>,
    durum_karti: DurumKarti,
    izlenenler: IzlenenlerBolumu,
    kaybolanlar_karti: KaybolanlarKarti,
    topic_listesi: TopicListesiKarti,
    node_listesi: NodeListesiKarti,
}

pub struct RobotikSayfasi {
    kok: gtk::ScrolledWindow,
    ic: Rc<RefCell<SayfaIci>>,
    dil: Dil,
}

impl RobotikSayfasi {
    pub fn yeni(
        pencere: &adw::ApplicationWindow,
        baglam: CizimBaglami,
        ayar: &Ayar,
        demo: bool,
        bildir: Rc<dyn Fn(&str)>,
    ) -> Self {
        let dil = baglam.dil;
        let m = metin(dil);
        // Açılışta bir kez bakılır; demo dışında ROS yoksa satır gizli kalır ve köprü kurulmaz.
        let ros_mevcut = demo || ros_var_mi();

        let icerik = gtk::Box::new(gtk::Orientation::Vertical, 16);

        let gec_ic: Rc<RefCell<Option<Rc<RefCell<SayfaIci>>>>> = Rc::new(RefCell::new(None));

        let yeniden_dene: Rc<dyn Fn()> = {
            let g = gec_ic.clone();
            Rc::new(move || {
                let rc = g.try_borrow().ok().and_then(|o| o.clone());
                if let Some(rc) = rc {
                    if let Ok(mut ic) = rc.try_borrow_mut() {
                        ic.kopru_hazirla_ve_baslat();
                    }
                }
            })
        };

        let izle_cb: Rc<dyn Fn(&str)> = {
            let g = gec_ic.clone();
            Rc::new(move |topic| {
                let rc = g.try_borrow().ok().and_then(|o| o.clone());
                if let Some(rc) = rc {
                    if let Ok(ic) = rc.try_borrow() {
                        if let Some(ref k) = ic.kopru {
                            let _ = k.izle(topic);
                        }
                    }
                }
            })
        };

        let birak_cb: Rc<dyn Fn(&str)> = {
            let g = gec_ic.clone();
            Rc::new(move |topic| {
                let rc = g.try_borrow().ok().and_then(|o| o.clone());
                if let Some(rc) = rc {
                    if let Ok(ic) = rc.try_borrow() {
                        if let Some(ref k) = ic.kopru {
                            k.birak(topic);
                        }
                    }
                }
            })
        };

        let kopyala_cb: Rc<dyn Fn(&str)> = {
            let p = pencere.clone();
            let b = bildir.clone();
            Rc::new(move |komut| {
                p.clipboard().set_text(komut);
                b(m.robotik_komut_kopyalandi);
            })
        };

        let filtre_degisti: Rc<dyn Fn()> = {
            let g = gec_ic.clone();
            Rc::new(move || {
                let rc = g.try_borrow().ok().and_then(|o| o.clone());
                if let Some(rc) = rc {
                    if let Ok(mut ic) = rc.try_borrow_mut() {
                        ic.filtre_degisti = true;
                        ic.son_goruntuyu_yansit();
                    }
                }
            })
        };

        let durum_karti = DurumKarti::yeni(dil, yeniden_dene);
        let izlenenler = IzlenenlerBolumu::yeni(baglam, birak_cb.clone(), kopyala_cb.clone());
        let kaybolanlar_karti = KaybolanlarKarti::yeni(dil);
        let topic_listesi = TopicListesiKarti::yeni(
            dil,
            filtre_degisti.clone(),
            izle_cb,
            birak_cb,
            kopyala_cb.clone(),
        );
        let node_listesi = NodeListesiKarti::yeni(dil, filtre_degisti, kopyala_cb);

        icerik.append(&durum_karti.kok);
        icerik.append(&izlenenler.kok);
        icerik.append(&kaybolanlar_karti.kok);
        icerik.append(&topic_listesi.kok);
        icerik.append(&node_listesi.kok);

        let kok = sayfa_sarici(&icerik);

        let (proc_kol, proc_rx, surecler) = if demo {
            (None, None, demo_surec_kaynaklari())
        } else {
            (None, None, HashMap::new())
        };

        let ic = Rc::new(RefCell::new(SayfaIci {
            dil,
            demo,
            ros_mevcut,
            gorunur: false,
            ayar: ayar.clone(),
            kopru: None,
            son_goruntu: None,
            son_degisim_no: 0,
            son_geri_sayim_sn: None,
            filtre_degisti: false,
            proc_kol,
            proc_rx,
            surecler,
            durum_karti,
            izlenenler,
            kaybolanlar_karti,
            topic_listesi,
            node_listesi,
        }));
        if let Ok(mut g) = gec_ic.try_borrow_mut() {
            *g = Some(ic.clone());
        }

        Self { kok, ic, dil }
    }
}

impl Sayfa for RobotikSayfasi {
    fn kimlik(&self) -> &'static str {
        "robotik"
    }

    fn baslik(&self) -> &'static str {
        metin(self.dil).sayfa_robotik
    }

    fn grup(&self) -> SayfaGrubu {
        SayfaGrubu::Ozel
    }

    fn kullanilabilir(&self, _son_olcum: Option<&Olcum>) -> bool {
        self.ic.try_borrow().is_ok_and(|ic| ic.ros_mevcut)
    }

    fn kok(&self) -> gtk::Widget {
        self.kok.clone().upcast()
    }

    fn kenar_gorseli(&self) -> KenarGorsel {
        KenarGorsel::Simge("applications-engineering-symbolic")
    }

    fn baslangic_ozeti(&self) -> &'static str {
        metin(self.dil).robotik_kenar_varsayilan
    }

    fn olcum_bagimli(&self) -> bool {
        false
    }

    fn goster(&mut self) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            if !ic.ros_mevcut {
                return;
            }
            ic.gorunur = true;
            ic.kopru_hazirla_ve_baslat();
            if !ic.demo {
                if ic.proc_kol.is_none() {
                    if let Some((kol, rx)) = proc_tarayici_baslat() {
                        ic.proc_kol = Some(kol);
                        ic.proc_rx = Some(rx);
                    }
                }
                if let Some(ref kol) = ic.proc_kol {
                    kol.etkin_ayarla(true);
                }
            }
        }
    }

    fn gizle(&mut self) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.gorunur = false;
            if let Some(ref kopru) = ic.kopru {
                kopru.durdur();
            }
            if let Some(ref kol) = ic.proc_kol {
                kol.etkin_ayarla(false);
            }
        }
    }

    fn ciz(&self) {
        if let Ok(ic) = self.ic.try_borrow() {
            ic.izlenenler.ciz();
        }
    }

    fn periyodik_isle(&mut self) -> Option<KenarOzet> {
        let mut ic = self.ic.try_borrow_mut().ok()?;
        if !ic.ros_mevcut || !ic.gorunur {
            return None;
        }

        let mut yeni_surecler = None;
        if let Some(ref rx) = ic.proc_rx {
            while let Ok(harita) = rx.try_recv() {
                yeni_surecler = Some(harita);
            }
        }
        let proc_guncellendi = if let Some(harita) = yeni_surecler {
            ic.surecler = harita;
            true
        } else {
            false
        };

        let goruntu = ic.kopru.as_ref()?.goruntu();
        let simdi = simdi_ms();
        let geri_sayim_sn = match goruntu.durum {
            KopruDurumu::Hata {
                sonraki_deneme_ms: Some(hedef),
                ..
            } => Some(hedef.saturating_sub(simdi).div_ceil(1000).max(1)),
            _ => None,
        };

        let yenile_gerekli = goruntu.degisim_no != ic.son_degisim_no
            || proc_guncellendi
            || ic.filtre_degisti
            || geri_sayim_sn != ic.son_geri_sayim_sn;

        if !yenile_gerekli {
            return None;
        }

        ic.son_degisim_no = goruntu.degisim_no;
        ic.son_geri_sayim_sn = geri_sayim_sn;
        ic.filtre_degisti = false;
        let ozet = kenar_ozeti_olustur(&goruntu, ic.topic_listesi.gizliler_acik(), ic.dil);
        ic.goruntuyu_yansit(&goruntu, simdi);
        ic.son_goruntu = Some(goruntu);
        Some(ozet)
    }

    fn kapat(&mut self) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.gorunur = false;
            if let Some(kol) = ic.proc_kol.take() {
                kol.kapat();
            }
            if let Some(kopru) = ic.kopru.take() {
                // `durdur()` çağrılmadan doğrudan `drop(kopru)` ayrı iş parçacığına devredilir;
                // `main.rs` pencere kapandıktan sonra sınırlı süre bekler.
                let varsayilan = KopruAyari::default();
                let azami = Duration::from_millis(
                    varsayilan
                        .kapanma_bekleme_ms
                        .saturating_add(varsayilan.sonlandirma_bekleme_ms)
                        .saturating_add(2_000),
                );
                let bitti = Arc::new((Mutex::new(false), Condvar::new()));
                let bitti_k = bitti.clone();
                if thread::Builder::new()
                    .name("ros-kopru-kapat".to_owned())
                    .spawn(move || {
                        drop(kopru);
                        let mut tamam = bitti_k.0.lock().unwrap_or_else(|e| e.into_inner());
                        *tamam = true;
                        bitti_k.1.notify_all();
                    })
                    .is_ok()
                {
                    kapanis_gorevi_ekle(bitti, azami);
                }
            }
        }
    }
}

impl SayfaIci {
    fn kopru_hazirla_ve_baslat(&mut self) {
        if self.kopru.is_none() {
            let mut r_ayar = KopruAyari::default();
            r_ayar.domain = self.ayar.kara_kutu.ros_domain_id;
            r_ayar.beklenen_hz = self.ayar.teshis.ros_beklenen_hz.clone();
            let kopru = if self.demo {
                Kopru::demo(r_ayar)
            } else {
                Kopru::yeni(r_ayar)
            };
            for topic in &self.ayar.kara_kutu.ros_topicleri {
                let _ = kopru.izle(topic);
            }
            self.kopru = Some(kopru);
        }
        if let Some(ref kopru) = self.kopru {
            kopru.baslat();
        }
    }

    fn son_goruntuyu_yansit(&mut self) {
        if let Some(g) = self.son_goruntu.clone() {
            self.filtre_degisti = false;
            self.goruntuyu_yansit(&g, simdi_ms());
        }
    }

    fn goruntuyu_yansit(&mut self, g: &Goruntu, simdi: u64) {
        let ros1 = g.ros.as_ref().is_some_and(|r| r.ros1_mi());
        let gizli_goster = self.topic_listesi.gizliler_acik();
        self.durum_karti.guncelle(g, simdi, gizli_goster);
        self.izlenenler.guncelle(&g.izlenenler, ros1);
        self.kaybolanlar_karti
            .guncelle(&g.kaybolanlar, &g.dugumler, gizli_goster);

        let izlenen_kume: HashSet<&str> = g.izlenenler.iter().map(|i| i.topic.as_str()).collect();
        self.topic_listesi.guncelle(
            &g.topicler,
            g.topic_alinmayan,
            &izlenen_kume,
            g.izlenenler.len(),
            ros1,
        );

        self.node_listesi.guncelle(
            &g.dugumler,
            g.dugum_alinmayan,
            &self.surecler,
            gizli_goster,
            ros1,
        );
    }
}

fn kenar_ozeti_olustur(g: &Goruntu, gizli_goster: bool, dil: Dil) -> KenarOzet {
    let m = metin(dil);
    match g.durum {
        KopruDurumu::Calisiyor | KopruDurumu::RoscoreYok => {
            let node_sayisi = gorunur_node_sayisi(g, gizli_goster);
            let dusuk = dusuk_hizli_sayisi(&g.izlenenler);
            if dusuk > 0 {
                KenarOzet {
                    metin: doldur(
                        m.robotik_kenar_ozet_dusuk,
                        &[
                            ("node", &node_sayisi.to_string()),
                            ("dusuk", &dusuk.to_string()),
                        ],
                    ),
                    durum: Some(Durum::Uyari),
                }
            } else {
                KenarOzet {
                    metin: doldur(
                        m.robotik_kenar_ozet,
                        &[
                            ("node", &node_sayisi.to_string()),
                            ("izlenen", &g.izlenenler.len().to_string()),
                        ],
                    ),
                    durum: if matches!(g.durum, KopruDurumu::RoscoreYok) {
                        Some(Durum::Uyari)
                    } else {
                        None
                    },
                }
            }
        }
        KopruDurumu::Hata { .. } | KopruDurumu::SurumUyusmuyor { .. } => KenarOzet {
            metin: m.robotik_durum_rozet_hata.to_owned(),
            durum: Some(Durum::Kritik),
        },
        KopruDurumu::KopruYok | KopruDurumu::RosYok => KenarOzet {
            metin: m.robotik_kenar_varsayilan.to_owned(),
            durum: Some(Durum::Uyari),
        },
        KopruDurumu::Kapali | KopruDurumu::Basliyor => KenarOzet {
            metin: m.robotik_kenar_varsayilan.to_owned(),
            durum: None,
        },
    }
}
