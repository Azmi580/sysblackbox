//! Geçici klasörde sahte powercap ağacı.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static SIRA: AtomicU32 = AtomicU32::new(0);

pub struct Agac(PathBuf);

impl Agac {
    pub fn yeni() -> Self {
        let ad = format!("watt-deneme-{}-{}", std::process::id(), SIRA.fetch_add(1, Ordering::Relaxed));
        let kok = std::env::temp_dir().join(ad);
        fs::create_dir(&kok).unwrap();
        Agac(kok)
    }

    pub fn kok(&self) -> &Path {
        &self.0
    }

    pub fn yaz(&self, alan: &str, dosya: &str, icerik: impl ToString) {
        let k = self.0.join(alan);
        fs::create_dir_all(&k).unwrap();
        // Servis aynı anda okurken yarım dosya görmesin.
        let gecici = k.join("yeni");
        fs::write(&gecici, format!("{}\n", icerik.to_string())).unwrap();
        fs::rename(gecici, k.join(dosya)).unwrap();
    }

    pub fn alan(&self, alan: &str, ad: &str, enerji: u64) {
        self.yaz(alan, "name", ad);
        self.yaz(alan, "max_energy_range_uj", 1_000_000_000u64);
        self.enerji(alan, enerji);
    }

    pub fn enerji(&self, alan: &str, uj: u64) {
        self.yaz(alan, "energy_uj", uj);
    }

    pub fn sil(&self, yol: &str) {
        fs::remove_file(self.0.join(yol)).unwrap();
    }
}

impl Drop for Agac {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
