//! İsteğe bağlı veri kaynakları: konteyner, pil, disk sağlığı, güç profili, sistem raporu.
//!
//! Buradaki kod metin üretmez: sayı, enum ve ham ad döner, çeviriyi pencere yapar.
//! Okunamayan değer `None` olur. Sistem ayarı değiştirilmez.

#![forbid(unsafe_code)]

pub mod konteyner;
pub mod pil;
pub mod rapor;

#[cfg(feature = "dbus")]
pub mod dbus;
#[cfg(feature = "dbus")]
pub mod disk_sagligi;
#[cfg(feature = "dbus")]
pub mod guc_profili;

#[cfg(test)]
mod sahte;

use std::path::Path;
use std::str::FromStr;

/// `/proc` ve `/sys` dosyaları için üst sınır.
const EN_BUYUK_DOSYA: usize = 64 * 1024;

/// Kırpılmış dosya içeriği; okunamazsa `None`.
fn metin(yol: &Path) -> Option<String> {
    let m = ortak::islem::proc::sinirli_metin_oku(yol, EN_BUYUK_DOSYA).ok()?;
    Some(m.trim().to_owned())
}

fn sayi<T: FromStr>(yol: &Path) -> Option<T> {
    metin(yol)?.parse().ok()
}
