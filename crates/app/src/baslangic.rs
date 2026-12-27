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
pub const AJAN_BASLANGIC_DOSYASI: &str = "sysblackbox.desktop";
static GECICI_SAYAC: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BaslangicHatasi {
    KlasorBulunamadi,
    GecersizAd,
    GecersizAjanYolu,
    SembolikBaglanti(String),
    Okunamadi(String),
    KlasorOlusturulamadi(String),
    GeciciDosya(String),
    Yazilamadi(String),
}

impl BaslangicHatasi {
    pub fn mesaj(&self, m: &'static Metin) -> String {
        match self {
            Self::KlasorBulunamadi => m.baslangic_hata_klasor_yok.to_owned(),
            Self::GecersizAd => m.baslangic_hata_gecersiz_ad.to_owned(),
            Self::GecersizAjanYolu => m.baslangic_hata_ajan_yolu.to_owned(),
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
                let anahtar = ascii_kirp(&govde[..esit_pos]);
                let deger = ascii_kirp(&govde[esit_pos + 1..]);
                if anahtar == b"X-GNOME-Autostart-enabled" {
                    if !anahtar_yazildi {
                        sonuc.extend_from_slice(yeni_satir_govde);
                        sonuc.extend_from_slice(eol);
                        anahtar_yazildi = true;
                    }
                    continue;
                }
                if etkin && anahtar == b"Hidden" && deger.eq_ignore_ascii_case(b"true") {
                    sonuc.extend_from_slice(b"Hidden=false");
                    sonuc.extend_from_slice(eol);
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

/// Exec değeri iki kez çözülür: önce `.desktop` metni (`\\`), sonra tırnak içi; `%` ayrıca katlanır.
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

/// Yeni oluşturulan ajan `.desktop` dosyasının şablon içeriğini üretir.
fn ajan_desktop_icerigi(exec: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=sysblackbox\n\
         Comment=CPU ve sıcaklığı üst barda gösterir\nExec={exec} --gecikmeli\n\
         Icon=utilities-system-monitor\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    )
}

/// Ajanın kullanıcı başlangıç kaydının etkin olup olmadığını okur.
pub fn ajan_kaydi_durumu() -> bool {
    let Some(klasor) = kullanici_autostart_klasoru() else {
        return false;
    };
    ajan_kaydi_durumu_klasorde(&klasor)
}

/// Verilen autostart klasöründe ajan başlangıç kaydının etkinliğini denetler.
pub fn ajan_kaydi_durumu_klasorde(kullanici_klasor: &Path) -> bool {
    let dosya = kullanici_klasor.join(AJAN_BASLANGIC_DOSYASI);
    let Some(icerik) = sinirli_bayt_oku(&dosya) else {
        return false;
    };
    let (mut grupta, mut gizli, mut acik) = (false, false, true);
    for satir in icerik.split(|&b| b == b'\n').map(ascii_kirp) {
        if satir.starts_with(b"[") && satir.ends_with(b"]") {
            grupta = satir == b"[Desktop Entry]";
        } else if grupta && !satir.starts_with(b"#") {
            if let Some(esit_pos) = satir.iter().position(|&b| b == b'=') {
                let anahtar = ascii_kirp(&satir[..esit_pos]);
                let deger = ascii_kirp(&satir[esit_pos + 1..]);
                match anahtar {
                    b"Hidden" => gizli |= deger.eq_ignore_ascii_case(b"true"),
                    b"X-GNOME-Autostart-enabled" => {
                        acik = !deger.eq_ignore_ascii_case(b"false");
                    }
                    _ => {}
                }
            }
        }
    }
    acik && !gizli
}

/// Ajanın kullanıcı başlangıç kaydını etkinleştirir veya devre dışı bırakır.
pub fn ajan_kaydini_ayarla(acik: bool, ajan_yolu: &Path) -> Result<(), BaslangicHatasi> {
    let klasor = kullanici_autostart_klasoru().ok_or(BaslangicHatasi::KlasorBulunamadi)?;
    ajan_kaydini_ayarla_klasorde(&klasor, acik, ajan_yolu)
}

/// Verilen autostart klasöründe ajan başlangıç kaydını atomik olarak ayarlar.
pub fn ajan_kaydini_ayarla_klasorde(
    kullanici_klasor: &Path,
    acik: bool,
    ajan_yolu: &Path,
) -> Result<(), BaslangicHatasi> {
    let hedef = kullanici_klasor.join(AJAN_BASLANGIC_DOSYASI);
    match fs::symlink_metadata(&hedef) {
        Ok(meta) if meta.file_type().is_symlink() => {
            Err(BaslangicHatasi::SembolikBaglanti(
                AJAN_BASLANGIC_DOSYASI.to_owned(),
            ))
        }
        Ok(_) => {
            let kayit = BaslangicKaydi {
                dosya_adi: AJAN_BASLANGIC_DOSYASI.to_owned(),
                kaynak_yol: hedef,
                kaynak: Kaynak::Kullanici,
                ad: String::new(),
                aciklama: String::new(),
                etkin: !acik,
            };
            durum_degistir(kullanici_klasor, &kayit, acik)?;
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if !acik {
                return Ok(());
            }
            let exec = ajan_yolu
                .to_str()
                .and_then(exec_kacisla)
                .ok_or(BaslangicHatasi::GecersizAjanYolu)?;
            let icerik = ajan_desktop_icerigi(&exec);

            fs::create_dir_all(kullanici_klasor)
                .map_err(|err| BaslangicHatasi::KlasorOlusturulamadi(err.to_string()))?;

            let (mut gecici_dosya, gecici_yol) =
                benzersiz_gecici_dosya(kullanici_klasor, AJAN_BASLANGIC_DOSYASI)
                    .map_err(|err| BaslangicHatasi::GeciciDosya(err.to_string()))?;

            let yazma_sonucu = (|| -> std::io::Result<()> {
                gecici_dosya.write_all(icerik.as_bytes())?;
                gecici_dosya.sync_all()?;
                gecici_dosya.set_permissions(fs::Permissions::from_mode(0o644))?;
                drop(gecici_dosya);
                fs::rename(&gecici_yol, &hedef)?;
                Ok(())
            })();

            if let Err(err) = yazma_sonucu {
                let _ = fs::remove_file(&gecici_yol);
                return Err(BaslangicHatasi::Yazilamadi(err.to_string()));
            }
            Ok(())
        }
        Err(_) => Err(BaslangicHatasi::Okunamadi(
            AJAN_BASLANGIC_DOSYASI.to_owned(),
        )),
    }
}

/// `--demo` modu için gerçek sisteme dokunmayan örnek başlangıç kayıtları.
pub fn demo_kayitlari(dil: Dil) -> Vec<BaslangicKaydi> {
    let m = metin(dil);
    vec![
        BaslangicKaydi {
            dosya_adi: "sysblackbox.desktop".to_owned(),
            kaynak_yol: PathBuf::from("/demo/sysblackbox.desktop"),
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

    #[test]
    fn ajan_desktop_icerigi_ajan_sablonuyla_bayt_bayt_ayni() {
        let exec = exec_kacisla("/opt/bir yer/sysblackbox-ajan").unwrap();
        let uretilen = ajan_desktop_icerigi(&exec);
        let beklenen = "[Desktop Entry]\n\
            Type=Application\n\
            Name=sysblackbox\n\
            Comment=CPU ve sıcaklığı üst barda gösterir\n\
            Exec=\"/opt/bir yer/sysblackbox-ajan\" --gecikmeli\n\
            Icon=utilities-system-monitor\n\
            Terminal=false\n\
            X-GNOME-Autostart-enabled=true\n";
        assert_eq!(uretilen.as_bytes(), beklenen.as_bytes());

        // crates/agent/src/otomatik.rs içindeki şablonla birebir eşleştiğini doğrula.
        let otomatik_kaynak = include_str!("../../agent/src/otomatik.rs");
        let fonk_basi = otomatik_kaynak
            .find("fn icerik(exec: &str) -> String")
            .expect("otomatik.rs içinde fn icerik bulunamadı");
        let govde = &otomatik_kaynak[fonk_basi..];
        let sablon_basi = govde.find("\"[Desktop Entry]").unwrap() + 1;
        let sablon_sonu = govde[sablon_basi..].find("\"\n").unwrap() + sablon_basi;
        let ham_sablon = &govde[sablon_basi..sablon_sonu];
        // Rust satır devamı (`\\\n` + baştaki boşluklar) ve `\n` kaçışını çöz.
        let mut cozulmus = String::new();
        let mut it = ham_sablon.chars().peekable();
        while let Some(c) = it.next() {
            if c == '\\' {
                match it.next() {
                    Some('n') => cozulmus.push('\n'),
                    Some('\n') => {
                        while matches!(it.peek(), Some(' ' | '\t')) {
                            it.next();
                        }
                    }
                    Some(diger) => cozulmus.push(diger),
                    None => break,
                }
            } else {
                cozulmus.push(c);
            }
        }
        let ajan_uretilen = cozulmus.replace("{exec}", &exec);
        assert_eq!(uretilen.as_bytes(), ajan_uretilen.as_bytes());
    }

    #[test]
    fn exec_kacisla_ozel_karakter_bosluk_turkce_ve_kontrol() {
        assert_eq!(
            exec_kacisla(r#"/a%b/$x`"\"#).as_deref(),
            Some(r#""/a%%b/\\$x\\`\\"\\\\""#)
        );
        assert_eq!(
            exec_kacisla("/opt/bir yer/sysblackbox-ajan").as_deref(),
            Some("\"/opt/bir yer/sysblackbox-ajan\"")
        );
        assert_eq!(
            exec_kacisla("/ev/özgür/çalışma/ajan").as_deref(),
            Some("\"/ev/özgür/çalışma/ajan\"")
        );
        assert!(exec_kacisla("/a\nExec=kotu").is_none());
        assert!(exec_kacisla("/a\0b").is_none());
        assert!(exec_kacisla("/a\rb").is_none());

        let kok = gecici_klasor("gecersiz-yol");
        let klasor = kok.join("autostart");
        assert_eq!(
            ajan_kaydini_ayarla_klasorde(&klasor, true, Path::new("/a\nExec=kotu")),
            Err(BaslangicHatasi::GecersizAjanYolu)
        );
        assert_eq!(
            ajan_kaydini_ayarla_klasorde(&klasor, true, Path::new("/a\0b")),
            Err(BaslangicHatasi::GecersizAjanYolu)
        );
        assert!(!klasor.exists());
        let _ = fs::remove_dir_all(&kok);
    }

    #[test]
    fn hidden_true_yalniz_acarken_ve_desktop_entry_grubunda_duzeltilir() {
        let ham = b"[Desktop Entry]\nName=Ornek\nHidden=true\nX-GNOME-Autostart-enabled=false\n[Desktop Action Ek]\nHidden=true\n";
        let acik = autostart_anahtarini_duzenle_bayt(ham, true);
        assert_eq!(
            acik,
            b"[Desktop Entry]\nName=Ornek\nHidden=false\nX-GNOME-Autostart-enabled=true\n[Desktop Action Ek]\nHidden=true\n"
        );

        let bosluklu_crlf =
            b"[Desktop Entry]\r\n#Hidden=true\r\nHidden = True\r\nX-GNOME-Autostart-enabled=false\r\n";
        let acik_crlf = autostart_anahtarini_duzenle_bayt(bosluklu_crlf, true);
        assert_eq!(
            acik_crlf,
            b"[Desktop Entry]\r\n#Hidden=true\r\nHidden=false\r\nX-GNOME-Autostart-enabled=true\r\n"
        );

        // Kapatırken Hidden=true satırına dokunulmaz.
        let kapali = autostart_anahtarini_duzenle_bayt(ham, false);
        assert_eq!(kapali, ham);
    }

    #[test]
    fn ajan_kaydi_durumu_klasorde_kurallari() {
        let kok = gecici_klasor("durum-oku");
        let dosya = kok.join(AJAN_BASLANGIC_DOSYASI);

        // Dosya yok -> false
        assert!(!ajan_kaydi_durumu_klasorde(&kok));

        // Başka grupta enabled=false ve Hidden=true -> true
        fs::write(
            &dosya,
            "[Desktop Entry]\nName=sysblackbox\n[Desktop Action b]\nX-GNOME-Autostart-enabled=false\nHidden=true\n",
        )
        .unwrap();
        assert!(ajan_kaydi_durumu_klasorde(&kok));

        // CRLF + boşluklu X-GNOME-Autostart-enabled = False -> false
        fs::write(&dosya, "[Desktop Entry]\r\n X-GNOME-Autostart-enabled = False \r\n").unwrap();
        assert!(!ajan_kaydi_durumu_klasorde(&kok));

        // Yorum satırındaki #Hidden=true yok sayılır -> true
        fs::write(&dosya, "[Desktop Entry]\n#Hidden=true\n").unwrap();
        assert!(ajan_kaydi_durumu_klasorde(&kok));

        // Hidden=true + enabled=true -> false
        fs::write(
            &dosya,
            "[Desktop Entry]\nHidden=true\nX-GNOME-Autostart-enabled=true\n",
        )
        .unwrap();
        assert!(!ajan_kaydi_durumu_klasorde(&kok));

        let _ = fs::remove_dir_all(&kok);
    }

    #[test]
    fn ajan_kaydini_ayarla_yokken_kapatma_ve_acma() {
        let kok = gecici_klasor("yokken-ayarla");
        let klasor = kok.join("autostart");
        let ajan = Path::new("/opt/bir yer/sysblackbox-ajan");

        // Dosya yok + acik=false -> klasör bile oluşmaz
        ajan_kaydini_ayarla_klasorde(&klasor, false, ajan).unwrap();
        assert!(!klasor.exists());
        assert!(!ajan_kaydi_durumu_klasorde(&klasor));

        // Dosya yok + acik=true -> dosya oluşur, izin 0o644, geçici .tmp kalmaz, içerik birebir
        ajan_kaydini_ayarla_klasorde(&klasor, true, ajan).unwrap();
        let hedef = klasor.join(AJAN_BASLANGIC_DOSYASI);
        assert!(hedef.exists());
        assert_eq!(
            fs::metadata(&hedef).unwrap().permissions().mode() & 0o777,
            0o644
        );
        let girdiler: Vec<_> = fs::read_dir(&klasor).unwrap().flatten().collect();
        assert_eq!(girdiler.len(), 1);
        assert_eq!(girdiler[0].file_name(), AJAN_BASLANGIC_DOSYASI);

        let beklenen = ajan_desktop_icerigi(&exec_kacisla(ajan.to_str().unwrap()).unwrap());
        assert_eq!(fs::read(&hedef).unwrap(), beklenen.as_bytes());
        assert!(ajan_kaydi_durumu_klasorde(&klasor));

        let _ = fs::remove_dir_all(&kok);
    }

    #[test]
    fn ajan_kaydini_ayarla_varolan_dosyayi_ve_izinleri_korur() {
        let kok = gecici_klasor("varolan-ayarla");
        let hedef = kok.join(AJAN_BASLANGIC_DOSYASI);
        let baslangic = "# Kullanici notu\n\
            [Desktop Entry]\n\
            Type=Application\n\
            Name=sysblackbox\n\
            Exec=/opt/eski/sysblackbox-ajan\n\
            X-Benim-Alanim=42\n\
            Hidden=true\n\
            X-GNOME-Autostart-enabled=false\n";
        fs::write(&hedef, baslangic).unwrap();
        fs::set_permissions(&hedef, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(!ajan_kaydi_durumu_klasorde(&kok));

        ajan_kaydini_ayarla_klasorde(&kok, true, Path::new("/opt/yeni/ajan")).unwrap();
        assert!(ajan_kaydi_durumu_klasorde(&kok));
        let guncel = fs::read_to_string(&hedef).unwrap();
        assert!(guncel.contains("# Kullanici notu\n"));
        assert!(guncel.contains("X-Benim-Alanim=42\n"));
        assert!(guncel.contains("Hidden=false\n"));
        assert!(guncel.contains("X-GNOME-Autostart-enabled=true\n"));
        assert_eq!(
            fs::metadata(&hedef).unwrap().permissions().mode() & 0o777,
            0o600
        );

        ajan_kaydini_ayarla_klasorde(&kok, false, Path::new("/opt/yeni/ajan")).unwrap();
        assert!(!ajan_kaydi_durumu_klasorde(&kok));
        let kapali = fs::read_to_string(&hedef).unwrap();
        assert!(kapali.contains("# Kullanici notu\n"));
        assert!(kapali.contains("X-Benim-Alanim=42\n"));
        assert!(kapali.contains("X-GNOME-Autostart-enabled=false\n"));
        assert_eq!(
            fs::metadata(&hedef).unwrap().permissions().mode() & 0o777,
            0o600
        );

        let _ = fs::remove_dir_all(&kok);
    }

    #[test]
    fn ajan_kaydini_ayarla_sembolik_ve_kopuk_baga_dokunmaz() {
        let kok = gecici_klasor("sembolik-bag");
        let gercek = kok.join("gercek.desktop");
        let bag = kok.join(AJAN_BASLANGIC_DOSYASI);
        let ilk_icerik = b"[Desktop Entry]\nName=Gercek\n";
        fs::write(&gercek, ilk_icerik).unwrap();
        symlink(&gercek, &bag).unwrap();

        assert_eq!(
            ajan_kaydini_ayarla_klasorde(&kok, true, Path::new("/opt/ajan")),
            Err(BaslangicHatasi::SembolikBaglanti(
                AJAN_BASLANGIC_DOSYASI.to_owned()
            ))
        );
        assert_eq!(
            ajan_kaydini_ayarla_klasorde(&kok, false, Path::new("/opt/ajan")),
            Err(BaslangicHatasi::SembolikBaglanti(
                AJAN_BASLANGIC_DOSYASI.to_owned()
            ))
        );
        assert_eq!(fs::read(&gercek).unwrap(), ilk_icerik);

        // Hedefi sil -> kopuk sembolik bağ
        fs::remove_file(&gercek).unwrap();
        assert_eq!(
            ajan_kaydini_ayarla_klasorde(&kok, true, Path::new("/opt/ajan")),
            Err(BaslangicHatasi::SembolikBaglanti(
                AJAN_BASLANGIC_DOSYASI.to_owned()
            ))
        );
        assert!(fs::symlink_metadata(&bag).unwrap().file_type().is_symlink());

        let _ = fs::remove_dir_all(&kok);
    }

    #[test]
    fn yeni_hata_varyantlari_metinlerle_eslesir() {
        for dil in [Dil::Tr, Dil::En] {
            let m = metin(dil);
            assert_eq!(
                BaslangicHatasi::KlasorBulunamadi.mesaj(m),
                m.baslangic_hata_klasor_yok
            );
            assert_eq!(
                BaslangicHatasi::GecersizAjanYolu.mesaj(m),
                m.baslangic_hata_ajan_yolu
            );
        }
    }
}
