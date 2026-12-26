//! Testler için kendini silen klasör.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub struct GeciciKlasor(PathBuf);

impl GeciciKlasor {
    pub fn yeni() -> Self {
        static SAYAC: AtomicU32 = AtomicU32::new(0);
        let no = SAYAC.fetch_add(1, Ordering::Relaxed);
        let yol = std::env::temp_dir().join(format!("sistem-paneli-test-{}-{no}", std::process::id()));
        std::fs::create_dir(&yol).unwrap();
        GeciciKlasor(yol)
    }

    pub fn yol(&self) -> &Path {
        &self.0
    }
}

impl Drop for GeciciKlasor {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
