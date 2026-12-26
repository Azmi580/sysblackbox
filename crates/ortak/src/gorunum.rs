//! Pencerenin görünüm tercihi. Kullanıcının açıklamalı ayar.yaml dosyası bozulmasın diye
//! ayrı bir dosyada (`gorunum.yaml`) tutulur; bu dosyayı pencere yazar.

use crate::ayar::{kullanici_ayar_yolu, sinirli_oku};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tema {
    #[default]
    Sistem,
    Acik,
    Koyu,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Palet {
    #[default]
    Ubuntu,
    Okyanus,
    Orman,
    Neon,
    /// Renk körlüğünde de ayırt edilen renkler.
    RenkKoru,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gorunum {
    pub tema: Tema,
    pub palet: Palet,
}

pub fn gorunum_yolu() -> Option<PathBuf> {
    Some(kullanici_ayar_yolu()?.with_file_name("gorunum.yaml"))
}

impl Gorunum {
    /// Dosya yoksa ya da bozuksa varsayılan döner.
    pub fn oku(yol: &Path) -> Self {
        sinirli_oku(yol)
            .and_then(|m| serde_yaml_ng::from_str(&m).ok())
            .unwrap_or_default()
    }

    /// Yarım dosya kalmasın diye önce geçici dosyaya yazar, sonra yerine taşır.
    pub fn yaz(&self, yol: &Path) -> io::Result<()> {
        if let Some(klasor) = yol.parent() {
            std::fs::create_dir_all(klasor)?;
        }
        let gecici = yol.with_extension("yaml.yeni");
        std::fs::write(&gecici, serde_yaml_ng::to_string(self).map_err(io::Error::other)?)?;
        std::fs::rename(gecici, yol)
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn yazilan_geri_okunur_bozuk_varsayilana_duser() {
        let klasor = std::env::temp_dir().join(format!("sp-gorunum-{}", std::process::id()));
        let yol = klasor.join("gorunum.yaml");
        let g = Gorunum { tema: Tema::Koyu, palet: Palet::RenkKoru };
        g.yaz(&yol).unwrap();
        assert_eq!(Gorunum::oku(&yol), g);
        std::fs::write(&yol, "tema: mor").unwrap();
        assert_eq!(Gorunum::oku(&yol), Gorunum::default());
        std::fs::remove_dir_all(klasor).unwrap();
    }
}
