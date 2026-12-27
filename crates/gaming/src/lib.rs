//! MangoHud kaydını izleme, FPS istatistikleri ve oyun raporu. Arayüz ve cümle içermez.
//!
//! - `bicim`: MangoHud CSV satırlarını çözer.
//! - `izleyici`: klasördeki en yeni kaydı artımlı okur ya da bitmiş bir kaydı baştan sona okur.
//! - `istatistik`: ortalama FPS, %1 / %0,1 low, takılma anları.
//! - `rapor`: takılmaları sistem ölçümleriyle eşleştirir.
//! - `yonerge`: MangoHud kurulu mu, oyun hangi komutla başlatılmalı.
//!
//! Kayıt dosyası güvenilmez veridir: boyu sınırlı okunur, bozuk satır atlanır.
//!
//! ```no_run
//! use oyun::istatistik::istatistik;
//! use oyun::izleyici::{kayit_oku, Durum, Izleyici, Sinir};
//! use oyun::rapor::{rapor, RaporAyari, SistemOrnegi};
//!
//! # fn main() -> std::io::Result<()> {
//! let mut izleyici = Izleyici::yeni("/kayit/klasoru", Sinir::default());
//! let mut ornekler = Vec::new();
//!
//! // Zamanlayıcının her vuruşunda; `devami_var` ise beklemeden yeniden.
//! let y = izleyici.yokla()?;
//! if y.yeni_kayit {
//!     ornekler.clear();
//! }
//! ornekler.extend(y.ornekler); // grafik: `gecen_ns` ve `fps()`
//! if let Some(i) = istatistik(&ornekler) {
//!     println!("{:.0} FPS, %1 low {:?}, {:?}", i.ort_fps, i.dusuk_yuzde_1, i.yontem);
//! }
//!
//! // Oyun bitince, arayüz iş parçacığının dışında.
//! if let (Durum::Bitti, Some(yol)) = (y.durum, y.dosya) {
//!     let sistem: Vec<SistemOrnegi> = Vec::new(); // kara kutudan
//!     let kayit = kayit_oku(&yol, &Sinir::default())?;
//!     if let Some(r) = rapor(&kayit, &sistem, &RaporAyari::default()) {
//!         println!("{} takılma", r.takilmalar.len());
//!     }
//! }
//! # Ok(())
//! # }
//! ```

pub mod bicim;
pub mod istatistik;
pub mod izleyici;
pub mod rapor;
pub mod yonerge;

#[cfg(test)]
mod deneme;
