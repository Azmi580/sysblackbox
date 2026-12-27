//! Testler için geçici klasörde sahte dosya ağacı.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub struct SahteAgac(PathBuf);

impl SahteAgac {
    pub fn yeni() -> Self {
        static SIRA: AtomicU32 = AtomicU32::new(0);
        let no = SIRA.fetch_add(1, Ordering::Relaxed);
        let yol = std::env::temp_dir().join(format!("kaynaklar-{}-{no}", std::process::id()));
        fs::create_dir_all(&yol).unwrap();
        SahteAgac(yol)
    }

    pub fn kok(&self) -> &Path {
        &self.0
    }

    pub fn yaz(&self, yol: &str, icerik: impl AsRef<[u8]>) -> &Self {
        let tam = self.0.join(yol);
        fs::create_dir_all(tam.parent().unwrap()).unwrap();
        fs::write(tam, icerik).unwrap();
        self
    }

    pub fn bagla(&self, yol: &str, hedef: &str) -> &Self {
        let tam = self.0.join(yol);
        fs::create_dir_all(tam.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(hedef, tam).unwrap();
        self
    }
}

impl Drop for SahteAgac {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
