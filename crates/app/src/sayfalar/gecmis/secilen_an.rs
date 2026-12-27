//! Geçmiş sayfasının altındaki "Seçilen an" kartı:
//! tarih ve saat, ölçüm değerleri, o an için teşhis (`ozet.rs` yardımcılarıyla)
//! ve en yakın program listesi.

use std::rc::Rc;

use adw::prelude::*;
use gtk::pango;

use ortak::ayar::Ayar;
use ortak::kayit::Kayit;
use ortak::metin::{doldur, metin, Dil, Metin};
use ortak::teshis::ros::RosOlayi;
use ortak::teshis::{Onem, Sonuc};

use crate::bicim::{bayt, hiz, sicaklik, sure, yuzde_ondalik, yuzde_tam};
use crate::kara_kutu::{
    bellek_yuzde, secilen_an_teshisi, yakin_programlar, AnTeshisi, SecimSonucu, ZamanKaydi,
};
use crate::robotik_durum::{
    ana_uyan_ros_olaylari, eslik_kanit_metni, eslik_turu_cumlesi, hz_bicimle,
};
use crate::sayfalar::cpu::fan_devir_bicimle;
use crate::sayfalar::gecmis::bicimle::{
    ag_baslik_yazi, saat_dakika_saniye_bicimle, tam_zaman_bicimle,
};
use crate::sayfalar::ozet::{hedef_sayfa, hedef_sayfa_basligi, kanit_metni, tur_cumlesi};
use crate::sayfalar::{kart_kutusu, AnahtarDegerSatir};

pub struct SecilenAnKarti {
    pub kok: gtk::Box,
    zaman_etiket: gtk::Label,
    bosluk_etiket: gtk::Label,
    icerik_kutu: gtk::Box,
    // Değer satırları
    cpu_satir: AnahtarDegerSatir,
    gpu_satirlar_kutu: gtk::Box,
    bellek_satir: AnahtarDegerSatir,
    takas_satir: AnahtarDegerSatir,
    sicaklik_satir: AnahtarDegerSatir,
    disk_satir: AnahtarDegerSatir,
    ag_satir: AnahtarDegerSatir,
    fan_satir: AnahtarDegerSatir,
    // Teşhis bölümü
    teshis_durum_etiket: gtk::Label,
    teshis_liste: gtk::Box,
    // Programlar bölümü
    program_bilgi_etiket: gtk::Label,
    program_liste: gtk::Box,
    // Robot bölümü (kayıtlarda ROS varsa görünür)
    robot_bolum: gtk::Box,
    robot_dusus_yok: gtk::Label,
    robot_olay_liste: gtk::Box,
    robot_kaybolan_kutu: gtk::Box,
    robot_kaybolan_liste: gtk::Box,
    dil: Dil,
    git: Rc<dyn Fn(&str)>,
}

impl SecilenAnKarti {
    pub fn yeni(dil: Dil, git: Rc<dyn Fn(&str)>) -> Self {
        let m = metin(dil);
        let kok = kart_kutusu(None);
        kok.set_visible(false);

        let ust = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let baslik = gtk::Label::new(None);
        baslik.set_text(m.gecmis_secilen_baslik);
        baslik.set_xalign(0.0);
        baslik.set_hexpand(true);
        baslik.add_css_class("kart-baslik");

        let zaman_etiket = gtk::Label::new(None);
        zaman_etiket.set_text("");
        zaman_etiket.set_xalign(1.0);
        zaman_etiket.add_css_class("sayisal");
        zaman_etiket.add_css_class("kenar-baslik");

        ust.append(&baslik);
        ust.append(&zaman_etiket);
        kok.append(&ust);

        let bosluk_etiket = gtk::Label::new(None);
        bosluk_etiket.set_text(m.gecmis_bosluk_uyari);
        bosluk_etiket.set_xalign(0.0);
        bosluk_etiket.set_wrap(true);
        bosluk_etiket.add_css_class("soluk-yazi");
        bosluk_etiket.set_visible(false);
        kok.append(&bosluk_etiket);

        let icerik_kutu = gtk::Box::new(gtk::Orientation::Vertical, 10);

        let cpu_satir = AnahtarDegerSatir::yeni(m.sayfa_cpu);
        let gpu_satirlar_kutu = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let bellek_satir = AnahtarDegerSatir::yeni(m.sayfa_bellek);
        let takas_satir = AnahtarDegerSatir::yeni(m.gecmis_an_takas);
        let sicaklik_satir = AnahtarDegerSatir::yeni(m.gecmis_grafik_sicaklik);
        let disk_satir = AnahtarDegerSatir::yeni(m.sayfa_disk);
        let ag_satir = AnahtarDegerSatir::yeni(m.sayfa_ag);
        let fan_satir = AnahtarDegerSatir::yeni(m.gecmis_an_fan);

        icerik_kutu.append(&cpu_satir.kutu);
        icerik_kutu.append(&gpu_satirlar_kutu);
        icerik_kutu.append(&bellek_satir.kutu);
        icerik_kutu.append(&takas_satir.kutu);
        icerik_kutu.append(&sicaklik_satir.kutu);
        icerik_kutu.append(&disk_satir.kutu);
        icerik_kutu.append(&ag_satir.kutu);
        icerik_kutu.append(&fan_satir.kutu);

        icerik_kutu.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

        // Teşhis bölümü
        let teshis_baslik = gtk::Label::new(None);
        teshis_baslik.set_text(m.gecmis_an_teshis_baslik);
        teshis_baslik.set_xalign(0.0);
        teshis_baslik.add_css_class("kart-baslik");
        icerik_kutu.append(&teshis_baslik);

        let teshis_durum_etiket = gtk::Label::new(None);
        teshis_durum_etiket.set_xalign(0.0);
        teshis_durum_etiket.set_wrap(true);
        teshis_durum_etiket.add_css_class("soluk-yazi");
        icerik_kutu.append(&teshis_durum_etiket);

        let teshis_liste = gtk::Box::new(gtk::Orientation::Vertical, 8);
        icerik_kutu.append(&teshis_liste);

        icerik_kutu.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

        // Öne çıkan programlar bölümü
        let prog_ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let prog_baslik = gtk::Label::new(None);
        prog_baslik.set_text(m.gecmis_an_programlar_baslik);
        prog_baslik.set_xalign(0.0);
        prog_baslik.set_hexpand(true);
        prog_baslik.add_css_class("kart-baslik");
        prog_ust.append(&prog_baslik);
        icerik_kutu.append(&prog_ust);

        let program_bilgi_etiket = gtk::Label::new(None);
        program_bilgi_etiket.set_xalign(0.0);
        program_bilgi_etiket.set_wrap(true);
        program_bilgi_etiket.add_css_class("soluk-yazi");
        icerik_kutu.append(&program_bilgi_etiket);

        let program_liste = gtk::Box::new(gtk::Orientation::Vertical, 6);
        icerik_kutu.append(&program_liste);

        // Robot bölümü (kayıtlarda `ros` varsa görünür)
        let robot_bolum = gtk::Box::new(gtk::Orientation::Vertical, 8);
        robot_bolum.set_visible(false);
        robot_bolum.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

        let robot_baslik = gtk::Label::new(None);
        robot_baslik.set_text(m.gecmis_robot_baslik);
        robot_baslik.set_xalign(0.0);
        robot_baslik.add_css_class("kart-baslik");
        robot_bolum.append(&robot_baslik);

        let robot_dusus_yok = gtk::Label::new(None);
        robot_dusus_yok.set_text(m.gecmis_robot_dusus_yok);
        robot_dusus_yok.set_xalign(0.0);
        robot_dusus_yok.set_wrap(true);
        robot_dusus_yok.add_css_class("soluk-yazi");
        robot_bolum.append(&robot_dusus_yok);

        let robot_olay_liste = gtk::Box::new(gtk::Orientation::Vertical, 8);
        robot_bolum.append(&robot_olay_liste);

        let robot_kaybolan_kutu = gtk::Box::new(gtk::Orientation::Vertical, 4);
        robot_kaybolan_kutu.set_visible(false);
        let kaybolan_baslik = gtk::Label::new(None);
        kaybolan_baslik.set_text(m.gecmis_robot_kaybolan_baslik);
        kaybolan_baslik.set_xalign(0.0);
        kaybolan_baslik.add_css_class("kenar-baslik");
        let robot_kaybolan_liste = gtk::Box::new(gtk::Orientation::Vertical, 4);
        robot_kaybolan_kutu.append(&kaybolan_baslik);
        robot_kaybolan_kutu.append(&robot_kaybolan_liste);
        robot_bolum.append(&robot_kaybolan_kutu);

        let robot_nedensellik = gtk::Label::new(None);
        robot_nedensellik.set_text(m.gecmis_robot_nedensellik_not);
        robot_nedensellik.set_xalign(0.0);
        robot_nedensellik.set_wrap(true);
        robot_nedensellik.add_css_class("soluk-yazi");
        robot_bolum.append(&robot_nedensellik);

        icerik_kutu.append(&robot_bolum);

        kok.append(&icerik_kutu);

        Self {
            kok,
            zaman_etiket,
            bosluk_etiket,
            icerik_kutu,
            cpu_satir,
            gpu_satirlar_kutu,
            bellek_satir,
            takas_satir,
            sicaklik_satir,
            disk_satir,
            ag_satir,
            fan_satir,
            teshis_durum_etiket,
            teshis_liste,
            program_bilgi_etiket,
            program_liste,
            robot_bolum,
            robot_dusus_yok,
            robot_olay_liste,
            robot_kaybolan_kutu,
            robot_kaybolan_liste,
            dil,
            git,
        }
    }

    pub fn gizle(&self) {
        self.kok.set_visible(false);
    }

    pub fn guncelle(
        &self,
        kayitlar: &[ZamanKaydi],
        secilen_ms: Option<u64>,
        secim_sonucu: Option<SecimSonucu>,
        ros_var: bool,
        ros_olaylari: &[RosOlayi],
        ayar: &Ayar,
    ) {
        let Some(ms) = secilen_ms else {
            self.kok.set_visible(false);
            return;
        };

        let m = metin(self.dil);
        self.kok.set_visible(true);

        let Some(SecimSonucu::Kayit(indeks)) = secim_sonucu else {
            self.zaman_etiket.set_text(&tam_zaman_bicimle(ms, self.dil, m));
            self.bosluk_etiket.set_visible(true);
            self.icerik_kutu.set_visible(false);
            return;
        };

        let Some(zk) = kayitlar.get(indeks) else {
            self.zaman_etiket.set_text(&tam_zaman_bicimle(ms, self.dil, m));
            self.bosluk_etiket.set_visible(true);
            self.icerik_kutu.set_visible(false);
            return;
        };

        let k = &zk.kayit;
        self.zaman_etiket
            .set_text(&tam_zaman_bicimle(k.zaman_ms, self.dil, m));
        self.bosluk_etiket.set_visible(false);
        self.icerik_kutu.set_visible(true);

        self.degerleri_guncelle(k, m);
        self.teshisi_guncelle(kayitlar, indeks, k, ayar, m);
        self.programlari_guncelle(kayitlar, indeks, ayar, m);
        self.robot_guncelle(k, ros_var, ros_olaylari, m);
    }

    fn degerleri_guncelle(&self, k: &Kayit, m: &'static Metin) {
        let dil = self.dil;

        match k.cpu {
            Some(c) => self.cpu_satir.ayarla(&deger_yuzde_yazi(c.ort, c.tepe, dil, m)),
            None => self.cpu_satir.gizle(),
        }

        kutuyu_temizle(&self.gpu_satirlar_kutu);
        let coklu_gpu = k.gpular.len() > 1;
        let mut gpu_eklendi = false;
        for (i, g) in k.gpular.iter().enumerate() {
            let mut parcalar = Vec::new();
            if let Some(u) = g.kullanim {
                parcalar.push(yuzde_tam(u.ort as f32, dil));
            }
            if let Some(v) = g.vram {
                parcalar.push(bayt(v.ort.max(0.0) as u64, dil));
            }
            if let Some(w) = g.guc_w {
                parcalar.push(crate::bicim::watt(w.ort as f32, dil));
            }
            if parcalar.is_empty() {
                continue;
            }
            let baslik = if coklu_gpu {
                if g.ad.trim().is_empty() {
                    format!("{} {}", m.sayfa_gpu, i + 1)
                } else {
                    g.ad.clone()
                }
            } else {
                m.sayfa_gpu.to_owned()
            };
            let satir = AnahtarDegerSatir::yeni(&baslik);
            satir.ayarla(&parcalar.join(" · "));
            self.gpu_satirlar_kutu.append(&satir.kutu);
            gpu_eklendi = true;
        }
        self.gpu_satirlar_kutu.set_visible(gpu_eklendi);

        match (k.ram, k.ram_toplam) {
            (Some(r), t) if t > 0 => {
                let y = bellek_yuzde(k)
                    .map(|d| yuzde_tam(d.ort as f32, dil))
                    .unwrap_or_default();
                let metin_s = format!(
                    "{} / {} ({y})",
                    bayt(r.ort.max(0.0) as u64, dil),
                    bayt(t, dil)
                );
                self.bellek_satir.ayarla(&metin_s);
            }
            (Some(r), _) => self.bellek_satir.ayarla(&bayt(r.ort.max(0.0) as u64, dil)),
            _ => self.bellek_satir.gizle(),
        }

        match k.takas {
            Some(t) if t.ort > 0.0 || t.tepe > 0.0 => {
                let mut metin_s = bayt(t.ort.max(0.0) as u64, dil);
                let giris = k.takas_giris_sn.map(|d| d.ort.max(0.0)).unwrap_or(0.0);
                let cikis = k.takas_cikis_sn.map(|d| d.ort.max(0.0)).unwrap_or(0.0);
                if giris + cikis > 0.0 {
                    metin_s.push_str(" · ");
                    metin_s.push_str(&hiz((giris + cikis) as u64, dil));
                }
                self.takas_satir.ayarla(&metin_s);
            }
            _ => self.takas_satir.gizle(),
        }

        let mut sicakliklar = Vec::new();
        if let Some(c) = k.cpu_sicaklik_c {
            sicakliklar.push(format!("CPU {}", sicaklik(c.tepe as f32)));
        }
        for (i, g) in k.gpular.iter().enumerate() {
            if let Some(c) = g.sicaklik_c {
                let etiket = if coklu_gpu {
                    let temiz = g.ad.trim();
                    if temiz.is_empty() {
                        format!("GPU {}", i + 1)
                    } else {
                        temiz.to_owned()
                    }
                } else {
                    "GPU".to_owned()
                };
                sicakliklar.push(format!("{etiket} {}", sicaklik(c.tepe as f32)));
            }
        }
        if sicakliklar.is_empty() {
            self.sicaklik_satir.gizle();
        } else {
            self.sicaklik_satir.ayarla(&sicakliklar.join(" · "));
        }

        if k.disk_okuma_sn.is_some() || k.disk_yazma_sn.is_some() {
            let okuma = k
                .disk_okuma_sn
                .map(|d| hiz(d.ort.max(0.0) as u64, dil))
                .unwrap_or_else(|| "—".to_owned());
            let yazma = k
                .disk_yazma_sn
                .map(|d| hiz(d.ort.max(0.0) as u64, dil))
                .unwrap_or_else(|| "—".to_owned());
            self.disk_satir.ayarla(&doldur(
                m.gecmis_an_okuma_yazma,
                &[("okuma", &okuma), ("yazma", &yazma)],
            ));
        } else {
            self.disk_satir.gizle();
        }

        if k.ag_indirme_sn.is_some() || k.ag_yukleme_sn.is_some() {
            self.ag_satir.ayarla(&ag_baslik_yazi(k, dil));
        } else {
            self.ag_satir.gizle();
        }

        match k.fan_devir {
            Some(f) if f.ort.is_finite() => {
                let devir = f.ort.round().max(0.0) as u32;
                self.fan_satir.ayarla(&fan_devir_bicimle(devir, m));
            }
            _ => self.fan_satir.gizle(),
        }
    }

    fn teshisi_guncelle(
        &self,
        kayitlar: &[ZamanKaydi],
        indeks: usize,
        k: &Kayit,
        ayar: &Ayar,
        m: &'static Metin,
    ) {
        kutuyu_temizle(&self.teshis_liste);

        match secilen_an_teshisi(kayitlar, indeks, ayar) {
            AnTeshisi::YetersizKayit => {
                self.teshis_durum_etiket.set_text(m.gecmis_an_yetersiz_kayit);
                self.teshis_durum_etiket.set_visible(true);
                self.teshis_liste.set_visible(false);
            }
            AnTeshisi::NedenYok => {
                self.teshis_durum_etiket.set_text(m.gecmis_an_neden_yok);
                self.teshis_durum_etiket.set_visible(true);
                self.teshis_liste.set_visible(false);
            }
            AnTeshisi::Sonuclar(sonuclar) => {
                self.teshis_durum_etiket.set_visible(false);
                self.teshis_liste.set_visible(true);
                for s in sonuclar.iter().take(3) {
                    let satir = self.neden_satiri_kur(s, k, m);
                    self.teshis_liste.append(&satir);
                }
            }
        }
    }

    fn neden_satiri_kur(&self, sonuc: &Sonuc, k: &Kayit, m: &'static Metin) -> gtk::Box {
        let kart_adi = if k.gpular.len() > 1 {
            sonuc.gpu.map(|i| {
                k.gpular
                    .get(i)
                    .map(|g| g.ad.trim())
                    .filter(|ad| !ad.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("GPU {}", i + 1))
            })
        } else {
            None
        };

        let cumle = tur_cumlesi(
            sonuc.tur,
            sonuc.program.as_deref(),
            kart_adi.as_deref(),
            m,
        );
        let kanit = kanit_metni(sonuc, self.dil, m);
        let hedef = hedef_sayfa(sonuc);
        let hedef_baslik = hedef_sayfa_basligi(hedef, m);

        let satir = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        satir.add_css_class("neden-satir");
        satir.set_valign(gtk::Align::Center);

        let (onem_yazi, onem_sinif) = match sonuc.onem {
            Onem::Bilgi => (m.ozet_onem_bilgi, "durum-bilgi"),
            Onem::Uyari => (m.ozet_onem_uyari, "durum-uyari"),
            Onem::Kritik => (m.ozet_onem_kritik, "durum-kritik"),
        };
        let rozet = gtk::Label::new(None);
        rozet.set_text(onem_yazi);
        rozet.set_valign(gtk::Align::Center);
        rozet.add_css_class("durum-rozet");
        rozet.add_css_class(onem_sinif);

        let metin_kutu = gtk::Box::new(gtk::Orientation::Vertical, 2);
        metin_kutu.set_hexpand(true);

        let cumle_etiket = gtk::Label::new(None);
        cumle_etiket.set_text(&cumle);
        cumle_etiket.set_xalign(0.0);
        cumle_etiket.set_wrap(true);
        cumle_etiket.add_css_class("kenar-baslik");

        let kanit_etiket = gtk::Label::new(None);
        kanit_etiket.set_text(&kanit);
        kanit_etiket.set_xalign(0.0);
        kanit_etiket.set_wrap(true);
        kanit_etiket.add_css_class("soluk-yazi");
        kanit_etiket.add_css_class("sayisal");

        metin_kutu.append(&cumle_etiket);
        metin_kutu.append(&kanit_etiket);

        let dugme = gtk::Button::with_label(hedef_baslik);
        dugme.set_valign(gtk::Align::Center);
        let git_k = self.git.clone();
        dugme.connect_clicked(move |_| {
            git_k(hedef);
        });

        satir.append(&rozet);
        satir.append(&metin_kutu);
        satir.append(&dugme);
        satir
    }

    fn programlari_guncelle(
        &self,
        kayitlar: &[ZamanKaydi],
        indeks: usize,
        ayar: &Ayar,
        m: &'static Metin,
    ) {
        kutuyu_temizle(&self.program_liste);

        let Some(yakin) = yakin_programlar(kayitlar, indeks, &ayar.kara_kutu) else {
            self.program_bilgi_etiket.set_text(m.gecmis_an_program_yok);
            self.program_liste.set_visible(false);
            return;
        };

        let saat = saat_dakika_saniye_bicimle(yakin.zaman_ms);
        self.program_bilgi_etiket
            .set_text(&doldur(m.gecmis_an_programlar_saat, &[("saat", &saat)]));
        self.program_liste.set_visible(true);

        let sirali = ortak::kayit::one_cikanlar(yakin.programlar);
        for p in sirali.into_iter().take(10) {
            let satir = gtk::Box::new(gtk::Orientation::Horizontal, 10);

            let ad = gtk::Label::new(None);
            ad.set_text(if p.ad.trim().is_empty() {
                m.gpu_bilinmeyen_islem
            } else {
                &p.ad
            });
            ad.set_xalign(0.0);
            ad.set_hexpand(true);
            ad.set_ellipsize(pango::EllipsizeMode::End);

            let cpu = gtk::Label::new(None);
            cpu.set_text(&yuzde_ondalik(p.cpu.ort as f32, self.dil));
            cpu.set_xalign(1.0);
            cpu.add_css_class("sayisal");

            let ram = gtk::Label::new(None);
            ram.set_text(&bayt(p.ram.ort.max(0.0) as u64, self.dil));
            ram.set_xalign(1.0);
            ram.add_css_class("soluk-yazi");
            ram.add_css_class("sayisal");

            satir.append(&ad);
            satir.append(&cpu);
            satir.append(&ram);
            self.program_liste.append(&satir);
        }
    }

    fn robot_guncelle(
        &self,
        k: &Kayit,
        ros_var: bool,
        ros_olaylari: &[RosOlayi],
        m: &'static Metin,
    ) {
        if !ros_var {
            self.robot_bolum.set_visible(false);
            return;
        }
        self.robot_bolum.set_visible(true);
        kutuyu_temizle(&self.robot_olay_liste);
        kutuyu_temizle(&self.robot_kaybolan_liste);

        let uyan = ana_uyan_ros_olaylari(ros_olaylari, k);
        self.robot_dusus_yok.set_visible(uyan.is_empty());
        self.robot_olay_liste.set_visible(!uyan.is_empty());

        for olay in uyan {
            let kutu = gtk::Box::new(gtk::Orientation::Vertical, 4);
            kutu.add_css_class("neden-satir");

            let sure_sn = olay
                .dusus
                .bitis_ms
                .saturating_sub(olay.dusus.baslangic_ms)
                / 1000;
            let baslik = gtk::Label::new(None);
            baslik.set_text(&doldur(
                m.gecmis_robot_dusus_satir,
                &[
                    ("topic", &olay.dusus.topic),
                    ("beklenen", &hz_bicimle(olay.dusus.beklenen_hz, self.dil)),
                    ("en_dusuk", &hz_bicimle(olay.dusus.en_dusuk_hz, self.dil)),
                    ("sure", &sure(sure_sn.max(1), self.dil)),
                ],
            ));
            baslik.set_xalign(0.0);
            baslik.set_wrap(true);
            baslik.add_css_class("kenar-baslik");
            baslik.add_css_class("sayisal");
            kutu.append(&baslik);

            let eslik_baslik = gtk::Label::new(None);
            eslik_baslik.set_text(m.gecmis_robot_eslik_baslik);
            eslik_baslik.set_xalign(0.0);
            eslik_baslik.add_css_class("soluk-yazi");
            kutu.append(&eslik_baslik);

            if olay.eslik_edenler.is_empty() {
                let yok = gtk::Label::new(None);
                yok.set_text(m.gecmis_robot_eslik_yok);
                yok.set_xalign(0.0);
                yok.set_wrap(true);
                yok.add_css_class("soluk-yazi");
                kutu.append(&yok);
            } else {
                for e in &olay.eslik_edenler {
                    let mut satir_metin = eslik_turu_cumlesi(e.tur, e.program.as_deref(), m);
                    let kanit = eslik_kanit_metni(e, self.dil, m);
                    if !kanit.is_empty() {
                        satir_metin.push_str(" — ");
                        satir_metin.push_str(&kanit);
                    }
                    if e.onceden_de_vardi {
                        satir_metin.push_str(" (");
                        satir_metin.push_str(m.gecmis_robot_onceden_vardi);
                        satir_metin.push(')');
                    }
                    let etiket = gtk::Label::new(None);
                    etiket.set_text(&satir_metin);
                    etiket.set_xalign(0.0);
                    etiket.set_wrap(true);
                    etiket.add_css_class("sayisal");
                    kutu.append(&etiket);
                }
            }

            self.robot_olay_liste.append(&kutu);
        }

        if let Some(ros) = k.ros.as_ref().filter(|r| !r.kaybolanlar.is_empty()) {
            self.robot_kaybolan_kutu.set_visible(true);
            for d in &ros.kaybolanlar {
                let satir = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                let ad = gtk::Label::new(None);
                ad.set_text(&d.ad);
                ad.set_xalign(0.0);
                ad.set_hexpand(true);
                ad.set_ellipsize(pango::EllipsizeMode::End);

                let saat = gtk::Label::new(None);
                saat.set_text(&saat_dakika_saniye_bicimle(d.son_gorulme_ms));
                saat.set_xalign(1.0);
                saat.add_css_class("soluk-yazi");
                saat.add_css_class("sayisal");

                satir.append(&ad);
                satir.append(&saat);
                self.robot_kaybolan_liste.append(&satir);
            }
        } else {
            self.robot_kaybolan_kutu.set_visible(false);
        }
    }
}

fn deger_yuzde_yazi(ort: f64, tepe: f64, dil: Dil, m: &'static Metin) -> String {
    if (tepe - ort).abs() >= 1.0 {
        let o = yuzde_tam(ort as f32, dil);
        let t = yuzde_tam(tepe as f32, dil);
        doldur(m.gecmis_ort_tepe, &[("ort", &o), ("tepe", &t)])
    } else {
        yuzde_tam(ort as f32, dil)
    }
}

fn kutuyu_temizle(kutu: &gtk::Box) {
    while let Some(c) = kutu.first_child() {
        kutu.remove(&c);
    }
}
