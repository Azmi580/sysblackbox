//! XDG başlangıç uygulamaları (`.desktop`) okuma, süzme ve atomik düzenleme.
//!
//! Bütün yollar parametre olarak alınabilir; testler gerçek `~/.config`
//! dizinine dokunmadan izole geçici klasörlerde çalışır.

use std::collections::HashSet;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use ortak::metin::{doldur, metin, Dil, Metin};

const EN_BUYUK_DESKTOP: usize = 64 * 1024;
static GECICI_SAYAC: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BaslangicHatasi {
    GecersizAd,
    SembolikBaglanti(String),
    Okunamadi(String),
    KlasorOlusturulamadi(String),
    GeciciDosya(String),
    Yazilamadi(String),
}

impl BaslangicHatasi {
    pub fn mesaj(&self, m: &'static Metin) -> String {
        match self {
            Self::GecersizAd => m.baslangic_hata_gecersiz_ad.to_owned(),
            Self::SembolikBaglanti(d) => doldur(m.baslangic_hata_sembolik, &[("dosya", d)]),
            Self::Okunamadi(d) => doldur(m.baslangic_hata_okunamadi, &[("dosya", d)]),
            Self::KlasorOlusturulamadi(h) => {
                doldur(m.baslangic_hata_klasor_olustur, &[("hata", h)])
            }
            Self::GeciciDosya(h) => doldur(m.baslangic_hata_gecici_dosya, &[("hata", h)]),
            Self::Yazilamadi(h) => doldur(m.baslangic_hata_yazilamadi, &[("hata", h)]),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kaynak {
    Kullanici,
    Sistem,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaslangicKaydi {
    pub dosya_adi: String,
    pub kaynak_yol: PathBuf,
    pub kaynak: Kaynak,
    pub ad: String,
    pub aciklama: String,
    pub etkin: bool,
}

/// `$XDG_CONFIG_HOME/autostart` veya `$HOME/.config/autostart`.
pub fn kullanici_autostart_klasoru() -> Option<PathBuf> {
    let kok = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".config")))?;
    Some(kok.join("autostart"))
}

/// `$XDG_CONFIG_DIRS` (varsayılan `/etc/xdg`) altındaki `autostart` klasörleri.
pub fn sistem_autostart_klasorleri() -> Vec<PathBuf> {
    let ham = env::var_os("XDG_CONFIG_DIRS")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/etc/xdg".into());
    env::split_paths(&ham)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("autostart"))
        .collect()
}

/// `$XDG_CURRENT_DESKTOP` değerini `:` ayırıcısıyla böler.
pub fn mevcut_masaustleri() -> Vec<String> {
    env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Dosya adının yol geçişi içermeyen geçerli bir `.desktop` adı olduğunu doğrular.
pub fn dosya_adi_gecerli_mi(ad: &str) -> bool {
    !ad.is_empty()
        && ad.ends_with(".desktop")
        && ad != ".desktop"
        && !ad.contains('/')
        && !ad.contains('\\')
        && !ad.contains('\0')
        && !ad.contains("..")
}

/// `OnlyShowIn` ve `NotShowIn` kurallarına göre kaydın geçerli masaüstünde görünürlüğünü kontrol eder.
pub fn masaustu_uygun_mu(
    only_show_in: Option<&str>,
    not_show_in: Option<&str>,
    masaustleri: &[String],
) -> bool {
    let eslesir = |liste: &str| -> bool {
        liste
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .any(|oge| masaustleri.iter().any(|m| m.eq_ignore_ascii_case(oge)))
    };

    if let Some(only) = only_show_in {
        if !eslesir(only) {
            return false;
        }
    }
    if let Some(not_in) = not_show_in {
        if eslesir(not_in) {
            return false;
        }
    }
    true
}

/// `TryExec` değerinin çalışır bir dosyaya işaret edip etmediğini denetler.
pub fn try_exec_uygun_mu(try_exec: &str) -> bool {
    let komut = try_exec.trim();
    if komut.is_empty() {
        return true;
    }
    let yol = Path::new(komut);
    if yol.is_absolute() {
        return calistirilabilir_dosya_mi(yol);
    }
    let Some(path_env) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path_env).any(|klasor| calistirilabilir_dosya_mi(&klasor.join(komut)))
}

fn calistirilabilir_dosya_mi(yol: &Path) -> bool {
    let Ok(meta) = fs::metadata(yol) else {
        return false;
    };
    meta.is_file() && (meta.permissions().mode() & 0o111 != 0)
}

/// Yalnız normal dosyaları en fazla `EN_BUYUK_DESKTOP` bayt okur (FIFO/aygıtta takılmaz).
fn sinirli_bayt_oku(yol: &Path) -> Option<Vec<u8>> {
    if !fs::metadata(yol).ok()?.is_file() {
        return None;
    }
    let dosya = File::open(yol).ok()?;
    let mut tampon = Vec::new();
    dosya
        .take((EN_BUYUK_DESKTOP as u64) + 1)
        .read_to_end(&mut tampon)
        .ok()?;
    if tampon.len() > EN_BUYUK_DESKTOP {
        return None;
    }
    Some(tampon)
}

fn sinirli_oku(yol: &Path) -> Option<String> {
    let baytlar = sinirli_bayt_oku(yol)?;
    Some(String::from_utf8_lossy(&baytlar).into_owned())
}

/// Sistem ve kullanıcı klasörlerindeki geçerli başlangıç kayıtlarını listeler.
///
/// Aynı dosya adında kullanıcı kaydı sistem kaydını ezer.
pub fn listele(
    kullanici_klasor: Option<&Path>,
    sistem_klasorleri: &[PathBuf],
    masaustleri: &[String],
    dil: Dil,
) -> Vec<BaslangicKaydi> {
    let mut gorulenler: HashSet<String> = HashSet::new();
    let mut sonuc = Vec::new();

    let mut klasor_tara = |klasor: &Path, kaynak: Kaynak| {
        let Ok(girdiler) = fs::read_dir(klasor) else {
            return;
        };
        let mut yollar: Vec<PathBuf> = girdiler.flatten().map(|g| g.path()).collect();
        yollar.sort();

        for yol in yollar {
            let Some(dosya_adi) = yol.file_name().and_then(|s| s.to_str()).map(str::to_owned)
            else {
                continue;
            };
            if !dosya_adi_gecerli_mi(&dosya_adi) {
                continue;
            }
            if !gorulenler.insert(dosya_adi.clone()) {
                // Kullanıcı veya daha yüksek öncelikli klasör zaten bu dosyayı tanımladı.
                continue;
            }
            let Some(icerik) = sinirli_oku(&yol) else {
                continue;
            };
            if let Some(kayit) =
                desktop_kaydi_ayristir(&dosya_adi, &yol, kaynak, &icerik, masaustleri, dil)
            {
                sonuc.push(kayit);
            }
        }
    };

    if let Some(k) = kullanici_klasor {
        klasor_tara(k, Kaynak::Kullanici);
    }
    for s in sistem_klasorleri {
        klasor_tara(s, Kaynak::Sistem);
    }

    sonuc.sort_by(|a, b| a.ad.to_lowercase().cmp(&b.ad.to_lowercase()));
    sonuc
}

fn desktop_kaydi_ayristir(
    dosya_adi: &str,
    yol: &Path,
    kaynak: Kaynak,
    icerik: &str,
    masaustleri: &[String],
    dil: Dil,
) -> Option<BaslangicKaydi> {
    let mut desktop_entry = false;
    let mut ad: Option<String> = None;
    let mut ad_dil: Option<String> = None;
    let mut ad_bolge: Option<String> = None;
    let mut aciklama: Option<String> = None;
    let mut aciklama_dil: Option<String> = None;
    let mut aciklama_bolge: Option<String> = None;
    let mut only_show_in: Option<String> = None;
    let mut not_show_in: Option<String> = None;
    let mut try_exec: Option<String> = None;
    let mut gizli = false;
    let mut etkin = true;

    let (ad_bolge_k, ad_dil_k, aciklama_bolge_k, aciklama_dil_k) = match dil {
        Dil::Tr => ("Name[tr_TR]", "Name[tr]", "Comment[tr_TR]", "Comment[tr]"),
        Dil::En => ("Name[en_US]", "Name[en]", "Comment[en_US]", "Comment[en]"),
    };

    for ham_satir in icerik.lines() {
        let satir = ham_satir.trim();
        if satir.is_empty() || satir.starts_with('#') {
            continue;
        }
        if satir.starts_with('[') && satir.ends_with(']') {
            desktop_entry = satir == "[Desktop Entry]";
            continue;
        }
        if !desktop_entry {
            continue;
        }
        let Some((anahtar, deger)) = satir.split_once('=') else {
            continue;
        };
        let anahtar = anahtar.trim();
        let deger = deger.trim();
        if anahtar == ad_bolge_k && !deger.is_empty() {
            ad_bolge = Some(deger.to_owned());
            continue;
        }
        if anahtar == ad_dil_k && !deger.is_empty() {
            ad_dil = Some(deger.to_owned());
            continue;
        }
        if anahtar == aciklama_bolge_k && !deger.is_empty() {
            aciklama_bolge = Some(deger.to_owned());
            continue;
        }
        if anahtar == aciklama_dil_k && !deger.is_empty() {
            aciklama_dil = Some(deger.to_owned());
            continue;
        }
        match anahtar {
            "Name" if ad.is_none() => ad = Some(deger.to_owned()),
            "Comment" if aciklama.is_none() => aciklama = Some(deger.to_owned()),
            "Hidden" if deger.eq_ignore_ascii_case("true") => gizli = true,
            "OnlyShowIn" => only_show_in = Some(deger.to_owned()),
            "NotShowIn" => not_show_in = Some(deger.to_owned()),
            "TryExec" => try_exec = Some(deger.to_owned()),
            "X-GNOME-Autostart-enabled" => {
                etkin = !deger.eq_ignore_ascii_case("false");
            }
            _ => {}
        }
    }

    if gizli {
        return None;
    }
    if !masaustu_uygun_mu(only_show_in.as_deref(), not_show_in.as_deref(), masaustleri) {
        return None;
    }
    if let Some(ref te) = try_exec {
        if !try_exec_uygun_mu(te) {
            return None;
        }
    }

    let gorunen_ad = ad_bolge
        .or(ad_dil)
        .or(ad)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| dosya_adi.trim_end_matches(".desktop").to_owned());

    Some(BaslangicKaydi {
        dosya_adi: dosya_adi.to_owned(),
        kaynak_yol: yol.to_path_buf(),
        kaynak,
        ad: gorunen_ad,
        aciklama: aciklama_bolge
            .or(aciklama_dil)
            .or(aciklama)
            .unwrap_or_default(),
        etkin,
    })
}

/// `.desktop` içeriğinde yalnız `[Desktop Entry]` grubundaki `X-GNOME-Autostart-enabled`
/// anahtarını bayt düzeyinde günceller veya ekler; UTF-8 olmayan satırlar dahil geri kalanı
/// bayt bayt korur.
pub fn autostart_anahtarini_duzenle_bayt(icerik: &[u8], etkin: bool) -> Vec<u8> {
    let yeni_satir_govde: &[u8] = if etkin {
        b"X-GNOME-Autostart-enabled=true"
    } else {
        b"X-GNOME-Autostart-enabled=false"
    };

    let satir_sonu: &[u8] = if icerik.windows(2).any(|w| w == b"\r\n") {
        b"\r\n"
    } else {
        b"\n"
    };
    let sonda_yeni_satir = icerik.ends_with(b"\n");

    let mut parcalar: Vec<&[u8]> = Vec::new();
    let mut bas = 0;
    for (i, &b) in icerik.iter().enumerate() {
        if b == b'\n' {
            parcalar.push(&icerik[bas..=i]);
            bas = i + 1;
        }
    }
    if bas < icerik.len() {
        parcalar.push(&icerik[bas..]);
    }

    let mut sonuc = Vec::with_capacity(icerik.len() + 40);
    let mut desktop_entry_icinde = false;
    let mut desktop_entry_goruldu = false;
    let mut anahtar_yazildi = false;

    for parca in &parcalar {
        let (govde, eol): (&[u8], &[u8]) = if let Some(g) = parca.strip_suffix(b"\r\n") {
            (g, b"\r\n")
        } else if let Some(g) = parca.strip_suffix(b"\n") {
            (g, b"\n")
        } else {
            (*parca, b"")
        };
        let kirpilmis = ascii_kirp(govde);

        if kirpilmis.starts_with(b"[") && kirpilmis.ends_with(b"]") {
            if desktop_entry_icinde && !anahtar_yazildi {
                sonuc.extend_from_slice(yeni_satir_govde);
                sonuc.extend_from_slice(satir_sonu);
                anahtar_yazildi = true;
            }
            desktop_entry_icinde = kirpilmis == b"[Desktop Entry]";
            if desktop_entry_icinde {
                desktop_entry_goruldu = true;
            }
            sonuc.extend_from_slice(parca);
            continue;
        }

        if desktop_entry_icinde && !kirpilmis.starts_with(b"#") {
            if let Some(esit_pos) = govde.iter().position(|&b| b == b'=') {
                if ascii_kirp(&govde[..esit_pos]) == b"X-GNOME-Autostart-enabled" {
                    if !anahtar_yazildi {
                        sonuc.extend_from_slice(yeni_satir_govde);
                        sonuc.extend_from_slice(eol);
                        anahtar_yazildi = true;
                    }
                    continue;
                }
            }
        }

        sonuc.extend_from_slice(parca);
    }

    if !anahtar_yazildi {
        if !sonuc.is_empty() && !sonuc.ends_with(b"\n") {
            sonuc.extend_from_slice(satir_sonu);
        }
        if !desktop_entry_goruldu {
            sonuc.extend_from_slice(b"[Desktop Entry]");
            sonuc.extend_from_slice(satir_sonu);
        }
        sonuc.extend_from_slice(yeni_satir_govde);
        if sonda_yeni_satir {
            sonuc.extend_from_slice(satir_sonu);
        }
    }

    sonuc
}

fn ascii_kirp(mut dilim: &[u8]) -> &[u8] {
    while let Some((&ilk, kalan)) = dilim.split_first() {
        if ilk.is_ascii_whitespace() {
            dilim = kalan;
        } else {
            break;
        }
    }
    while let Some((&son, kalan)) = dilim.split_last() {
        if son.is_ascii_whitespace() {
            dilim = kalan;
        } else {
            break;
        }
    }
    dilim
}

/// Başlangıç kaydının etkin/devre dışı durumunu atomik olarak yazar.
///
/// - Sistem kaydıysa kullanıcı klasörüne kopyalanıp kopya değiştirilir.
/// - Hedef dosya sembolik bağlantıysa hedefini ezmez, hata döndürür.
/// - Aynı klasörde benzersiz geçici dosya (`create_new`) + `sync_all` + izin koruma + `rename`.
pub fn durum_degistir(
    kullanici_klasor: &Path,
    kayit: &BaslangicKaydi,
    etkin: bool,
) -> Result<PathBuf, BaslangicHatasi> {
    if !dosya_adi_gecerli_mi(&kayit.dosya_adi) {
        return Err(BaslangicHatasi::GecersizAd);
    }

    let hedef = kullanici_klasor.join(&kayit.dosya_adi);

    // Sembolik bağlantı denetimi: hedef sembolik bağlantıysa kesinlikle ezme
    if let Ok(meta) = fs::symlink_metadata(&hedef) {
        if meta.file_type().is_symlink() {
            return Err(BaslangicHatasi::SembolikBaglanti(kayit.dosya_adi.clone()));
        }
    }

    let okunacak_yol = if hedef.exists() {
        &hedef
    } else {
        &kayit.kaynak_yol
    };

    let mevcut_icerik = sinirli_bayt_oku(okunacak_yol)
        .ok_or_else(|| BaslangicHatasi::Okunamadi(kayit.dosya_adi.clone()))?;
    let yeni_icerik = autostart_anahtarini_duzenle_bayt(&mevcut_icerik, etkin);

    let izinler = fs::metadata(okunacak_yol)
        .map(|m| m.permissions())
        .unwrap_or_else(|_| fs::Permissions::from_mode(0o644));

    fs::create_dir_all(kullanici_klasor)
        .map_err(|e| BaslangicHatasi::KlasorOlusturulamadi(e.to_string()))?;

    // Aynı klasörde benzersiz geçici dosya oluştur (create_new)
    let (mut gecici_dosya, gecici_yol) = benzersiz_gecici_dosya(kullanici_klasor, &kayit.dosya_adi)
        .map_err(|e| BaslangicHatasi::GeciciDosya(e.to_string()))?;

    let yazma_sonucu = (|| -> std::io::Result<()> {
        gecici_dosya.write_all(&yeni_icerik)?;
        gecici_dosya.sync_all()?;
        gecici_dosya.set_permissions(izinler)?;
        drop(gecici_dosya);
        fs::rename(&gecici_yol, &hedef)?;
        Ok(())
    })();

    if let Err(e) = yazma_sonucu {
        let _ = fs::remove_file(&gecici_yol);
        return Err(BaslangicHatasi::Yazilamadi(e.to_string()));
    }

    Ok(hedef)
}

fn benzersiz_gecici_dosya(klasor: &Path, dosya_adi: &str) -> std::io::Result<(File, PathBuf)> {
    let pid = std::process::id();
    for _ in 0..32 {
        let sira = GECICI_SAYAC.fetch_add(1, Ordering::Relaxed);
        let yol = klasor.join(format!(".{dosya_adi}.{pid}.{sira}.tmp"));
        match OpenOptions::new().write(true).create_new(true).open(&yol) {
            Ok(f) => return Ok((f, yol)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "temp file collision",
    ))
}

/// `--demo` modu için gerçek sisteme dokunmayan örnek başlangıç kayıtları.
pub fn demo_kayitlari(dil: Dil) -> Vec<BaslangicKaydi> {
    let m = metin(dil);
    vec![
        BaslangicKaydi {
            dosya_adi: "sistem-paneli.desktop".to_owned(),
            kaynak_yol: PathBuf::from("/demo/sistem-paneli.desktop"),
            kaynak: Kaynak::Kullanici,
            ad: m.baslangic_demo_ajan_ad.to_owned(),
            aciklama: m.baslangic_demo_ajan_aciklama.to_owned(),
            etkin: true,
        },
        BaslangicKaydi {
            dosya_adi: "nm-applet.desktop".to_owned(),
            kaynak_yol: PathBuf::from("/demo/nm-applet.desktop"),
            kaynak: Kaynak::Sistem,
            ad: m.baslangic_demo_ag_ad.to_owned(),
            aciklama: m.baslangic_demo_ag_aciklama.to_owned(),
            etkin: true,
        },
        BaslangicKaydi {
            dosya_adi: "geary.desktop".to_owned(),
            kaynak_yol: PathBuf::from("/demo/geary.desktop"),
            kaynak: Kaynak::Kullanici,
            ad: m.baslangic_demo_eposta_ad.to_owned(),
            aciklama: m.baslangic_demo_eposta_aciklama.to_owned(),
            etkin: false,
        },
    ]
}

#[cfg(test)]
mod testler {
    use super::*;
    use std::os::unix::fs::symlink;

    fn gecici_klasor(ad: &str) -> PathBuf {
        let sira = GECICI_SAYAC.fetch_add(1, Ordering::Relaxed);
        let yol = std::env::temp_dir().join(format!(
            "sp-baslangic-{ad}-{}-{sira}",
            std::process::id()
        ));
        fs::create_dir_all(&yol).unwrap();
        yol
    }

    #[test]
    fn desktop_duzenleme_anahtar_yok_var_ve_baska_grupta() {
        // 1. Anahtar yok -> [Desktop Entry] sonuna eklenir, yorumlar ve diğer grup korunur
        let ham = b"# Ust yorum\n[Desktop Entry]\nName=Ornek\n# Ic yorum\nExec=/bin/true\n\n[Desktop Action Yeni]\nName=Yeni\nX-GNOME-Autostart-enabled=true\n";
        let kapali = autostart_anahtarini_duzenle_bayt(ham, false);
        assert_eq!(
            kapali,
            b"# Ust yorum\n[Desktop Entry]\nName=Ornek\n# Ic yorum\nExec=/bin/true\n\nX-GNOME-Autostart-enabled=false\n[Desktop Action Yeni]\nName=Yeni\nX-GNOME-Autostart-enabled=true\n"
        );

        // 2. Anahtar var -> yerinde değişir, başka gruptaki aynı anahtar bozulmaz
        let acik = autostart_anahtarini_duzenle_bayt(&kapali, true);
        assert_eq!(
            acik,
            b"# Ust yorum\n[Desktop Entry]\nName=Ornek\n# Ic yorum\nExec=/bin/true\n\nX-GNOME-Autostart-enabled=true\n[Desktop Action Yeni]\nName=Yeni\nX-GNOME-Autostart-enabled=true\n"
        );
    }

    #[test]
    fn desktop_duzenleme_crlf_sonda_yeni_satir_yok_ve_utf8_olmayan_baytlar() {
        let crlf = b"[Desktop Entry]\r\nName=Test\r\nX-GNOME-Autostart-enabled=true\r\n";
        let sonuc = autostart_anahtarini_duzenle_bayt(crlf, false);
        assert_eq!(
            sonuc,
            b"[Desktop Entry]\r\nName=Test\r\nX-GNOME-Autostart-enabled=false\r\n"
        );

        let eol_yok = b"[Desktop Entry]\nName=Test";
        let sonuc2 = autostart_anahtarini_duzenle_bayt(eol_yok, false);
        assert_eq!(
            sonuc2,
            b"[Desktop Entry]\nName=Test\nX-GNOME-Autostart-enabled=false"
        );

        // UTF-8 olmayan ham baytlar (ör. Latin-1 / bozuk sekans) bayt bayt korunur
        let utf8_disi = b"# Ham \xff\xfe\xfd yorum\n[Desktop Entry]\nName=Test\n";
        let sonuc3 = autostart_anahtarini_duzenle_bayt(utf8_disi, false);
        assert_eq!(
            sonuc3,
            b"# Ham \xff\xfe\xfd yorum\n[Desktop Entry]\nName=Test\nX-GNOME-Autostart-enabled=false\n"
        );
    }

    #[test]
    fn only_show_in_ve_not_show_in_suzgeci() {
        let ubuntu_gnome = vec!["ubuntu".to_owned(), "GNOME".to_owned()];
        assert!(masaustu_uygun_mu(Some("GNOME;Unity;"), None, &ubuntu_gnome));
        assert!(!masaustu_uygun_mu(Some("KDE;XFCE;"), None, &ubuntu_gnome));
        assert!(!masaustu_uygun_mu(None, Some("GNOME;"), &ubuntu_gnome));
        assert!(masaustu_uygun_mu(None, Some("KDE;"), &ubuntu_gnome));
    }

    #[test]
    fn kullanici_sistemi_ezer_ve_sembolik_baglanti_korunur() {
        let kok = gecici_klasor("ezme");
        let kullanici = kok.join("kullanici");
        let sistem = kok.join("sistem");
        fs::create_dir_all(&kullanici).unwrap();
        fs::create_dir_all(&sistem).unwrap();

        fs::write(
            sistem.join("ornek.desktop"),
            "[Desktop Entry]\nName=Sistem Ornek\nName[tr]=Türkçe Sistem\n",
        )
        .unwrap();
        fs::write(
            sistem.join("gizli.desktop"),
            "[Desktop Entry]\nName=Gizli\nHidden=true\n",
        )
        .unwrap();

        let liste = listele(
            Some(&kullanici),
            &[sistem.clone()],
            &["GNOME".to_owned()],
            Dil::Tr,
        );
        assert_eq!(liste.len(), 1);
        assert_eq!(liste[0].ad, "Türkçe Sistem");
        assert_eq!(liste[0].kaynak, Kaynak::Sistem);
        assert!(liste[0].etkin);

        let liste_en = listele(
            Some(&kullanici),
            &[sistem.clone()],
            &["GNOME".to_owned()],
            Dil::En,
        );
        assert_eq!(liste_en[0].ad, "Sistem Ornek");

        // Sistem kaydını kapat -> kullanıcı klasörüne kopyalanır, sistem dosyası değişmez
        let yazilan = durum_degistir(&kullanici, &liste[0], false).unwrap();
        assert_eq!(yazilan, kullanici.join("ornek.desktop"));
        assert!(!fs::read_to_string(sistem.join("ornek.desktop"))
            .unwrap()
            .contains("X-GNOME-Autostart-enabled"));
        assert!(fs::read_to_string(&yazilan)
            .unwrap()
            .contains("X-GNOME-Autostart-enabled=false"));

        // Sembolik bağlantı hedefi asla ezilmez
        let hedef_gercek = kok.join("gercek.desktop");
        fs::write(&hedef_gercek, "[Desktop Entry]\nName=Gercek\n").unwrap();
        let bag_dosya = kullanici.join("bag.desktop");
        symlink(&hedef_gercek, &bag_dosya).unwrap();
        let bag_kayit = BaslangicKaydi {
            dosya_adi: "bag.desktop".to_owned(),
            kaynak_yol: bag_dosya,
            kaynak: Kaynak::Kullanici,
            ad: "Bag".to_owned(),
            aciklama: String::new(),
            etkin: true,
        };
        assert!(durum_degistir(&kullanici, &bag_kayit, false).is_err());

        let _ = fs::remove_dir_all(&kok);
    }
}
