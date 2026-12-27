//! Ekran kartı sayfası: NVIDIA, AMD ve Intel kartlarını alt alta gösterir.
//!
//! `None` alanlar gizlenir; bütün alanları gizli kartlar da gizlenir; aynı bilgi
//! iki kez gösterilmez. Kart kimliği PCI adresidir (yoksa sıra+ad), bu yüzden kart
//! gelip gidince grafik geçmişi karışmaz.

mod kart;
pub mod mantik;

use gtk::prelude::*;

use ortak::ayar::Ayar;
use ortak::metin::metin;
use ortak::olcum::{Gpu, GpuEki, Olcum, TamSatir};

use crate::gecmis::EN_COK_GPU;
use crate::grafik::{cizgi_grafik_ciz, CizgiGrafikAyar};
use crate::renk::RenkPaleti;
use crate::sayfalar::{
    sayfa_sarici, CizimBaglami, KenarGorsel, KenarOzet, Sayfa, SayfaGrubu,
};
use crate::veri::{gpu_eklerini_esle, gpu_kimligi};

use self::kart::GpuGorunumu;
use self::mantik::kenar_ozeti_hesapla;

pub struct GpuSayfasi {
    pub kok: gtk::ScrolledWindow,
    bos_durum: adw::StatusPage,
    liste_kutu: gtk::Box,
    gpu_kimlikleri: Vec<String>,
    gpu_gorunumleri: Vec<GpuGorunumu>,
    baglam: CizimBaglami,
    gecmis_sn: u64,
}

impl GpuSayfasi {
    pub fn yeni(baglam: CizimBaglami, ayar: &Ayar) -> Self {
        let m = metin(baglam.dil);
        let icerik = gtk::Box::new(gtk::Orientation::Vertical, 20);

        let bos_durum = adw::StatusPage::builder()
            .icon_name("video-display-symbolic")
            .title(m.gpu_surucu_yok_baslik)
            .description(m.gpu_surucu_yok_aciklama)
            .vexpand(true)
            .build();

        let liste_kutu = gtk::Box::new(gtk::Orientation::Vertical, 24);
        liste_kutu.set_visible(false);

        icerik.append(&bos_durum);
        icerik.append(&liste_kutu);

        let kok = sayfa_sarici(&icerik);

        Self {
            kok,
            bos_durum,
            liste_kutu,
            gpu_kimlikleri: Vec::new(),
            gpu_gorunumleri: Vec::new(),
            baglam,
            gecmis_sn: ayar.gecmis_sn,
        }
    }

    pub fn guncelle_eklerle(&mut self, gpular: &[Gpu], ham_ekler: &[GpuEki], ayar: &Ayar) {
        let adet = gpular.len().min(EN_COK_GPU);
        if adet == 0 {
            self.bos_durum.set_visible(true);
            self.liste_kutu.set_visible(false);
            return;
        }

        self.bos_durum.set_visible(false);
        self.liste_kutu.set_visible(true);

        let gpular_dilim = &gpular[..adet];
        let ekler = gpu_eklerini_esle(gpular_dilim, ham_ekler);
        let yeni_kimlikler: Vec<String> = gpular_dilim
            .iter()
            .zip(&ekler)
            .enumerate()
            .map(|(i, (g, e))| gpu_kimligi(i, g, e))
            .collect();
        if self.gpu_kimlikleri != yeni_kimlikler {
            self.gorunimleri_kur(&yeni_kimlikler);
        }

        let coklu = adet > 1;
        let dil = self.baglam.dil;
        for (indeks, (gorunum, (gpu, ek))) in self
            .gpu_gorunumleri
            .iter_mut()
            .zip(gpular_dilim.iter().zip(&ekler))
            .enumerate()
        {
            gorunum.guncelle(indeks, coklu, gpu, ek, ayar, dil);
        }

        self.grafikleri_ciz();
    }

    fn gorunimleri_kur(&mut self, kimlikler: &[String]) {
        while let Some(cocuk) = self.liste_kutu.first_child() {
            self.liste_kutu.remove(&cocuk);
        }
        self.gpu_gorunumleri.clear();
        self.gpu_kimlikleri = kimlikler.to_vec();

        for kimlik in kimlikler {
            let (bolum, gorunum) =
                GpuGorunumu::yeni(kimlik.clone(), &self.baglam, self.gecmis_sn);
            self.liste_kutu.append(&bolum);
            self.gpu_gorunumleri.push(gorunum);
        }
    }

    pub fn temizle(&mut self) {
        for g in &mut self.gpu_gorunumleri {
            g.temizle();
        }
        self.grafikleri_ciz();
    }

    pub fn grafikleri_ciz(&self) {
        for g in &self.gpu_gorunumleri {
            g.grafikleri_ciz();
        }
    }
}

impl Sayfa for GpuSayfasi {
    fn kimlik(&self) -> &'static str {
        "gpu"
    }

    fn baslik(&self) -> &'static str {
        metin(self.baglam.dil).sayfa_gpu
    }

    fn grup(&self) -> SayfaGrubu {
        SayfaGrubu::Donanim
    }

    fn kullanilabilir(&self, son_olcum: Option<&Olcum>) -> bool {
        // Ölçüm henüz gelmediyse veya bağlantı koptuğunda satır titremesin;
        // ölçüm geldiğinde hiç GPU yoksa gizlenir.
        son_olcum.is_none_or(|o| !o.gpular.is_empty())
    }

    fn kok(&self) -> gtk::Widget {
        self.kok.clone().upcast()
    }

    fn kenar_gorseli(&self) -> KenarGorsel {
        let grafik = gtk::DrawingArea::new();
        grafik.set_content_width(60);
        grafik.set_content_height(30);
        grafik.set_valign(gtk::Align::Center);
        let b = self.baglam.clone();
        grafik.set_draw_func(move |_area, cr, w, h| {
            let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
            let gecmis = b.gecmis.borrow();
            if let Some(gg) = gecmis.gpu_gecmisi_secili() {
                let ayar = CizgiGrafikAyar::mini_yuzde();
                cizgi_grafik_ciz(cr, w, h, &[(&gg.kullanim, palet.gpu)], &ayar, &palet);
            }
        });
        KenarGorsel::MiniGrafik(grafik)
    }

    fn kenar_ozeti(&self, olcum: &Olcum, ayar: &Ayar) -> Option<KenarOzet> {
        Some(kenar_ozeti_hesapla(&olcum.gpular, &[], ayar, self.baglam.dil))
    }

    fn kenar_ozeti_tam_satirdan(&self, satir: &TamSatir, ayar: &Ayar) -> Option<KenarOzet> {
        Some(kenar_ozeti_hesapla(
            &satir.satir.ajan.olcum.gpular,
            &satir.gpu_ekleri,
            ayar,
            self.baglam.dil,
        ))
    }

    fn guncelle(&mut self, olcum: &Olcum, ayar: &Ayar) {
        self.guncelle_eklerle(&olcum.gpular, &[], ayar);
    }

    fn guncelle_tam_satirdan(&mut self, satir: &TamSatir, ayar: &Ayar) {
        self.guncelle_eklerle(&satir.satir.ajan.olcum.gpular, &satir.gpu_ekleri, ayar);
    }

    fn ciz(&self) {
        self.grafikleri_ciz();
    }

    fn temizle(&mut self) {
        GpuSayfasi::temizle(self);
    }
}
