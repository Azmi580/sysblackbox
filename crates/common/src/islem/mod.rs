//! `/proc` işlem tarama ve `.desktop` uygulama eşleme (GTK'sız, ortak çekirdek).
//!
//! Hem ajan hem pencere tarafından paylaşılır.

pub mod proc;
pub mod uygulama;

/// Tek bir işlem kaydı.
#[derive(Debug, Clone)]
pub struct IslemBilgisi {
    pub pid: u32,
    pub baslangic_zamani: u64,
    pub uid: u32,
    pub kullanici: String,
    /// `/proc/PID/stat` içindeki asıl süreç adı.
    pub comm: String,
    pub ad: String,
    pub simge: Option<String>,
    pub uygulama_mi: bool,
    pub cpu_yuzde: f32,
    pub ram_bayt: u64,
    pub disk_okuma_bayt_sn: Option<u64>,
    pub disk_yazma_bayt_sn: Option<u64>,
}
