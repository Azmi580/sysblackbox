//! Diski kullanan programlar: `/proc/PID/io` sayaçlarının farkı. Yalnız bu kullanıcının süreçleri okunabilir.

use ortak::islem::proc::{io_ayristir, sinirli_metin_oku};
use ortak::kayit::temiz_ad;
use std::collections::HashMap;
use std::path::PathBuf;

const EN_BUYUK_DOSYA: usize = 4096;

pub trait DiskKaynagi {
    /// Önceki çağrıdan beri program başına okunan + yazılan bayt. İlk çağrıda `None`.
    fn tara(&mut self) -> Option<Vec<(String, u64)>>;
    /// Sayaçları unutur; sonraki `tara` yeniden başlangıç olur.
    fn birak(&mut self);
}

pub struct DiskProgramlari {
    proc: PathBuf,
    /// PID -> okunan + yazılan toplam.
    onceki: Option<HashMap<u32, u64>>,
}

impl DiskProgramlari {
    pub fn yeni() -> Self {
        DiskProgramlari { proc: "/proc".into(), onceki: None }
    }
}

impl DiskKaynagi for DiskProgramlari {
    fn tara(&mut self) -> Option<Vec<(String, u64)>> {
        let sayac = |g: std::fs::DirEntry| {
            let pid: u32 = g.file_name().to_str()?.parse().ok()?;
            let (okuma, yazma) = io_ayristir(&sinirli_metin_oku(&g.path().join("io"), EN_BUYUK_DOSYA).ok()?);
            Some((pid, okuma?.saturating_add(yazma?)))
        };
        let yeni: HashMap<u32, u64> =
            std::fs::read_dir(&self.proc).into_iter().flatten().flatten().filter_map(sayac).collect();
        let onceki = self.onceki.replace(yeni)?;
        let mut programlar: HashMap<String, u64> = HashMap::new();
        for (pid, toplam) in self.onceki.iter().flatten() {
            // Arada doğan süreç doğduğundan beri sayılır; sayaç küçüldüyse numara başka sürece geçmiştir.
            let eski = onceki.get(pid).copied().filter(|e| e <= toplam).unwrap_or(0);
            if *toplam == eski {
                continue;
            }
            if let Ok(ad) = sinirli_metin_oku(&self.proc.join(format!("{pid}/comm")), EN_BUYUK_DOSYA) {
                *programlar.entry(temiz_ad(ad.trim_end(), usize::MAX)).or_default() += toplam - eski;
            }
        }
        Some(programlar.into_iter().collect())
    }

    fn birak(&mut self) {
        self.onceki = None;
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::gecici::GeciciKlasor;

    #[test]
    fn fark_ada_gore_toplanir() {
        let g = GeciciKlasor::yeni();
        let yaz = |pid: u32, ad: &str, okunan: u64, yazilan: u64| {
            let k = g.yol().join(pid.to_string());
            std::fs::create_dir_all(&k).unwrap();
            std::fs::write(k.join("comm"), format!("{ad}\n")).unwrap();
            std::fs::write(k.join("io"), format!("rchar: 9\nread_bytes: {okunan}\nwrite_bytes: {yazilan}\n")).unwrap();
        };
        yaz(1, "rsync", 100, 0);
        yaz(2, "bos", 500, 500);
        // `io` dosyası okunamayan süreç atlanır.
        std::fs::create_dir(g.yol().join("3")).unwrap();
        let mut d = DiskProgramlari { proc: g.yol().to_owned(), onceki: None };
        assert_eq!(d.tara(), None);
        yaz(1, "rsync", 150, 25);
        yaz(4, "rsync", 0, 30);
        assert_eq!(d.tara(), Some(vec![("rsync".into(), 105)]));
        assert_eq!(d.tara(), Some(vec![]));
        d.birak();
        assert_eq!(d.tara(), None);
    }
}
