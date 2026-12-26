//! Raporun Markdown çıktısı. Başlık metinleri dışarıdan gelir.

use super::{DiskTuru, GpuOlcumu, Oturum, SistemRaporu, SonOlcum};
use ortak::metin::Dil;
use std::fmt::Display;

/// Rapordaki bütün çevrilen metinler.
#[derive(Debug, Clone, Copy)]
pub struct Basliklar<'a> {
    pub rapor: &'a str,
    pub dagitim: &'a str,
    pub cekirdek: &'a str,
    pub oturum: &'a str,
    pub masaustu: &'a str,
    pub islemci: &'a str,
    pub ekran_karti: &'a str,
    pub surucu: &'a str,
    pub ram: &'a str,
    pub takas: &'a str,
    pub disk: &'a str,
    pub cikarilabilir: &'a str,
    pub son_olcum: &'a str,
    pub programlar: &'a str,
}

/// Okunamayan değerin satırı hiç yazılmaz.
pub fn markdown(r: &SistemRaporu, b: &Basliklar, dil: Dil) -> String {
    let mut y = Yazici(format!("# {}\n\n", kacir(b.rapor)));
    y.satir(b.dagitim, r.dagitim.as_deref());
    y.satir(b.cekirdek, r.cekirdek.as_deref());
    y.satir(b.oturum, r.oturum.map(oturum_adi));
    y.satir(b.masaustu, r.masaustu.as_deref());
    let cpu = r.cpu.as_ref().map(|c| match r.mantiksal_islemci {
        Some(n) => format!("{c} (x{n})"),
        None => c.clone(),
    });
    y.satir(b.islemci, cpu);
    for g in &r.gpular {
        let surucu: Vec<&str> = [&g.surucu, &g.surucu_surumu].into_iter().flatten().map(String::as_str).collect();
        let ek = if surucu.is_empty() { String::new() } else { format!(" ({}: {})", b.surucu, surucu.join(" ")) };
        y.satir(b.ekran_karti, Some(format!("{}{ek}", g.ad)));
    }
    y.satir(b.ram, r.ram.map(|n| gib(n, dil)));
    y.satir(b.takas, r.takas.filter(|n| *n > 0).map(|n| gib(n, dil)));
    for d in &r.diskler {
        let tur = match d.tur {
            DiskTuru::Nvme => "NVMe",
            DiskTuru::Ssd => "SSD",
            DiskTuru::Hdd => "HDD",
            DiskTuru::Kart => "SD/eMMC",
            DiskTuru::Cikarilabilir => b.cikarilabilir,
        };
        y.satir(b.disk, Some(format!("{tur}, {}", gib(d.boyut, dil))));
    }
    if let Some(o) = &r.olcum {
        y.bolum(b.son_olcum);
        olcum_yaz(&mut y, o, b, dil);
    }
    if !r.programlar.is_empty() {
        y.bolum(b.programlar);
        for p in &r.programlar {
            y.0.push_str(&format!("- {}\n", kacir(p)));
        }
    }
    y.0
}

fn olcum_yaz(y: &mut Yazici, o: &SonOlcum, b: &Basliklar, dil: Dil) {
    let cpu = [Some(yuzde(o.cpu_yuzde, dil)), o.cpu_sicaklik_c.filter(|s| s.is_finite()).map(derece)];
    y.satir(b.islemci, birlestir(cpu));
    y.satir(b.ram, Some(gib(o.ram_kullanilan, dil)));
    y.satir(b.takas, Some(o.takas_kullanilan).filter(|n| *n > 0).map(|n| gib(n, dil)));
    for GpuOlcumu { kullanim_yuzde, sicaklik_c, vram_kullanilan } in &o.gpular {
        let vram = vram_kullanilan.map(|v| format!("VRAM {}", gib(v, dil)));
        let kart = [kullanim_yuzde.map(|k| yuzde(k as f32, dil)), sicaklik_c.map(|s| derece(s as f32)), vram];
        y.satir(b.ekran_karti, birlestir(kart));
    }
}

struct Yazici(String);

impl Yazici {
    fn satir(&mut self, baslik: &str, deger: Option<impl Display>) {
        if let Some(d) = deger {
            self.0.push_str(&format!("- **{}:** {}\n", kacir(baslik), kacir(&d.to_string())));
        }
    }

    fn bolum(&mut self, baslik: &str) {
        self.0.push_str(&format!("\n## {}\n\n", kacir(baslik)));
    }
}

fn birlestir<const N: usize>(parcalar: [Option<String>; N]) -> Option<String> {
    let dolu: Vec<String> = parcalar.into_iter().flatten().collect();
    (!dolu.is_empty()).then(|| dolu.join(", "))
}

fn oturum_adi(o: Oturum) -> &'static str {
    match o {
        Oturum::X11 => "X11",
        Oturum::Wayland => "Wayland",
        Oturum::Konsol => "TTY",
    }
}

/// Sistemden gelen metin biçimlendirme ya da HTML olarak yorumlanmasın.
fn kacir(s: &str) -> String {
    let mut c = String::with_capacity(s.len());
    for k in s.chars().filter(|k| !k.is_control()) {
        if matches!(k, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|' | '#') {
            c.push('\\');
        }
        c.push(k);
    }
    c
}

fn gib(bayt: u64, dil: Dil) -> String {
    let m = format!("{:.1} GiB", bayt as f64 / f64::from(1u32 << 30));
    if dil == Dil::Tr { m.replace('.', ",") } else { m }
}

fn yuzde(deger: f32, dil: Dil) -> String {
    // NaN'da `as` sıfır verir.
    let v = deger.clamp(0.0, 100.0).round() as u32;
    if dil == Dil::Tr { format!("%{v}") } else { format!("{v}%") }
}

fn derece(c: f32) -> String {
    format!("{}°C", c.round() as i32)
}
