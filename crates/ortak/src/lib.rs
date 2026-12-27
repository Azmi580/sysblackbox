//! Ajan ile pencere arasındaki veri sözleşmesi ve ortak ayarlar.
//!
//! Soketten satır başına bir JSON `Olcum` akar (ajan -> pencere, tek yön).
//! Okunamayan her değer `None` olur; pencere o alanı gizler.

pub mod ayar;
pub mod baslangic_kaydi;
pub mod gorunum;
pub mod islem;
pub mod kayit;
pub mod metin;
pub mod olcum;
pub mod teshis;

use std::ffi::OsString;
use std::path::PathBuf;

/// Bir JSON satırının izin verilen en büyük boyu.
pub const EN_BUYUK_SATIR: usize = 256 * 1024;

/// `$XDG_RUNTIME_DIR/sysblackbox`. Değişken yoksa `None`; /tmp'ye düşülmez.
pub fn calisma_klasoru() -> Option<PathBuf> {
    calisma_klasoru_sec(std::env::var_os("XDG_RUNTIME_DIR"))
}

fn calisma_klasoru_sec(xdg: Option<OsString>) -> Option<PathBuf> {
    let kok = PathBuf::from(xdg?);
    kok.is_absolute().then(|| kok.join("sysblackbox"))
}

pub fn soket_yolu() -> Option<PathBuf> {
    Some(calisma_klasoru()?.join("ajan.sock"))
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn calisma_klasoru_yoksa_baska_yere_dusulmez() {
        let sec = |y: &str| calisma_klasoru_sec(Some(y.into()));
        assert_eq!(sec("/run/user/1000"), Some("/run/user/1000/sysblackbox".into()));
        assert_eq!((calisma_klasoru_sec(None), sec(""), sec("goreli/yol")), (None, None, None));
    }
}
