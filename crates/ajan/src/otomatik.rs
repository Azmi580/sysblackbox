//! Oturum açılınca başlama: `~/.config/autostart/sistem-paneli.desktop`.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

pub fn dosya_yolu() -> Option<PathBuf> {
    // Ayar dosyasıyla aynı kök: $XDG_CONFIG_HOME ya da ~/.config.
    let kok = ortak::ayar::kullanici_ayar_yolu()?.parent()?.parent()?.to_owned();
    Some(kok.join("autostart/sistem-paneli.desktop"))
}

/// GNOME'un "Başlangıç Uygulamaları" aracı dosyayı silmek yerine kapalı işaretleyebilir.
pub fn acik_mi(dosya: &Path) -> bool {
    std::fs::read_to_string(dosya).is_ok_and(|m| {
        !m.lines().any(|s| {
            let s = s.replace(' ', "");
            s == "Hidden=true" || s == "X-GNOME-Autostart-enabled=false"
        })
    })
}

pub fn ayarla(dosya: &Path, ajan: &Path, acik: bool) -> io::Result<()> {
    if !acik {
        return match std::fs::remove_file(dosya) {
            Err(h) if h.kind() == ErrorKind::NotFound => Ok(()),
            s => s,
        };
    }
    let icerik = icerik(ajan)
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "ajan yolu .desktop dosyasına yazılamıyor"))?;
    if let Some(k) = dosya.parent() {
        std::fs::create_dir_all(k)?;
    }
    // Yarım dosya kalmasın diye önce yanına yazılır, sonra yerine taşınır.
    let gecici = dosya.with_extension("yeni");
    std::fs::write(&gecici, icerik)?;
    std::fs::rename(&gecici, dosya)
}

fn icerik(ajan: &Path) -> Option<String> {
    Some(format!(
        "[Desktop Entry]\nType=Application\nName=Sistem Paneli\n\
         Comment=CPU ve sıcaklığı üst barda gösterir\nExec={} --gecikmeli\n\
         Icon=utilities-system-monitor\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exec_kacisla(ajan.to_str()?)?
    ))
}

/// Exec değeri iki kez çözülür: önce .desktop metni (`\\`), sonra tırnak içi. `%` ayrıca katlanır.
fn exec_kacisla(yol: &str) -> Option<String> {
    if yol.chars().any(char::is_control) {
        return None;
    }
    let mut s = String::from("\"");
    for c in yol.chars() {
        match c {
            '\\' => s.push_str(r"\\\\"),
            '"' | '`' | '$' => {
                s.push_str(r"\\");
                s.push(c);
            }
            '%' => s.push_str("%%"),
            _ => s.push(c),
        }
    }
    s.push('"');
    Some(s)
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::gecici::GeciciKlasor;

    #[test]
    fn yaz_oku_sil() {
        let g = GeciciKlasor::yeni();
        let d = g.yol().join("autostart/sistem-paneli.desktop");
        assert!(!acik_mi(&d));
        ayarla(&d, Path::new("/opt/bir yer/ajan"), true).unwrap();
        assert!(acik_mi(&d));
        let m = std::fs::read_to_string(&d).unwrap();
        assert!(m.contains("\nExec=\"/opt/bir yer/ajan\" --gecikmeli\n"));
        std::fs::write(&d, m.replace("enabled=true", "enabled=false")).unwrap();
        assert!(!acik_mi(&d));
        ayarla(&d, Path::new("/x"), false).unwrap();
        ayarla(&d, Path::new("/x"), false).unwrap();
        assert!(!d.exists());
    }

    #[test]
    fn exec_kacislari() {
        assert_eq!(exec_kacisla(r#"/a%b/$x`"\"#).unwrap(), r#""/a%%b/\\$x\\`\\"\\\\""#);
        assert!(exec_kacisla("/a\nExec=kötü").is_none());
    }
}
