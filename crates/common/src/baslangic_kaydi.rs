//! Oturum açılınca başlama kaydının (`.desktop`) metni. Dosyaya dokunmaz; ajan ve panel aynı kuralı kullanır.

use std::path::Path;

/// Ajanın `autostart` klasöründeki kaydı.
pub const DOSYA_ADI: &str = "sysblackbox.desktop";
const GRUP: &[u8] = b"[Desktop Entry]";
const ACIK: &[u8] = b"X-GNOME-Autostart-enabled";

/// Yalnız `[Desktop Entry]` grubuna bakılır. Kapalı dosya silinmez, işaretlenir; GNOME'un aracı da böyle yapar.
pub fn acik_mi(icerik: &[u8]) -> bool {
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

fn grup(satir: &[u8]) -> Option<&[u8]> {
    (satir.starts_with(b"[") && satir.ends_with(b"]")).then_some(satir)
}

fn anahtar_deger(satir: &[u8]) -> Option<(&[u8], &[u8])> {
    let i = satir.iter().position(|b| *b == b'=').filter(|_| !satir.starts_with(b"#"))?;
    Some((satir[..i].trim_ascii(), satir[i + 1..].trim_ascii()))
}

/// Herhangi bir programın kaydını açar ya da kapatır; komutuna dokunmaz. Satır satır, bayt bayt korur.
/// Açarken `Hidden=true` da kaldırılır; yoksa açmanın etkisi olmazdı.
pub fn duzenle(eski: &[u8], acik: bool) -> Vec<u8> {
    let (mut sonuc, grup_var) = satirlari_duzenle(eski, acik, |_| None);
    if !grup_var {
        let ln = satir_sonu(eski);
        sonuc.extend([GRUP, ln, &durum_satiri(acik)].concat());
        if eski.ends_with(b"\n") {
            sonuc.extend_from_slice(ln);
        }
    }
    sonuc
}

fn satir_sonu(metin: &[u8]) -> &'static [u8] {
    if metin.windows(2).any(|c| c == b"\r\n") { b"\r\n" } else { b"\n" }
}

fn durum_satiri(acik: bool) -> Vec<u8> {
    [ACIK, if acik { b"=true" } else { b"=false" }].concat()
}

/// Yeni metin ve `[Desktop Entry]` grubu var mı. `exec`: komutun yeni değeri, değişmeyecekse `None`.
fn satirlari_duzenle(eski: &[u8], acik: bool, exec: impl Fn(&str) -> Option<String>) -> (Vec<u8>, bool) {
    let (satir_sonu, durum) = (satir_sonu(eski), durum_satiri(acik));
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
                    .and_then(&exec)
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
    if !yazildi {
        if !sonuc.is_empty() && !sonuc.ends_with(b"\n") {
            sonuc.extend_from_slice(satir_sonu);
        }
        if grup_var {
            sonuc.extend(durum);
            if eski.ends_with(b"\n") {
                sonuc.extend_from_slice(satir_sonu);
            }
        }
    }
    (sonuc, grup_var)
}

/// Ajanın kendi kaydındaki komut.
pub struct AjanKomutu<'a> {
    yol: &'a Path,
    exec: String,
}

impl<'a> AjanKomutu<'a> {
    /// Yol `.desktop` dosyasına yazılamıyorsa (UTF-8 değil, denetim karakteri var) `None`.
    pub fn yeni(yol: &'a Path) -> Option<Self> {
        Some(AjanKomutu { yol, exec: exec_kacisla(yol.to_str()?)? })
    }

    /// Dosya yokken yazılacak kayıt.
    pub fn yeni_kayit(&self) -> String {
        icerik(&self.exec)
    }

    /// `duzenle` gibi, ama eskimiş ajan yolunu da günceller; açılan boş ya da bozuk dosyaya çalışan kayıt ekler.
    /// `var_mi`: komutun gösterdiği dosya duruyor mu.
    pub fn duzenle(&self, eski: &[u8], acik: bool, var_mi: impl Fn(&Path) -> bool) -> Vec<u8> {
        let exec = |d: &str| exec_guncelle(d, self.yol, &self.exec, &var_mi);
        let (mut sonuc, grup_var) = satirlari_duzenle(eski, acik, exec);
        if !grup_var && acik {
            sonuc.extend(self.yeni_kayit().into_bytes());
        }
        sonuc
    }
}

/// Komut ajanın eski yerini ya da artık olmayan bir dosyayı gösteriyorsa yalnız yolu değiştirir, girdiler kalır.
/// Kullanıcının yazdığı başka komuta (ör. `env X=1 …`) dokunmaz. Değişiklik gerekmiyorsa `None`.
fn exec_guncelle(deger: &str, ajan: &Path, exec: &str, var_mi: impl Fn(&Path) -> bool) -> Option<String> {
    let (komut, son) = ilk_kelime(deger)?;
    let komut = Path::new(&komut);
    let eski = komut.is_absolute() && komut != ajan && (komut.file_name() == ajan.file_name() || !var_mi(komut));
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

    #[test]
    fn grup_yorum_ve_satir_sonu_korunur() {
        let ham = b"# Ust yorum\n[Desktop Entry]\nName=Ornek\n# Ic yorum\nExec=/bin/true\n\n[Desktop Action Yeni]\nName=Yeni\nX-GNOME-Autostart-enabled=true\n";
        let kapali = duzenle(ham, false);
        assert_eq!(kapali, b"# Ust yorum\n[Desktop Entry]\nName=Ornek\n# Ic yorum\nExec=/bin/true\n\nX-GNOME-Autostart-enabled=false\n[Desktop Action Yeni]\nName=Yeni\nX-GNOME-Autostart-enabled=true\n");
        assert_eq!(duzenle(&kapali, true), b"# Ust yorum\n[Desktop Entry]\nName=Ornek\n# Ic yorum\nExec=/bin/true\n\nX-GNOME-Autostart-enabled=true\n[Desktop Action Yeni]\nName=Yeni\nX-GNOME-Autostart-enabled=true\n");
        let crlf = b"[Desktop Entry]\r\nName=Test\r\nX-GNOME-Autostart-enabled=true\r\n";
        assert_eq!(duzenle(crlf, false), b"[Desktop Entry]\r\nName=Test\r\nX-GNOME-Autostart-enabled=false\r\n");
        assert_eq!(duzenle(b"[Desktop Entry]\nName=Test", false), b"[Desktop Entry]\nName=Test\nX-GNOME-Autostart-enabled=false");
        assert_eq!(duzenle(b"# \xff\xfe\n[Desktop Entry]\nName=T\n", false), b"# \xff\xfe\n[Desktop Entry]\nName=T\nX-GNOME-Autostart-enabled=false\n");
    }

    #[test]
    fn eski_exec_yolu_guncellenir_kullanicinin_komutu_kalir() {
        let var_mi = |y: &Path| y == Path::new("/bin/sh");
        let e = |d: &str| exec_guncelle(d, Path::new("/yeni/ajan"), "\"/yeni/ajan\"", var_mi);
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
    fn exec_kacislari() {
        assert_eq!(exec_kacisla(r#"/a%b/$x`"\"#).unwrap(), r#""/a%%b/\\$x\\`\\"\\\\""#);
        assert!(exec_kacisla("/a\nExec=kötü").is_none());
    }

    #[test]
    fn grupsuz_dosya() {
        let ajan = AjanKomutu::yeni(Path::new("/yeni/ajan")).unwrap();
        // Ajan boş dosyayı çalışan kayda çevirir; bilinmeyen program için yalnız anahtar yazılır.
        assert_eq!(ajan.duzenle(b"", true, |_| true), ajan.yeni_kayit().as_bytes());
        assert_eq!(ajan.duzenle(b"x\n", false, |_| true), b"x\n");
        assert_eq!(duzenle(b"x\n", false), b"x\n[Desktop Entry]\nX-GNOME-Autostart-enabled=false\n");
        assert_eq!(duzenle(b"", true), b"[Desktop Entry]\nX-GNOME-Autostart-enabled=true");
        assert!(acik_mi(&duzenle(b"", true)) && !acik_mi(&duzenle(b"", false)));
    }

    #[test]
    fn genel_duzenleme_komuta_dokunmaz() {
        let eski = b"[Desktop Entry]\nExec=/eski/ajan -x\nHidden=true\n";
        let ajan = AjanKomutu::yeni(Path::new("/yeni/ajan")).unwrap();
        assert_eq!(duzenle(eski, true), b"[Desktop Entry]\nExec=/eski/ajan -x\nHidden=false\nX-GNOME-Autostart-enabled=true\n");
        let yeni = ajan.duzenle(eski, true, |_| true);
        assert_eq!(yeni, b"[Desktop Entry]\nExec=\"/yeni/ajan\" -x\nHidden=false\nX-GNOME-Autostart-enabled=true\n");
    }
}
