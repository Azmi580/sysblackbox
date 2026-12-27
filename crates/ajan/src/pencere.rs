//! Paneli (pencere sürecini) açma. Pencere kurulu olmayabilir: Ubuntu 20.04 paketinde yalnız ajan vardır.

use std::io::{self, ErrorKind};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const KURULU_YOL: &str = "/usr/bin/sysblackbox";

/// Pencerenin olabileceği yerler. Her soruda yeniden bakılır: sonradan kurulabilir ya da kaldırılabilir.
#[derive(Debug, Clone)]
pub struct Panel {
    adaylar: Vec<PathBuf>,
}

impl Panel {
    /// Ajanın yanındaki dosya, yoksa kurulu olan.
    pub fn yeni(ajan: &Path) -> Self {
        Self::adaylardan(ajan, Path::new(KURULU_YOL))
    }

    pub(crate) fn adaylardan(ajan: &Path, kurulu: &Path) -> Self {
        let yanda = ajan.parent().map(|k| k.join("sysblackbox"));
        Panel { adaylar: yanda.into_iter().chain([kurulu.to_owned()]).collect() }
    }

    fn yol(&self) -> Option<&Path> {
        self.adaylar.iter().find(|y| y.is_file()).map(PathBuf::as_path)
    }

    pub fn var_mi(&self) -> bool {
        self.yol().is_some()
    }

    pub fn ac(&self) -> io::Result<()> {
        let mut cocuk = Command::new(self.yol().ok_or(ErrorKind::NotFound)?)
            .stdin(Stdio::null())
            // Ajana gelen Ctrl+C pencereyi kapatmasın.
            .process_group(0)
            .spawn()?;
        // Pencere kapanınca çıkış kodu alınır, zombi kalmaz.
        std::thread::Builder::new().name("pencere".into()).spawn(move || cocuk.wait())?;
        Ok(())
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::gecici::GeciciKlasor;

    #[test]
    fn once_yandaki_dosya_her_seferinde_yeniden_bakilir() {
        let g = GeciciKlasor::yeni();
        let (yanda, kurulu) = (g.yol().join("sysblackbox"), g.yol().join("kurulu"));
        let p = Panel::adaylardan(&g.yol().join("sysblackbox-agent"), &kurulu);
        assert!(!p.var_mi());
        assert_eq!(p.ac().unwrap_err().kind(), ErrorKind::NotFound);
        std::fs::write(&kurulu, "").unwrap();
        assert_eq!(p.yol(), Some(kurulu.as_path()));
        std::fs::write(&yanda, "").unwrap();
        assert_eq!(p.yol(), Some(yanda.as_path()));
        std::fs::remove_file(&yanda).unwrap();
        std::fs::remove_file(&kurulu).unwrap();
        // Aynı adlı klasör pencere değildir.
        std::fs::create_dir(&yanda).unwrap();
        assert!(!p.var_mi());
    }
}
