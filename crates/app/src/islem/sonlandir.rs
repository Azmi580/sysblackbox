//! `pidfd` tabanlı güvenli işlem sonlandırma.
//!
//! Sıra kesindir:
//! 1. Yetki ve hedef denetimi (PID 1, kendi sürecimiz, başka kullanıcı reddedilir).
//! 2. `pidfd_open(pid)` — desteklenmiyorsa `kill(pid)`'e DÜŞÜLMEZ, hata döner.
//! 3. `/proc/<pid>/stat` ve `/proc/<pid>/status` tekrar okunur; başlangıç zamanı
//!    ve UID listedekiyle aynı değilse sinyal iptal edilir.
//! 4. `pidfd_send_signal` ile `SIGTERM` veya `SIGKILL` gönderilir.

use ortak::islem::proc::pid_kimlik_oku;
use ortak::metin::{doldur, Metin};
use rustix::process::{self, Pid, PidfdFlags, Signal};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SonlandirmaSinyali {
    /// Nazik sonlandırma (`SIGTERM`).
    Nazik,
    /// Zorla kapatma (`SIGKILL`).
    Zorla,
}

impl SonlandirmaSinyali {
    fn rustix_sinyali(self) -> Signal {
        match self {
            SonlandirmaSinyali::Nazik => Signal::TERM,
            SonlandirmaSinyali::Zorla => Signal::KILL,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SonlandirmaHatasi {
    GecersizPid,
    Pid1,
    KendiSurec,
    BaskaKullanici,
    PidAralikDisi,
    PidfdDesteklenmiyor,
    Calismiyor,
    PidfdAcilamadi(String),
    Dogrulanamadi,
    KimlikDegisti,
    SinyalHatasi(String),
}

impl SonlandirmaHatasi {
    pub fn mesaj(&self, m: &'static Metin) -> String {
        match self {
            Self::GecersizPid => m.islem_hata_gecersiz_pid.to_owned(),
            Self::Pid1 => m.islem_hata_pid1.to_owned(),
            Self::KendiSurec => m.islem_hata_kendi_surec.to_owned(),
            Self::BaskaKullanici => m.islem_hata_baska_kullanici.to_owned(),
            Self::PidAralikDisi => m.islem_hata_pid_aralik.to_owned(),
            Self::PidfdDesteklenmiyor => m.islem_hata_pidfd_yok.to_owned(),
            Self::Calismiyor => m.islem_hata_calismiyor.to_owned(),
            Self::PidfdAcilamadi(h) => doldur(m.islem_hata_pidfd_ac, &[("hata", h)]),
            Self::Dogrulanamadi => m.islem_hata_dogrulanamadi.to_owned(),
            Self::KimlikDegisti => m.islem_hata_kimlik_degisti.to_owned(),
            Self::SinyalHatasi(h) => doldur(m.islem_hata_sinyal, &[("hata", h)]),
        }
    }
}

pub fn kendi_uid() -> u32 {
    process::getuid().as_raw()
}

pub fn kendi_pid() -> u32 {
    std::process::id()
}

/// Bir işlemin sonlandırılabilir olup olmadığını hem UI hem çekirdek için denetler.
pub fn sonlandirilabilir_mi(
    pid: u32,
    uid: u32,
    mevcut_pid: u32,
    mevcut_uid: u32,
) -> Result<(), SonlandirmaHatasi> {
    if pid == 0 {
        return Err(SonlandirmaHatasi::GecersizPid);
    }
    if pid == 1 {
        return Err(SonlandirmaHatasi::Pid1);
    }
    if pid == mevcut_pid {
        return Err(SonlandirmaHatasi::KendiSurec);
    }
    if uid != mevcut_uid {
        return Err(SonlandirmaHatasi::BaskaKullanici);
    }
    Ok(())
}

/// Seçili işlemi `pidfd_open` + başlangıç zamanı/UID doğrulaması + `pidfd_send_signal` ile sonlandırır.
pub fn sonlandir_islemi(
    hedef_pid: u32,
    beklenen_baslangic: u64,
    beklenen_uid: u32,
    sinyal: SonlandirmaSinyali,
) -> Result<(), SonlandirmaHatasi> {
    sonlandirilabilir_mi(hedef_pid, beklenen_uid, kendi_pid(), kendi_uid())?;

    let pid_i32 = i32::try_from(hedef_pid).map_err(|_| SonlandirmaHatasi::PidAralikDisi)?;
    let pid = Pid::from_raw(pid_i32).ok_or(SonlandirmaHatasi::GecersizPid)?;

    // 1. Önce pidfd açılır; yoksa kill(pid)'e kesinlikle düşülmez.
    let pidfd = process::pidfd_open(pid, PidfdFlags::empty()).map_err(|hata| {
        if hata == rustix::io::Errno::NOSYS {
            SonlandirmaHatasi::PidfdDesteklenmiyor
        } else if hata == rustix::io::Errno::SRCH {
            SonlandirmaHatasi::Calismiyor
        } else {
            SonlandirmaHatasi::PidfdAcilamadi(hata.to_string())
        }
    })?;

    // 2. pidfd açıldıktan SONRA /proc üzerinden başlangıç zamanı ve UID doğrulanır.
    let Some((guncel_baslangic, guncel_uid)) = pid_kimlik_oku(hedef_pid) else {
        return Err(SonlandirmaHatasi::Dogrulanamadi);
    };

    if guncel_baslangic != beklenen_baslangic || guncel_uid != beklenen_uid {
        return Err(SonlandirmaHatasi::KimlikDegisti);
    }

    // 3. Doğrulanan pidfd üzerine sinyal gönderilir.
    process::pidfd_send_signal(&pidfd, sinyal.rustix_sinyali())
        .map_err(|hata| SonlandirmaHatasi::SinyalHatasi(hata.to_string()))
}

#[cfg(test)]
mod testler {
    use super::*;
    use std::process::Command;

    #[test]
    fn pid1_kendi_surec_ve_baska_kullanici_reddedilir() {
        assert_eq!(
            sonlandirilabilir_mi(1, 1000, 500, 1000),
            Err(SonlandirmaHatasi::Pid1)
        );
        assert_eq!(
            sonlandirilabilir_mi(500, 1000, 500, 1000),
            Err(SonlandirmaHatasi::KendiSurec)
        );
        assert_eq!(
            sonlandirilabilir_mi(600, 0, 500, 1000),
            Err(SonlandirmaHatasi::BaskaKullanici)
        );
        assert!(sonlandirilabilir_mi(600, 1000, 500, 1000).is_ok());

        // Çekirdek işlevin kendisi de PID 1 ve kendi sürecini reddetmeli
        assert_eq!(
            sonlandir_islemi(1, 1, kendi_uid(), SonlandirmaSinyali::Nazik),
            Err(SonlandirmaHatasi::Pid1)
        );
        assert_eq!(
            sonlandir_islemi(kendi_pid(), 1, kendi_uid(), SonlandirmaSinyali::Nazik),
            Err(SonlandirmaHatasi::KendiSurec)
        );
    }

    #[test]
    fn baslangic_zamani_uyusmazsa_sinyal_gitmez() {
        let mut cocuk = Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("sleep başlatılmalı");
        let pid = cocuk.id();
        let (gercek_baslangic, uid) = pid_kimlik_oku(pid).expect("çocuk süreç okunmalı");

        let sonuc = sonlandir_islemi(
            pid,
            gercek_baslangic.wrapping_add(999),
            uid,
            SonlandirmaSinyali::Nazik,
        );
        assert_eq!(sonuc, Err(SonlandirmaHatasi::KimlikDegisti));
        // Çocuk hâlâ hayatta olmalı
        assert!(cocuk.try_wait().unwrap().is_none());

        // Temizlik: doğru başlangıç zamanıyla SIGTERM gönder
        sonlandir_islemi(pid, gercek_baslangic, uid, SonlandirmaSinyali::Nazik)
            .expect("SIGTERM başarılı olmalı");
        let durum = cocuk.wait().expect("çocuk beklenmeli");
        assert!(!durum.success());
    }

    #[test]
    fn cocuk_surece_sigkill_gonderilir() {
        let mut cocuk = Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("sleep başlatılmalı");
        let pid = cocuk.id();
        let (baslangic, uid) = pid_kimlik_oku(pid).expect("çocuk süreç okunmalı");

        sonlandir_islemi(pid, baslangic, uid, SonlandirmaSinyali::Zorla)
            .expect("SIGKILL başarılı olmalı");
        let durum = cocuk.wait().expect("çocuk beklenmeli");
        assert!(!durum.success());
    }
}
