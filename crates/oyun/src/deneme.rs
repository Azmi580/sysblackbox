//! Testler için MangoHud biçimine uygun örnekler. Gerçek oyundan alınmadı; `logging.cpp`ye göre üretilir.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Surum {
    V065,
    V069,
    V072,
    V081,
    V084,
}

pub const SURUMLER: [Surum; 5] = [Surum::V065, Surum::V069, Surum::V072, Surum::V081, Surum::V084];

pub const OZET: &str = "0.1% Min FPS,1% Min FPS,97% Percentile FPS,Average FPS,GPU Load,CPU Load,Average Frame Time\n\
                        20.0,25.0,60.0,55.0,90.0,30.0,18.1";

pub fn basliklar(s: Surum) -> String {
    let sutunlar = match s {
        Surum::V065 | Surum::V069 => {
            "fps,frametime,cpu_load,gpu_load,cpu_temp,gpu_temp,gpu_core_clock,gpu_mem_clock,gpu_vram_used,gpu_power,ram_used,elapsed"
        }
        Surum::V072 => {
            "fps,frametime,cpu_load,gpu_load,cpu_temp,gpu_temp,gpu_core_clock,gpu_mem_clock,gpu_vram_used,gpu_power,ram_used,swap_used,process_rss,elapsed"
        }
        Surum::V081 => {
            "fps,frametime,cpu_load,cpu_power,gpu_load,cpu_temp,gpu_temp,gpu_core_clock,gpu_mem_clock,gpu_vram_used,gpu_power,ram_used,swap_used,process_rss,elapsed"
        }
        Surum::V084 => {
            "fps,frametime,cpu_load,cpu_power,gpu_load,cpu_temp,gpu_temp,gpu_core_clock,gpu_mem_clock,gpu_vram_used,gpu_power,ram_used,swap_used,process_rss,cpu_mhz,elapsed"
        }
    };
    format!(
        "os,cpu,gpu,ram,kernel,driver,cpuscheduler\n\
         Ubuntu 22.04,Ornek CPU,Ornek GPU,16303428,6.8.0,535.1,powersave\n{sutunlar}\n"
    )
}

/// `once_ns`: bu kareden önce geçen süre.
pub fn satir(s: Surum, once_ns: u64, kare_ms: f64) -> String {
    let gecen = once_ns + (kare_ms * 1e6) as u64;
    let fps = 1000.0 / kare_ms;
    match s {
        // 0.6.5: FPS yarım saniyelik ortalama, kare süresi mikrosaniye.
        Surum::V065 => format!("60.0024,{},25.5,90,70,65,1800,6000,3.5,80,9.25,{gecen}\n", (kare_ms * 1000.0) as u64),
        Surum::V069 => format!("{fps},{kare_ms},25.5,90,70,65,1800,6000,3.5,80,9.25,{gecen}\n"),
        Surum::V072 => format!("{fps},{kare_ms},25.5,90,70,65,1800,6000,3.5,80,9.25,0.5,2.75,{gecen}\n"),
        Surum::V081 => format!("{fps},{kare_ms},25.5,45.5,90,70,65,1800,6000,3.5,80,9.25,0.5,2.75,{gecen}\n"),
        Surum::V084 => format!("{fps},{kare_ms},25.5,45.5,90,70,65,1800,6000,3.5,80,9.25,0.5,2.75,4200,{gecen}\n"),
    }
}

/// Her karenin kaydedildiği tam dosya.
pub fn kayit(s: Surum, kareler: &[f64]) -> String {
    let mut metin = basliklar(s);
    let mut gecen = 0;
    for k in kareler {
        metin += &satir(s, gecen, *k);
        gecen += (k * 1e6) as u64;
    }
    metin
}

pub struct GeciciKlasor(PathBuf);

impl GeciciKlasor {
    pub fn yeni() -> Self {
        static SAYAC: AtomicU32 = AtomicU32::new(0);
        let ad = format!("sysblackbox-oyun-{}-{}", std::process::id(), SAYAC.fetch_add(1, Ordering::Relaxed));
        let yol = std::env::temp_dir().join(ad);
        std::fs::create_dir(&yol).unwrap();
        Self(yol)
    }

    pub fn yol(&self) -> &Path {
        &self.0
    }

    pub fn yaz(&self, ad: &str, metin: &str) -> PathBuf {
        let yol = self.0.join(ad);
        std::fs::write(&yol, metin).unwrap();
        yol
    }

    pub fn ekle(&self, ad: &str, metin: &str) {
        use std::io::Write;
        std::fs::OpenOptions::new().append(true).open(self.0.join(ad)).unwrap().write_all(metin.as_bytes()).unwrap();
    }
}

impl Drop for GeciciKlasor {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
