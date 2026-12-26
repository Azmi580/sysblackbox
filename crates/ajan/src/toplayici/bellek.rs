use ortak::olcum::Bellek;

/// /proc/meminfo metni.
pub fn ayristir(metin: &str) -> Bellek {
    let al = |ad: &str| {
        metin
            .lines()
            .find_map(|s| s.strip_prefix(ad)?.strip_prefix(':')?.split_whitespace().next()?.parse::<u64>().ok())
            .unwrap_or(0)
            .saturating_mul(1024)
    };
    let (toplam, kullanilabilir) = (al("MemTotal"), al("MemAvailable"));
    let takas_toplam = al("SwapTotal");
    Bellek {
        toplam,
        kullanilan: toplam.saturating_sub(kullanilabilir),
        kullanilabilir,
        onbellek: al("Buffers") + al("Cached") + al("SReclaimable"),
        takas_toplam,
        takas_kullanilan: takas_toplam.saturating_sub(al("SwapFree")),
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn meminfo_bayta_cevrilir() {
        let b = ayristir(
            "MemTotal:  1000 kB\nMemFree: 100 kB\nMemAvailable: 600 kB\nBuffers: 10 kB\nCached: 200 kB\n\
             SwapCached: 99 kB\nSwapTotal: 50 kB\nSwapFree: 20 kB\nSReclaimable: 5 kB\n",
        );
        assert_eq!((b.toplam, b.kullanilan, b.kullanilabilir), (1000 * 1024, 400 * 1024, 600 * 1024));
        assert_eq!((b.onbellek, b.takas_kullanilan), (215 * 1024, 30 * 1024));
        assert_eq!(ayristir("bozuk"), Bellek::default());
    }
}
