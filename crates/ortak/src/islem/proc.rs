//! `/proc` dosya sisteminden güvenli ve sınırlı işlem bilgisi okuma.
//!
//! `/proc/PID/cmdline` güvenlik gerekçesiyle asla okunmaz.
//! Tüm dosyalar üst boyut sınırıyla okunur; PID bazlı hatalar sessizce atlanır.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::Instant;

use crate::islem::uygulama::UygulamaDizini;
use crate::islem::IslemBilgisi;

const EN_BUYUK_PROC_DOSYA: usize = 64 * 1024;
const EN_BUYUK_PASSWD: usize = 512 * 1024;

/// `/proc/<pid>/stat` ayrıştırma sonucu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatBilgisi {
    pub comm: String,
    pub utime: u64,
    pub stime: u64,
    pub baslangic_zamani: u64,
    pub rss_sayfa: u64,
}

/// Bir dosyayı en fazla `sinir` bayt okuyarak UTF-8 kayıplı metne çevirir.
pub fn sinirli_metin_oku(yol: &Path, sinir: usize) -> io::Result<String> {
    let dosya = File::open(yol)?;
    let mut tampon = Vec::new();
    dosya
        .take((sinir as u64).saturating_add(1))
        .read_to_end(&mut tampon)?;
    if tampon.len() > sinir {
        tampon.truncate(sinir);
    }
    Ok(String::from_utf8_lossy(&tampon).into_owned())
}

/// `/proc/<pid>/stat` satırını son `')'` karakterine göre güvenli biçimde ayrıştırır.
///
/// Süreç adında boşluk, parantez veya `") R 1"` gibi diziler bulunsa da bozulmaz.
pub fn stat_ayristir(metin: &str) -> Option<StatBilgisi> {
    let ilk_parantez = metin.find('(')?;
    let son_parantez = metin.rfind(')')?;
    if son_parantez <= ilk_parantez {
        return None;
    }

    let comm = metin[ilk_parantez + 1..son_parantez].to_owned();
    let alanlar: Vec<&str> = metin[son_parantez + 1..].split_whitespace().collect();

    // `)` sonrası ilk alan `state` (alan 3).
    // utime = alan 14 (indeks 11), stime = alan 15 (indeks 12),
    // starttime = alan 22 (indeks 19), rss = alan 24 (indeks 21).
    if alanlar.len() <= 21 {
        return None;
    }

    let utime = alanlar[11].parse::<u64>().ok()?;
    let stime = alanlar[12].parse::<u64>().ok()?;
    let baslangic_zamani = alanlar[19].parse::<u64>().ok()?;
    let rss_ham = alanlar[21].parse::<i64>().ok()?;
    let rss_sayfa = rss_ham.max(0) as u64;

    Some(StatBilgisi {
        comm,
        utime,
        stime,
        baslangic_zamani,
        rss_sayfa,
    })
}

/// `/proc/<pid>/status` içeriğinden gerçek UID değerini okur.
pub fn status_uid_ayristir(metin: &str) -> Option<u32> {
    for satir in metin.lines() {
        if let Some(deger) = satir.strip_prefix("Uid:") {
            return deger.split_whitespace().next()?.parse::<u32>().ok();
        }
    }
    None
}

/// `/proc/<pid>/io` içeriğinden `read_bytes` ve `write_bytes` değerlerini okur.
pub fn io_ayristir(metin: &str) -> (Option<u64>, Option<u64>) {
    let mut okuma = None;
    let mut yazma = None;
    for satir in metin.lines() {
        if let Some(v) = satir.strip_prefix("read_bytes:") {
            okuma = v.trim().parse::<u64>().ok();
        } else if let Some(v) = satir.strip_prefix("write_bytes:") {
            yazma = v.trim().parse::<u64>().ok();
        }
    }
    (okuma, yazma)
}

/// `/proc/<pid>/cgroup` satırından çıkarılan uygulama eşleme bilgisi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CgroupUygulama {
    /// Aynı uygulamanın alt süreçlerini gruplamak için benzersiz cgroup birim adı.
    pub birim: String,
    /// `.desktop` dizininde aranacak uygulama kimliği.
    pub kimlik: String,
}

/// `/proc/<pid>/cgroup` satırlarından uygulama cgroup birimini ve kimliğini çıkarır.
///
/// - `app-*.scope` / `app-*.service` (systemd / GNOME / Flatpak)
/// - `snap.<paket>.<uygulama>.<uuid>.scope` veya `snap.<paket>.<uygulama>-<uuid>.scope`
///   (`.service` ile biten snap birimleri arka plan servisi sayılır, eşlenmez.)
pub fn cgroup_uygulama_bilgisi(metin: &str) -> Option<CgroupUygulama> {
    for satir in metin.lines() {
        let yol = satir.rsplit(':').next()?;
        for parca in yol.split('/').rev() {
            if let Some(kimlik) = snap_scope_kimligi(parca) {
                return Some(CgroupUygulama {
                    birim: parca.to_owned(),
                    kimlik,
                });
            }

            let govde = if let Some(g) = parca
                .strip_prefix("app-")
                .and_then(|s| s.strip_suffix(".scope"))
            {
                g
            } else if let Some(g) = parca
                .strip_prefix("app-")
                .and_then(|s| s.strip_suffix(".service"))
            {
                g
            } else {
                continue;
            };

            let temiz = systemd_kimlik_temizle(govde);
            if !temiz.is_empty() {
                return Some(CgroupUygulama {
                    birim: parca.to_owned(),
                    kimlik: temiz,
                });
            }
        }
    }
    None
}

/// `snap.<paket>.<uygulama>.<uuid>.scope` veya `snap.<paket>.<uygulama>-<uuid>.scope`
/// biçimindeki birimden `<paket>_<uygulama>` (.desktop dosya adı) çıkarır.
/// `.service` ile biten snap birimleri uygulama sayılmaz (`None`).
fn snap_scope_kimligi(parca: &str) -> Option<String> {
    let govde = parca.strip_prefix("snap.")?.strip_suffix(".scope")?;
    let (paket, kalan) = govde.split_once('.')?;
    if paket.is_empty() || kalan.is_empty() {
        return None;
    }

    let uygulama = if let Some((uyg, _)) = kalan.split_once('.') {
        // snap.<paket>.<uygulama>.<uuid>.scope
        uyg
    } else {
        // snap.<paket>.<uygulama>-<uuid>.scope
        snap_uuid_soneki_soy(kalan)
    };

    if uygulama.is_empty() {
        return None;
    }
    Some(format!("{paket}_{uygulama}"))
}

/// `<uygulama>-<uuid>` biçiminde sondaki UUID (8-4-4-4-12 hex) veya hex/sayı ekini soyar.
fn snap_uuid_soneki_soy(kalan: &str) -> &str {
    // Standart 36 karakterlik UUID soneki: -xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx
    // Ad ASCII olmayabilir; `get` karakter ortasından bölmeye çalışınca None döner.
    if let Some(bolum) = kalan.len().checked_sub(37).and_then(|i| kalan.get(i..)) {
        let b = bolum.as_bytes();
        if b[0] == b'-'
            && b[9] == b'-'
            && b[14] == b'-'
            && b[19] == b'-'
            && b[24] == b'-'
            && bolum[1..]
                .bytes()
                .enumerate()
                .all(|(i, ch)| matches!(i, 8 | 13 | 18 | 23) || ch.is_ascii_hexdigit())
        {
            return &kalan[..kalan.len() - 37];
        }
    }

    // Kısa hex veya sayısal sonek: -<en az 6 hex veya tümü rakam>
    if let Some((sol, sag)) = kalan.rsplit_once('-') {
        let sonek_mi = !sag.is_empty()
            && (sag.chars().all(|c| c.is_ascii_digit())
                || (sag.len() >= 6 && sag.chars().all(|c| c.is_ascii_hexdigit())));
        if sonek_mi && !sol.is_empty() {
            return sol;
        }
    }

    kalan
}

/// Aynı uygulama cgroup'undaki süreçlere yanıltıcı olmayan adlar atar.
///
/// En eski süreç (en küçük `baslangic_zamani`, eşitse en küçük `pid`) uygulamanın
/// adını alır; aynı cgroup'taki diğer alt süreçler `"comm (Uygulama Adı)"` olur.
pub fn uygulama_adlarini_coz(
    islemler: &mut [IslemBilgisi],
    cgroup_eslemeleri: &[Option<(String, String)>],
) {
    // Her cgroup birimi için en eski sürecin indeksini bul
    let mut en_eski: HashMap<&str, (u64, u32, usize)> = HashMap::new();
    for (idx, (islem, esleme)) in islemler.iter().zip(cgroup_eslemeleri).enumerate() {
        let Some((birim, _)) = esleme.as_ref() else {
            continue;
        };
        let aday = (islem.baslangic_zamani, islem.pid, idx);
        match en_eski.get(birim.as_str()) {
            Some(&(eski_bas, eski_pid, _))
                if (eski_bas, eski_pid) <= (aday.0, aday.1) => {}
            _ => {
                en_eski.insert(birim.as_str(), aday);
            }
        }
    }

    for (idx, (islem, esleme)) in islemler.iter_mut().zip(cgroup_eslemeleri).enumerate() {
        let Some((birim, uygulama_adi)) = esleme.as_ref() else {
            continue;
        };
        let ana_surec_mi = en_eski
            .get(birim.as_str())
            .is_some_and(|&(_, _, ana_idx)| ana_idx == idx);
        if ana_surec_mi {
            islem.ad = uygulama_adi.clone();
        } else {
            islem.ad = format!("{} ({})", islem.comm, uygulama_adi);
        }
    }
}

fn systemd_kimlik_temizle(ham: &str) -> String {
    // `@instance` ekini at
    let mut s = ham.split('@').next().unwrap_or(ham).to_owned();

    // Systemd `\x2d` kaçışlarını `-` yap
    s = systemd_kacis_coz(&s);

    // Bilinen başlatıcı öneklerini soy (ör. gnome-, flatpak-, snap-)
    for onek in ["gnome-", "flatpak-", "kde-", "ubuntu-", "snap-"] {
        if let Some(kalan) = s.strip_prefix(onek) {
            if !kalan.is_empty() {
                s = kalan.to_owned();
                break;
            }
        }
    }

    // Sondaki `-<sayı>` veya `-<en az 6 hex karakter>` benzersiz oturum ekini soy
    if let Some((sol, sag)) = s.rsplit_once('-') {
        let sayi_veya_hex = !sag.is_empty()
            && (sag.chars().all(|c| c.is_ascii_digit())
                || (sag.len() >= 6 && sag.chars().all(|c| c.is_ascii_hexdigit())));
        if sayi_veya_hex && !sol.is_empty() {
            s = sol.to_owned();
        }
    }

    s.trim().to_owned()
}

fn systemd_kacis_coz(metin: &str) -> String {
    let baytlar = metin.as_bytes();
    let mut sonuc = Vec::with_capacity(baytlar.len());
    let mut i = 0;
    while i < baytlar.len() {
        if baytlar[i] == b'\\' && i + 3 < baytlar.len() && baytlar[i + 1] == b'x' {
            if let Ok(hex) = std::str::from_utf8(&baytlar[i + 2..i + 4]) {
                if let Ok(deger) = u8::from_str_radix(hex, 16) {
                    sonuc.push(deger);
                    i += 4;
                    continue;
                }
            }
        }
        sonuc.push(baytlar[i]);
        i += 1;
    }
    String::from_utf8_lossy(&sonuc).into_owned()
}

/// İki ölçüm arasındaki tüm-işlemci CPU yüzdesini hesaplar (`%100 = tüm çekirdekler dolu`).
///
/// Sayaç geri giderse veya süre/sabitler geçersizse `0.0` döner.
pub fn cpu_yuzdesi_hesapla(
    onceki_tik: u64,
    yeni_tik: u64,
    gecen_sn: f64,
    clk_tck: u64,
    cekirdek_sayisi: usize,
) -> f32 {
    if yeni_tik < onceki_tik
        || !gecen_sn.is_finite()
        || gecen_sn <= 0.0
        || clk_tck == 0
        || cekirdek_sayisi == 0
    {
        return 0.0;
    }
    let delta_tik = yeni_tik - onceki_tik;
    let islem_sn = delta_tik as f64 / clk_tck as f64;
    let yuzde = (islem_sn / (gecen_sn * cekirdek_sayisi as f64)) * 100.0;
    if yuzde.is_finite() {
        yuzde.clamp(0.0, 100.0) as f32
    } else {
        0.0
    }
}

/// `/etc/passwd` dosyasından UID -> kullanıcı adı eşlemesini yükler.
pub fn passwd_yukle(yol: &Path) -> HashMap<u32, String> {
    let mut harita = HashMap::new();
    let Ok(metin) = sinirli_metin_oku(yol, EN_BUYUK_PASSWD) else {
        return harita;
    };
    for satir in metin.lines() {
        let mut bolumler = satir.split(':');
        let Some(ad) = bolumler.next() else { continue };
        let _parola = bolumler.next();
        let Some(uid_str) = bolumler.next() else { continue };
        if let Ok(uid) = uid_str.parse::<u32>() {
            if !ad.is_empty() {
                harita.entry(uid).or_insert_with(|| ad.to_owned());
            }
        }
    }
    harita
}

/// Bir PID için `/proc/<pid>/stat` ve `/proc/<pid>/status` üzerinden kimlik doğrulama bilgisi okur.
pub fn pid_kimlik_oku(pid: u32) -> Option<(u64, u32)> {
    let kok = Path::new("/proc").join(pid.to_string());
    let stat_metin = sinirli_metin_oku(&kok.join("stat"), EN_BUYUK_PROC_DOSYA).ok()?;
    let stat = stat_ayristir(&stat_metin)?;
    let status_metin = sinirli_metin_oku(&kok.join("status"), EN_BUYUK_PROC_DOSYA).ok()?;
    let uid = status_uid_ayristir(&status_metin)?;
    Some((stat.baslangic_zamani, uid))
}

#[derive(Clone, Copy)]
struct OncekiOrnek {
    cpu_tik: u64,
    okuma_bayt: Option<u64>,
    yazma_bayt: Option<u64>,
}

/// Süreç listesini monotonik zaman farkıyla tarayan `/proc` okuyucusu.
pub struct ProcTarayici {
    clk_tck: u64,
    sayfa_boyu: u64,
    cekirdek_sayisi: usize,
    kullanicilar: HashMap<u32, String>,
    onceki: HashMap<(u32, u64), OncekiOrnek>,
    son_tarama: Option<Instant>,
    /// Kullanıcı adı, disk hızı ve uygulama eşleşmesi de istenir.
    ayrintili: bool,
}

impl ProcTarayici {
    pub fn yeni() -> Self {
        let clk_tck = rustix::param::clock_ticks_per_second().max(1);
        let sayfa_boyu = rustix::param::page_size() as u64;
        let cekirdek_sayisi = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        let kullanicilar = passwd_yukle(Path::new("/etc/passwd"));

        Self {
            clk_tck,
            sayfa_boyu,
            cekirdek_sayisi,
            kullanicilar,
            onceki: HashMap::new(),
            son_tarama: None,
            ayrintili: true,
        }
    }

    /// Yalnız ad, CPU ve RAM gerekenler için: işlem başına dört yerine bir dosya okunur.
    /// `kullanici` ve disk alanları boş kalır, `uid` `/proc/PID` klasörünün sahibidir, uygulama eşlenmez.
    pub fn yalin() -> Self {
        Self {
            clk_tck: rustix::param::clock_ticks_per_second().max(1),
            sayfa_boyu: rustix::param::page_size() as u64,
            cekirdek_sayisi: std::thread::available_parallelism().map_or(1, |n| n.get()),
            kullanicilar: HashMap::new(),
            onceki: HashMap::new(),
            son_tarama: None,
            ayrintili: false,
        }
    }

    pub fn tara(&mut self, uygulamalar: &UygulamaDizini) -> Vec<IslemBilgisi> {
        let simdi = Instant::now();
        let gecen_sn = self
            .son_tarama
            .map(|eski| simdi.saturating_duration_since(eski).as_secs_f64())
            .unwrap_or(0.0);

        let Ok(girdiler) = fs::read_dir("/proc") else {
            return Vec::new();
        };

        let mut yeni_onceki = HashMap::with_capacity(self.onceki.len().max(128));
        let mut liste = Vec::with_capacity(self.onceki.len().max(128));
        let mut cgroup_eslemeleri: Vec<Option<(String, String)>> =
            Vec::with_capacity(self.onceki.len().max(128));

        for girdi in girdiler.flatten() {
            let ad_os = girdi.file_name();
            let Some(ad_str) = ad_os.to_str() else {
                continue;
            };
            let Ok(pid) = ad_str.parse::<u32>() else {
                continue;
            };

            let yol = girdi.path();
            let Ok(stat_metin) = sinirli_metin_oku(&yol.join("stat"), EN_BUYUK_PROC_DOSYA) else {
                continue;
            };
            let Some(stat) = stat_ayristir(&stat_metin) else {
                continue;
            };

            let uid = if self.ayrintili {
                sinirli_metin_oku(&yol.join("status"), EN_BUYUK_PROC_DOSYA)
                    .ok()
                    .and_then(|m| status_uid_ayristir(&m))
            } else {
                fs::metadata(&yol).ok().map(|b| b.uid())
            };
            let Some(uid) = uid else {
                continue;
            };

            let ek_oku = |ad: &str| {
                self.ayrintili
                    .then(|| sinirli_metin_oku(&yol.join(ad), EN_BUYUK_PROC_DOSYA).ok())
                    .flatten()
            };
            let (okuma_toplam, yazma_toplam) = ek_oku("io").map_or((None, None), |m| io_ayristir(&m));
            let cgroup_bilgi = ek_oku("cgroup").and_then(|m| cgroup_uygulama_bilgisi(&m));

            let (simge, uygulama_mi, esleme) = match cgroup_bilgi
                .as_ref()
                .and_then(|cg| uygulamalar.eslestir(Some(&cg.kimlik)).map(|k| (cg, k)))
            {
                Some((cg, kayit)) => (
                    kayit.simge.clone(),
                    true,
                    Some((cg.birim.clone(), kayit.ad.clone())),
                ),
                None => (None, false, None),
            };

            let cpu_tik = stat.utime.saturating_add(stat.stime);
            let anahtar = (pid, stat.baslangic_zamani);

            let (cpu_yuzde, disk_okuma, disk_yazma) =
                if let Some(eski) = self.onceki.get(&anahtar) {
                    let cpu = cpu_yuzdesi_hesapla(
                        eski.cpu_tik,
                        cpu_tik,
                        gecen_sn,
                        self.clk_tck,
                        self.cekirdek_sayisi,
                    );
                    let okuma_hiz = match (eski.okuma_bayt, okuma_toplam) {
                        (Some(e), Some(y)) if gecen_sn > 0.0 => {
                            Some((y.saturating_sub(e) as f64 / gecen_sn) as u64)
                        }
                        (_, Some(_)) => Some(0),
                        _ => None,
                    };
                    let yazma_hiz = match (eski.yazma_bayt, yazma_toplam) {
                        (Some(e), Some(y)) if gecen_sn > 0.0 => {
                            Some((y.saturating_sub(e) as f64 / gecen_sn) as u64)
                        }
                        (_, Some(_)) => Some(0),
                        _ => None,
                    };
                    (cpu, okuma_hiz, yazma_hiz)
                } else {
                    (0.0, okuma_toplam.map(|_| 0), yazma_toplam.map(|_| 0))
                };

            yeni_onceki.insert(
                anahtar,
                OncekiOrnek {
                    cpu_tik,
                    okuma_bayt: okuma_toplam,
                    yazma_bayt: yazma_toplam,
                },
            );

            let kullanici = if self.ayrintili {
                self.kullanicilar
                    .get(&uid)
                    .cloned()
                    .unwrap_or_else(|| uid.to_string())
            } else {
                String::new()
            };

            liste.push(IslemBilgisi {
                pid,
                baslangic_zamani: stat.baslangic_zamani,
                uid,
                kullanici,
                comm: stat.comm.clone(),
                ad: stat.comm,
                simge,
                uygulama_mi,
                cpu_yuzde,
                ram_bayt: stat.rss_sayfa.saturating_mul(self.sayfa_boyu),
                disk_okuma_bayt_sn: disk_okuma,
                disk_yazma_bayt_sn: disk_yazma,
            });
            cgroup_eslemeleri.push(esleme);
        }

        uygulama_adlarini_coz(&mut liste, &cgroup_eslemeleri);
        self.onceki = yeni_onceki;
        self.son_tarama = Some(simdi);
        liste
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn ascii_disi_snap_adi_paniklemez() {
        let ad = "ş".repeat(30);
        assert_eq!(snap_uuid_soneki_soy(&ad), ad);
    }

    #[test]
    fn stat_ayristirma_bosluk_parantez_ve_sahte_bitis() {
        // Süreç adı içinde boşluk, parantez ve ") R 1" bulunuyor
        let satir = "4321 (garip (isim) ) R 1) S 100 4321 4321 0 -1 4194304 10 0 0 0 250 150 0 0 20 0 4 0 987654 100000 512 18446744073709551615\n";
        let s = stat_ayristir(satir).expect("stat ayrıştırılmalı");
        assert_eq!(s.comm, "garip (isim) ) R 1");
        assert_eq!(s.utime, 250);
        assert_eq!(s.stime, 150);
        assert_eq!(s.baslangic_zamani, 987654);
        assert_eq!(s.rss_sayfa, 512);
    }

    #[test]
    fn yalin_tarama_ayni_surecleri_gorur() {
        let dizin = UygulamaDizini::default();
        let kendi = |t: &mut ProcTarayici| {
            t.tara(&dizin).into_iter().find(|i| i.pid == std::process::id()).expect("kendi süreci")
        };
        let (tam, yalin) = (kendi(&mut ProcTarayici::yeni()), kendi(&mut ProcTarayici::yalin()));
        assert_eq!(
            (&tam.comm, tam.baslangic_zamani, tam.uid),
            (&yalin.comm, yalin.baslangic_zamani, yalin.uid)
        );
        assert!(yalin.ram_bayt > 0 && yalin.disk_okuma_bayt_sn.is_none());
    }

    #[test]
    fn cpu_farki_ve_geri_giden_sayac() {
        // 4 çekirdekli sistemde 2 saniyede 200 tik (clk_tck=100) = 2 sn CPU / (2 sn * 4) = %25
        let y = cpu_yuzdesi_hesapla(100, 300, 2.0, 100, 4);
        assert!((y - 25.0).abs() < 0.01);

        // Sayaç geri giderse 0,0 dönmeli
        assert_eq!(cpu_yuzdesi_hesapla(500, 400, 2.0, 100, 4), 0.0);
        // Süre 0 ise 0,0
        assert_eq!(cpu_yuzdesi_hesapla(100, 300, 0.0, 100, 4), 0.0);
    }

    #[test]
    fn cgroup_uygulama_kimligi_cikarimi() {
        let g1 = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-gnome-firefox-123456.scope\n";
        assert_eq!(
            cgroup_uygulama_bilgisi(g1).map(|c| c.kimlik).as_deref(),
            Some("firefox")
        );

        let g2 = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-flatpak-org.mozilla.firefox-9876.scope\n";
        assert_eq!(
            cgroup_uygulama_bilgisi(g2).map(|c| c.kimlik).as_deref(),
            Some("org.mozilla.firefox")
        );

        let g3 = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-org.gnome.Terminal@autostart.service\n";
        assert_eq!(
            cgroup_uygulama_bilgisi(g3).map(|c| c.kimlik).as_deref(),
            Some("org.gnome.Terminal")
        );

        let g4 = "0::/user.slice/user-1000.slice/user@1000.service/session.slice/dbus.service\n";
        assert_eq!(cgroup_uygulama_bilgisi(g4), None);

        let g5 = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-gnome-gnome\\x2dsystem\\x2dmonitor-42.scope\n";
        assert_eq!(
            cgroup_uygulama_bilgisi(g5).map(|c| c.kimlik).as_deref(),
            Some("gnome-system-monitor")
        );
    }

    #[test]
    fn snap_scope_kimligi_ve_servis_reddi() {
        let s1 = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/snap.firefox.firefox.1234abcd-5678-90ef-1234-567890abcdef.scope\n";
        assert_eq!(
            cgroup_uygulama_bilgisi(s1).map(|c| c.kimlik).as_deref(),
            Some("firefox_firefox")
        );

        let s2 = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/snap.code.code-1234abcd-5678-90ef-1234-567890abcdef.scope\n";
        assert_eq!(
            cgroup_uygulama_bilgisi(s2).map(|c| c.kimlik).as_deref(),
            Some("code_code")
        );

        // .service ile biten snap birimleri uygulama sayılmaz
        let s3 = "0::/system.slice/snap.cups.cupsd.service\n";
        assert_eq!(cgroup_uygulama_bilgisi(s3), None);
    }

    #[test]
    fn ayni_cgrouptaki_alt_surecler_yaniltici_ad_almaz() {
        let ornek = |pid: u32, baslangic: u64, comm: &str| IslemBilgisi {
            pid,
            baslangic_zamani: baslangic,
            uid: 1000,
            kullanici: "kullanici".to_owned(),
            comm: comm.to_owned(),
            ad: comm.to_owned(),
            simge: Some("code".to_owned()),
            uygulama_mi: true,
            cpu_yuzde: 0.0,
            ram_bayt: 0,
            disk_okuma_bayt_sn: None,
            disk_yazma_bayt_sn: None,
        };

        let mut liste = vec![
            ornek(300, 100, "bash"),
            ornek(200, 100, "code"), // aynı başlangıç zamanı, küçük PID -> ana süreç
            ornek(400, 150, "python3"),
        ];
        let esleme = vec![
            Some(("app-code.scope".to_owned(), "Kod Editörü".to_owned())),
            Some(("app-code.scope".to_owned(), "Kod Editörü".to_owned())),
            Some(("app-code.scope".to_owned(), "Kod Editörü".to_owned())),
        ];

        uygulama_adlarini_coz(&mut liste, &esleme);
        assert_eq!(liste[1].ad, "Kod Editörü");
        assert_eq!(liste[0].ad, "bash (Kod Editörü)");
        assert_eq!(liste[2].ad, "python3 (Kod Editörü)");
        assert!(liste.iter().all(|i| i.uygulama_mi));
    }
}
