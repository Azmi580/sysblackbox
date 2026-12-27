//! Oturum açılınca başlama: `~/.config/autostart/sysblackbox.desktop`.

use ortak::baslangic_kaydi::{self, AjanKomutu, DOSYA_ADI};
use std::fs::{File, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const EN_BUYUK_DOSYA: u64 = 64 * 1024;

pub fn dosya_yolu() -> Option<PathBuf> {
    // Ayar dosyasıyla aynı kök: $XDG_CONFIG_HOME ya da ~/.config.
    let kok = ortak::ayar::kullanici_ayar_yolu()?.parent()?.parent()?.to_owned();
    Some(kok.join("autostart").join(DOSYA_ADI))
}

pub fn acik_mi(dosya: &Path) -> bool {
    matches!(oku(dosya), Ok(Some(icerik)) if baslangic_kaydi::acik_mi(&icerik))
}

/// Dosya varsa kullanıcının eklediği alanlar durur; yalnız açık/kapalı satırı ve eskimiş ajan yolu değişir.
pub fn ayarla(dosya: &Path, ajan: &Path, acik: bool) -> io::Result<()> {
    let gecersiz = |m: &str| io::Error::new(ErrorKind::InvalidInput, m.to_owned());
    let komut = AjanKomutu::yeni(ajan).ok_or_else(|| gecersiz("ajan yolu .desktop dosyasına yazılamıyor"))?;
    let (yeni, izin) = match oku(dosya)? {
        None if !acik => return Ok(()),
        None => (komut.yeni_kayit().into_bytes(), Permissions::from_mode(0o644)),
        // Bağın yerine dosya koymak, hedefi başka yerde yöneten kullanıcının düzenini bozardı.
        Some(_) if dosya.is_symlink() => return Err(gecersiz("başlangıç dosyası sembolik bağ, değiştirilmedi")),
        Some(eski) => (komut.duzenle(&eski, acik, Path::exists), std::fs::metadata(dosya)?.permissions()),
    };
    let klasor = dosya.parent().ok_or_else(|| gecersiz("başlangıç dosyasının klasörü yok"))?;
    std::fs::create_dir_all(klasor)?;
    // Yarım dosya kalmasın diye önce yanına yazılır, sonra yerine taşınır.
    let gecici = klasor.join(format!(".sysblackbox.desktop.{}.yeni", std::process::id()));
    let _ = std::fs::remove_file(&gecici);
    let yaz = || {
        let mut d = OpenOptions::new().write(true).create_new(true).open(&gecici)?;
        d.write_all(&yeni)?;
        d.set_permissions(izin)?;
        d.sync_all()?;
        std::fs::rename(&gecici, dosya)
    };
    yaz().inspect_err(|_| {
        let _ = std::fs::remove_file(&gecici);
    })
}

/// Dosya yoksa `None`. Boru, aygıt ve çok büyük dosya okunmaz.
fn oku(dosya: &Path) -> io::Result<Option<Vec<u8>>> {
    match std::fs::metadata(dosya) {
        Ok(b) if b.is_file() => {}
        Ok(_) => return Err(io::Error::new(ErrorKind::InvalidInput, "başlangıç dosyası normal dosya değil")),
        // Kopuk bağ da "yok" görünür; üstüne yazılmasın.
        Err(h) if h.kind() == ErrorKind::NotFound && !dosya.is_symlink() => return Ok(None),
        Err(h) => return Err(h),
    }
    let mut icerik = Vec::new();
    File::open(dosya)?.take(EN_BUYUK_DOSYA + 1).read_to_end(&mut icerik)?;
    if icerik.len() as u64 > EN_BUYUK_DOSYA {
        return Err(io::Error::new(ErrorKind::InvalidData, "başlangıç dosyası çok büyük"));
    }
    Ok(Some(icerik))
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::gecici::GeciciKlasor;

    /// Yazılan kaydın beklenen hâli. Panelin testi de bu metni buradan okur (`pencere/src/baslangic.rs`).
    fn icerik(exec: &str) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName=sysblackbox\n\
             Comment=CPU ve sıcaklığı üst barda gösterir\nExec={exec} --gecikmeli\n\
             Icon=utilities-system-monitor\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
        )
    }

    #[test]
    fn yaz_oku_kapat() {
        let g = GeciciKlasor::yeni();
        let d = g.yol().join("autostart/sysblackbox.desktop");
        assert!(!acik_mi(&d));
        ayarla(&d, Path::new("/opt/bir yer/ajan"), true).unwrap();
        assert!(acik_mi(&d));
        let m = std::fs::read_to_string(&d).unwrap();
        assert!(m.contains("\nExec=\"/opt/bir yer/ajan\" --gecikmeli\n"));
        std::fs::write(&d, m.replace("enabled=true", "enabled=false")).unwrap();
        assert!(!acik_mi(&d));
        std::fs::remove_file(&d).unwrap();
        ayarla(&d, Path::new("/x"), false).unwrap();
        assert!(!d.exists());
        assert_eq!(std::fs::read_dir(d.parent().unwrap()).unwrap().count(), 0);
    }

    #[test]
    fn kullanicinin_ekledigi_alanlar_korunur() {
        let g = GeciciKlasor::yeni();
        let d = g.yol().join("autostart/sysblackbox.desktop");
        let ajan = Path::new("/opt/ajan");
        ayarla(&d, ajan, true).unwrap();
        let m = std::fs::read_to_string(&d).unwrap().replace("Terminal=false\n", "Terminal=false\nX-Benim=1\n# not\n");
        std::fs::write(&d, &m).unwrap();
        ayarla(&d, ajan, false).unwrap();
        assert!(d.exists() && !acik_mi(&d));
        ayarla(&d, ajan, true).unwrap();
        assert!(acik_mi(&d));
        assert_eq!(std::fs::read_to_string(&d).unwrap(), m);
    }


    #[test]
    fn acik_kapali_pencere_gibi_okunur() {
        let g = GeciciKlasor::yeni();
        let d = g.yol().join("a.desktop");
        let acik = |m: &str| {
            std::fs::write(&d, m).unwrap();
            acik_mi(&d)
        };
        assert!(acik("[Desktop Entry]\nName=a\n[Desktop Action b]\nX-GNOME-Autostart-enabled=false\nHidden=true\n"));
        assert!(!acik("[Desktop Entry]\r\n X-GNOME-Autostart-enabled = False \r\n"));
        assert!(acik("[Desktop Entry]\n#Hidden=true\n"));
        assert!(!acik("[Desktop Entry]\nHidden=true\nX-GNOME-Autostart-enabled=true\n"));
        // Açınca gizli kalmamalı.
        ayarla(&d, Path::new("/yeni/ajan"), true).unwrap();
        assert!(acik_mi(&d));
        // Boş dosya açılınca çalışan bir kayda döner.
        std::fs::write(&d, "").unwrap();
        ayarla(&d, Path::new("/yeni/ajan"), true).unwrap();
        assert_eq!(std::fs::read_to_string(&d).unwrap(), icerik("\"/yeni/ajan\""));
    }

    #[test]
    fn bag_ve_izin_korunur() {
        let g = GeciciKlasor::yeni();
        let (asil, bag) = (g.yol().join("asil"), g.yol().join("a.desktop"));
        std::fs::write(&asil, "[Desktop Entry]\nName=a\n").unwrap();
        std::fs::set_permissions(&asil, Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&asil, &bag).unwrap();
        assert!(ayarla(&bag, Path::new("/x"), false).is_err());
        assert_eq!(std::fs::read(&asil).unwrap(), b"[Desktop Entry]\nName=a\n");
        ayarla(&asil, Path::new("/x"), false).unwrap();
        assert_eq!(std::fs::metadata(&asil).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::remove_file(&asil).unwrap();
        assert!(ayarla(&bag, Path::new("/x"), true).is_err() && bag.is_symlink());
    }

}
