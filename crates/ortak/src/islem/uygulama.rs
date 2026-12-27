//! `.desktop` dosyalarından uygulama adı ve simgesi eşleme dizini.
//!
//! Arka planda bir kez taranır; `cgroup` uygulama kimliklerini okunur uygulama
//! adı ve simge adıyla eşleştirir.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::islem::proc::sinirli_metin_oku;
use crate::metin::Dil;

const EN_BUYUK_DESKTOP_DOSYA: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct UygulamaKaydi {
    pub ad: String,
    pub simge: Option<String>,
}

/// `.desktop` kayıtlarından oluşturulan salt-okunur uygulama eşleme dizini.
#[derive(Debug, Default)]
pub struct UygulamaDizini {
    /// Küçük harfli anahtar (dosya kimliği, `StartupWMClass` veya `Exec` adı) -> kayıt indeksi.
    anahtarlar: HashMap<String, usize>,
    kayitlar: Vec<UygulamaKaydi>,
}

impl UygulamaDizini {
    /// Sistemin standart XDG uygulama klasörlerini seçili dile göre bir kez tarar.
    pub fn tara_varsayilan(dil: Dil) -> Self {
        let mut klasorler = Vec::new();
        if let Some(veri_ev) = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".local/share")))
        {
            klasorler.push(veri_ev.join("applications"));
        }

        let veri_dizinleri = env::var_os("XDG_DATA_DIRS")
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        for parca in env::split_paths(&veri_dizinleri) {
            if parca.is_absolute() {
                klasorler.push(parca.join("applications"));
            }
        }

        // Ubuntu 22.04 snap uygulamaları XDG_DATA_DIRS'te olmasa da taranır.
        let snap_klasor = PathBuf::from("/var/lib/snapd/desktop/applications");
        if !klasorler.contains(&snap_klasor) {
            klasorler.push(snap_klasor);
        }

        Self::klasorlerden_tara(&klasorler, dil)
    }

    pub fn klasorlerden_tara(klasorler: &[PathBuf], dil: Dil) -> Self {
        let mut dizin = Self::default();
        for klasor in klasorler {
            dizin.klasor_ekle(klasor, dil);
        }
        dizin
    }

    fn klasor_ekle(&mut self, klasor: &Path, dil: Dil) {
        let Ok(girdiler) = fs::read_dir(klasor) else {
            return;
        };
        for girdi in girdiler.flatten() {
            let yol = girdi.path();
            if yol.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            // Boru açılırsa okuyan iş parçacığı sonsuza dek beklerdi.
            if !fs::metadata(&yol).is_ok_and(|b| b.is_file()) {
                continue;
            }
            let Ok(metin) = sinirli_metin_oku(&yol, EN_BUYUK_DESKTOP_DOSYA) else {
                continue;
            };
            let Some(dosya_kimlik) = yol.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if let Some((kayit, ekstra_anahtarlar)) = desktop_ayristir(&metin, dil) {
                let indeks = self.kayitlar.len();
                self.kayitlar.push(kayit);
                self.anahtarlar
                    .entry(dosya_kimlik.to_ascii_lowercase())
                    .or_insert(indeks);
                for anahtar in ekstra_anahtarlar {
                    self.anahtarlar.entry(anahtar).or_insert(indeks);
                }
            }
        }
    }

    /// `cgroup` uygulama kimliğini kayıtlı bir `.desktop` uygulamasıyla eşleştirir.
    pub fn eslestir(&self, cgroup_kimlik: Option<&str>) -> Option<&UygulamaKaydi> {
        let kimlik = cgroup_kimlik?.trim();
        if kimlik.is_empty() {
            return None;
        }
        let kucuk = kimlik.to_ascii_lowercase();
        if let Some(&idx) = self.anahtarlar.get(&kucuk) {
            return self.kayitlar.get(idx);
        }
        // `org.gnome.Nautilus` gibi ters alan adında son parçayı da dene
        if let Some((_, son)) = kucuk.rsplit_once('.') {
            if let Some(&idx) = self.anahtarlar.get(son) {
                return self.kayitlar.get(idx);
            }
        }
        None
    }
}

fn desktop_ayristir(metin: &str, dil: Dil) -> Option<(UygulamaKaydi, Vec<String>)> {
    let mut gecerli_grup = false;
    let mut ad: Option<String> = None;
    let mut ad_dil: Option<String> = None;
    let mut ad_bolge: Option<String> = None;
    let mut simge: Option<String> = None;
    let mut gizli = false;
    let mut ekstra = Vec::new();

    let (anahtar_bolge, anahtar_dil) = match dil {
        Dil::Tr => ("Name[tr_TR]", "Name[tr]"),
        Dil::En => ("Name[en_US]", "Name[en]"),
    };

    for ham_satir in metin.lines() {
        let satir = ham_satir.trim();
        if satir.is_empty() || satir.starts_with('#') {
            continue;
        }
        if satir.starts_with('[') && satir.ends_with(']') {
            gecerli_grup = satir == "[Desktop Entry]";
            continue;
        }
        if !gecerli_grup {
            continue;
        }
        let Some((anahtar, deger)) = satir.split_once('=') else {
            continue;
        };
        let anahtar = anahtar.trim();
        let deger = deger.trim();
        if anahtar == anahtar_bolge && !deger.is_empty() {
            ad_bolge = Some(deger.to_owned());
            continue;
        }
        if anahtar == anahtar_dil && !deger.is_empty() {
            ad_dil = Some(deger.to_owned());
            continue;
        }
        match anahtar {
            "Name" if ad.is_none() => ad = Some(deger.to_owned()),
            "Icon" if !deger.is_empty() => simge = Some(deger.to_owned()),
            "Hidden" if deger.eq_ignore_ascii_case("true") => gizli = true,
            "StartupWMClass" if !deger.is_empty() => {
                ekstra.push(deger.to_ascii_lowercase());
            }
            "Exec" => {
                if let Some(komut) = exec_ilk_komut(deger) {
                    ekstra.push(komut.to_ascii_lowercase());
                }
            }
            _ => {}
        }
    }

    if gizli {
        return None;
    }
    let son_ad = ad_bolge.or(ad_dil).or(ad)?;
    if son_ad.is_empty() {
        return None;
    }
    Some((
        UygulamaKaydi {
            ad: son_ad,
            simge,
        },
        ekstra,
    ))
}

fn exec_ilk_komut(deger: &str) -> Option<String> {
    let ilk = deger.split_whitespace().next()?.trim_matches('"');
    let ad = Path::new(ilk).file_name()?.to_str()?;
    (!ad.is_empty()).then(|| ad.to_owned())
}
