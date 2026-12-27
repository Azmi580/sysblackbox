use std::collections::BTreeMap;
use std::path::PathBuf;

/// Süreler ve sınırlar. Varsayılanlar köprünün saniyede bir `durum` yazmasına göre seçildi.
#[derive(Debug, Clone, PartialEq)]
pub struct Ayar {
    /// Başlatılacak dosya. `None`: ROS sürümüne göre kendisi bulur.
    pub kopru_yolu: Option<PathBuf>,
    /// Köprüye eklenecek ortam değişkenleri, ör. `ROS_DOMAIN_ID`.
    pub ortam: Vec<(String, String)>,
    /// Köprüye `ROS_DOMAIN_ID` olarak verilir, `ortam`dakinin yerine geçer. `None`: ortam değişmez.
    pub domain: Option<u32>,
    /// Köprü bu sürede hazır olmazsa takılmış sayılır. Soğuk diskte ROS'un yüklenmesi uzun sürebilir.
    pub baslatma_siniri_ms: u64,
    /// Çalışan köprüden bu sürede geçerli satır gelmezse donmuş sayılır. Köprünün ölçüm aralığından
    /// (en çok 10 sn) uzun olmalı.
    pub donma_siniri_ms: u64,
    /// stdin kapandıktan sonra kendiliğinden çıkması için beklenen süre; dolunca SIGTERM.
    pub kapanma_bekleme_ms: u64,
    /// SIGTERM'den sonra beklenen süre; dolunca SIGKILL.
    pub sonlandirma_bekleme_ms: u64,
    /// Çökünce ilk yeniden denemeye kadar beklenen süre; her denemede ikiye katlanır.
    pub ilk_deneme_ms: u64,
    pub en_uzun_deneme_ms: u64,
    /// Arka arkaya bu kadar yeniden denemeden sonra vazgeçilir.
    pub en_cok_deneme: u32,
    /// Köprü bu kadar çalıştıysa deneme sayısı sıfırlanır.
    pub saglam_calisma_ms: u64,
    /// İzlenen topic başına tutulan nokta; saniyede bir nokta gelir.
    pub gecmis_boyu: usize,
    pub hiz: HizAyari,
    /// Topic'in tam adı -> beklenen Hz. Verilmeyen topic'te hız öğrenilir; 0 ve altı yok sayılır.
    pub beklenen_hz: BTreeMap<String, f64>,
}

impl Default for Ayar {
    fn default() -> Self {
        Ayar {
            kopru_yolu: None,
            ortam: Vec::new(),
            domain: None,
            baslatma_siniri_ms: 30_000,
            donma_siniri_ms: 15_000,
            kapanma_bekleme_ms: 1500,
            sonlandirma_bekleme_ms: 1000,
            ilk_deneme_ms: 1000,
            en_uzun_deneme_ms: 30_000,
            en_cok_deneme: 6,
            saglam_calisma_ms: 60_000,
            gecmis_boyu: 300,
            hiz: HizAyari::default(),
            beklenen_hz: BTreeMap::new(),
        }
    }
}

/// "Beklenen hızdan düşük" kuralının eşikleri.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HizAyari {
    /// Bir hızın beklenen sayılması için kararlı kalması gereken süre.
    pub ogrenme_ms: u64,
    /// Öğrenirken aynı hız sayılan oynama.
    pub tolerans_yuzde: f64,
    /// Kararlı sayılmak için sürenin en az bu kadarı `tolerans_yuzde` içinde geçmeli.
    pub kararli_yuzde: f64,
    /// Hız beklenenin en az bu kadar altına inerse düşük sayılır.
    pub dusus_yuzde: f64,
    /// Düşük hız bundan kısa sürerse söylenmez.
    pub en_az_ms: u64,
    /// Bu kadar süren kararlı düşük hız kalıcı sayılır ve yeni beklenen olur. Geçmişin boyundan kısa olmalı.
    pub alisma_ms: u64,
}

impl Default for HizAyari {
    fn default() -> Self {
        HizAyari {
            ogrenme_ms: 30_000,
            tolerans_yuzde: 15.0,
            kararli_yuzde: 75.0,
            dusus_yuzde: 20.0,
            en_az_ms: 5_000,
            alisma_ms: 180_000,
        }
    }
}
