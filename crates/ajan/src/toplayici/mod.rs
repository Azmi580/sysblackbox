//! /proc ve /sys okuyup `Olcum` doldurur. Metin ayrıştıran işlevler saftır.

mod ag;
mod bellek;
mod cpu;
mod disk;
mod fan;
mod zorlanma;

use ortak::olcum::{AgArayuzu, Fan, Olcum, Zorlanma};
use std::path::Path;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Toplayici {
    cpu: cpu::CpuOkuyucu,
    disk: disk::DiskOkuyucu,
    zorlanma: zorlanma::ZorlanmaOkuyucu,
    ag: ag::AgOkuyucu,
    fan: fan::FanOkuyucu,
}

impl Toplayici {
    /// Hız ve kullanım iki okuma arasındaki farktır; ilk okuma burada yapılır.
    pub fn yeni() -> Self {
        Toplayici {
            cpu: cpu::CpuOkuyucu::yeni(),
            disk: disk::DiskOkuyucu::yeni(),
            zorlanma: zorlanma::ZorlanmaOkuyucu::yeni(),
            ag: ag::AgOkuyucu::yeni(),
            fan: fan::FanOkuyucu::yeni(),
        }
    }

    /// GPU alanı boş gelir; onu ayrı iş parçacığı okur.
    pub fn olc(&mut self) -> Olcum {
        Olcum {
            zaman_ms: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |s| s.as_millis() as u64),
            cpu: self.cpu.oku(),
            bellek: bellek::ayristir(&metin("/proc/meminfo").unwrap_or_default()),
            diskler: self.disk.oku(),
            gpular: Vec::new(),
        }
    }

    /// GPU alanı boş gelir.
    pub fn zorlanma(&mut self) -> Zorlanma {
        self.zorlanma.oku()
    }

    pub fn ag(&mut self) -> Vec<AgArayuzu> {
        self.ag.oku()
    }

    pub fn fanlar(&mut self) -> Vec<Fan> {
        self.fan.oku()
    }
}

pub(crate) fn metin(yol: impl AsRef<Path>) -> Option<String> {
    std::fs::read_to_string(yol).ok()
}

pub(crate) fn sayi<T: FromStr>(yol: impl AsRef<Path>) -> Option<T> {
    metin(yol)?.trim().parse().ok()
}

/// hwmon sıcaklığı bin kat verir. Bozuk algılayıcının uç değerleri atılır.
pub(crate) fn sicaklik(yol: &Path) -> Option<f32> {
    let c = sayi::<i32>(yol)? as f32 / 1000.0;
    (-40.0..=150.0).contains(&c).then_some(c)
}
