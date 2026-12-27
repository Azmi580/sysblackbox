//! İşlemler sayfası: `gtk::ColumnView` + `gio::ListStore` + `glib::Object` alt sınıfı,
//! grup içi sıralama (Uygulamalar / Arka plan), arama ve `pidfd` tabanlı onaylı sonlandırma.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib, pango};
use ortak::metin::{doldur, metin, Dil, Metin};

use crate::bicim::{bayt, bekleme_ms_sn, hiz, temiz_yuzde, yuzde_ondalik};
use crate::islem::sonlandir::{
    kendi_pid, kendi_uid, sonlandir_islemi, sonlandirilabilir_mi, SonlandirmaHatasi,
    SonlandirmaSinyali,
};
use crate::islem::{self, PencereIslem};
use crate::sayfalar::{KenarGorsel, KenarOzet, Sayfa, SayfaGrubu};

/// Varsayılan 1060×720 pencerede tablo alanı ~748 px'tir.
/// Sütun genişlikleri toplamı: 200 + 60 + 74 + 64 + 88 + 88 + 88 + 84 = 746 px <= 748 px;
/// böylece iki dilde de yatay kaydırmasız ve sayı kesilmeden sığar.
/// `Ad` sütunu `expand = true` ile geniş pencerede kalan alanı alır, dar pencerede 200 px kalır.
const SUTUN_AD: i32 = 200;
const SUTUN_PID: i32 = 60;
const SUTUN_KULLANICI: i32 = 74;
const SUTUN_CPU: i32 = 64;
const SUTUN_RAM: i32 = 88;
const SUTUN_OKUMA: i32 = 88;
const SUTUN_YAZMA: i32 = 88;
const SUTUN_BEKLEME: i32 = 84;

/// `bekleme-ms-sn` glib özelliği sonlu aralık (`-f64::MAX..=f64::MAX`) beklediği için
/// ölçüm bulunmayan (`None`) satırları temsil eden işaret değeri. Geçerli tüm bekleme
/// değerleri `>= 0.0` olduğundan `-1.0` sıralamada daima en küçük konumdadır (disk
/// sütunlarındaki `-1` ile aynı mantık).
const BEKLEME_YOK: f64 = -1.0;

mod imp {
    use super::*;
    use gtk::glib::subclass::prelude::*;
    use gtk::glib::Properties;

    #[derive(Properties, Default)]
    #[properties(wrapper_type = super::IslemSatir)]
    pub struct IslemSatir {
        #[property(get, set)]
        pub pid: Cell<u32>,
        #[property(get, set)]
        pub baslangic_zamani: Cell<u64>,
        #[property(get, set)]
        pub uid: Cell<u32>,
        #[property(get, set)]
        pub uygulama_mi: Cell<bool>,
        #[property(get, set)]
        pub comm: RefCell<String>,
        #[property(get, set)]
        pub ad: RefCell<String>,
        #[property(get, set)]
        pub simge: RefCell<String>,
        #[property(get, set)]
        pub grup_yazi: RefCell<String>,
        #[property(get, set)]
        pub kullanici: RefCell<String>,
        #[property(get, set)]
        pub pid_yazi: RefCell<String>,
        #[property(get, set)]
        pub cpu_yuzde: Cell<f32>,
        #[property(get, set)]
        pub cpu_yazi: RefCell<String>,
        #[property(get, set)]
        pub ram_bayt: Cell<u64>,
        #[property(get, set)]
        pub ram_yazi: RefCell<String>,
        #[property(get, set)]
        pub disk_okuma: Cell<i64>,
        #[property(get, set)]
        pub disk_okuma_yazi: RefCell<String>,
        #[property(get, set)]
        pub disk_yazma: Cell<i64>,
        #[property(get, set)]
        pub disk_yazma_yazi: RefCell<String>,
        #[property(get, set)]
        pub bekleme_ms_sn: Cell<f64>,
        #[property(get, set)]
        pub bekleme_yazi: RefCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for IslemSatir {
        const NAME: &'static str = "SysblackboxIslemSatir";
        type Type = super::IslemSatir;
    }

    #[glib::derived_properties]
    impl ObjectImpl for IslemSatir {}
}

glib::wrapper! {
    pub struct IslemSatir(ObjectSubclass<imp::IslemSatir>);
}

impl IslemSatir {
    fn yeni(p: &PencereIslem, dil: Dil) -> Self {
        let obj: Self = glib::Object::new();
        obj.guncelle(p, dil);
        obj
    }

    fn guncelle(&self, p: &PencereIslem, dil: Dil) {
        let b = &p.bilgi;
        let m = metin(dil);
        // Üretilen `set_*` değer aynı kalsa da bildirim yollar; yüzlerce satırda çoğu değer değişmez.
        macro_rules! yaz {
            ($al:ident, $ayarla:ident, $deger:expr $(,)?) => {{
                let yeni = $deger;
                if self.$al() != yeni {
                    self.$ayarla(yeni);
                }
            }};
        }
        yaz!(pid, set_pid, b.pid);
        yaz!(baslangic_zamani, set_baslangic_zamani, b.baslangic_zamani);
        yaz!(uid, set_uid, b.uid);
        yaz!(uygulama_mi, set_uygulama_mi, b.uygulama_mi);
        yaz!(comm, set_comm, b.comm.clone());
        yaz!(ad, set_ad, b.ad.clone());
        yaz!(simge, set_simge,
            b.simge
                .clone()
                .unwrap_or_else(|| "application-x-executable-symbolic".to_owned()),
        );
        yaz!(grup_yazi, set_grup_yazi, if b.uygulama_mi {
            m.islem_grup_uygulama.to_owned()
        } else {
            m.islem_grup_arka_plan.to_owned()
        });
        yaz!(kullanici, set_kullanici, b.kullanici.clone());
        yaz!(pid_yazi, set_pid_yazi, b.pid.to_string());
        let cpu = temiz_yuzde(b.cpu_yuzde);
        yaz!(cpu_yuzde, set_cpu_yuzde, cpu);
        yaz!(cpu_yazi, set_cpu_yazi, yuzde_ondalik(cpu, dil));
        yaz!(ram_bayt, set_ram_bayt, b.ram_bayt);
        yaz!(ram_yazi, set_ram_yazi, bayt(b.ram_bayt, dil));
        yaz!(disk_okuma, set_disk_okuma,
            b.disk_okuma_bayt_sn
                .map(|v| v.min(i64::MAX as u64) as i64)
                .unwrap_or(-1),
        );
        yaz!(disk_okuma_yazi, set_disk_okuma_yazi,
            b.disk_okuma_bayt_sn
                .map(|v| hiz(v, dil))
                .unwrap_or_else(|| "—".to_owned()),
        );
        yaz!(disk_yazma, set_disk_yazma,
            b.disk_yazma_bayt_sn
                .map(|v| v.min(i64::MAX as u64) as i64)
                .unwrap_or(-1),
        );
        yaz!(disk_yazma_yazi, set_disk_yazma_yazi,
            b.disk_yazma_bayt_sn
                .map(|v| hiz(v, dil))
                .unwrap_or_else(|| "—".to_owned()),
        );
        let temiz_bekleme = p.bekleme_ms_sn.filter(|v| v.is_finite() && *v >= 0.0);
        yaz!(bekleme_ms_sn, set_bekleme_ms_sn, temiz_bekleme.unwrap_or(BEKLEME_YOK));
        yaz!(bekleme_yazi, set_bekleme_yazi,
            temiz_bekleme
                .map(|v| bekleme_ms_sn(v, dil))
                .unwrap_or_else(|| "–".to_owned()),
        );
    }
}

#[derive(Clone)]
struct HedefIslem {
    pid: u32,
    baslangic_zamani: u64,
    uid: u32,
    comm: String,
    ad: String,
}

pub struct IslemlerSayfasi {
    pub kok: gtk::Box,
    dil: Dil,
    depo: gio::ListStore,
    kimlik_haritasi: HashMap<(u32, u64), IslemSatir>,
    secim: gtk::SingleSelection,
    ozet_etiket: gtk::Label,
    sonlandir_dugme: gtk::Button,
    zorla_dugme: gtk::Button,
    engel_etiket: gtk::Label,
    filtre: gtk::CustomFilter,
    sirala_model: gtk::SortListModel,
    mevcut_pid: u32,
    mevcut_uid: u32,
    devam_eden_hedefler: Rc<RefCell<HashSet<(u32, u64)>>>,
    tarayici_etkin: Arc<AtomicBool>,
    tarayici_durdur: Arc<AtomicBool>,
    tarayici_rx: Receiver<Vec<PencereIslem>>,
}

impl IslemlerSayfasi {
    pub fn yeni(
        pencere: &adw::ApplicationWindow,
        dil: Dil,
        demo: bool,
        bildir: Rc<dyn Fn(&str)>,
    ) -> Self {
        let m = metin(dil);
        let kok = gtk::Box::new(gtk::Orientation::Vertical, 10);
        kok.set_margin_top(12);
        kok.set_margin_bottom(12);
        kok.set_margin_start(16);
        kok.set_margin_end(16);
        kok.set_vexpand(true);
        kok.set_hexpand(true);

        // Üst araç çubuğu: genişte arama kalan tüm alanı kaplar ve özet sağda durur,
        // dar pencerede alt alta akar (FlowBox çocuk dolgusu olmadan kenarlara tam hizalı).
        let arama = gtk::SearchEntry::new();
        arama.set_placeholder_text(Some(m.islem_arama_ipucu));
        arama.set_hexpand(true);
        arama.set_width_chars(10);

        let ozet_etiket = gtk::Label::new(None);
        ozet_etiket.set_text(m.islem_yukleniyor);
        ozet_etiket.set_xalign(0.0);
        ozet_etiket.set_ellipsize(pango::EllipsizeMode::End);
        ozet_etiket.set_valign(gtk::Align::Center);
        ozet_etiket.add_css_class("soluk-yazi");
        ozet_etiket.add_css_class("sayisal");

        let ust_satir = AkanSatir::yeni(&arama, &ozet_etiket, 180, 12, 6);
        kok.append(&ust_satir);

        // Kısa bilgilendirme notu
        let cpu_notu = gtk::Label::new(None);
        cpu_notu.set_text(m.islem_cpu_notu);
        cpu_notu.set_xalign(0.0);
        cpu_notu.set_wrap(true);
        cpu_notu.add_css_class("soluk-yazi");
        kok.append(&cpu_notu);

        // Liste modeli: ListStore -> FilterListModel -> SortListModel -> SingleSelection
        let depo = gio::ListStore::new::<IslemSatir>();
        let arama_metni = Rc::new(RefCell::new(String::new()));

        let filtre = {
            let metin_a = arama_metni.clone();
            gtk::CustomFilter::new(move |obj| {
                let aranan = metin_a.borrow();
                if aranan.is_empty() {
                    return true;
                }
                let Some(satir) = obj.downcast_ref::<IslemSatir>() else {
                    return false;
                };
                satir.ad().to_lowercase().contains(aranan.as_str())
                    || satir.comm().to_lowercase().contains(aranan.as_str())
                    || satir.kullanici().to_lowercase().contains(aranan.as_str())
                    || satir.pid_yazi().contains(aranan.as_str())
            })
        };
        let filtre_model = gtk::FilterListModel::new(Some(depo.clone()), Some(filtre.clone()));

        // ColumnView + sütunlar
        let tablo = gtk::ColumnView::new(None::<gtk::SelectionModel>);
        tablo.add_css_class("data-table");
        tablo.set_show_column_separators(false);
        tablo.set_show_row_separators(true);

        // 1. Ad (simge + düz metin ad + grup etiketi)
        let ad_sutun = ad_sutunu_kur(m.islem_sutun_ad);
        tablo.append_column(&ad_sutun);

        // 2. PID
        let pid_sutun = metin_sutunu_kur(
            m.islem_sutun_pid,
            "pid-yazi",
            true,
            SUTUN_PID,
            gtk::CustomSorter::new(|a, b| {
                let a = a.downcast_ref::<IslemSatir>().unwrap();
                let b = b.downcast_ref::<IslemSatir>().unwrap();
                a.pid().cmp(&b.pid()).into()
            }),
        );
        tablo.append_column(&pid_sutun);

        // 3. Kullanıcı
        let kullanici_sutun = metin_sutunu_kur(
            m.islem_sutun_kullanici,
            "kullanici",
            false,
            SUTUN_KULLANICI,
            gtk::CustomSorter::new(|a, b| {
                let a = a.downcast_ref::<IslemSatir>().unwrap();
                let b = b.downcast_ref::<IslemSatir>().unwrap();
                a.kullanici()
                    .to_lowercase()
                    .cmp(&b.kullanici().to_lowercase())
                    .into()
            }),
        );
        tablo.append_column(&kullanici_sutun);

        // 4. CPU %
        let cpu_sutun = metin_sutunu_kur(
            m.islem_sutun_cpu,
            "cpu-yazi",
            true,
            SUTUN_CPU,
            gtk::CustomSorter::new(|a, b| {
                let a = a.downcast_ref::<IslemSatir>().unwrap();
                let b = b.downcast_ref::<IslemSatir>().unwrap();
                a.cpu_yuzde().total_cmp(&b.cpu_yuzde()).into()
            }),
        );
        tablo.append_column(&cpu_sutun);

        // 5. RAM
        let ram_sutun = metin_sutunu_kur(
            m.islem_sutun_ram,
            "ram-yazi",
            true,
            SUTUN_RAM,
            gtk::CustomSorter::new(|a, b| {
                let a = a.downcast_ref::<IslemSatir>().unwrap();
                let b = b.downcast_ref::<IslemSatir>().unwrap();
                a.ram_bayt().cmp(&b.ram_bayt()).into()
            }),
        );
        tablo.append_column(&ram_sutun);

        // 6. Disk Okuma
        let okuma_sutun = metin_sutunu_kur(
            m.islem_sutun_okuma,
            "disk-okuma-yazi",
            true,
            SUTUN_OKUMA,
            gtk::CustomSorter::new(|a, b| {
                let a = a.downcast_ref::<IslemSatir>().unwrap();
                let b = b.downcast_ref::<IslemSatir>().unwrap();
                a.disk_okuma().cmp(&b.disk_okuma()).into()
            }),
        );
        tablo.append_column(&okuma_sutun);

        // 7. Disk Yazma
        let yazma_sutun = metin_sutunu_kur(
            m.islem_sutun_yazma,
            "disk-yazma-yazi",
            true,
            SUTUN_YAZMA,
            gtk::CustomSorter::new(|a, b| {
                let a = a.downcast_ref::<IslemSatir>().unwrap();
                let b = b.downcast_ref::<IslemSatir>().unwrap();
                a.disk_yazma().cmp(&b.disk_yazma()).into()
            }),
        );
        tablo.append_column(&yazma_sutun);

        // 8. Bekleme (ms/sn; ayrıntılı açıklama sütun başlığı ipucunda)
        let bekleme_sutun = metin_sutunu_kur(
            m.islem_sutun_bekleme,
            "bekleme-yazi",
            true,
            SUTUN_BEKLEME,
            gtk::CustomSorter::new(|a, b| {
                let a = a.downcast_ref::<IslemSatir>().unwrap();
                let b = b.downcast_ref::<IslemSatir>().unwrap();
                bekleme_karsilastir(a, b).into()
            }),
        );
        tablo.append_column(&bekleme_sutun);

        // GTK 4.6'da ColumnViewColumn::set_tooltip_text yoktur; başlık bileşeni map sonrası
        // sınırlı ağaç aramasıyla bulunur ve bulunamazsa sessizce atlanır.
        {
            let aranan = m.islem_sutun_bekleme;
            let ipucu = m.islem_sutun_bekleme_ipucu;
            tablo.connect_map(move |cv| {
                sutun_basligina_ipucu_bagla(cv, aranan, ipucu);
            });
        }

        // Varsayılan sıralama: CPU azalan, ancak Uygulamalar her zaman üst grupta
        tablo.sort_by_column(Some(&cpu_sutun), gtk::SortType::Descending);

        let grup_sirala = gtk::CustomSorter::new(|a, b| {
            let a = a.downcast_ref::<IslemSatir>().unwrap();
            let b = b.downcast_ref::<IslemSatir>().unwrap();
            b.uygulama_mi().cmp(&a.uygulama_mi()).into()
        });
        let coklu_sirala = gtk::MultiSorter::new();
        coklu_sirala.append(grup_sirala);
        if let Some(tablo_sirala) = tablo.sorter() {
            coklu_sirala.append(tablo_sirala);
        }

        let sirala_model = gtk::SortListModel::new(Some(filtre_model), Some(coklu_sirala));
        let secim = gtk::SingleSelection::new(Some(sirala_model.clone()));
        secim.set_autoselect(false);
        secim.set_can_unselect(true);
        tablo.set_model(Some(&secim));

        let kaydirma = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Automatic)
            .propagate_natural_width(false)
            .min_content_width(100)
            .vexpand(true)
            .hexpand(true)
            .child(&tablo)
            .build();
        kaydirma.add_css_class("panel-kart");
        kok.append(&kaydirma);

        // Alt işlem eylem çubuğu (genişte yan yana, dar pencerede düğmeler alt satırda;
        // FlowBox çocuk dolgusu olmadan tablo kenarlarına tam hizalı).
        let engel_etiket = gtk::Label::new(None);
        engel_etiket.set_text(m.islem_secim_bekleniyor);
        engel_etiket.set_xalign(0.0);
        engel_etiket.set_hexpand(true);
        engel_etiket.set_wrap(true);
        engel_etiket.set_valign(gtk::Align::Center);
        engel_etiket.add_css_class("soluk-yazi");

        let dugme_kutu = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        dugme_kutu.set_halign(gtk::Align::End);
        dugme_kutu.set_valign(gtk::Align::Center);

        let sonlandir_dugme = gtk::Button::with_label(m.islem_dugme_sonlandir);
        sonlandir_dugme.set_sensitive(false);

        let zorla_dugme = gtk::Button::with_label(m.islem_dugme_zorla);
        zorla_dugme.add_css_class("destructive-action");
        zorla_dugme.set_sensitive(false);

        dugme_kutu.append(&sonlandir_dugme);
        dugme_kutu.append(&zorla_dugme);

        let alt_satir = AkanSatir::yeni(&engel_etiket, &dugme_kutu, 160, 10, 8);
        kok.append(&alt_satir);

        let mevcut_pid = kendi_pid();
        let mevcut_uid = kendi_uid();
        let devam_eden_hedefler: Rc<RefCell<HashSet<(u32, u64)>>> =
            Rc::new(RefCell::new(HashSet::new()));

        let tarayici_etkin = Arc::new(AtomicBool::new(false));
        let tarayici_durdur = Arc::new(AtomicBool::new(false));
        let tarayici_rx =
            islem::baslat(demo, dil, tarayici_etkin.clone(), tarayici_durdur.clone());

        // Arama kutusu bağlantısı
        {
            let metin_a = arama_metni.clone();
            let f = filtre.clone();
            arama.connect_search_changed(move |giris| {
                *metin_a.borrow_mut() = giris.text().trim().to_lowercase();
                f.changed(gtk::FilterChange::Different);
            });
        }

        // Seçim değişince düğmeleri güncelle
        {
            let s_dugme = sonlandir_dugme.clone();
            let z_dugme = zorla_dugme.clone();
            let engel = engel_etiket.clone();
            let devam = devam_eden_hedefler.clone();
            secim.connect_selected_item_notify(move |sel| {
                secim_durumunu_yansit(
                    sel,
                    &s_dugme,
                    &z_dugme,
                    &engel,
                    &devam,
                    mevcut_pid,
                    mevcut_uid,
                    m,
                );
            });
        }

        // Sonlandırma düğmeleri (SIGTERM / SIGKILL)
        let onay_baglami = OnayBaglami {
            pencere: pencere.clone(),
            demo,
            metinler: m,
            bildir,
            devam_eden: devam_eden_hedefler.clone(),
            secim: secim.clone(),
            sonlandir_dugme: sonlandir_dugme.clone(),
            zorla_dugme: zorla_dugme.clone(),
            engel_etiket: engel_etiket.clone(),
            mevcut_pid,
            mevcut_uid,
        };
        {
            let bag = onay_baglami.clone();
            sonlandir_dugme.connect_clicked(move |_| {
                if let Some(hedef) = secili_hedef(&bag.secim) {
                    onay_penceresi_ac(&bag, hedef, SonlandirmaSinyali::Nazik);
                }
            });
        }
        {
            let bag = onay_baglami;
            zorla_dugme.connect_clicked(move |_| {
                if let Some(hedef) = secili_hedef(&bag.secim) {
                    onay_penceresi_ac(&bag, hedef, SonlandirmaSinyali::Zorla);
                }
            });
        }

        Self {
            kok,
            dil,
            depo,
            kimlik_haritasi: HashMap::new(),
            secim,
            ozet_etiket,
            sonlandir_dugme,
            zorla_dugme,
            engel_etiket,
            filtre,
            sirala_model,
            mevcut_pid,
            mevcut_uid,
            devam_eden_hedefler,
            tarayici_etkin,
            tarayici_durdur,
            tarayici_rx,
        }
    }

    /// Yeni işlem listesini mevcut nesneleri yerinde güncelleyerek uygular.
    ///
    /// Seçim ve kaydırma konumu korunur; liste sıfırlanmaz.
    pub fn guncelle(&mut self, islemler: &[PencereIslem]) {
        let dil = self.dil;
        let m = metin(dil);
        let mut guncel_anahtarlar = HashMap::with_capacity(islemler.len());
        let mut uygulama_sayisi = 0_usize;

        for p in islemler {
            let b = &p.bilgi;
            if b.uygulama_mi {
                uygulama_sayisi += 1;
            }
            let anahtar = (b.pid, b.baslangic_zamani);
            guncel_anahtarlar.insert(anahtar, ());

            if let Some(mevcut) = self.kimlik_haritasi.get(&anahtar) {
                mevcut.guncelle(p, dil);
            } else {
                let yeni = IslemSatir::yeni(p, dil);
                self.depo.append(&yeni);
                self.kimlik_haritasi.insert(anahtar, yeni);
            }
        }

        // Biten süreçleri depodan kaldır (sondan başa doğru)
        let mut silinecek_anahtarlar = Vec::new();
        for i in (0..self.depo.n_items()).rev() {
            if let Some(obj) = self.depo.item(i) {
                if let Some(satir) = obj.downcast_ref::<IslemSatir>() {
                    let anahtar = (satir.pid(), satir.baslangic_zamani());
                    if !guncel_anahtarlar.contains_key(&anahtar) {
                        self.depo.remove(i);
                        silinecek_anahtarlar.push(anahtar);
                    }
                }
            }
        }
        for anahtar in silinecek_anahtarlar {
            self.kimlik_haritasi.remove(&anahtar);
        }

        // Sıralama ve süzgeci nazikçe güncelle
        if let Some(sirala) = self.sirala_model.sorter() {
            sirala.changed(gtk::SorterChange::Different);
        }
        self.filtre.changed(gtk::FilterChange::Different);

        let arka_plan = islemler.len().saturating_sub(uygulama_sayisi);
        let uyg_s = uygulama_sayisi.to_string();
        let ark_s = arka_plan.to_string();
        self.ozet_etiket.set_text(&doldur(
            m.islem_ozet,
            &[("uygulama", &uyg_s), ("arka_plan", &ark_s)],
        ));

        secim_durumunu_yansit(
            &self.secim,
            &self.sonlandir_dugme,
            &self.zorla_dugme,
            &self.engel_etiket,
            &self.devam_eden_hedefler,
            self.mevcut_pid,
            self.mevcut_uid,
            m,
        );
    }
}

impl Sayfa for IslemlerSayfasi {
    fn kimlik(&self) -> &'static str {
        "islemler"
    }

    fn baslik(&self) -> &'static str {
        metin(self.dil).sayfa_islemler
    }

    fn grup(&self) -> SayfaGrubu {
        SayfaGrubu::Programlar
    }

    fn kok(&self) -> gtk::Widget {
        self.kok.clone().upcast()
    }

    fn kenar_gorseli(&self) -> KenarGorsel {
        KenarGorsel::Simge("view-list-symbolic")
    }

    fn baslangic_ozeti(&self) -> &'static str {
        metin(self.dil).kenar_gorev_yoneticisi
    }

    fn olcum_bagimli(&self) -> bool {
        false
    }

    fn goster(&mut self) {
        self.tarayici_etkin.store(true, Ordering::Relaxed);
    }

    fn gizle(&mut self) {
        self.tarayici_etkin.store(false, Ordering::Relaxed);
    }

    fn periyodik_isle(&mut self) -> Option<KenarOzet> {
        let mut son_liste = None;
        while let Ok(liste) = self.tarayici_rx.try_recv() {
            son_liste = Some(liste);
        }
        let islemler = son_liste?;
        let adet = islemler.len();
        if self.tarayici_etkin.load(Ordering::Relaxed) {
            self.guncelle(&islemler);
        }
        let sayi_s = adet.to_string();
        Some(KenarOzet {
            metin: doldur(metin(self.dil).kenar_islem_sayisi, &[("sayi", &sayi_s)]),
            durum: None,
        })
    }

    fn kapat(&mut self) {
        self.tarayici_etkin.store(false, Ordering::Relaxed);
        self.tarayici_durdur.store(true, Ordering::Relaxed);
    }
}

fn secili_hedef(secim: &gtk::SingleSelection) -> Option<HedefIslem> {
    let item = secim.selected_item()?;
    let satir = item.downcast_ref::<IslemSatir>()?;
    Some(HedefIslem {
        pid: satir.pid(),
        baslangic_zamani: satir.baslangic_zamani(),
        uid: satir.uid(),
        comm: satir.comm(),
        ad: satir.ad(),
    })
}

fn secim_durumunu_yansit(
    secim: &gtk::SingleSelection,
    sonlandir_dugme: &gtk::Button,
    zorla_dugme: &gtk::Button,
    engel_etiket: &gtk::Label,
    devam_eden: &Rc<RefCell<HashSet<(u32, u64)>>>,
    mevcut_pid: u32,
    mevcut_uid: u32,
    m: &'static Metin,
) {
    let Some(hedef) = secili_hedef(secim) else {
        sonlandir_dugme.set_sensitive(false);
        zorla_dugme.set_sensitive(false);
        sonlandir_dugme.set_tooltip_text(Some(m.islem_once_sec));
        zorla_dugme.set_tooltip_text(Some(m.islem_once_sec));
        engel_etiket.set_text(m.islem_secim_bekleniyor);
        return;
    };

    if devam_eden
        .borrow()
        .contains(&(hedef.pid, hedef.baslangic_zamani))
    {
        sonlandir_dugme.set_sensitive(false);
        zorla_dugme.set_sensitive(false);
        sonlandir_dugme.set_tooltip_text(Some(m.islem_istek_suruyor));
        zorla_dugme.set_tooltip_text(Some(m.islem_istek_suruyor));
        engel_etiket.set_text(m.islem_istek_suruyor);
        return;
    }

    match sonlandirilabilir_mi(hedef.pid, hedef.uid, mevcut_pid, mevcut_uid) {
        Ok(()) => {
            sonlandir_dugme.set_sensitive(true);
            zorla_dugme.set_sensitive(true);
            sonlandir_dugme.set_tooltip_text(Some(m.islem_ipucu_sigterm));
            zorla_dugme.set_tooltip_text(Some(m.islem_ipucu_sigkill));
            let pid_s = hedef.pid.to_string();
            engel_etiket.set_text(&doldur(
                m.islem_secili_bilgi,
                &[("ad", &hedef.ad), ("pid", &pid_s)],
            ));
        }
        Err(hata) => {
            let neden = hata.mesaj(m);
            sonlandir_dugme.set_sensitive(false);
            zorla_dugme.set_sensitive(false);
            sonlandir_dugme.set_tooltip_text(Some(&neden));
            zorla_dugme.set_tooltip_text(Some(&neden));
            engel_etiket.set_text(&neden);
        }
    }
}

#[derive(Clone)]
struct OnayBaglami {
    pencere: adw::ApplicationWindow,
    demo: bool,
    metinler: &'static Metin,
    bildir: Rc<dyn Fn(&str)>,
    devam_eden: Rc<RefCell<HashSet<(u32, u64)>>>,
    secim: gtk::SingleSelection,
    sonlandir_dugme: gtk::Button,
    zorla_dugme: gtk::Button,
    engel_etiket: gtk::Label,
    mevcut_pid: u32,
    mevcut_uid: u32,
}

fn onay_penceresi_ac(bag: &OnayBaglami, hedef: HedefIslem, sinyal: SonlandirmaSinyali) {
    let m = bag.metinler;
    let anahtar = (hedef.pid, hedef.baslangic_zamani);
    if bag.devam_eden.borrow().contains(&anahtar) {
        (bag.bildir)(m.islem_istek_zaten_suruyor);
        return;
    }

    let pid_s = hedef.pid.to_string();
    let (baslik, aciklama, onay_yazi) = match sinyal {
        SonlandirmaSinyali::Nazik => (
            doldur(
                m.islem_onay_nazik_baslik,
                &[("ad", &hedef.ad), ("pid", &pid_s)],
            ),
            doldur(m.islem_onay_nazik_aciklama, &[("comm", &hedef.comm)]),
            m.islem_dugme_sonlandir,
        ),
        SonlandirmaSinyali::Zorla => (
            doldur(
                m.islem_onay_zorla_baslik,
                &[("ad", &hedef.ad), ("pid", &pid_s)],
            ),
            doldur(m.islem_onay_zorla_aciklama, &[("comm", &hedef.comm)]),
            m.islem_dugme_zorla,
        ),
    };

    // libadwaita 1.1'de AdwMessageDialog yok; gtk::MessageDialog (use_markup=false) kullanılır.
    let dialog = gtk::MessageDialog::builder()
        .transient_for(&bag.pencere)
        .modal(true)
        .message_type(gtk::MessageType::Warning)
        .buttons(gtk::ButtonsType::None)
        .use_markup(false)
        .text(&baslik)
        .secondary_text(&aciklama)
        .build();

    dialog.add_button(m.islem_vazgec, gtk::ResponseType::Cancel);
    let onay_dugme = dialog.add_button(onay_yazi, gtk::ResponseType::Accept);
    onay_dugme.add_css_class("destructive-action");

    let bag_k = bag.clone();
    dialog.connect_response(move |d, yanit| {
        d.close();
        if yanit != gtk::ResponseType::Accept {
            return;
        }
        let m = bag_k.metinler;
        if bag_k.demo {
            (bag_k.bildir)(m.islem_demo_sonlandirma);
            return;
        }
        if !bag_k.devam_eden.borrow_mut().insert(anahtar) {
            (bag_k.bildir)(m.islem_istek_zaten_suruyor);
            return;
        }
        secim_durumunu_yansit(
            &bag_k.secim,
            &bag_k.sonlandir_dugme,
            &bag_k.zorla_dugme,
            &bag_k.engel_etiket,
            &bag_k.devam_eden,
            bag_k.mevcut_pid,
            bag_k.mevcut_uid,
            m,
        );

        let (tx, rx) = mpsc::sync_channel::<Result<(), SonlandirmaHatasi>>(1);
        let pid = hedef.pid;
        let baslangic = hedef.baslangic_zamani;
        let uid = hedef.uid;
        let _ = thread::Builder::new()
            .name("islem-sonlandir".to_owned())
            .spawn(move || {
                let sonuc = sonlandir_islemi(pid, baslangic, uid, sinyal);
                let _ = tx.send(sonuc);
            });

        let ad_k = hedef.ad.clone();
        let bag_donus = bag_k.clone();

        glib::timeout_add_local(Duration::from_millis(50), move || match rx.try_recv() {
            Ok(sonuc) => {
                let m = bag_donus.metinler;
                bag_donus.devam_eden.borrow_mut().remove(&anahtar);
                match sonuc {
                    Ok(()) => {
                        let pid_s = pid.to_string();
                        let sablon = match sinyal {
                            SonlandirmaSinyali::Nazik => m.islem_sonuc_sigterm,
                            SonlandirmaSinyali::Zorla => m.islem_sonuc_sigkill,
                        };
                        (bag_donus.bildir)(&doldur(sablon, &[("ad", &ad_k), ("pid", &pid_s)]));
                    }
                    Err(hata) => (bag_donus.bildir)(&hata.mesaj(m)),
                }
                secim_durumunu_yansit(
                    &bag_donus.secim,
                    &bag_donus.sonlandir_dugme,
                    &bag_donus.zorla_dugme,
                    &bag_donus.engel_etiket,
                    &bag_donus.devam_eden,
                    bag_donus.mevcut_pid,
                    bag_donus.mevcut_uid,
                    m,
                );
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => {
                bag_donus.devam_eden.borrow_mut().remove(&anahtar);
                secim_durumunu_yansit(
                    &bag_donus.secim,
                    &bag_donus.sonlandir_dugme,
                    &bag_donus.zorla_dugme,
                    &bag_donus.engel_etiket,
                    &bag_donus.devam_eden,
                    bag_donus.mevcut_pid,
                    bag_donus.mevcut_uid,
                    bag_donus.metinler,
                );
                glib::ControlFlow::Break
            }
        });
    });

    dialog.present();
}

fn ad_sutunu_kur(baslik: &str) -> gtk::ColumnViewColumn {
    let fabrika = gtk::SignalListItemFactory::new();
    let baglantilar: Rc<RefCell<HashMap<gtk::ListItem, Vec<glib::Binding>>>> =
        Rc::new(RefCell::new(HashMap::new()));

    fabrika.connect_setup(|_, list_item| {
        let Some(list_item) = list_item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let kutu = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        kutu.set_valign(gtk::Align::Center);

        let simge = gtk::Image::new();
        simge.set_pixel_size(18);

        let ad = gtk::Label::new(None);
        ad.set_xalign(0.0);
        ad.set_hexpand(true);
        ad.set_ellipsize(pango::EllipsizeMode::End);

        let grup = gtk::Label::new(None);
        grup.set_ellipsize(pango::EllipsizeMode::End);
        grup.add_css_class("soluk-yazi");

        kutu.append(&simge);
        kutu.append(&ad);
        kutu.append(&grup);
        list_item.set_child(Some(&kutu));
    });

    {
        let bag = baglantilar.clone();
        fabrika.connect_bind(move |_, list_item| {
            let Some(list_item) = list_item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let Some(satir) = list_item.item().and_downcast::<IslemSatir>() else {
                return;
            };
            let Some(kutu) = list_item.child().and_downcast::<gtk::Box>() else {
                return;
            };
            let Some(simge) = kutu.first_child().and_downcast::<gtk::Image>() else {
                return;
            };
            let Some(ad) = simge.next_sibling().and_downcast::<gtk::Label>() else {
                return;
            };
            let Some(grup) = ad.next_sibling().and_downcast::<gtk::Label>() else {
                return;
            };

            let b1 = satir
                .bind_property("simge", &simge, "icon-name")
                .sync_create()
                .build();
            let b2 = satir
                .bind_property("ad", &ad, "label")
                .sync_create()
                .build();
            let b3 = satir
                .bind_property("grup-yazi", &grup, "label")
                .sync_create()
                .build();

            bag.borrow_mut().insert(list_item.clone(), vec![b1, b2, b3]);
        });
    }

    {
        let bag = baglantilar;
        fabrika.connect_unbind(move |_, list_item| {
            if let Some(list_item) = list_item.downcast_ref::<gtk::ListItem>() {
                if let Some(liste) = bag.borrow_mut().remove(list_item) {
                    for b in liste {
                        b.unbind();
                    }
                }
            }
        });
    }

    let sirala = gtk::CustomSorter::new(|a, b| {
        let a = a.downcast_ref::<IslemSatir>().unwrap();
        let b = b.downcast_ref::<IslemSatir>().unwrap();
        a.ad().to_lowercase().cmp(&b.ad().to_lowercase()).into()
    });

    let sutun = gtk::ColumnViewColumn::new(Some(baslik), Some(fabrika));
    sutun.set_fixed_width(SUTUN_AD);
    sutun.set_expand(true);
    sutun.set_resizable(true);
    sutun.set_sorter(Some(&sirala));
    sutun
}

fn metin_sutunu_kur(
    baslik: &str,
    ozellik: &'static str,
    saga_yasla: bool,
    genislik: i32,
    sirala: gtk::CustomSorter,
) -> gtk::ColumnViewColumn {
    let fabrika = gtk::SignalListItemFactory::new();
    let baglantilar: Rc<RefCell<HashMap<gtk::ListItem, glib::Binding>>> =
        Rc::new(RefCell::new(HashMap::new()));

    fabrika.connect_setup(move |_, list_item| {
        let Some(list_item) = list_item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let etiket = gtk::Label::new(None);
        etiket.set_xalign(if saga_yasla { 1.0 } else { 0.0 });
        etiket.set_ellipsize(pango::EllipsizeMode::End);
        if saga_yasla {
            etiket.add_css_class("sayisal");
        }
        list_item.set_child(Some(&etiket));
    });

    {
        let bag = baglantilar.clone();
        fabrika.connect_bind(move |_, list_item| {
            let Some(list_item) = list_item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let Some(satir) = list_item.item().and_downcast::<IslemSatir>() else {
                return;
            };
            let Some(etiket) = list_item.child().and_downcast::<gtk::Label>() else {
                return;
            };
            let b = satir
                .bind_property(ozellik, &etiket, "label")
                .sync_create()
                .build();
            bag.borrow_mut().insert(list_item.clone(), b);
        });
    }

    {
        let bag = baglantilar;
        fabrika.connect_unbind(move |_, list_item| {
            if let Some(list_item) = list_item.downcast_ref::<gtk::ListItem>() {
                if let Some(b) = bag.borrow_mut().remove(list_item) {
                    b.unbind();
                }
            }
        });
    }

    let sutun = gtk::ColumnViewColumn::new(Some(baslik), Some(fabrika));
    sutun.set_fixed_width(genislik);
    sutun.set_resizable(true);
    sutun.set_sorter(Some(&sirala));
    sutun
}

/// İki bileşenli uyarlanır satır: yeterli genişlikte ilk bileşen kalan tüm alanı alır,
/// ikinci bileşen sağ kenarda doğal genişliğinde durur; dar pencerede alt alta akar.
/// `FlowBox` çocuk dolgusu eklemediğinden sayfa kenarlarına tam hizalı kalır.
mod akan_satir {
    use std::cell::Cell;

    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;

    pub(super) struct AkanSatirDuzeni {
        pub(super) ilk_en_az_yatay: Cell<i32>,
        pub(super) yatay_bosluk: Cell<i32>,
        pub(super) dikey_bosluk: Cell<i32>,
    }

    impl Default for AkanSatirDuzeni {
        fn default() -> Self {
            Self {
                ilk_en_az_yatay: Cell::new(160),
                yatay_bosluk: Cell::new(10),
                dikey_bosluk: Cell::new(6),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AkanSatirDuzeni {
        const NAME: &'static str = "SysblackboxAkanSatirDuzeni";
        type Type = super::AkanSatirDuzeni;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for AkanSatirDuzeni {}

    impl LayoutManagerImpl for AkanSatirDuzeni {
        fn request_mode(&self, _widget: &gtk::Widget) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(
            &self,
            widget: &gtk::Widget,
            orientation: gtk::Orientation,
            for_size: i32,
        ) -> (i32, i32, i32, i32) {
            let Some(ilk) = widget.first_child() else {
                return (0, 0, -1, -1);
            };
            let Some(son) = ilk.next_sibling() else {
                return ilk.measure(orientation, for_size);
            };

            let y_bos = self.yatay_bosluk.get();
            let d_bos = self.dikey_bosluk.get();
            let (ilk_min_w, ilk_nat_w, _, _) = ilk.measure(gtk::Orientation::Horizontal, -1);
            let (son_min_w, son_nat_w, _, _) = son.measure(gtk::Orientation::Horizontal, -1);
            let yatay_gerekli = self.ilk_en_az_yatay.get().max(ilk_min_w) + y_bos + son_nat_w;

            match orientation {
                gtk::Orientation::Horizontal => {
                    let min_w = ilk_min_w.max(son_min_w);
                    let nat_w = (ilk_nat_w.max(self.ilk_en_az_yatay.get()) + y_bos + son_nat_w)
                        .max(min_w);
                    (min_w, nat_w, -1, -1)
                }
                gtk::Orientation::Vertical => {
                    let yatay = for_size < 0 || for_size >= yatay_gerekli;
                    if yatay {
                        let son_w = if for_size < 0 {
                            -1
                        } else {
                            son_nat_w.min(for_size)
                        };
                        let ilk_w = if for_size < 0 {
                            -1
                        } else {
                            (for_size - son_w - y_bos).max(ilk_min_w)
                        };
                        let (i_min, i_nat, _, _) = ilk.measure(gtk::Orientation::Vertical, ilk_w);
                        let (s_min, s_nat, _, _) = son.measure(gtk::Orientation::Vertical, son_w);
                        (i_min.max(s_min), i_nat.max(s_nat), -1, -1)
                    } else {
                        let (i_min, i_nat, _, _) =
                            ilk.measure(gtk::Orientation::Vertical, for_size.max(ilk_min_w));
                        let (s_min, s_nat, _, _) =
                            son.measure(gtk::Orientation::Vertical, for_size.max(son_min_w));
                        (i_min + d_bos + s_min, i_nat + d_bos + s_nat, -1, -1)
                    }
                }
                _ => (0, 0, -1, -1),
            }
        }

        fn allocate(&self, widget: &gtk::Widget, width: i32, height: i32, _baseline: i32) {
            if width <= 0 || height <= 0 {
                return;
            }
            let Some(ilk) = widget.first_child() else {
                return;
            };
            let Some(son) = ilk.next_sibling() else {
                if ilk.should_layout() {
                    ilk.size_allocate(&gtk::Allocation::new(0, 0, width, height), -1);
                }
                return;
            };

            let y_bos = self.yatay_bosluk.get();
            let d_bos = self.dikey_bosluk.get();
            let (ilk_min_w, _, _, _) = ilk.measure(gtk::Orientation::Horizontal, -1);
            let (son_min_w, son_nat_w, _, _) = son.measure(gtk::Orientation::Horizontal, -1);
            let yatay_gerekli = self.ilk_en_az_yatay.get().max(ilk_min_w) + y_bos + son_nat_w;

            if width >= yatay_gerekli {
                let son_w = son_nat_w.min(width);
                let ilk_w = (width - son_w - y_bos).max(0);
                if ilk.should_layout() {
                    ilk.size_allocate(&gtk::Allocation::new(0, 0, ilk_w, height), -1);
                }
                if son.should_layout() {
                    son.size_allocate(&gtk::Allocation::new(ilk_w + y_bos, 0, son_w, height), -1);
                }
            } else {
                let (i_min, i_nat, _, _) =
                    ilk.measure(gtk::Orientation::Vertical, width.max(ilk_min_w));
                let (s_min, _, _, _) =
                    son.measure(gtk::Orientation::Vertical, width.max(son_min_w));
                let ilk_h = i_nat.min((height - d_bos - s_min).max(i_min));
                let son_y = ilk_h + d_bos;
                let son_h = (height - son_y).max(s_min);
                if ilk.should_layout() {
                    ilk.size_allocate(&gtk::Allocation::new(0, 0, width, ilk_h), -1);
                }
                if son.should_layout() {
                    son.size_allocate(&gtk::Allocation::new(0, son_y, width, son_h), -1);
                }
            }
        }
    }

    #[derive(Default)]
    pub(super) struct AkanSatir;

    #[glib::object_subclass]
    impl ObjectSubclass for AkanSatir {
        const NAME: &'static str = "SysblackboxAkanSatir";
        type Type = super::AkanSatir;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_layout_manager_type::<super::AkanSatirDuzeni>();
        }
    }

    impl ObjectImpl for AkanSatir {
        fn dispose(&self) {
            while let Some(c) = self.obj().first_child() {
                c.unparent();
            }
        }
    }

    impl WidgetImpl for AkanSatir {}
}

glib::wrapper! {
    struct AkanSatirDuzeni(ObjectSubclass<akan_satir::AkanSatirDuzeni>)
        @extends gtk::LayoutManager;
}

glib::wrapper! {
    struct AkanSatir(ObjectSubclass<akan_satir::AkanSatir>)
        @extends gtk::Widget;
}

impl AkanSatir {
    fn yeni(
        ilk: &impl IsA<gtk::Widget>,
        son: &impl IsA<gtk::Widget>,
        ilk_en_az_yatay: i32,
        yatay_bosluk: i32,
        dikey_bosluk: i32,
    ) -> Self {
        use gtk::subclass::prelude::ObjectSubclassIsExt;
        let satir: Self = glib::Object::new();
        if let Some(duzen) = satir
            .layout_manager()
            .and_downcast::<AkanSatirDuzeni>()
        {
            let imp = duzen.imp();
            imp.ilk_en_az_yatay.set(ilk_en_az_yatay);
            imp.yatay_bosluk.set(yatay_bosluk);
            imp.dikey_bosluk.set(dikey_bosluk);
        }
        ilk.set_parent(&satir);
        son.set_parent(&satir);
        satir
    }
}

/// GTK 4.6'da `ColumnViewColumn`'un ipucu özelliği olmadığından, başlık satırındaki
/// ilgili sütun etiketini ve üst başlık düğmesini güvenli biçimde bulup ipucu ekler.
///
/// Yalnız ilk üst çocuk (başlık çubuğu) taranır; bulunamazsa hiçbir şey yapmaz.
fn sutun_basligina_ipucu_bagla(tablo: &gtk::ColumnView, baslik: &str, ipucu: &str) {
    let Some(baslik_cubugu) = tablo.first_child() else {
        return;
    };
    let mut kuyruk: Vec<(gtk::Widget, usize)> = vec![(baslik_cubugu.clone(), 0)];
    let mut gezilen = 0_usize;

    while let Some((w, derinlik)) = kuyruk.pop() {
        gezilen += 1;
        if gezilen > 128 || derinlik > 6 {
            continue;
        }
        if let Some(etiket) = w.downcast_ref::<gtk::Label>() {
            if etiket.text().as_str() == baslik {
                etiket.set_tooltip_text(Some(ipucu));
                if let Some(ebeveyn) = etiket.parent() {
                    if ebeveyn != baslik_cubugu {
                        ebeveyn.set_tooltip_text(Some(ipucu));
                        if let Some(ust) = ebeveyn.parent() {
                            if ust != baslik_cubugu && ust.downcast_ref::<gtk::ColumnView>().is_none() {
                                ust.set_tooltip_text(Some(ipucu));
                            }
                        }
                    }
                }
                return;
            }
        }
        let mut cocuk = w.first_child();
        while let Some(c) = cocuk {
            kuyruk.push((c.clone(), derinlik + 1));
            cocuk = c.next_sibling();
        }
    }
}

fn bekleme_karsilastir(a: &IslemSatir, b: &IslemSatir) -> std::cmp::Ordering {
    a.bekleme_ms_sn().total_cmp(&b.bekleme_ms_sn())
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::islem::IslemBilgisi;

    fn ornek_islem(pid: u32, cpu_yuzde: f32, bekleme_ms_sn: Option<f64>) -> PencereIslem {
        PencereIslem {
            bilgi: IslemBilgisi {
                pid,
                baslangic_zamani: 100,
                uid: 1000,
                kullanici: "kullanici".to_owned(),
                comm: "ornek".to_owned(),
                ad: "Örnek".to_owned(),
                simge: None,
                uygulama_mi: false,
                cpu_yuzde,
                ram_bayt: 1024,
                disk_okuma_bayt_sn: None,
                disk_yazma_bayt_sn: None,
            },
            bekleme_ms_sn,
        }
    }

    #[test]
    fn islem_satir_bekleme_some_ve_none_kurulur_ve_siralanir() {
        let yok = IslemSatir::yeni(&ornek_islem(1, 0.1, None), Dil::Tr);
        let sifir = IslemSatir::yeni(&ornek_islem(2, 1.0, Some(0.0)), Dil::Tr);
        let dolu = IslemSatir::yeni(&ornek_islem(3, 5.0, Some(12.5)), Dil::En);

        assert_eq!(yok.bekleme_ms_sn(), BEKLEME_YOK);
        assert_eq!(yok.bekleme_yazi(), "–");
        assert_eq!(sifir.bekleme_ms_sn(), 0.0);
        assert_eq!(sifir.bekleme_yazi(), "0,0 ms/sn");
        assert_eq!(dolu.bekleme_ms_sn(), 12.5);
        assert_eq!(dolu.bekleme_yazi(), "12.5 ms/s");

        assert_eq!(bekleme_karsilastir(&yok, &sifir), std::cmp::Ordering::Less);
        assert_eq!(bekleme_karsilastir(&sifir, &dolu), std::cmp::Ordering::Less);
        assert_eq!(bekleme_karsilastir(&yok, &dolu), std::cmp::Ordering::Less);
    }

    #[test]
    fn islem_satir_nan_ve_sonsuz_degerlerde_paniklemez() {
        let satir = IslemSatir::yeni(&ornek_islem(10, f32::NAN, Some(f64::NEG_INFINITY)), Dil::Tr);
        assert_eq!(satir.cpu_yuzde(), 0.0);
        assert_eq!(satir.bekleme_ms_sn(), BEKLEME_YOK);
        assert_eq!(satir.bekleme_yazi(), "–");

        satir.guncelle(&ornek_islem(10, f32::INFINITY, Some(f64::NAN)), Dil::Tr);
        assert_eq!(satir.cpu_yuzde(), 0.0);
        assert_eq!(satir.bekleme_ms_sn(), BEKLEME_YOK);
        assert_eq!(satir.bekleme_yazi(), "–");

        satir.guncelle(&ornek_islem(10, f32::NEG_INFINITY, Some(f64::INFINITY)), Dil::En);
        assert_eq!(satir.cpu_yuzde(), 0.0);
        assert_eq!(satir.bekleme_ms_sn(), BEKLEME_YOK);
        assert_eq!(satir.bekleme_yazi(), "–");
    }
}
