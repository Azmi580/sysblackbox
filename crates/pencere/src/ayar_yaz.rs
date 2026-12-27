//! `ayar.yaml` içinde tek bir ayarı, dosyanın geri kalanına dokunmadan değiştirir.
//!
//! Dosya kullanıcınındır: yorum, sıra, girinti ve tanınmayan anahtarlar olduğu gibi kalır. Bunun için YAML
//! yeniden üretilmez, yalnız ilgili satır düzenlenir. Satır bulucu her YAML biçimini tanımaz; bu yüzden sonuç
//! ayrıştırılıp yalnız istenen değerin değiştiği doğrulanır, doğrulanamazsa dosyaya hiç yazılmaz.

use ortak::ayar::{ros_topic_gecerli, Ayar, EN_COK_ROS_TOPIC};
use rustix::fs::{self, AtFlags, FileType, Mode, OFlags, RenameFlags};
use rustix::io::Errno;
use serde_yaml_ng::{Mapping, Value};
use std::ffi::OsStr;
use std::fs::{DirBuilder, File};
use std::io::{ErrorKind, Read, Write};
use std::ops::Range;
use std::os::fd::OwnedFd;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::LazyLock;

/// `ortak::ayar` bundan büyük dosyayı hiç okumaz.
const EN_BUYUK_DOSYA: usize = 64 * 1024;
/// Bilinen anahtarlar ve değer türleri buradan öğrenilir; `ortak::ayar` ile aynı dosya.
const VARSAYILAN: &str = include_str!("../../../config/varsayilan.yaml");
/// Sınır aranırken bakılan en büyük sayı.
const EN_BUYUK_SAYI: u64 = u32::MAX as u64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deger {
    Mantik(bool),
    Sayi(u64),
    Metin(String),
    Liste(Vec<String>),
    /// Satır kaldırılır; programın varsayılanı geçerli olur.
    VarsayilanaDon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sonuc {
    Yazildi,
    /// Dosya zaten istenen değerdeydi; yazılmadı.
    Degismedi,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hata {
    /// Dosya geçerli YAML değil (yinelenen anahtar dahil); satır 1'den başlar.
    BozukYaml { satir: Option<usize> },
    /// Dosyanın kökü anahtar-değer eşlemesi değil.
    KokEslemeDegil,
    BolumEslemeDegil,
    BilinmeyenAyar,
    DegerTuru,
    SayiAralikDisi { deger: u64, en_az: u64, en_cok: u64 },
    /// Türü doğru ama program bu metni kabul etmiyor.
    MetinGecersiz,
    TopicGecersiz(String),
    TopicYinelendi(String),
    CokTopic { sinir: usize },
    /// Bu biçim (`ajan: {a: 1}`, içinde yorum olan çok satırlı liste...) bozulmadan düzenlenemiyor.
    GuvenliDuzenlenemedi,
    SembolikBag,
    NormalDosyaDegil,
    /// Dosya ya da klasörü başka kullanıcının.
    SahipBaskasi,
    CokBuyuk,
    Utf8Degil,
    /// Okunduktan sonra başka program değiştirdi.
    DosyaDegisti,
    Klasor(ErrorKind),
    Oku(ErrorKind),
    Yaz(ErrorKind),
}

/// `yol`: `ortak::ayar::kullanici_ayar_yolu()`. Hata dönerse dosya değişmemiştir.
pub fn ayar_yaz(yol: &Path, bolum: &str, anahtar: &str, deger: &Deger) -> Result<Sonuc, Hata> {
    let okunan = dosya_oku(yol)?;
    let eski = okunan.as_ref().map_or("", |o| o.metin.as_str());
    let yeni = metni_duzenle(eski, bolum, anahtar, deger)?;
    if yeni == eski {
        return Ok(Sonuc::Degismedi);
    }
    dosya_yaz(yol, okunan.as_ref(), &yeni)?;
    Ok(Sonuc::Yazildi)
}

/// Sayı ayarının programca kabul edilen (en az, en çok) değeri; sayı değilse `None`.
/// Kabul sınırı denenerek bulunur, birkaç on milisaniye sürebilir: sonucu sakla.
pub fn sinirlar(bolum: &str, anahtar: &str) -> Option<(u64, u64)> {
    let varsayilan = varsayilan_deger(bolum, anahtar).ok()?;
    if deger_turu(anahtar, &varsayilan) != Tur::Sayi {
        return None;
    }
    let kabul = |n: u64| varsayilan.as_u64() == Some(n) || program_kabul_eder(bolum, anahtar, n.into());
    let ic = varsayilan.as_u64().unwrap_or(0);
    kabul(ic).then(|| (sinir_ara(ic, 0, &kabul), sinir_ara(ic, EN_BUYUK_SAYI, &kabul)))
}

/// `ic` kabul edilir; `dis` yönünde kabul edilen son sayı.
fn sinir_ara(mut ic: u64, mut dis: u64, kabul: &impl Fn(u64) -> bool) -> u64 {
    if kabul(dis) {
        return dis;
    }
    while ic.abs_diff(dis) > 1 {
        let orta = ic.midpoint(dis);
        if kabul(orta) {
            ic = orta;
        } else {
            dis = orta;
        }
    }
    ic
}

// --- Değer denetimi ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tur {
    Mantik,
    Sayi,
    Metin,
    Liste,
    /// Programın değil, `ros/baslat.sh` betiğinin okuduğu dağıtım adı.
    Dagitim,
}

fn varsayilan_deger(bolum: &str, anahtar: &str) -> Result<Value, Hata> {
    static AGAC: LazyLock<Value> = LazyLock::new(|| serde_yaml_ng::from_str(VARSAYILAN).unwrap_or_default());
    AGAC.get(bolum).and_then(|b| b.get(anahtar)).cloned().ok_or(Hata::BilinmeyenAyar)
}

fn deger_turu(anahtar: &str, varsayilan: &Value) -> Tur {
    match varsayilan {
        Value::Bool(_) => Tur::Mantik,
        Value::Sequence(_) => Tur::Liste,
        Value::String(_) => Tur::Metin,
        // Varsayılanı boş olan iki ayar var; türü yalnız adından anlaşılır.
        Value::Null if anahtar == "ros_dagitimi" => Tur::Dagitim,
        _ => Tur::Sayi,
    }
}

/// Geçersiz değeri program sessizce varsayılana çevirir; ayar değişmediyse kabul edilmemiştir.
fn program_kabul_eder(bolum: &str, anahtar: &str, deger: Value) -> bool {
    static BOS: LazyLock<Ayar> = LazyLock::new(|| Ayar::metinden(""));
    let ic = Mapping::from_iter([(anahtar.into(), deger)]);
    let kok = Mapping::from_iter([(bolum.into(), Value::Mapping(ic))]);
    serde_yaml_ng::to_string(&kok).is_ok_and(|y| Ayar::metinden(&y) != *BOS)
}

/// Denetlenmiş değer; `None` satırın kaldırılması.
fn degeri_denetle(bolum: &str, anahtar: &str, deger: &Deger) -> Result<Option<Value>, Hata> {
    let varsayilan = varsayilan_deger(bolum, anahtar)?;
    let deger = match (deger_turu(anahtar, &varsayilan), deger) {
        (_, Deger::VarsayilanaDon) => return Ok(None),
        (Tur::Mantik, Deger::Mantik(b)) => (*b).into(),
        (Tur::Sayi, Deger::Sayi(n)) => {
            if varsayilan.as_u64() != Some(*n) && !program_kabul_eder(bolum, anahtar, (*n).into()) {
                let (en_az, en_cok) = sinirlar(bolum, anahtar).ok_or(Hata::DegerTuru)?;
                return Err(Hata::SayiAralikDisi { deger: *n, en_az, en_cok });
            }
            (*n).into()
        }
        (Tur::Metin, Deger::Metin(m)) => {
            let ayni = varsayilan.as_str().is_some_and(|v| {
                // Renkte büyük-küçük harf fark etmez; varsayılan rengin küçük harflisi de geçerlidir.
                v == m || (v.starts_with('#') && v.eq_ignore_ascii_case(m))
            });
            if !ayni && !program_kabul_eder(bolum, anahtar, m.as_str().into()) {
                return Err(Hata::MetinGecersiz);
            }
            m.as_str().into()
        }
        (Tur::Dagitim, Deger::Metin(m)) => {
            let gecerli = (1..=32).contains(&m.len()) && m.bytes().all(|b| b.is_ascii_lowercase());
            if !gecerli {
                return Err(Hata::MetinGecersiz);
            }
            m.as_str().into()
        }
        (Tur::Liste, Deger::Liste(l)) => {
            topicleri_denetle(l)?;
            l.iter().map(|t| Value::from(t.as_str())).collect::<Vec<_>>().into()
        }
        _ => return Err(Hata::DegerTuru),
    };
    Ok(Some(deger))
}

fn topicleri_denetle(liste: &[String]) -> Result<(), Hata> {
    if liste.len() > EN_COK_ROS_TOPIC {
        return Err(Hata::CokTopic { sinir: EN_COK_ROS_TOPIC });
    }
    for (i, t) in liste.iter().enumerate() {
        if !ros_topic_gecerli(t) {
            return Err(Hata::TopicGecersiz(t.clone()));
        }
        if liste[..i].contains(t) {
            return Err(Hata::TopicYinelendi(t.clone()));
        }
    }
    Ok(())
}

// --- Metin düzenleme ---

/// Dosyanın yeni içeriği. Değer zaten istenen gibiyse metin aynen döner.
pub fn metni_duzenle(eski: &str, bolum: &str, anahtar: &str, deger: &Deger) -> Result<String, Hata> {
    let deger = degeri_denetle(bolum, anahtar, deger)?;
    if eski.len() > EN_BUYUK_DOSYA {
        return Err(Hata::CokBuyuk);
    }
    let onceki = kok_ayristir(eski)?;
    let bolum_degeri = match onceki.get(bolum) {
        None | Some(Value::Null) => None,
        Some(Value::Mapping(b)) => Some(b),
        Some(_) => return Err(Hata::BolumEslemeDegil),
    };
    let simdiki = bolum_degeri.and_then(|b| b.get(anahtar));
    if simdiki == deger.as_ref() {
        return Ok(eski.to_owned());
    }

    let mut beklenen = onceki.clone();
    let mut ic = bolum_degeri.cloned().unwrap_or_default();
    match &deger {
        Some(d) => ic.insert(anahtar.into(), d.clone()),
        None => ic.shift_remove(anahtar),
    };
    // İçinde anahtar kalmayan bölüm `ajan:` olarak durur ve boş okunur.
    beklenen.insert(bolum.into(), if ic.is_empty() { Value::Null } else { Value::Mapping(ic) });

    let yer = Yer { bolum, anahtar, bolum_var: onceki.contains_key(bolum), anahtar_var: simdiki.is_some() };
    let yeni = satirlari_duzenle(eski, &yer, deger.as_ref()).ok_or(Hata::GuvenliDuzenlenemedi)?;
    if yeni.len() > EN_BUYUK_DOSYA {
        return Err(Hata::CokBuyuk);
    }
    if kok_ayristir(&yeni).ok() != Some(beklenen) {
        return Err(Hata::GuvenliDuzenlenemedi);
    }
    Ok(yeni)
}

fn kok_ayristir(metin: &str) -> Result<Mapping, Hata> {
    match serde_yaml_ng::from_str(metin) {
        Ok(Value::Mapping(m)) => Ok(m),
        Ok(Value::Null) => Ok(Mapping::new()),
        Ok(_) => Err(Hata::KokEslemeDegil),
        Err(h) => Err(Hata::BozukYaml { satir: h.location().map(|k| k.line()) }),
    }
}

struct Yer<'a> {
    bolum: &'a str,
    anahtar: &'a str,
    /// Ayrıştırıcının gördüğü; satır bulucu bulamazsa düzenleme bırakılır.
    bolum_var: bool,
    anahtar_var: bool,
}

struct Satir<'a> {
    /// Metindeki yeri.
    bas: usize,
    /// Satır sonu hariç içerik.
    metin: &'a str,
    /// Satır sonu dahil bitiş.
    bitis: usize,
}

impl Satir<'_> {
    fn girinti(&self) -> usize {
        self.metin.len() - self.metin.trim_start_matches(' ').len()
    }

    /// Boş ve yalnız yorum olan satırlar yapıya katılmaz.
    fn icerik_mi(&self) -> bool {
        let m = self.metin.trim();
        !m.is_empty() && !m.starts_with('#')
    }

    fn liste_ogesi_mi(&self) -> bool {
        let m = self.metin.trim_start_matches(' ');
        m == "-" || m.starts_with("- ")
    }
}

fn satirlara_bol(metin: &str) -> Vec<Satir<'_>> {
    // Dosya başındaki BOM ilk anahtarın parçası sayılmasın.
    let mut bas = if metin.starts_with('\u{feff}') { '\u{feff}'.len_utf8() } else { 0 };
    metin[bas..]
        .split_inclusive('\n')
        .map(|ham| {
            let m = ham.strip_suffix('\n').unwrap_or(ham);
            let s = Satir { bas, metin: m.strip_suffix('\r').unwrap_or(m), bitis: bas + ham.len() };
            bas = s.bitis;
            s
        })
        .collect()
}

fn satirlari_duzenle(eski: &str, yer: &Yer, deger: Option<&Value>) -> Option<String> {
    let satirlar = satirlara_bol(eski);
    let satir_sonu = if eski.split_inclusive('\n').next().is_some_and(|s| s.ends_with("\r\n")) { "\r\n" } else { "\n" };
    let yaz = |d| Some(format!("{}: {}", yer.anahtar, yaml_yaz(d)?));
    if !yer.bolum_var {
        let satir = yaz(deger?)?;
        let bosluk = if satirlar.last().is_none_or(|s| s.metin.trim().is_empty()) { "" } else { satir_sonu };
        let ek = format!("{bosluk}{}:{satir_sonu}  {satir}{satir_sonu}", yer.bolum);
        return Some(araya_ekle(eski, eski.len(), &ek, satir_sonu));
    }

    let kok_girinti = satirlar.iter().find(|s| s.icerik_mi() && !s.metin.starts_with("---"))?.girinti();
    let (bolum_no, sonrasi) = anahtari_bul(&satirlar, 0..satirlar.len(), kok_girinti, yer.bolum)?;
    // `ajan: {a: 1}` ve `ajan: &isim` düzenlenmez.
    let kalan = satirlar[bolum_no].metin[sonrasi..].trim_start();
    if !(kalan.is_empty() || kalan.starts_with('#')) {
        return None;
    }
    let bolum_sonu = (bolum_no + 1..satirlar.len())
        .find(|i| satirlar[*i].icerik_mi() && satirlar[*i].girinti() <= kok_girinti)
        .unwrap_or(satirlar.len());
    let ic = bolum_no + 1..bolum_sonu;
    let ilk = ic.clone().find(|i| satirlar[*i].icerik_mi());
    let girinti = ilk.map_or(kok_girinti + 2, |i| satirlar[i].girinti());

    if !yer.anahtar_var {
        // Bölümün son dolu satırının ardına; sonraki bölümün üstündeki yorumlar yerinde kalır.
        let son = ic.rev().find(|i| satirlar[*i].icerik_mi()).unwrap_or(bolum_no);
        let ek = format!("{:girinti$}{}{satir_sonu}", "", yaz(deger?)?);
        return Some(araya_ekle(eski, satirlar[son].bitis, &ek, satir_sonu));
    }

    let (no, sonrasi) = anahtari_bul(&satirlar, ic.clone(), girinti, yer.anahtar)?;
    let devam = (no + 1..ic.end)
        .take_while(|i| {
            let s = &satirlar[*i];
            !s.icerik_mi() || s.girinti() > girinti || (s.girinti() == girinti && s.liste_ogesi_mi())
        })
        .filter(|i| satirlar[*i].icerik_mi())
        .last()
        .unwrap_or(no);
    // Çok satırlı değerin içindeki yorum silinirdi.
    if satirlar[no + 1..=devam].iter().any(|s| s.metin.contains('#')) {
        return None;
    }
    let s = &satirlar[no];
    let mut yeni = eski[..s.bas].to_owned();
    if let Some(d) = deger {
        let (once, kalan) = s.metin.split_at(sonrasi);
        let eski_deger = degeri_bul(kalan)?;
        let bosluk = if eski_deger.is_empty() { " " } else { &kalan[..eski_deger.start] };
        yeni += &format!("{once}{bosluk}{}{}", yaml_yaz(d)?, &kalan[eski_deger.end..]);
        yeni += &eski[s.bas + s.metin.len()..s.bitis];
    }
    yeni += &eski[satirlar[devam].bitis..];
    Some(yeni)
}

/// Son satırı satır sonuyla bitmeyen dosyada ek, o satıra yapışmaz.
fn araya_ekle(eski: &str, yer: usize, ek: &str, satir_sonu: &str) -> String {
    let (once, sonra) = eski.split_at(yer);
    let eksik = !once.trim_start_matches('\u{feff}').is_empty() && !once.ends_with('\n');
    format!("{once}{}{ek}{sonra}", if eksik { satir_sonu } else { "" })
}

/// Anahtarın satırı ve o satırda iki noktadan sonrası. Birden çok aday varsa `None`.
fn anahtari_bul(satirlar: &[Satir], aralik: Range<usize>, girinti: usize, ad: &str) -> Option<(usize, usize)> {
    let mut adaylar = aralik.filter(|i| satirlar[*i].icerik_mi() && satirlar[*i].girinti() == girinti).filter_map(|i| {
        let (bulunan, sonrasi) = anahtar_coz(&satirlar[i].metin[girinti..])?;
        (bulunan == ad).then_some((i, girinti + sonrasi))
    });
    let ilk = adaylar.next()?;
    adaylar.next().is_none().then_some(ilk)
}

/// `ad:`, `"ad" :` ya da `'ad':`; ad ve iki noktanın hemen sonrası.
fn anahtar_coz(s: &str) -> Option<(&str, usize)> {
    let (ad, bitis) = if s.starts_with(['"', '\'']) {
        let bitis = tirnak_sonu(s)?;
        (&s[1..bitis - 1], bitis)
    } else {
        let bitis = s.match_indices(':').find(|(i, _)| s[i + 1..].is_empty() || s[i + 1..].starts_with([' ', '\t']))?.0;
        (s[..bitis].trim_end(), bitis)
    };
    let sonra = s[bitis..].trim_start_matches([' ', '\t']).strip_prefix(':')?;
    (sonra.is_empty() || sonra.starts_with([' ', '\t'])).then_some((ad, s.len() - sonra.len()))
}

/// Tırnakla başlayan metinde kapanan tırnağın hemen sonrası.
fn tirnak_sonu(s: &str) -> Option<usize> {
    let tirnak = s.chars().next()?;
    let mut harfler = s.char_indices().skip(1).peekable();
    while let Some((i, h)) = harfler.next() {
        if h == '\\' && tirnak == '"' {
            harfler.next();
        } else if h == tirnak {
            // Tek tırnakta '' bir tırnak işaretidir.
            if tirnak == '\'' && harfler.next_if(|(_, h)| *h == '\'').is_some() {
                continue;
            }
            return Some(i + 1);
        }
    }
    None
}

/// İki noktadan sonraki değerin yeri; ardında yalnız boşluk ve yorum kalır. Satırda bitmeyen değerde satırın
/// tamamıdır. Yorumun nerede başladığı anlaşılamazsa `None`.
fn degeri_bul(kalan: &str) -> Option<Range<usize>> {
    let bas = kalan.len() - kalan.trim_start_matches([' ', '\t']).len();
    let d = &kalan[bas..];
    if d.is_empty() || d.starts_with('#') {
        return Some(0..0);
    }
    let bitis = match d.chars().next()? {
        '"' | '\'' => tirnak_sonu(d),
        '[' | '{' => parantez_sonu(d),
        _ => Some(yorumsuz(d).len()),
    };
    let Some(bitis) = bitis else {
        return (!d.contains('#')).then_some(bas..kalan.trim_end().len());
    };
    let artik = &d[bitis..];
    let yorum = artik.trim_start_matches([' ', '\t']);
    let gecerli = yorum.is_empty() || (yorum.starts_with('#') && yorum.len() < artik.len());
    gecerli.then_some(bas..bas + bitis)
}

/// Tırnaksız değer: boşluktan sonra gelen `#` yorum başlatır.
fn yorumsuz(d: &str) -> &str {
    let bitis = d.match_indices('#').find(|(i, _)| d[..*i].ends_with([' ', '\t'])).map_or(d.len(), |(i, _)| i);
    d[..bitis].trim_end()
}

fn parantez_sonu(d: &str) -> Option<usize> {
    let mut derinlik = 0usize;
    let mut i = 0;
    while let Some(h) = d[i..].chars().next() {
        match h {
            '"' | '\'' => {
                i += tirnak_sonu(&d[i..])?;
                continue;
            }
            '[' | '{' => derinlik += 1,
            ']' | '}' => derinlik = derinlik.checked_sub(1)?,
            // Kapanmadan başlayan yorum: değer sonraki satırda sürüyor.
            '#' => return None,
            _ => {}
        }
        i += h.len_utf8();
        if derinlik == 0 {
            return Some(i);
        }
    }
    None
}

fn yaml_yaz(d: &Value) -> Option<String> {
    Some(match d {
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(m) => tirnakla(m),
        Value::Sequence(l) => format!("[{}]", l.iter().map(yaml_yaz).collect::<Option<Vec<_>>>()?.join(", ")),
        _ => return None,
    })
}

/// Çift tırnak: `yes`, `0x1`, `a: b # c` gibi metinler başka türe dönmez.
fn tirnakla(m: &str) -> String {
    let mut s = String::from('"');
    for h in m.chars() {
        match h {
            '"' | '\\' => s.extend(['\\', h]),
            // YAML bunları satır sonu ya da görünmez işaret sayar.
            h if h.is_control() || matches!(h, '\u{2028}' | '\u{2029}' | '\u{feff}') => {
                s += &format!("\\u{:04x}", h as u32);
            }
            _ => s.push(h),
        }
    }
    s.push('"');
    s
}

// --- Dosya ---

struct Okunan {
    metin: String,
    /// Aygıt ve dosya numarası.
    kimlik: (u64, u64),
}

/// Dosya yoksa `None`. Sembolik bağ izlenmez; adlandırılmış boruda beklenmez.
fn dosya_oku(yol: &Path) -> Result<Option<Okunan>, Hata> {
    let bayrak = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let fd = match fs::open(yol, bayrak, Mode::empty()) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return Ok(None),
        Err(Errno::LOOP) => return Err(Hata::SembolikBag),
        // Soket dosyası açılamaz.
        Err(Errno::NXIO) => return Err(Hata::NormalDosyaDegil),
        Err(h) => return Err(Hata::Oku(h.kind())),
    };
    let bilgi = fs::fstat(&fd).map_err(|h| Hata::Oku(h.kind()))?;
    if FileType::from_raw_mode(bilgi.st_mode) != FileType::RegularFile {
        return Err(Hata::NormalDosyaDegil);
    }
    sahibi_denetle(bilgi.st_uid)?;
    let mut ham = Vec::new();
    File::from(fd).take(EN_BUYUK_DOSYA as u64 + 1).read_to_end(&mut ham).map_err(|h| Hata::Oku(h.kind()))?;
    if ham.len() > EN_BUYUK_DOSYA {
        return Err(Hata::CokBuyuk);
    }
    let metin = String::from_utf8(ham).map_err(|_| Hata::Utf8Degil)?;
    Ok(Some(Okunan { metin, kimlik: (bilgi.st_dev, bilgi.st_ino) }))
}

fn sahibi_denetle(uid: u32) -> Result<(), Hata> {
    if uid == rustix::process::geteuid().as_raw() { Ok(()) } else { Err(Hata::SahipBaskasi) }
}

/// Yeni içerik önce yanına yazılır, sonra tek adımda yerine geçer; elektrik kesilse de dosya yarım kalmaz.
fn dosya_yaz(yol: &Path, okunan: Option<&Okunan>, yeni: &str) -> Result<(), Hata> {
    let (Some(klasor), Some(ad)) = (yol.parent(), yol.file_name()) else {
        return Err(Hata::Klasor(ErrorKind::InvalidInput));
    };
    let klasor = klasor_ac(klasor)?;
    let gecici = Gecici::yaz(&klasor, ad, yeni)?;

    // Başka program arada kaydettiyse onun değişikliği ezilmez.
    let simdi = dosya_oku(yol)?;
    let ayni = match (okunan, &simdi) {
        (None, None) => true,
        (Some(o), Some(s)) => o.kimlik == s.kimlik && o.metin == s.metin,
        _ => false,
    };
    if !ayni {
        return Err(Hata::DosyaDegisti);
    }
    gecici.yerine_koy(ad, okunan.is_none())?;
    // İçerik yerinde; klasör kaydının diske inmemesi yalnız ani kapanmada eski dosyayı geri getirir.
    let _ = fs::fsync(&klasor);
    Ok(())
}

fn klasor_ac(yol: &Path) -> Result<OwnedFd, Hata> {
    let hata = |h: Errno| Hata::Klasor(h.kind());
    DirBuilder::new().recursive(true).mode(0o700).create(yol).map_err(|h| Hata::Klasor(h.kind()))?;
    let fd = fs::open(yol, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC, Mode::empty()).map_err(hata)?;
    sahibi_denetle(fs::fstat(&fd).map_err(hata)?.st_uid)?;
    Ok(fd)
}

/// Yerine konmadan bırakılırsa silinen geçici dosya.
struct Gecici<'a> {
    klasor: &'a OwnedFd,
    ad: String,
}

impl<'a> Gecici<'a> {
    fn yaz(klasor: &'a OwnedFd, hedef: &OsStr, icerik: &str) -> Result<Self, Hata> {
        static SIRA: AtomicU32 = AtomicU32::new(0);
        let bayrak = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        for _ in 0..16 {
            let sira = SIRA.fetch_add(1, Ordering::Relaxed);
            let ad = format!(".{}.{}.{sira}.tmp", hedef.to_string_lossy(), std::process::id());
            let fd = match fs::openat(klasor, &ad, bayrak, Mode::RUSR | Mode::WUSR) {
                Ok(fd) => fd,
                Err(Errno::EXIST) => continue,
                Err(h) => return Err(Hata::Yaz(h.kind())),
            };
            let gecici = Gecici { klasor, ad };
            let mut dosya = File::from(fd);
            dosya.write_all(icerik.as_bytes()).and_then(|()| dosya.sync_all()).map_err(|h| Hata::Yaz(h.kind()))?;
            return Ok(gecici);
        }
        Err(Hata::Yaz(ErrorKind::AlreadyExists))
    }

    /// `ilk`: hedef yoktu. Son anda oluştuysa üzerine yazılmaz.
    fn yerine_koy(mut self, hedef: &OsStr, ilk: bool) -> Result<(), Hata> {
        let k = self.klasor;
        let sonuc = if ilk {
            match fs::renameat_with(k, &self.ad, k, hedef, RenameFlags::NOREPLACE) {
                // Bu seçeneği tanımayan dosya sistemi (ör. bazı ağ diskleri).
                Err(Errno::INVAL | Errno::NOSYS) => fs::renameat(k, &self.ad, k, hedef),
                s => s,
            }
        } else {
            fs::renameat(k, &self.ad, k, hedef)
        };
        match sonuc {
            Ok(()) => {
                self.ad.clear();
                Ok(())
            }
            Err(Errno::EXIST) => Err(Hata::DosyaDegisti),
            Err(h) => Err(Hata::Yaz(h.kind())),
        }
    }
}

impl Drop for Gecici<'_> {
    fn drop(&mut self) {
        // Yerine konduysa adı boştur.
        if self.ad.is_empty() {
            return;
        }
        let _ = fs::unlinkat(self.klasor, &self.ad, AtFlags::empty());
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
    use std::path::PathBuf;

    fn sayi(n: u64) -> Deger {
        Deger::Sayi(n)
    }

    fn metin(m: &str) -> Deger {
        Deger::Metin(m.into())
    }

    fn liste(l: &[&str]) -> Deger {
        Deger::Liste(l.iter().map(|s| s.to_string()).collect())
    }

    /// `ajan.yenileme_ms`
    fn yenile(eski: &str, d: Deger) -> Result<String, Hata> {
        metni_duzenle(eski, "ajan", "yenileme_ms", &d)
    }

    fn topicler(eski: &str, d: Deger) -> Result<String, Hata> {
        metni_duzenle(eski, "kara_kutu", "ros_topicleri", &d)
    }

    #[test]
    fn yalniz_deger_degisir() {
        let eski = "# benim ayarım\n\najan:\n    # hızlı olsun\n    yenileme_ms:   500   # yarım saniye\n    \
                    bilinmeyen: [1, {a: b}]\n\n# sonraki\nteshis:\n    pencere_sn: 60\n";
        let yeni = yenile(eski, sayi(750)).unwrap();
        assert_eq!(yeni, eski.replace("500", "750"));
        // CRLF ve son satırda satır sonu olmaması korunur.
        let crlf = eski.replace('\n', "\r\n");
        assert_eq!(yenile(&crlf, sayi(750)).unwrap(), crlf.replace("500", "750"));
        assert_eq!(yenile("ajan:\n  yenileme_ms: 500", sayi(750)).unwrap(), "ajan:\n  yenileme_ms: 750");
        assert_eq!(yenile("\u{feff}ajan:\n  yenileme_ms: 500\n", sayi(750)).unwrap(), "\u{feff}ajan:\n  yenileme_ms: 750\n");
    }

    #[test]
    fn tirnakli_ve_bos_deger() {
        for (eski, yeni) in [
            ("yenileme_ms: '5 # ''00' # y", "yenileme_ms: 750 # y"),
            (r##"yenileme_ms: "a\"# b"  # y"##, "yenileme_ms: 750  # y"),
            (r#""yenileme_ms" : 5"#, r#""yenileme_ms" : 750"#),
            ("'yenileme_ms': 5", "'yenileme_ms': 750"),
            ("yenileme_ms:   # y", "yenileme_ms: 750   # y"),
            ("yenileme_ms:", "yenileme_ms: 750"),
            ("yenileme_ms: a#b", "yenileme_ms: 750"),
            ("yenileme_ms: {a: ']#'} # y", "yenileme_ms: 750 # y"),
        ] {
            assert_eq!(yenile(&format!("ajan:\n  {eski}\n"), sayi(750)).unwrap(), format!("ajan:\n  {yeni}\n"));
        }
    }

    #[test]
    fn olmayan_anahtar_ve_bolum_eklenir() {
        assert_eq!(yenile("", sayi(500)).unwrap(), "ajan:\n  yenileme_ms: 500\n");
        assert_eq!(yenile("# not", sayi(500)).unwrap(), "# not\n\najan:\n  yenileme_ms: 500\n");
        assert_eq!(yenile("a: 1\r\n", sayi(500)).unwrap(), "a: 1\r\n\r\najan:\r\n  yenileme_ms: 500\r\n");
        // Var olan girinti kullanılır, sonraki bölümün yorumu yerinde kalır.
        assert_eq!(
            yenile("ajan:\n   gpu_tarama_sn: 5\n\n# t\nteshis:\n", sayi(500)).unwrap(),
            "ajan:\n   gpu_tarama_sn: 5\n   yenileme_ms: 500\n\n# t\nteshis:\n"
        );
        assert_eq!(yenile("ajan: # x\n  # y\nb: 1", sayi(500)).unwrap(), "ajan: # x\n  yenileme_ms: 500\n  # y\nb: 1");
        assert_eq!(yenile("ajan:", sayi(500)).unwrap(), "ajan:\n  yenileme_ms: 500\n");
        // Aynı ad başka bölümde ya da daha derindeyse karışmaz.
        let eski = "x:\n  yenileme_ms: 1\najan:\n  y:\n    yenileme_ms: 2\n";
        assert_eq!(yenile(eski, sayi(500)).unwrap(), format!("{eski}  yenileme_ms: 500\n"));
    }

    #[test]
    fn varsayilana_donunce_satir_kalkar() {
        let don = Deger::VarsayilanaDon;
        assert_eq!(yenile("ajan:\n  yenileme_ms: 5\n  x: 1\n", don.clone()).unwrap(), "ajan:\n  x: 1\n");
        let tek = yenile("ajan:\n  # y\n  yenileme_ms: 5\n", don.clone()).unwrap();
        assert_eq!(tek, "ajan:\n  # y\n");
        assert_eq!(yenile(&tek, sayi(500)).unwrap(), "ajan:\n  yenileme_ms: 500\n  # y\n");
        for ayni in ["", "b: 1", "ajan:\n  x: 1", "ajan: {x: 1}"] {
            assert_eq!(yenile(ayni, don.clone()).unwrap(), ayni);
        }
        assert_eq!(topicler("kara_kutu:\n  ros_topicleri:\n  - /a\n  - /b\n  acik: true\n", don).unwrap(), "kara_kutu:\n  acik: true\n");
    }

    #[test]
    fn cok_satirli_liste() {
        let beklenen = "kara_kutu:\n  ros_topicleri: [\"/x\", \"/y\"] # n\n  acik: true\n";
        for govde in [" # n\n    - /a\n\n    - '/b'\n", " # n\n  - /a\n", " [/a] # n\n"] {
            let eski = format!("kara_kutu:\n  ros_topicleri:{govde}  acik: true\n");
            assert_eq!(topicler(&eski, liste(&["/x", "/y"])).unwrap(), beklenen);
        }
        let akis = "kara_kutu:\n  ros_topicleri: [/a,\n    /b]\n  # y\n";
        assert_eq!(topicler(akis, liste(&[])).unwrap(), "kara_kutu:\n  ros_topicleri: []\n  # y\n");
        // Listenin içindeki yorum silineceği için dokunulmaz.
        for govde in ["\n    - /a # y\n", "\n    # y\n    - /a\n", " [ # y\n    /a]\n", " [/a,\n    # y\n    /b]\n"] {
            let eski = format!("kara_kutu:\n  ros_topicleri:{govde}");
            assert_eq!(topicler(&eski, liste(&["/x"])), Err(Hata::GuvenliDuzenlenemedi), "{eski}");
        }
    }

    #[test]
    fn duzenlenemeyen_bicimler() {
        for eski in [
            "ajan: {yenileme_ms: 5}",
            "ajan: {}",
            "{ajan: {yenileme_ms: 5}}",
            "{a: 1}",
            "ajan: &x\n  yenileme_ms: 5\n",
            // Çapa kalkarsa takma ad boşa düşer.
            "ajan:\n  yenileme_ms: &x 5\n  b: *x\n",
            "? ajan\n: yenileme_ms: 5\n",
            "\"aj\\u0061n\":\n  yenileme_ms: 5\n",
            "a: 1\n...\n",
        ] {
            assert_eq!(yenile(eski, sayi(500)), Err(Hata::GuvenliDuzenlenemedi), "{eski}");
        }
        // Çok satırlı metnin içindeki benzer satır ayar sanılmaz.
        let tuzak = "a: \"\najan:\n  yenileme_ms: 5\n  \"\n";
        assert!(matches!(yenile(tuzak, sayi(500)), Ok(y) if y.starts_with(tuzak)));
        let tuzak = "ajan:\n  a: |\n   # x\n   yenileme_ms: 5\n  yenileme_ms: 5\n";
        assert_eq!(yenile(tuzak, sayi(500)).unwrap(), "ajan:\n  a: |\n   # x\n   yenileme_ms: 5\n  yenileme_ms: 500\n");
    }

    #[test]
    fn bozuk_dosya() {
        assert!(matches!(yenile("a: 1\nb: [", sayi(500)), Err(Hata::BozukYaml { satir: Some(_) })));
        for yinelenen in ["ajan:\n  yenileme_ms: 5\n  yenileme_ms: 6\n", "ajan:\n  x: 1\najan:\n  y: 1\n"] {
            assert!(matches!(yenile(yinelenen, sayi(500)), Err(Hata::BozukYaml { .. })), "{yinelenen}");
        }
        assert_eq!(yenile("- a", sayi(500)), Err(Hata::KokEslemeDegil));
        assert_eq!(yenile("metin", sayi(500)), Err(Hata::KokEslemeDegil));
        for b in ["ajan: 5", "ajan: [1]", "ajan:\n- a\n"] {
            assert_eq!(yenile(b, sayi(500)), Err(Hata::BolumEslemeDegil));
        }
        let dolu = format!("# {}\n", "x".repeat(EN_BUYUK_DOSYA - 5));
        assert_eq!(yenile(&dolu, sayi(500)), Err(Hata::CokBuyuk));
    }

    #[test]
    fn deger_denetimi() {
        let ust_bar = |a, d| metni_duzenle("", "ust_bar", a, &d);
        assert_eq!(yenile("", sayi(249)), Err(Hata::SayiAralikDisi { deger: 249, en_az: 250, en_cok: 10_000 }));
        assert_eq!(yenile("", metin("500")), Err(Hata::DegerTuru));
        assert_eq!(metni_duzenle("", "ajan", "yok", &sayi(1)), Err(Hata::BilinmeyenAyar));
        assert_eq!(metni_duzenle("", "yok", "yok", &Deger::VarsayilanaDon), Err(Hata::BilinmeyenAyar));
        assert_eq!(ust_bar("cpu_rengi", metin("#12345")), Err(Hata::MetinGecersiz));
        assert_eq!(ust_bar("cpu_rengi", metin("#35c5f0")).unwrap(), "ust_bar:\n  cpu_rengi: \"#35c5f0\"\n");
        assert_eq!(ust_bar("gpu_secimi", metin("OTOMATIK")), Err(Hata::MetinGecersiz));
        assert_eq!(ust_bar("cpu_bicimi", metin("a\nb")), Err(Hata::MetinGecersiz));
        assert_eq!(topicler("", liste(&["scan"])), Err(Hata::TopicGecersiz("scan".into())));
        assert_eq!(topicler("", liste(&["/a", "/a"])), Err(Hata::TopicYinelendi("/a".into())));
        let cok: Vec<String> = (0..=EN_COK_ROS_TOPIC).map(|i| format!("/t{i}")).collect();
        assert_eq!(topicler("", Deger::Liste(cok)), Err(Hata::CokTopic { sinir: EN_COK_ROS_TOPIC }));
        let dagitim = |m| metni_duzenle("", "kara_kutu", "ros_dagitimi", &metin(m));
        assert!(dagitim("humble").unwrap().ends_with("ros_dagitimi: \"humble\"\n"));
        assert_eq!((dagitim("a b"), dagitim("")), (Err(Hata::MetinGecersiz), Err(Hata::MetinGecersiz)));
    }

    #[test]
    fn metin_guvenli_tirnaklanir() {
        for m in ["yes", "%{cpu} # x: y", "\"a\\", "'", "- [a", "ş🌡️", "\u{2028}x\u{feff}", " bosluk "] {
            let yeni = metni_duzenle("", "ust_bar", "cpu_bicimi", &metin(m)).unwrap();
            assert_eq!(Ayar::metinden(&yeni).cpu_bicimi, m);
        }
    }

    /// `config/varsayilan.yaml`'a yeni ayar eklenince burası onu da dener.
    #[test]
    fn butun_ayarlar_varsayilan_dosyada_degisir() {
        let v: Value = serde_yaml_ng::from_str(VARSAYILAN).unwrap();
        for (bolum, ic) in v.as_mapping().unwrap() {
            for (anahtar, eski) in ic.as_mapping().unwrap() {
                let (b, a) = (bolum.as_str().unwrap(), anahtar.as_str().unwrap());
                let yeni = match deger_turu(a, eski) {
                    Tur::Mantik => vec![Deger::Mantik(!eski.as_bool().unwrap())],
                    Tur::Sayi => {
                        let (az, cok) = sinirlar(b, a).unwrap();
                        assert!(az < cok && cok < EN_BUYUK_SAYI, "{b}.{a}");
                        assert!(matches!(metni_duzenle("", b, a, &sayi(cok + 1)), Err(Hata::SayiAralikDisi { .. })));
                        vec![sayi(az), sayi(cok)]
                    }
                    Tur::Liste => vec![liste(&["/a", "/b/c"])],
                    Tur::Dagitim => vec![metin("jazzy")],
                    Tur::Metin if a.ends_with("rengi") => vec![metin("#010203")],
                    Tur::Metin if a == "gpu_secimi" => vec![metin("intel")],
                    Tur::Metin => vec![metin("yeni")],
                };
                for d in yeni {
                    let sonuc = metni_duzenle(VARSAYILAN, b, a, &d).unwrap_or_else(|h| panic!("{b}.{a}: {h:?}"));
                    let farkli = VARSAYILAN.lines().zip(sonuc.lines()).filter(|(e, y)| e != y).count();
                    assert!(farkli <= 1 && sonuc.lines().count() == VARSAYILAN.lines().count(), "{b}.{a}");
                    // Renk değerindeki # ile birlikte yorumların hepsi durur.
                    assert_eq!(sonuc.matches('#').count(), VARSAYILAN.matches('#').count(), "{b}.{a}");
                }
            }
        }
        assert_eq!(sinirlar("ajan", "yenileme_ms"), Some((250, 10_000)));
        assert_eq!(sinirlar("kara_kutu", "ros_domain_id"), Some((0, 232)));
        assert_eq!((sinirlar("ust_bar", "cpu_rengi"), sinirlar("x", "y")), (None, None));
    }

    /// Sabit tohumlu xorshift.
    struct Zar(u64);

    impl Zar {
        fn at(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }

        fn sec<T: Copy>(&mut self, l: &[T]) -> T {
            l[self.at(l.len())]
        }
    }

    #[test]
    fn rastgele_dosyalar() {
        const PARCALAR: &[&str] = &[
            "ajan:", "ajan: {a: 1}", "kara_kutu:", "x:", "---", "...", "# yorum", "", "  # iç yorum", "\t", "'",
            "  yenileme_ms: 500", "  yenileme_ms: 600 # y", "  yenileme_ms:", "    yenileme_ms: 5", "  \"yenileme_ms\": '5'",
            "  ros_topicleri: [/a, /b] # y", "  ros_topicleri:", "  - /a", "    - /b # y", "    - ş", "  ros_topicleri: [",
            "    /a]", "  z: |", "    metin # değil", "  z: \"a", "  b\"", "  acik: true", "  q: &c 1", "  r: *c", "\u{85}",
        ];
        let mut z = Zar(0x5eed_1234_abcd);
        let (mut tamam, mut red) = (0, 0);
        for _ in 0..3_000 {
            let son = z.sec(&["\n", "\n", "\r\n"]);
            let mut eski = String::new();
            for _ in 0..z.at(9) {
                eski += z.sec(PARCALAR);
                eski += son;
            }
            if z.at(4) == 0 {
                eski = eski.trim_end().to_owned();
            }
            let topic = z.at(2) == 0;
            let (b, a) = if topic { ("kara_kutu", "ros_topicleri") } else { ("ajan", "yenileme_ms") };
            let d = match z.at(3) {
                0 => Deger::VarsayilanaDon,
                _ if topic => liste(&["/yeni", "/x"]),
                _ => sayi(700),
            };
            let Ok(yeni) = metni_duzenle(&eski, b, a, &d) else {
                red += 1;
                continue;
            };
            tamam += 1;
            let oku = |m: &str| serde_yaml_ng::from_str::<Value>(m).unwrap();
            let deger = oku(&yeni).get(b).and_then(|v| v.get(a)).cloned();
            assert_eq!(deger.is_none(), d == Deger::VarsayilanaDon, "{eski:?} -> {yeni:?}");
            // Yazılmışsa hiçbir yorum kaybolmaz.
            if d != Deger::VarsayilanaDon {
                assert_eq!(eski.matches('#').count(), yeni.matches('#').count(), "{eski:?} -> {yeni:?}");
            }
            assert_eq!(metni_duzenle(&yeni, b, a, &d).as_ref(), Ok(&yeni), "ikinci yazma değiştirmez");
        }
        assert!(tamam > 300 && red > 300, "{tamam} {red}");
    }

    struct Klasor(PathBuf);

    impl Klasor {
        fn yeni() -> Self {
            static SIRA: AtomicU32 = AtomicU32::new(0);
            let no = SIRA.fetch_add(1, Ordering::Relaxed);
            let k = std::env::temp_dir().join(format!("ayar-yaz-{}-{no}", std::process::id()));
            std::fs::create_dir_all(&k).unwrap();
            Klasor(k)
        }

        fn dosya(&self) -> PathBuf {
            self.0.join("ayar.yaml")
        }

        fn adlar(&self) -> Vec<String> {
            let adlar = std::fs::read_dir(&self.0).unwrap();
            adlar.map(|g| g.unwrap().file_name().into_string().unwrap()).collect()
        }
    }

    impl Drop for Klasor {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn dene(yol: &Path, n: u64) -> Result<Sonuc, Hata> {
        ayar_yaz(yol, "ajan", "yenileme_ms", &sayi(n))
    }

    #[test]
    fn dosya_olusur_ve_guncellenir() {
        let k = Klasor::yeni();
        let yol = k.0.join("alt/sysblackbox/ayar.yaml");
        assert_eq!(ayar_yaz(&yol, "ajan", "yenileme_ms", &Deger::VarsayilanaDon), Ok(Sonuc::Degismedi));
        assert!(!yol.parent().unwrap().exists());
        assert_eq!(dene(&yol, 500), Ok(Sonuc::Yazildi));
        let once = std::fs::metadata(&yol).unwrap();
        assert_eq!(once.permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(yol.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(dene(&yol, 500), Ok(Sonuc::Degismedi));
        assert_eq!(std::fs::metadata(&yol).unwrap().ino(), once.ino());
        assert_eq!(dene(&yol, 600), Ok(Sonuc::Yazildi));
        assert_eq!(std::fs::read_to_string(&yol).unwrap(), "ajan:\n  yenileme_ms: 600\n");
        assert_eq!(std::fs::read_dir(yol.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn uygunsuz_hedefe_dokunulmaz() {
        let k = Klasor::yeni();
        let asil = k.0.join("asil");
        std::fs::write(&asil, "a: 1\n").unwrap();
        symlink(&asil, k.dosya()).unwrap();
        assert_eq!(dene(&k.dosya(), 500), Err(Hata::SembolikBag));
        std::fs::remove_file(k.dosya()).unwrap();
        symlink("olmayan", k.dosya()).unwrap();
        assert_eq!(dene(&k.dosya(), 500), Err(Hata::SembolikBag));
        std::fs::remove_file(k.dosya()).unwrap();
        std::fs::create_dir(k.dosya()).unwrap();
        assert_eq!(dene(&k.dosya(), 500), Err(Hata::NormalDosyaDegil));
        std::fs::remove_dir(k.dosya()).unwrap();
        let _soket = std::os::unix::net::UnixListener::bind(k.dosya()).unwrap();
        assert_eq!(dene(&k.dosya(), 500), Err(Hata::NormalDosyaDegil));
        std::fs::remove_file(k.dosya()).unwrap();
        for (icerik, hata) in [
            (&b"\xff\xfe"[..], Hata::Utf8Degil),
            (&vec![b'#'; EN_BUYUK_DOSYA + 1], Hata::CokBuyuk),
            (b"ajan: {a: 1}", Hata::GuvenliDuzenlenemedi),
        ] {
            std::fs::write(k.dosya(), icerik).unwrap();
            assert_eq!(dene(&k.dosya(), 500), Err(hata));
            assert_eq!(std::fs::read(k.dosya()).unwrap(), icerik);
        }
        assert_eq!(std::fs::read_to_string(&asil).unwrap(), "a: 1\n");
        assert_eq!(k.adlar().len(), 2);
        // Root'un dosyası (testi root çalıştırırsa anlamı kalmaz). Yazma denenmeden, okurken reddedilir.
        if !rustix::process::geteuid().is_root() {
            assert!(matches!(dosya_oku(Path::new("/etc/passwd")), Err(Hata::SahipBaskasi)));
            assert!(matches!(klasor_ac(Path::new("/etc")), Err(Hata::SahipBaskasi)));
        }
    }

    #[test]
    fn arada_degisen_dosya_ezilmez() {
        let k = Klasor::yeni();
        let yol = k.dosya();
        // Okurken yoktu, sonra oluştu.
        std::fs::write(&yol, "a: 1\n").unwrap();
        assert_eq!(dosya_yaz(&yol, None, "x: 1\n"), Err(Hata::DosyaDegisti));
        let okunan = dosya_oku(&yol).unwrap();
        std::fs::write(&yol, "a: 2\n").unwrap();
        assert_eq!(dosya_yaz(&yol, okunan.as_ref(), "x: 1\n"), Err(Hata::DosyaDegisti));
        assert_eq!(std::fs::read_to_string(&yol).unwrap(), "a: 2\n");
        // Okunduktan sonra silindi.
        std::fs::remove_file(&yol).unwrap();
        assert_eq!(dosya_yaz(&yol, okunan.as_ref(), "x: 1\n"), Err(Hata::DosyaDegisti));
        // Denetimden sonra, son anda oluştu.
        let klasor = klasor_ac(&k.0).unwrap();
        let gecici = Gecici::yaz(&klasor, OsStr::new("ayar.yaml"), "x: 1\n").unwrap();
        std::fs::write(&yol, "a: 3\n").unwrap();
        assert_eq!(gecici.yerine_koy(OsStr::new("ayar.yaml"), true), Err(Hata::DosyaDegisti));
        assert_eq!(std::fs::read_to_string(&yol).unwrap(), "a: 3\n");
        assert_eq!(k.adlar(), ["ayar.yaml"], "geçici dosya kalmamalı");
    }

    #[test]
    fn yazilamayan_klasor() {
        let k = Klasor::yeni();
        std::fs::write(k.dosya(), "a: 1\n").unwrap();
        if rustix::process::geteuid().is_root() {
            return;
        }
        std::fs::set_permissions(&k.0, PermissionsExt::from_mode(0o500)).unwrap();
        assert_eq!(dene(&k.dosya(), 500), Err(Hata::Yaz(ErrorKind::PermissionDenied)));
        std::fs::set_permissions(&k.0, PermissionsExt::from_mode(0o700)).unwrap();
        assert_eq!(std::fs::read_to_string(k.dosya()).unwrap(), "a: 1\n");
        let alt = k.dosya().join("ayar.yaml");
        assert_eq!(dene(&alt, 500), Err(Hata::Oku(ErrorKind::NotADirectory)));
    }
}
