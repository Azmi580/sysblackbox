//! Geçmiş sayfası grafikleri için seyreltme önbelleği (CPU, GPU, bellek, sıcaklık, disk, ağ).

use crate::kara_kutu::{bellek_yuzde, parcalari_seyrelt, seriyi_parcala, ZamanNoktasi};
use crate::sayfalar::gecmis::grafikler::GrafikVerisi;

/// Piksel genişliği veya veri değişmediği sürece yeniden hesaplanmayan seyreltme önbelleği.
#[derive(Default)]
pub struct SeyreltmeOnbellegi {
    veri_surumu: u64,
    genislik: i32,
    pub cpu: (Vec<Vec<ZamanNoktasi>>, bool),
    pub gpular: Vec<(Vec<Vec<ZamanNoktasi>>, bool)>,
    pub bellek: (Vec<Vec<ZamanNoktasi>>, bool),
    pub sicaklik_cpu: (Vec<Vec<ZamanNoktasi>>, bool),
    pub sicaklik_gpular: Vec<(Vec<Vec<ZamanNoktasi>>, bool)>,
    pub disk_okuma: (Vec<Vec<ZamanNoktasi>>, bool),
    pub disk_yazma: (Vec<Vec<ZamanNoktasi>>, bool),
    pub disk_tavan_bayt_sn: f64,
    pub ag_indirme: (Vec<Vec<ZamanNoktasi>>, bool),
    pub ag_yukleme: (Vec<Vec<ZamanNoktasi>>, bool),
    pub ag_tavan_bayt_sn: f64,
}

impl SeyreltmeOnbellegi {
    pub fn temizle(&mut self) {
        self.veri_surumu = 0;
        self.genislik = 0;
        self.cpu = (Vec::new(), false);
        self.gpular.clear();
        self.bellek = (Vec::new(), false);
        self.sicaklik_cpu = (Vec::new(), false);
        self.sicaklik_gpular.clear();
        self.disk_okuma = (Vec::new(), false);
        self.disk_yazma = (Vec::new(), false);
        self.disk_tavan_bayt_sn = 1_000_000.0;
        self.ag_indirme = (Vec::new(), false);
        self.ag_yukleme = (Vec::new(), false);
        self.ag_tavan_bayt_sn = 64.0 * 1024.0;
    }

    pub fn hazirla(&mut self, veri: &GrafikVerisi, genislik: i32) {
        let sutun = (genislik.max(40) as usize).min(1600);
        if self.veri_surumu == veri.veri_surumu && self.genislik == genislik {
            return;
        }
        self.veri_surumu = veri.veri_surumu;
        self.genislik = genislik;

        if veri.kayitlar.is_empty() || veri.son_ms <= veri.bas_ms {
            self.temizle();
            self.veri_surumu = veri.veri_surumu;
            self.genislik = genislik;
            return;
        }

        let k = &veri.kayitlar;
        let a = &veri.kara_kutu_ayari;
        let (bas, son) = (veri.bas_ms, veri.son_ms);

        let ham_cpu = seriyi_parcala(k, a, |r| r.cpu);
        self.cpu = parcalari_seyrelt(&ham_cpu, bas, son, sutun);

        self.gpular.clear();
        self.sicaklik_gpular.clear();
        for (sira, ad) in &veri.gpu_anahtarlari {
            let ham_k = seriyi_parcala(k, a, |r| {
                r.gpular
                    .get(*sira)
                    .filter(|g| g.ad == *ad)
                    .and_then(|g| g.kullanim)
            });
            self.gpular.push(parcalari_seyrelt(&ham_k, bas, son, sutun));

            let ham_s = seriyi_parcala(k, a, |r| {
                r.gpular
                    .get(*sira)
                    .filter(|g| g.ad == *ad)
                    .and_then(|g| g.sicaklik_c)
            });
            self.sicaklik_gpular
                .push(parcalari_seyrelt(&ham_s, bas, son, sutun));
        }

        let ham_ram = seriyi_parcala(k, a, bellek_yuzde);
        self.bellek = parcalari_seyrelt(&ham_ram, bas, son, sutun);

        let ham_cpu_c = seriyi_parcala(k, a, |r| r.cpu_sicaklik_c);
        self.sicaklik_cpu = parcalari_seyrelt(&ham_cpu_c, bas, son, sutun);

        let ham_do = seriyi_parcala(k, a, |r| r.disk_okuma_sn);
        let ham_dy = seriyi_parcala(k, a, |r| r.disk_yazma_sn);
        self.disk_okuma = parcalari_seyrelt(&ham_do, bas, son, sutun);
        self.disk_yazma = parcalari_seyrelt(&ham_dy, bas, son, sutun);
        self.disk_tavan_bayt_sn = cift_tavan(&self.disk_okuma.0, &self.disk_yazma.0, 1_000_000.0);

        let ham_ai = seriyi_parcala(k, a, |r| r.ag_indirme_sn);
        let ham_ay = seriyi_parcala(k, a, |r| r.ag_yukleme_sn);
        self.ag_indirme = parcalari_seyrelt(&ham_ai, bas, son, sutun);
        self.ag_yukleme = parcalari_seyrelt(&ham_ay, bas, son, sutun);
        self.ag_tavan_bayt_sn = cift_tavan(&self.ag_indirme.0, &self.ag_yukleme.0, 64.0 * 1024.0);
    }
}

fn cift_tavan(a: &[Vec<ZamanNoktasi>], b: &[Vec<ZamanNoktasi>], taban: f64) -> f64 {
    let mut en = taban;
    for parca in a.iter().chain(b) {
        for n in parca {
            if n.tepe.is_finite() && n.tepe > en {
                en = n.tepe;
            }
        }
    }
    en * 1.1
}
