//! MangoHud kaydını izleme, FPS istatistikleri ve oyun raporu. Arayüz ve cümle içermez.
//!
//! - `bicim`: MangoHud CSV satırlarını çözer.
//! - `izleyici`: klasördeki en yeni kaydı artımlı okur ya da bitmiş bir kaydı baştan sona okur.
//! - `istatistik`: ortalama FPS, %1 / %0,1 low, takılma anları.
//! - `rapor`: takılmaları sistem ölçümleriyle eşleştirir.
//! - `yonerge`: MangoHud kurulu mu, oyun hangi komutla başlatılmalı.
//!
//! Kayıt dosyası güvenilmez veridir: boyu sınırlı okunur, bozuk satır atlanır.

pub mod bicim;
pub mod istatistik;
pub mod izleyici;
pub mod rapor;
pub mod yonerge;

#[cfg(test)]
mod deneme;
