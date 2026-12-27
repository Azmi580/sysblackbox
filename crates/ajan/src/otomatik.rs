//! Oturum açılınca başlama: `~/.config/autostart/sysblackbox.desktop`.

use std::fs::{File, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const EN_BUYUK_DOSYA: u64 = 64 * 1024;
const GRUP: &[u8] = b"[Desktop Entry]";
const ACIK: &[u8] = b"X-GNOME-Autostart-enabled";

pub fn dosya_yolu() -> Option<PathBuf> {
    // Ayar dosyasıyla aynı kök: $XDG_CONFIG_HOME ya da ~/.config.
    let kok = ortak::ayar::kullanici_ayar_yolu()?.parent()?.parent()?.to_owned();
    Some(kok.join("autostart/sysblackbox.desktop"))
}

/// Yalnız `[Desktop Entry]` grubuna bakılır. Kapalı dosya silinmez, işaretlenir; GNOME'un aracı da böyle yapar.
pub fn acik_mi(dosya: &Path) -> bool {
    let Ok(Some(icerik)) = oku(dosya) else { return false };
    let (mut grupta, mut gizli, mut acik) = (false, false, true);
    for satir in icerik.split(|b| *b == b'\n').map(<[u8]>::trim_ascii) {
        if let Some(g) = grup(satir) {
            grupta = g == GRUP;
        } else if let Some((anahtar, deger)) = anahtar_deger(satir).filter(|_| grupta) {
            match anahtar {
                b"Hidden" => gizli |= deger.eq_ignore_ascii_case(b"true"),
                ACIK => acik = !deger.eq_ignore_ascii_case(b"false"),
                _ => {}
            }
        }
    }
    acik && !gizli
}

/// Dosya varsa kullanıcının eklediği alanlar durur; yalnız açık/kapalı satırı ve eskimiş ajan yolu değişir.
/// Panelin Başlangıç sayfası da aynı dosyayı aynı kuralla düzenler (`pencere/src/baslangic.rs`).
pub fn ayarla(dosya: &Path, ajan: &Path, acik: bool) -> io::Result<()> {
    let gecersiz = |m: &str| io::Error::new(ErrorKind::InvalidInput, m.to_owned());
    let exec = ajan.to_str().and_then(exec_kacisla).ok_or_else(|| gecersiz("ajan yolu .desktop dosyasına yazılamıyor"))?;
    let (yeni, izin) = match oku(dosya)? {
        None if !acik => return Ok(()),
        None => (icerik(&exec).into_bytes(), Permissions::from_mode(0o644)),
        // Bağın yerine dosya koymak, hedefi başka yerde yöneten kullanıcının düzenini bozardı.
        Some(_) if dosya.is_symlink() => return Err(gecersiz("başlangıç dosyası sembolik bağ, değiştirilmedi")),
        Some(eski) => (duzenle(&eski, ajan, &exec, acik), std::fs::metadata(dosya)?.permissions()),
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

fn grup(satir: &[u8]) -> Option<&[u8]> {
    (satir.starts_with(b"[") && satir.ends_with(b"]")).then_some(satir)
}

fn anahtar_deger(satir: &[u8]) -> Option<(&[u8], &[u8])> {
    let i = satir.iter().position(|b| *b == b'=').filter(|_| !satir.starts_with(b"#"))?;
    Some((satir[..i].trim_ascii(), satir[i + 1..].trim_ascii()))
}

/// Satır satır, bayt bayt korur. Açarken `Hidden=true` da kaldırılır; yoksa açmanın etkisi olmazdı.
fn duzenle(eski: &[u8], ajan: &Path, exec: &str, acik: bool) -> Vec<u8> {
    let satir_sonu: &[u8] = if eski.windows(2).any(|c| c == b"\r\n") { b"\r\n" } else { b"\n" };
    let durum = [ACIK, if acik { b"=true" } else { b"=false" }].concat();
    let mut sonuc = Vec::with_capacity(eski.len() + 64);
    let (mut grupta, mut grup_var, mut yazildi) = (false, false, false);
    for satir in eski.split_inclusive(|b| *b == b'\n') {
        let govde = satir.strip_suffix(b"\n").map_or(satir, |s| s.strip_suffix(b"\r").unwrap_or(s));
        let sonu = &satir[govde.len()..];
        if let Some(g) = grup(govde.trim_ascii()) {
            if grupta && !yazildi {
                sonuc.extend([&durum[..], satir_sonu].concat());
                yazildi = true;
            }
            grupta = g == GRUP;
            grup_var |= grupta;
        } else if let Some((anahtar, deger)) = anahtar_deger(govde.trim_ascii()).filter(|_| grupta) {
            let yeni = match anahtar {
                // Yinelenen anahtarın yalnız ilki kalır.
                ACIK if yazildi => continue,
                ACIK => {
                    yazildi = true;
                    Some(durum.clone())
                }
                b"Hidden" if acik && deger.eq_ignore_ascii_case(b"true") => Some(b"Hidden=false".to_vec()),
                b"Exec" => std::str::from_utf8(deger)
                    .ok()
                    .and_then(|d| exec_guncelle(d, ajan, exec))
                    .map(|d| format!("Exec={d}").into_bytes()),
                _ => None,
            };
            if let Some(y) = yeni {
                sonuc.extend(y);
                sonuc.extend_from_slice(sonu);
                continue;
            }
        }
        sonuc.extend_from_slice(satir);
    }
    if yazildi {
        return sonuc;
    }
    if !sonuc.is_empty() && !sonuc.ends_with(b"\n") {
        sonuc.extend_from_slice(satir_sonu);
    }
    if grup_var {
        sonuc.extend(durum);
        if eski.ends_with(b"\n") {
            sonuc.extend_from_slice(satir_sonu);
        }
    } else if acik {
        // Boş ya da bozuk dosya: çalışan bir kayıt eklenir.
        sonuc.extend(icerik(exec).into_bytes());
    }
    sonuc
}

/// Komut ajanın eski yerini ya da artık olmayan bir dosyayı gösteriyorsa yalnız yolu değiştirir, girdiler kalır.
/// Kullanıcının yazdığı başka komuta (ör. `env X=1 …`) dokunmaz. Değişiklik gerekmiyorsa `None`.
fn exec_guncelle(deger: &str, ajan: &Path, exec: &str) -> Option<String> {
    let (komut, son) = ilk_kelime(deger)?;
    let komut = Path::new(&komut);
    let eski = komut.is_absolute() && komut != ajan && (komut.file_name() == ajan.file_name() || !komut.exists());
    eski.then(|| format!("{exec}{}", &deger[son..]))
}

/// Exec değerinin çözülmüş ilk kelimesi ve ham metinde bittiği yer.
fn ilk_kelime(deger: &str) -> Option<(String, usize)> {
    // Birinci çözüm (.desktop metni): her karakter ve ham metinde bittiği yer.
    let mut cozulen = Vec::new();
    let mut ham = deger.char_indices();
    while let Some((i, c)) = ham.next() {
        let (c, i) = match c {
            '\\' => match ham.next()? {
                (i, 's') => (' ', i),
                (i, c) => (c, i),
            },
            _ => (c, i + c.len_utf8() - 1),
        };
        cozulen.push((c, i + 1));
    }
    let tirnakli = cozulen.first()?.0 == '"';
    let mut harfler = cozulen.into_iter().skip(usize::from(tirnakli));
    let (mut kelime, mut son) = (String::new(), 0);
    loop {
        match harfler.next() {
            Some(('"', i)) if tirnakli => {
                son = i;
                break;
            }
            // Kapanmamış tırnak.
            None if tirnakli => return None,
            None => break,
            Some((' ' | '\t', _)) if !tirnakli => break,
            Some(('\\', _)) if tirnakli => kelime.push(harfler.next()?.0),
            Some((c, i)) => {
                kelime.push(c);
                son = i;
            }
        }
    }
    Some((kelime.replace("%%", "%"), son))
}

fn icerik(exec: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=sysblackbox\n\
         Comment=CPU ve sıcaklığı üst barda gösterir\nExec={exec} --gecikmeli\n\
         Icon=utilities-system-monitor\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    )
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

    fn cevir(eski: &[u8], acik: bool) -> Vec<u8> {
        duzenle(eski, Path::new("/yeni/ajan"), &exec_kacisla("/yeni/ajan").unwrap(), acik)
    }

    /// Örnekler ve beklenen baytlar `pencere/src/baslangic.rs` testlerindekilerle aynı.
    #[test]
    fn pencereyle_ayni_sonucu_verir() {
        let ham = b"# Ust yorum\n[Desktop Entry]\nName=Ornek\n# Ic yorum\nExec=/bin/true\n\n[Desktop Action Yeni]\nName=Yeni\nX-GNOME-Autostart-enabled=true\n";
        let kapali = cevir(ham, false);
        assert_eq!(kapali, b"# Ust yorum\n[Desktop Entry]\nName=Ornek\n# Ic yorum\nExec=/bin/true\n\nX-GNOME-Autostart-enabled=false\n[Desktop Action Yeni]\nName=Yeni\nX-GNOME-Autostart-enabled=true\n");
        assert_eq!(cevir(&kapali, true), b"# Ust yorum\n[Desktop Entry]\nName=Ornek\n# Ic yorum\nExec=/bin/true\n\nX-GNOME-Autostart-enabled=true\n[Desktop Action Yeni]\nName=Yeni\nX-GNOME-Autostart-enabled=true\n");
        let crlf = b"[Desktop Entry]\r\nName=Test\r\nX-GNOME-Autostart-enabled=true\r\n";
        assert_eq!(cevir(crlf, false), b"[Desktop Entry]\r\nName=Test\r\nX-GNOME-Autostart-enabled=false\r\n");
        assert_eq!(cevir(b"[Desktop Entry]\nName=Test", false), b"[Desktop Entry]\nName=Test\nX-GNOME-Autostart-enabled=false");
        assert_eq!(cevir(b"# \xff\xfe\n[Desktop Entry]\nName=T\n", false), b"# \xff\xfe\n[Desktop Entry]\nName=T\nX-GNOME-Autostart-enabled=false\n");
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
    fn eski_exec_yolu_guncellenir_kullanicinin_komutu_kalir() {
        let e = |d: &str| exec_guncelle(d, Path::new("/yeni/ajan"), "\"/yeni/ajan\"");
        assert_eq!(e("\"/eski yer/ajan\" --gecikmeli %U").as_deref(), Some("\"/yeni/ajan\" --gecikmeli %U"));
        assert_eq!(e("/eski/ajan").as_deref(), Some("\"/yeni/ajan\""));
        assert_eq!(e("/olmayan/program --x").as_deref(), Some("\"/yeni/ajan\" --x"));
        for kalan in ["\"/yeni/ajan\" --gecikmeli", "/yeni/ajan -x", "/bin/sh -c '/eski/ajan'", "ajan", "", "\"/eski/ajan"] {
            assert_eq!(e(kalan), None, "{kalan}");
        }
        // Kendi yazdığımız kaçışlar geri okunur.
        for yol in [r#"/a%b/$x`"\"#, "/a b/ş", "/düz"] {
            let k = exec_kacisla(yol).unwrap();
            assert_eq!(ilk_kelime(&format!("{k} --gecikmeli")), Some((yol.to_owned(), k.len())));
        }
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

    #[test]
    fn exec_kacislari() {
        assert_eq!(exec_kacisla(r#"/a%b/$x`"\"#).unwrap(), r#""/a%%b/\\$x\\`\\"\\\\""#);
        assert!(exec_kacisla("/a\nExec=kötü").is_none());
    }
}
