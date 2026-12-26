//! Ajan ile pencere arasındaki veri sözleşmesi ve ortak ayarlar.
//!
//! Soketten satır başına bir JSON `Olcum` akar (ajan -> pencere, tek yön).
//! Okunamayan her değer `None` olur; pencere o alanı gizler.

pub mod ayar;
pub mod gorunum;
pub mod islem;
pub mod kayit;
pub mod metin;
pub mod olcum;
pub mod teshis;

use std::path::PathBuf;

/// Bir JSON satırının izin verilen en büyük boyu.
pub const EN_BUYUK_SATIR: usize = 256 * 1024;

/// `$XDG_RUNTIME_DIR/sistem-paneli`. Değişken yoksa `None`; /tmp'ye düşülmez.
pub fn calisma_klasoru() -> Option<PathBuf> {
    let kok = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    kok.is_absolute().then(|| kok.join("sistem-paneli"))
}

pub fn soket_yolu() -> Option<PathBuf> {
    Some(calisma_klasoru()?.join("ajan.sock"))
}
