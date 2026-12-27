//! Geçmiş sayfasının arka plan okuma/silme iş parçacığı ve onay penceresi.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use adw::prelude::*;
use ortak::kayit::{kayit_klasoru, sil};
use ortak::metin::Metin;

use crate::kara_kutu::karsilastirma::{klasorden_karsilastir, KarsilastirmaSonucu};
use crate::kara_kutu::{
    istekleri_birlestir, klasorden_yukle, Aralik, ArkaPlanIstek, GecmisDurumu,
};

pub enum ArkaPlanYanit {
    Yuklendi {
        istek_no: u64,
        aralik: Aralik,
        simdi_ms: u64,
        durum: GecmisDurumu,
    },
    Karsilastirildi {
        istek_no: u64,
        sonuc: KarsilastirmaSonucu,
    },
    Silindi {
        istek_no: u64,
        sonuc: Result<usize, String>,
    },
}

/// Arka plan okuyucu iş parçacığını başlatır; açılamazsa anlaşılır hata metni döner.
pub fn baslat(
    m: &'static Metin,
    durdur: Arc<AtomicBool>,
) -> Result<(SyncSender<ArkaPlanIstek>, Receiver<ArkaPlanYanit>), String> {
    let (istek_tx, istek_rx) = mpsc::sync_channel::<ArkaPlanIstek>(4);
    let (yanit_tx, yanit_rx) = mpsc::sync_channel::<ArkaPlanYanit>(4);

    thread::Builder::new()
        .name("gecmis-okuyucu".to_owned())
        .spawn(move || {
            while !durdur.load(Ordering::Relaxed) {
                let Ok(ilk) = istek_rx.recv() else {
                    break;
                };
                let bekleyen = std::iter::from_fn(|| istek_rx.try_recv().ok());
                for istek in istekleri_birlestir(ilk, bekleyen) {
                    if durdur.load(Ordering::Relaxed) {
                        return;
                    }
                    match istek {
                        ArkaPlanIstek::Kapat => return,
                        ArkaPlanIstek::Yukle {
                            istek_no,
                            aralik,
                            ayar,
                        } => {
                            let simdi_ms = simdiki_zaman_ms();
                            let durum = match kayit_klasoru() {
                                Some(klasor) => klasorden_yukle(&klasor, aralik, simdi_ms, &ayar),
                                None => {
                                    if ayar.kara_kutu.acik {
                                        GecmisDurumu::HicKayitYok
                                    } else {
                                        GecmisDurumu::KayitKapaliBos
                                    }
                                }
                            };
                            let yanit = ArkaPlanYanit::Yuklendi {
                                istek_no,
                                aralik,
                                simdi_ms,
                                durum,
                            };
                            if !yanit_gonder(&yanit_tx, yanit, &durdur) {
                                return;
                            }
                        }
                        ArkaPlanIstek::Karsilastir {
                            istek_no,
                            aralik,
                            ayar,
                        } => {
                            let sonuc = match kayit_klasoru() {
                                Some(klasor) => klasorden_karsilastir(&klasor, aralik, &ayar),
                                None => KarsilastirmaSonucu {
                                    aralik,
                                    karsilastirma: Default::default(),
                                    yeterli_veri: false,
                                    birinci_sure_ms: 0,
                                    ikinci_sure_ms: 0,
                                    farklar: Vec::new(),
                                    hic_dosya_yok: true,
                                    kayit_kapali_notu: !ayar.kara_kutu.acik,
                                },
                            };
                            let yanit = ArkaPlanYanit::Karsilastirildi { istek_no, sonuc };
                            if !yanit_gonder(&yanit_tx, yanit, &durdur) {
                                return;
                            }
                        }
                        ArkaPlanIstek::Sil { istek_no } => {
                            let sonuc = match kayit_klasoru() {
                                Some(klasor) => sil(&klasor).map_err(|e| e.to_string()),
                                None => Err(m.gecmis_klasor_yok.to_owned()),
                            };
                            let yanit = ArkaPlanYanit::Silindi { istek_no, sonuc };
                            if !yanit_gonder(&yanit_tx, yanit, &durdur) {
                                return;
                            }
                        }
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;

    Ok((istek_tx, yanit_rx))
}

/// Yanıt kanalı doluysa durdurma bayrağına saygılı şekilde bekleyip iletir; yanıtı düşürmez.
fn yanit_gonder(
    tx: &SyncSender<ArkaPlanYanit>,
    mut yanit: ArkaPlanYanit,
    durdur: &AtomicBool,
) -> bool {
    loop {
        match tx.try_send(yanit) {
            Ok(()) => return true,
            Err(TrySendError::Disconnected(_)) => return false,
            Err(TrySendError::Full(geri)) => {
                if durdur.load(Ordering::Relaxed) {
                    return false;
                }
                yanit = geri;
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

pub fn simdiki_zaman_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(1_700_000_000_000)
}

/// libadwaita 1.1'de `AdwMessageDialog` olmadığından `gtk::MessageDialog` ile onay sorar.
pub fn silme_onayi_goster<F: Fn() + 'static>(
    pencere: &adw::ApplicationWindow,
    m: &'static Metin,
    onaylandi: F,
) {
    let dialog = gtk::MessageDialog::builder()
        .transient_for(pencere)
        .modal(true)
        .message_type(gtk::MessageType::Warning)
        .buttons(gtk::ButtonsType::None)
        .use_markup(false)
        .text(m.gecmis_sil_onay_baslik)
        .secondary_text(m.gecmis_sil_onay_aciklama)
        .build();

    dialog.add_button(m.islem_vazgec, gtk::ResponseType::Cancel);
    let sil_dugme = dialog.add_button(m.gecmis_sil_dugme, gtk::ResponseType::Accept);
    sil_dugme.add_css_class("destructive-action");
    dialog.set_default_response(gtk::ResponseType::Cancel);

    dialog.connect_response(move |d, yanit| {
        d.close();
        if yanit == gtk::ResponseType::Accept {
            onaylandi();
        }
    });

    dialog.present();
}
