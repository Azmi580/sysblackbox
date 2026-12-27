//! Arka plan ajanı (`sysblackbox-agent`) yaşam döngüsü yönetimi.
//!
//! Çalışan ajanı `$XDG_RUNTIME_DIR/sysblackbox/ajan.kilit` dosyası ve
//! `/proc/locks` üzerinden bulur, `pidfd` açtıktan SONRA süreç kimliğini,
//! yürütülebilir adını ve açık kilit tanıtıcısını doğrular; yalnızca
//! doğrulanmış `pidfd` üzerine `SIGTERM` gönderir (asla `SIGKILL` veya
//! `kill(pid)` kullanmaz).

use ortak::islem::proc::{pid_kimlik_oku, sinirli_metin_oku};
use ortak::metin::{doldur, Metin};
use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::fs::{major, minor};
use rustix::io::Errno;
use rustix::process::{self, Pid, PidfdFlags, Signal};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::ErrorKind;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

const AJAN_IKILI_ADI: &str = "sysblackbox-agent";
const KURULU_AJAN_YOLU: &str = "/usr/bin/sysblackbox-agent";
const KILIT_DOSYA_ADI: &str = "ajan.kilit";
const EN_BUYUK_PROC_LOCKS: usize = 4 * 1024 * 1024;
const KAPANMA_ZAMAN_ASIMI: Duration = Duration::from_secs(10);
const BASLAMA_ZAMAN_ASIMI: Duration = Duration::from_secs(5);
const BASLAMA_KONTROL_ARALIGI: Duration = Duration::from_millis(30);

/// Doğrulanmış arka plan ajanı süreci.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AjanSureci {
    pub pid: u32,
    pub baslangic_zamani: u64,
    pub exe: PathBuf,
}

/// Ajan bulma veya yeniden başlatma sırasında oluşabilecek hatalar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AjanYonetHatasi {
    CalismaKlasoruYok,
    KilitSembolikBag,
    KilitNormalDosyaDegil,
    KilitBaskaKullanici,
    KilitOkunamadi(String),
    ProcLocksOkunamadi(String),
    PidfdDesteklenmiyor,
    PidfdAcilamadi(String),
    Dogrulanamadi,
    BaskaKullanici,
    AjanDegil,
    KilitDogrulanamadi,
    AjanIkiliBulunamadi,
    SinyalHatasi(String),
    KapanmaZamanAsimi,
    Baslatilamadi(String),
    ErkenCikti,
    BaslamaZamanAsimi,
}

impl AjanYonetHatasi {
    /// Kullanıcıya gösterilecek yerelleştirilmiş hata iletisini üretir.
    pub fn mesaj(&self, m: &'static Metin) -> String {
        match self {
            Self::CalismaKlasoruYok => m.ajan_yonet_hata_klasor_yok.to_owned(),
            Self::KilitSembolikBag => m.ajan_yonet_hata_kilit_bag.to_owned(),
            Self::KilitNormalDosyaDegil => m.ajan_yonet_hata_kilit_dosya.to_owned(),
            Self::KilitBaskaKullanici => m.ajan_yonet_hata_kilit_sahip.to_owned(),
            Self::KilitOkunamadi(h) => doldur(m.ajan_yonet_hata_kilit_oku, &[("hata", h)]),
            Self::ProcLocksOkunamadi(h) => doldur(m.ajan_yonet_hata_proc_locks, &[("hata", h)]),
            Self::PidfdDesteklenmiyor => m.ajan_yonet_hata_pidfd_yok.to_owned(),
            Self::PidfdAcilamadi(h) => doldur(m.ajan_yonet_hata_pidfd_ac, &[("hata", h)]),
            Self::Dogrulanamadi => m.ajan_yonet_hata_dogrulanamadi.to_owned(),
            Self::BaskaKullanici => m.ajan_yonet_hata_baska_kullanici.to_owned(),
            Self::AjanDegil => m.ajan_yonet_hata_ajan_degil.to_owned(),
            Self::KilitDogrulanamadi => m.ajan_yonet_hata_kilit_dogrula.to_owned(),
            Self::AjanIkiliBulunamadi => m.ajan_yonet_hata_ikili_yok.to_owned(),
            Self::SinyalHatasi(h) => doldur(m.ajan_yonet_hata_sinyal, &[("hata", h)]),
            Self::KapanmaZamanAsimi => m.ajan_yonet_hata_kapanma_sure.to_owned(),
            Self::Baslatilamadi(h) => doldur(m.ajan_yonet_hata_baslat, &[("hata", h)]),
            Self::ErkenCikti => m.ajan_yonet_hata_erken_cikti.to_owned(),
            Self::BaslamaZamanAsimi => m.ajan_yonet_hata_baslama_sure.to_owned(),
        }
    }
}

/// Çalışan `sysblackbox-agent` sürecini çalışma klasöründeki kilit üzerinden bulur ve doğrular.
pub fn bul() -> Result<Option<AjanSureci>, AjanYonetHatasi> {
    let klasor = ortak::calisma_klasoru().ok_or(AjanYonetHatasi::CalismaKlasoruYok)?;
    bul_klasorde(&klasor)
}

/// Başlangıç kaydı veya yeniden başlatma için ajan ikili yolunu öncelik sırasıyla bulur:
/// doğrulanan çalışan ajan -> panelin yanındaki dosya -> `/usr/bin/sysblackbox-agent`.
pub fn ajan_yolu_bul() -> Option<PathBuf> {
    let calisan_exe = bul().ok().flatten().map(|s| s.exe);
    let panel_exe = std::env::current_exe().ok();
    ajan_ikili_yolu_sec(
        calisan_exe.as_deref(),
        panel_exe.as_deref(),
        Path::new(KURULU_AJAN_YOLU),
    )
}

/// Çalışan ajanı güvenli biçimde kapatıp yenisini başlatır ve kilidi aldığını doğrular.
pub fn yeniden_baslat() -> Result<AjanSureci, AjanYonetHatasi> {
    let klasor = ortak::calisma_klasoru().ok_or(AjanYonetHatasi::CalismaKlasoruYok)?;
    let panel_yolu = std::env::current_exe().ok();
    yeniden_baslat_ic(
        &klasor,
        panel_yolu.as_deref(),
        Path::new(KURULU_AJAN_YOLU),
        &[],
        KAPANMA_ZAMAN_ASIMI,
        BASLAMA_ZAMAN_ASIMI,
    )
}

fn kendi_uid() -> u32 {
    process::getuid().as_raw()
}

fn kendi_pid() -> u32 {
    std::process::id()
}

/// `/proc/locks` içeriğinde verilen `(maj, min, ino)` için etkin `FLOCK` + `WRITE` kilidini
/// tutan PID'i bulur. Bekleyen (`->`), `READ`, `POSIX` ve `OFDLCK` satırları sayılmaz.
pub(crate) fn proc_locks_pid_bul(icerik: &str, maj: u32, min: u32, ino: u64) -> Option<u32> {
    for satir in icerik.lines() {
        let mut alanlar = satir.split_whitespace();
        let Some(sira) = alanlar.next() else {
            continue;
        };
        let Some(no) = sira.strip_suffix(':') else {
            continue;
        };
        if no.is_empty() || !no.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }

        let Some(sinif) = alanlar.next() else {
            continue;
        };
        // `<no>: -> ...` biçimindeki bekleyen kilitler atlanır; yalnızca FLOCK kabul edilir.
        if sinif != "FLOCK" {
            continue;
        }

        let Some(_tur) = alanlar.next() else {
            continue;
        };
        let Some(kip) = alanlar.next() else {
            continue;
        };
        if kip != "WRITE" {
            continue;
        }

        let Some(pid_str) = alanlar.next() else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };

        let Some(aygit_ino) = alanlar.next() else {
            continue;
        };
        let mut parcalar = aygit_ino.split(':');
        let (Some(maj_s), Some(min_s), Some(ino_s), None) = (
            parcalar.next(),
            parcalar.next(),
            parcalar.next(),
            parcalar.next(),
        ) else {
            continue;
        };
        let Ok(satir_maj) = u32::from_str_radix(maj_s, 16) else {
            continue;
        };
        let Ok(satir_min) = u32::from_str_radix(min_s, 16) else {
            continue;
        };
        let Ok(satir_ino) = ino_s.parse::<u64>() else {
            continue;
        };

        if (satir_maj, satir_min, satir_ino) == (maj, min, ino) {
            return Some(pid);
        }
    }
    None
}

/// `/proc/<pid>/exe` hedefinin `sysblackbox-agent` olduğunu doğrular ve varsa
/// sondaki `" (deleted)"` ekini soyup temiz mutlak yolu döndürür.
pub(crate) fn exe_ajan_mi_ve_temizle(ham: &Path) -> Option<PathBuf> {
    let baytlar = ham.as_os_str().as_bytes();
    let temiz_baytlar = baytlar.strip_suffix(b" (deleted)").unwrap_or(baytlar);
    if temiz_baytlar.is_empty() || temiz_baytlar.ends_with(b"/") {
        return None;
    }

    let temiz = PathBuf::from(OsString::from_vec(temiz_baytlar.to_vec()));
    if !temiz.is_absolute() {
        return None;
    }
    if temiz
        .components()
        .any(|b| matches!(b, Component::ParentDir | Component::CurDir))
    {
        return None;
    }
    if temiz.file_name() != Some(OsStr::new(AJAN_IKILI_ADI)) {
        return None;
    }
    Some(temiz)
}

/// Verilen çalışma klasöründeki kilit üzerinden ajanı bulup doğrular.
pub(crate) fn bul_klasorde(calisma_klasoru: &Path) -> Result<Option<AjanSureci>, AjanYonetHatasi> {
    Ok(bul_dogrula_ve_pidfd(calisma_klasoru)?.map(|(surec, _)| surec))
}

/// Ajanı bulur, `pidfd` açtıktan sonra doğrular ve aynı `pidfd`'yi döndürür.
fn bul_dogrula_ve_pidfd(
    calisma_klasoru: &Path,
) -> Result<Option<(AjanSureci, OwnedFd)>, AjanYonetHatasi> {
    let kilit_yolu = calisma_klasoru.join(KILIT_DOSYA_ADI);
    let meta = match fs::symlink_metadata(&kilit_yolu) {
        Ok(m) => m,
        Err(h) if h.kind() == ErrorKind::NotFound => return Ok(None),
        Err(h) => return Err(AjanYonetHatasi::KilitOkunamadi(h.to_string())),
    };

    if meta.file_type().is_symlink() {
        return Err(AjanYonetHatasi::KilitSembolikBag);
    }
    if !meta.file_type().is_file() {
        return Err(AjanYonetHatasi::KilitNormalDosyaDegil);
    }
    let kullanici = kendi_uid();
    if meta.uid() != kullanici {
        return Err(AjanYonetHatasi::KilitBaskaKullanici);
    }

    let kilit_dev = meta.dev();
    let kilit_ino = meta.ino();
    let maj = major(kilit_dev);
    let min = minor(kilit_dev);

    let kilit_tablosu = sinirli_metin_oku(Path::new("/proc/locks"), EN_BUYUK_PROC_LOCKS)
        .map_err(|h| AjanYonetHatasi::ProcLocksOkunamadi(h.to_string()))?;

    let Some(pid) = proc_locks_pid_bul(&kilit_tablosu, maj, min, kilit_ino) else {
        return Ok(None);
    };

    if pid == 0 || pid == 1 || pid == kendi_pid() {
        return Err(AjanYonetHatasi::AjanDegil);
    }
    let pid_i32 = i32::try_from(pid).map_err(|_| AjanYonetHatasi::AjanDegil)?;
    let rustix_pid = Pid::from_raw(pid_i32).ok_or(AjanYonetHatasi::AjanDegil)?;

    // Önce pidfd açılır; desteklenmiyorsa kill(pid)'e asla düşülmez.
    let pidfd = match process::pidfd_open(rustix_pid, PidfdFlags::empty()) {
        Ok(fd) => fd,
        Err(Errno::NOSYS) => return Err(AjanYonetHatasi::PidfdDesteklenmiyor),
        Err(Errno::SRCH) => return Ok(None),
        Err(h) => return Err(AjanYonetHatasi::PidfdAcilamadi(h.to_string())),
    };

    // pidfd açıldıktan SONRA kimlik, exe ve açık kilit tanıtıcısı doğrulanır.
    let Some((baslangic_zamani, uid)) = pid_kimlik_oku(pid) else {
        return Err(AjanYonetHatasi::Dogrulanamadi);
    };
    if uid != kullanici {
        return Err(AjanYonetHatasi::BaskaKullanici);
    }

    let ham_exe = fs::read_link(format!("/proc/{pid}/exe"))
        .map_err(|_| AjanYonetHatasi::Dogrulanamadi)?;
    let exe = exe_ajan_mi_ve_temizle(&ham_exe).ok_or(AjanYonetHatasi::AjanDegil)?;

    if !surec_kilidi_acik_tutuyor_mu(pid, kilit_dev, kilit_ino) {
        return Err(AjanYonetHatasi::KilitDogrulanamadi);
    }

    Ok(Some((
        AjanSureci {
            pid,
            baslangic_zamani,
            exe,
        },
        pidfd,
    )))
}

fn surec_kilidi_acik_tutuyor_mu(pid: u32, kilit_dev: u64, kilit_ino: u64) -> bool {
    let Ok(girdiler) = fs::read_dir(format!("/proc/{pid}/fd")) else {
        return false;
    };
    for girdi in girdiler.flatten() {
        if let Ok(meta) = fs::metadata(girdi.path()) {
            if (meta.dev(), meta.ino()) == (kilit_dev, kilit_ino) {
                return true;
            }
        }
    }
    false
}

fn calistirilabilir_normal_dosya_mi(yol: &Path) -> bool {
    fs::metadata(yol).is_ok_and(|meta| meta.is_file() && (meta.permissions().mode() & 0o111) != 0)
}

/// Başlatılacak `sysblackbox-agent` ikilisini öncelik sırasıyla seçer:
/// çalışan ajanın yolu -> panelin yanındaki dosya -> kurulu sistem yolu.
pub(crate) fn ajan_ikili_yolu_sec(
    calisan_exe: Option<&Path>,
    panel_exe: Option<&Path>,
    kurulu_yol: &Path,
) -> Option<PathBuf> {
    if let Some(exe) = calisan_exe {
        if calistirilabilir_normal_dosya_mi(exe) {
            return Some(exe.to_path_buf());
        }
    }
    if let Some(panel) = panel_exe {
        if let Some(klasor) = panel.parent() {
            let yanda = klasor.join(AJAN_IKILI_ADI);
            if calistirilabilir_normal_dosya_mi(&yanda) {
                return Some(yanda);
            }
        }
    }
    if calistirilabilir_normal_dosya_mi(kurulu_yol) {
        return Some(kurulu_yol.to_path_buf());
    }
    None
}

fn pidfd_kapanmayi_bekle(pidfd: &OwnedFd, sinir: Duration) -> Result<(), AjanYonetHatasi> {
    let bitis = Instant::now() + sinir;
    loop {
        let kalan = bitis.saturating_duration_since(Instant::now());
        let sure = Timespec::try_from(kalan).unwrap_or(Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        });
        let mut fds = [PollFd::new(pidfd, PollFlags::IN)];
        match poll(&mut fds, Some(&sure)) {
            Ok(0) => return Err(AjanYonetHatasi::KapanmaZamanAsimi),
            Ok(_) => {
                if fds[0]
                    .revents()
                    .intersects(PollFlags::IN | PollFlags::HUP | PollFlags::ERR)
                {
                    return Ok(());
                }
                if kalan.is_zero() {
                    return Err(AjanYonetHatasi::KapanmaZamanAsimi);
                }
            }
            Err(Errno::INTR) => continue,
            Err(h) => return Err(AjanYonetHatasi::SinyalHatasi(h.to_string())),
        }
    }
}

fn pidfd_hala_canli_mi(pidfd: &OwnedFd) -> bool {
    let sifir = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let mut fds = [PollFd::new(pidfd, PollFlags::IN)];
    matches!(poll(&mut fds, Some(&sifir)), Ok(0))
}

fn ajan_komutu_hazirla(ajan_yolu: &Path, ek_argumanlar: &[&OsStr]) -> Command {
    let mut komut = Command::new(ajan_yolu);
    if !ek_argumanlar.is_empty() {
        komut.args(ek_argumanlar);
    }
    komut
        .stdin(Stdio::null())
        .process_group(0)
        .env_remove("GSK_RENDERER");
    komut
}

/// Ajanı verilen çalışma klasörü ve aday yollarla yeniden başlatır.
pub(crate) fn yeniden_baslat_ic(
    calisma_klasoru: &Path,
    panel_exe: Option<&Path>,
    kurulu_yol: &Path,
    ek_argumanlar: &[&OsStr],
    kapanma_siniri: Duration,
    baslama_siniri: Duration,
) -> Result<AjanSureci, AjanYonetHatasi> {
    let mevcut = bul_dogrula_ve_pidfd(calisma_klasoru)?;

    // (1) Yeni ikili yolu eski ajan kapatılmadan önce doğrulanır.
    let ajan_yolu = ajan_ikili_yolu_sec(
        mevcut.as_ref().map(|(s, _)| s.exe.as_path()),
        panel_exe,
        kurulu_yol,
    )
    .ok_or(AjanYonetHatasi::AjanIkiliBulunamadi)?;

    // (2) ve (3) Çalışan ajan varsa yalnızca doğrulanan pidfd üzerine SIGTERM yollanır ve beklenir.
    if let Some((_eski, pidfd)) = mevcut {
        match process::pidfd_send_signal(&pidfd, Signal::TERM) {
            Ok(()) => {}
            Err(Errno::SRCH) => {}
            Err(h) => return Err(AjanYonetHatasi::SinyalHatasi(h.to_string())),
        }
        pidfd_kapanmayi_bekle(&pidfd, kapanma_siniri)?;
    }

    // (4) Yeni ajan girdisiz, ayrı süreç grubunda ve GSK_RENDERER olmadan başlatılır.
    let mut cocuk = ajan_komutu_hazirla(&ajan_yolu, ek_argumanlar)
        .spawn()
        .map_err(|h| AjanYonetHatasi::Baslatilamadi(h.to_string()))?;
    let yeni_pid = cocuk.id();

    let (cikis_tx, cikis_rx) = mpsc::channel::<()>();
    std::thread::Builder::new()
        .name("ajan-bekle".into())
        .spawn(move || {
            let _ = cocuk.wait();
            let _ = cikis_tx.send(());
        })
        .map_err(|h| AjanYonetHatasi::Baslatilamadi(h.to_string()))?;

    // (5) Yeni PID'in kilidi aldığını ve hâlâ yaşadığını doğrula.
    let bitis = Instant::now() + baslama_siniri;
    loop {
        if !matches!(cikis_rx.try_recv(), Err(TryRecvError::Empty)) {
            return Err(AjanYonetHatasi::ErkenCikti);
        }

        match bul_dogrula_ve_pidfd(calisma_klasoru) {
            Ok(Some((surec, pidfd))) if surec.pid == yeni_pid => {
                if pidfd_hala_canli_mi(&pidfd)
                    && matches!(cikis_rx.try_recv(), Err(TryRecvError::Empty))
                {
                    return Ok(surec);
                }
            }
            Ok(_) => {}
            Err(AjanYonetHatasi::Dogrulanamadi | AjanYonetHatasi::KilitDogrulanamadi) => {
                // Yeni süreç doğrulama sırasında kapandıysa ErkenCikti olarak bildir.
                if !matches!(
                    cikis_rx.recv_timeout(Duration::from_millis(20)),
                    Err(RecvTimeoutError::Timeout)
                ) {
                    return Err(AjanYonetHatasi::ErkenCikti);
                }
            }
            Err(hata) => return Err(hata),
        }

        let simdi = Instant::now();
        if simdi >= bitis {
            if !matches!(cikis_rx.try_recv(), Err(TryRecvError::Empty)) {
                return Err(AjanYonetHatasi::ErkenCikti);
            }
            return Err(AjanYonetHatasi::BaslamaZamanAsimi);
        }

        let uyku = BASLAMA_KONTROL_ARALIGI.min(bitis.saturating_duration_since(simdi));
        match cikis_rx.recv_timeout(uyku) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {
                return Err(AjanYonetHatasi::ErkenCikti);
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use ortak::metin::{metin, Dil};
    use std::fs::Permissions;
    use std::os::unix::fs::symlink;
    use std::os::unix::process::ExitStatusExt;
    use std::process::Child;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Mutex;

    static SAYAC: AtomicU64 = AtomicU64::new(0);
    static SUREC_TEST_KILIDI: Mutex<()> = Mutex::new(());

    struct GeciciKlasor {
        yol: PathBuf,
    }

    impl GeciciKlasor {
        fn yeni(etiket: &str) -> Self {
            let no = SAYAC.fetch_add(1, Ordering::Relaxed);
            let yol = std::env::temp_dir().join(format!(
                "sysblackbox-ajan-yonet-{etiket}-{}-{no}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&yol);
            fs::create_dir_all(&yol).expect("geçici klasör oluşturulmalı");
            Self { yol }
        }

        fn yol(&self) -> &Path {
            &self.yol
        }
    }

    impl Drop for GeciciKlasor {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.yol);
        }
    }

    /// Testte başlatılan süreç grubunu her koşulda kapatıp toplar.
    struct TestSureci {
        cocuk: Child,
        pgid: Option<Pid>,
        beklendi: bool,
    }

    impl TestSureci {
        fn baslat(mut komut: Command) -> Self {
            komut
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0);
            let cocuk = komut.spawn().expect("test süreci başlatılmalı");
            let pgid = i32::try_from(cocuk.id()).ok().and_then(Pid::from_raw);
            Self {
                cocuk,
                pgid,
                beklendi: false,
            }
        }

        fn pid(&self) -> u32 {
            self.cocuk.id()
        }

        fn yasiyor_mu(&mut self) -> bool {
            self.cocuk.try_wait().expect("try_wait").is_none()
        }

        fn bekle_ve_grubu_temizle(&mut self) -> std::process::ExitStatus {
            // Çocuk hâlâ toplanmadığı için PGID başka sürece geçemez.
            let durum = self.cocuk.wait().expect("çocuk beklenmeli");
            self.beklendi = true;
            if let Some(pgid) = self.pgid {
                let _ = process::kill_process_group(pgid, Signal::KILL);
            }
            durum
        }
    }

    impl Drop for TestSureci {
        fn drop(&mut self) {
            if !self.beklendi {
                if let Some(pgid) = self.pgid {
                    let _ = process::kill_process_group(pgid, Signal::KILL);
                }
                let _ = self.cocuk.kill();
                let _ = self.cocuk.wait();
                self.beklendi = true;
            }
        }
    }

    struct OrtamKoruyucu {
        ad: &'static str,
        eski: Option<OsString>,
    }

    impl OrtamKoruyucu {
        fn ayarla(ad: &'static str, deger: &str) -> Self {
            let eski = std::env::var_os(ad);
            std::env::set_var(ad, deger);
            Self { ad, eski }
        }
    }

    impl Drop for OrtamKoruyucu {
        fn drop(&mut self) {
            match &self.eski {
                Some(v) => std::env::set_var(self.ad, v),
                None => std::env::remove_var(self.ad),
            }
        }
    }

    fn ikili_kopyala(kaynak: &str, hedef: &Path) {
        if let Some(ust) = hedef.parent() {
            fs::create_dir_all(ust).expect("hedef klasörü oluşturulmalı");
        }
        let no = SAYAC.fetch_add(1, Ordering::Relaxed);
        let gecici = hedef.with_extension(format!("tmp.{no}"));
        fs::copy(kaynak, &gecici).expect("ikili kopyalanmalı");
        fs::set_permissions(&gecici, Permissions::from_mode(0o755))
            .expect("çalıştırma izni verilmeli");
        fs::rename(&gecici, hedef).expect("ikili yerine taşınmalı");
    }

    fn kilit_tutulana_kadar_bekle(klasor: &Path, beklenen_pid: u32) {
        let kilit = klasor.join(KILIT_DOSYA_ADI);
        let bitis = Instant::now() + Duration::from_secs(3);
        while Instant::now() < bitis {
            if let Ok(meta) = fs::symlink_metadata(&kilit) {
                let maj = major(meta.dev());
                let min = minor(meta.dev());
                if let Ok(tablo) = sinirli_metin_oku(Path::new("/proc/locks"), EN_BUYUK_PROC_LOCKS)
                {
                    if proc_locks_pid_bul(&tablo, maj, min, meta.ino()) == Some(beklenen_pid) {
                        return;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("test süreci ({beklenen_pid}) 3 saniyede kilidi alamadı");
    }

    /// `yeniden_baslat_ic` tarafından ayrı süreç grubunda başlatılan test sürecini kapatır.
    fn yeni_test_surecini_temizle(pid: u32) {
        let Some(rustix_pid) = i32::try_from(pid).ok().and_then(Pid::from_raw) else {
            return;
        };
        let Ok(pidfd) = process::pidfd_open(rustix_pid, PidfdFlags::empty()) else {
            return;
        };
        let _ = process::kill_process_group(rustix_pid, Signal::TERM);
        let _ = process::pidfd_send_signal(&pidfd, Signal::TERM);
        let _ = pidfd_kapanmayi_bekle(&pidfd, Duration::from_secs(3));
    }

    #[test]
    fn proc_locks_normal_ve_hex_eslesmeleri() {
        let icerik = "\
1: POSIX  ADVISORY  WRITE 111 00:1a:100 0 EOF
2: FLOCK  ADVISORY  WRITE 222 00:1a:12345 0 EOF
3: FLOCK  ADVISORY  WRITE 333 103:08:524290 0 EOF
4: FLOCK  ADVISORY  WRITE 444 0A:FF:999 0 EOF
";
        assert_eq!(proc_locks_pid_bul(icerik, 0x00, 0x1a, 12345), Some(222));
        assert_eq!(proc_locks_pid_bul(icerik, 0x103, 0x08, 524290), Some(333));
        assert_eq!(proc_locks_pid_bul(icerik, 0x0a, 0xff, 999), Some(444));
        // Farklı aygıt veya inode eşleşmez
        assert_eq!(proc_locks_pid_bul(icerik, 0x00, 0x1b, 12345), None);
        assert_eq!(proc_locks_pid_bul(icerik, 0x00, 0x1a, 12346), None);
    }

    #[test]
    fn proc_locks_bekleyen_read_posix_ofd_ve_bozuk_satirlar_atlanir() {
        let icerik = "\
1: -> FLOCK  ADVISORY  WRITE 9001 00:1a:42 0 EOF
2: FLOCK  ADVISORY  READ  9002 00:1a:42 0 EOF
3: POSIX  ADVISORY  WRITE 9003 00:1a:42 0 EOF
4: OFDLCK ADVISORY  WRITE -1   00:1a:42 0 EOF
bozuk satir
abc: FLOCK ADVISORY WRITE 9004 00:1a:42 0 EOF
5: FLOCK ADVISORY WRITE notapid 00:1a:42 0 EOF
6: FLOCK ADVISORY WRITE 9005 zz:1a:42 0 EOF
7: FLOCK ADVISORY WRITE 9006 00:1a:42:ek 0 EOF
8: FLOCK ADVISORY WRITE 9007 00:1a 0 EOF
";
        assert_eq!(proc_locks_pid_bul(icerik, 0x00, 0x1a, 42), None);

        // Bekleyen satırın ardından gelen gerçek sahip yine de bulunur.
        let karisik = "\
1: -> FLOCK  ADVISORY  WRITE 9001 00:1a:42 0 EOF
2: FLOCK  ADVISORY  WRITE 7777 00:1a:42 0 EOF
";
        assert_eq!(proc_locks_pid_bul(karisik, 0x00, 0x1a, 42), Some(7777));
    }

    #[test]
    fn exe_ajan_kontrolu_ve_deleted_temizleme() {
        assert_eq!(
            exe_ajan_mi_ve_temizle(Path::new("/usr/bin/sysblackbox-agent")),
            Some(PathBuf::from("/usr/bin/sysblackbox-agent"))
        );
        assert_eq!(
            exe_ajan_mi_ve_temizle(Path::new("/usr/bin/sysblackbox-agent (deleted)")),
            Some(PathBuf::from("/usr/bin/sysblackbox-agent"))
        );
        assert_eq!(
            exe_ajan_mi_ve_temizle(Path::new("/tmp/test/sysblackbox-agent (deleted)")),
            Some(PathBuf::from("/tmp/test/sysblackbox-agent"))
        );

        assert_eq!(
            exe_ajan_mi_ve_temizle(Path::new("/tmp/sysblackbox-agent-eski")),
            None
        );
        assert_eq!(exe_ajan_mi_ve_temizle(Path::new("/usr/bin/bash")), None);
        assert_eq!(exe_ajan_mi_ve_temizle(Path::new("")), None);
        assert_eq!(exe_ajan_mi_ve_temizle(Path::new("sysblackbox-agent")), None);
        assert_eq!(
            exe_ajan_mi_ve_temizle(Path::new("./sysblackbox-agent")),
            None
        );
        assert_eq!(
            exe_ajan_mi_ve_temizle(Path::new("/usr/bin/sysblackbox-agent/")),
            None
        );
        assert_eq!(
            exe_ajan_mi_ve_temizle(Path::new("/usr/bin/../bin/sysblackbox-agent")),
            None
        );
        assert_eq!(
            exe_ajan_mi_ve_temizle(Path::new("/usr/bin/sysblackbox-agent (deleted) (deleted)")),
            None
        );
    }

    #[test]
    fn tum_hata_mesajlari_tr_ve_en_dolu() {
        let hatalar = [
            AjanYonetHatasi::CalismaKlasoruYok,
            AjanYonetHatasi::KilitSembolikBag,
            AjanYonetHatasi::KilitNormalDosyaDegil,
            AjanYonetHatasi::KilitBaskaKullanici,
            AjanYonetHatasi::KilitOkunamadi("DENEME_HATA".into()),
            AjanYonetHatasi::ProcLocksOkunamadi("DENEME_HATA".into()),
            AjanYonetHatasi::PidfdDesteklenmiyor,
            AjanYonetHatasi::PidfdAcilamadi("DENEME_HATA".into()),
            AjanYonetHatasi::Dogrulanamadi,
            AjanYonetHatasi::BaskaKullanici,
            AjanYonetHatasi::AjanDegil,
            AjanYonetHatasi::KilitDogrulanamadi,
            AjanYonetHatasi::AjanIkiliBulunamadi,
            AjanYonetHatasi::SinyalHatasi("DENEME_HATA".into()),
            AjanYonetHatasi::KapanmaZamanAsimi,
            AjanYonetHatasi::Baslatilamadi("DENEME_HATA".into()),
            AjanYonetHatasi::ErkenCikti,
            AjanYonetHatasi::BaslamaZamanAsimi,
        ];

        for dil in [Dil::Tr, Dil::En] {
            let m = metin(dil);
            for hata in &hatalar {
                let s = hata.mesaj(m);
                assert!(!s.trim().is_empty(), "{hata:?} boş ileti verdi");
                assert!(!s.contains("{hata}"), "{hata:?} doldurulmamış: {s}");
                if matches!(
                    hata,
                    AjanYonetHatasi::KilitOkunamadi(_)
                        | AjanYonetHatasi::ProcLocksOkunamadi(_)
                        | AjanYonetHatasi::PidfdAcilamadi(_)
                        | AjanYonetHatasi::SinyalHatasi(_)
                        | AjanYonetHatasi::Baslatilamadi(_)
                ) {
                    assert!(s.contains("DENEME_HATA"), "{hata:?} ayrıntıyı içermeli: {s}");
                }
            }
        }
    }

    #[test]
    fn kilit_yok_sembolik_bag_ve_klasor_durumlari() {
        let g = GeciciKlasor::yeni("kilit-durum");
        assert_eq!(bul_klasorde(g.yol()), Ok(None));

        // Kilit dosyası var ama kilitli değil
        let kilit = g.yol().join(KILIT_DOSYA_ADI);
        fs::write(&kilit, "").unwrap();
        assert_eq!(bul_klasorde(g.yol()), Ok(None));
        fs::remove_file(&kilit).unwrap();

        // Kilit dosyası sembolik bağ
        let hedef = g.yol().join("gercek");
        fs::write(&hedef, "").unwrap();
        symlink(&hedef, &kilit).unwrap();
        assert_eq!(bul_klasorde(g.yol()), Err(AjanYonetHatasi::KilitSembolikBag));
        fs::remove_file(&kilit).unwrap();

        // Kilit yolu normal dosya değil (klasör)
        fs::create_dir(&kilit).unwrap();
        assert_eq!(
            bul_klasorde(g.yol()),
            Err(AjanYonetHatasi::KilitNormalDosyaDegil)
        );
    }

    #[test]
    fn ajan_ikili_secimi_oncelik_ve_calistirilabilir_denetimi() {
        let g = GeciciKlasor::yeni("ikili-sec");
        let calisan = g.yol().join("calisan/sysblackbox-agent");
        let panel_klasor = g.yol().join("panel");
        let panel = panel_klasor.join("sysblackbox");
        let yanda = panel_klasor.join("sysblackbox-agent");
        let kurulu = g.yol().join("kurulu/sysblackbox-agent");

        // Hiçbiri yok
        assert_eq!(
            ajan_ikili_yolu_sec(Some(&calisan), Some(&panel), &kurulu),
            None
        );

        // Çalıştırılabilir olmayan dosya seçilmez
        fs::create_dir_all(kurulu.parent().unwrap()).unwrap();
        fs::write(&kurulu, "metin").unwrap();
        fs::set_permissions(&kurulu, Permissions::from_mode(0o644)).unwrap();
        assert_eq!(ajan_ikili_yolu_sec(None, Some(&panel), &kurulu), None);

        // Kurulu çalıştırılabilir olunca seçilir
        fs::set_permissions(&kurulu, Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            ajan_ikili_yolu_sec(None, Some(&panel), &kurulu),
            Some(kurulu.clone())
        );

        // Panelin yanındaki dosya klasörse atlanır
        fs::create_dir_all(&yanda).unwrap();
        assert_eq!(
            ajan_ikili_yolu_sec(None, Some(&panel), &kurulu),
            Some(kurulu.clone())
        );
        fs::remove_dir(&yanda).unwrap();

        // Panelin yanındaki çalıştırılabilir dosya kurulunun önüne geçer
        fs::write(&yanda, "").unwrap();
        fs::set_permissions(&yanda, Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            ajan_ikili_yolu_sec(None, Some(&panel), &kurulu),
            Some(yanda.clone())
        );

        // Çalışan ajanın yolu en yüksek önceliklidir
        fs::create_dir_all(calisan.parent().unwrap()).unwrap();
        fs::write(&calisan, "").unwrap();
        fs::set_permissions(&calisan, Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            ajan_ikili_yolu_sec(Some(&calisan), Some(&panel), &kurulu),
            Some(calisan)
        );
    }

    #[test]
    fn dogru_ajan_bulunur_ve_yeniden_baslatilir() {
        let _kilit = SUREC_TEST_KILIDI.lock().unwrap_or_else(|e| e.into_inner());
        let g = GeciciKlasor::yeni("yeniden-baslat");
        let ajan_yolu = g.yol().join(AJAN_IKILI_ADI);
        let kilit_yolu = g.yol().join(KILIT_DOSYA_ADI);
        ikili_kopyala("/usr/bin/flock", &ajan_yolu);

        let mut komut = Command::new(&ajan_yolu);
        komut.args(["-o"]).arg(&kilit_yolu).args(["sleep", "20"]);
        let mut eski = TestSureci::baslat(komut);
        let eski_pid = eski.pid();
        kilit_tutulana_kadar_bekle(g.yol(), eski_pid);

        let bulunan = bul_klasorde(g.yol())
            .expect("bul_klasorde başarılı olmalı")
            .expect("ajan bulunmalı");
        assert_eq!(bulunan.pid, eski_pid);
        assert_eq!(bulunan.exe, ajan_yolu);
        assert!(bulunan.baslangic_zamani > 0);

        let arglar = [
            OsStr::new("-o"),
            kilit_yolu.as_os_str(),
            OsStr::new("sleep"),
            OsStr::new("20"),
        ];
        let yeni = yeniden_baslat_ic(
            g.yol(),
            None,
            &g.yol().join("kurulu-yok"),
            &arglar,
            Duration::from_secs(5),
            Duration::from_secs(5),
        )
        .expect("yeniden başlatma başarılı olmalı");

        assert_ne!(yeni.pid, eski_pid);
        assert_eq!(yeni.exe, ajan_yolu);

        // Eski süreç SIGTERM ile kapanmış olmalı.
        let eski_durum = eski.bekle_ve_grubu_temizle();
        assert_eq!(eski_durum.signal(), Some(15));

        // Güncel bul_klasorde yeni ajanı döndürmeli.
        let guncel = bul_klasorde(g.yol())
            .expect("güncel ajan bulunmalı")
            .expect("yeni ajan çalışıyor olmalı");
        assert_eq!(guncel.pid, yeni.pid);

        yeni_test_surecini_temizle(yeni.pid);
        assert_eq!(bul_klasorde(g.yol()), Ok(None));
    }

    #[test]
    fn calisan_ajan_yokken_yeniden_baslat_yeni_baslatir() {
        let _kilit = SUREC_TEST_KILIDI.lock().unwrap_or_else(|e| e.into_inner());
        let g = GeciciKlasor::yeni("sifirdan-baslat");
        let panel_yolu = g.yol().join("sysblackbox");
        let ajan_yolu = g.yol().join(AJAN_IKILI_ADI);
        let kilit_yolu = g.yol().join(KILIT_DOSYA_ADI);
        ikili_kopyala("/usr/bin/flock", &ajan_yolu);

        assert_eq!(bul_klasorde(g.yol()), Ok(None));

        let arglar = [
            OsStr::new("-o"),
            kilit_yolu.as_os_str(),
            OsStr::new("sleep"),
            OsStr::new("20"),
        ];
        let yeni = yeniden_baslat_ic(
            g.yol(),
            Some(&panel_yolu),
            &g.yol().join("kurulu-yok"),
            &arglar,
            Duration::from_secs(5),
            Duration::from_secs(5),
        )
        .expect("ajan sıfırdan başlatılmalı");

        assert_eq!(yeni.exe, ajan_yolu);
        assert_eq!(bul_klasorde(g.yol()).unwrap().map(|s| s.pid), Some(yeni.pid));

        yeni_test_surecini_temizle(yeni.pid);
    }

    #[test]
    fn farkli_adli_surec_reddedilir_ve_sinyal_gitmez() {
        let _kilit = SUREC_TEST_KILIDI.lock().unwrap_or_else(|e| e.into_inner());
        let g = GeciciKlasor::yeni("baska-surec");
        let baska_yol = g.yol().join("baska-surec");
        let kilit_yolu = g.yol().join(KILIT_DOSYA_ADI);
        ikili_kopyala("/usr/bin/flock", &baska_yol);

        let mut komut = Command::new(&baska_yol);
        komut.args(["-o"]).arg(&kilit_yolu).args(["sleep", "20"]);
        let mut baska = TestSureci::baslat(komut);
        kilit_tutulana_kadar_bekle(g.yol(), baska.pid());

        assert_eq!(bul_klasorde(g.yol()), Err(AjanYonetHatasi::AjanDegil));

        let sonuc = yeniden_baslat_ic(
            g.yol(),
            None,
            &g.yol().join("kurulu-yok"),
            &[],
            Duration::from_secs(2),
            Duration::from_secs(2),
        );
        assert_eq!(sonuc, Err(AjanYonetHatasi::AjanDegil));

        // Yanlış sürece kesinlikle sinyal gönderilmemiş olmalı.
        assert!(baska.yasiyor_mu());
    }

    #[test]
    fn ikili_bulunamazsa_calisan_ajan_kapatilmaz() {
        let _kilit = SUREC_TEST_KILIDI.lock().unwrap_or_else(|e| e.into_inner());
        let g = GeciciKlasor::yeni("ikili-yok");
        let ajan_yolu = g.yol().join("eski/sysblackbox-agent");
        let kilit_yolu = g.yol().join(KILIT_DOSYA_ADI);
        ikili_kopyala("/usr/bin/flock", &ajan_yolu);

        let mut komut = Command::new(&ajan_yolu);
        komut.args(["-o"]).arg(&kilit_yolu).args(["sleep", "20"]);
        let mut eski = TestSureci::baslat(komut);
        kilit_tutulana_kadar_bekle(g.yol(), eski.pid());

        // Çalışan ikili diskten silinince /proc/<pid>/exe " (deleted)" olur.
        fs::remove_file(&ajan_yolu).unwrap();

        let bulunan = bul_klasorde(g.yol())
            .expect("silinmiş exe yine de ajan olarak tanınmalı")
            .expect("ajan bulunmalı");
        assert_eq!(bulunan.pid, eski.pid());
        assert_eq!(bulunan.exe, ajan_yolu);

        let sonuc = yeniden_baslat_ic(
            g.yol(),
            Some(&g.yol().join("olmayan-panel/sysblackbox")),
            &g.yol().join("olmayan-kurulu/sysblackbox-agent"),
            &[],
            Duration::from_secs(2),
            Duration::from_secs(2),
        );
        assert_eq!(sonuc, Err(AjanYonetHatasi::AjanIkiliBulunamadi));

        // İkili bulunamadığı için çalışan ajan kapatılmamış olmalı.
        assert!(eski.yasiyor_mu());
    }

    #[test]
    fn yeni_ajan_erken_cikarsa_hata_doner() {
        let _kilit = SUREC_TEST_KILIDI.lock().unwrap_or_else(|e| e.into_inner());
        let g = GeciciKlasor::yeni("erken-cikis");
        let ajan_yolu = g.yol().join(AJAN_IKILI_ADI);
        ikili_kopyala("/usr/bin/false", &ajan_yolu);

        let sonuc = yeniden_baslat_ic(
            g.yol(),
            Some(&g.yol().join("sysblackbox")),
            &g.yol().join("kurulu-yok"),
            &[],
            Duration::from_secs(2),
            Duration::from_secs(2),
        );
        assert_eq!(sonuc, Err(AjanYonetHatasi::ErkenCikti));
    }

    #[test]
    fn yeni_ajan_kilidi_almazsa_zaman_asimi_doner() {
        let _kilit = SUREC_TEST_KILIDI.lock().unwrap_or_else(|e| e.into_inner());
        let g = GeciciKlasor::yeni("baslama-sure");
        let ajan_yolu = g.yol().join(AJAN_IKILI_ADI);
        // `sleep` olmaz: 26.04'te coreutils tek ikilidir, adı değişince hemen çıkar.
        ikili_kopyala("/usr/bin/bash", &ajan_yolu);

        let arglar = [OsStr::new("-c"), OsStr::new("sleep 0.4; :")];
        let sonuc = yeniden_baslat_ic(
            g.yol(),
            Some(&g.yol().join("sysblackbox")),
            &g.yol().join("kurulu-yok"),
            &arglar,
            Duration::from_secs(2),
            Duration::from_millis(120),
        );
        assert_eq!(sonuc, Err(AjanYonetHatasi::BaslamaZamanAsimi));
    }

    #[test]
    fn pidfd_kapanma_zaman_asimi() {
        let _kilit = SUREC_TEST_KILIDI.lock().unwrap_or_else(|e| e.into_inner());
        let mut komut = Command::new("/usr/bin/sleep");
        komut.arg("10");
        let mut cocuk = TestSureci::baslat(komut);
        let rustix_pid = Pid::from_raw(i32::try_from(cocuk.pid()).unwrap()).unwrap();
        let pidfd = process::pidfd_open(rustix_pid, PidfdFlags::empty()).unwrap();

        assert_eq!(
            pidfd_kapanmayi_bekle(&pidfd, Duration::from_millis(60)),
            Err(AjanYonetHatasi::KapanmaZamanAsimi)
        );
        assert!(cocuk.yasiyor_mu());
    }

    #[test]
    fn gsk_renderer_cocuga_aktarilmaz() {
        let _kilit = SUREC_TEST_KILIDI.lock().unwrap_or_else(|e| e.into_inner());
        let g = GeciciKlasor::yeni("gsk-ortam");
        let ajan_yolu = g.yol().join(AJAN_IKILI_ADI);
        let cikti_yolu = g.yol().join("gsk.txt");

        // 1. Komut tanımı GSK_RENDERER değişkenini açıkça kaldırmalı.
        let komut = ajan_komutu_hazirla(&ajan_yolu, &[]);
        assert!(komut
            .get_envs()
            .any(|(ad, deger)| ad == OsStr::new("GSK_RENDERER") && deger.is_none()));

        // 2. Gerçek çocuk süreçte ortamdan aktarılmadığı doğrulanır.
        let betik = format!(
            "#!/bin/sh\nprintf '%s' \"${{GSK_RENDERER:-YOK}}\" > \"{}\"\nexit 1\n",
            cikti_yolu.display()
        );
        fs::write(&ajan_yolu, betik).unwrap();
        fs::set_permissions(&ajan_yolu, Permissions::from_mode(0o755)).unwrap();

        let _koruyucu = OrtamKoruyucu::ayarla("GSK_RENDERER", "cairo");
        let sonuc = yeniden_baslat_ic(
            g.yol(),
            Some(&g.yol().join("sysblackbox")),
            &g.yol().join("kurulu-yok"),
            &[],
            Duration::from_secs(2),
            Duration::from_secs(2),
        );
        assert_eq!(sonuc, Err(AjanYonetHatasi::ErkenCikti));
        assert_eq!(fs::read_to_string(&cikti_yolu).unwrap(), "YOK");
    }
}
