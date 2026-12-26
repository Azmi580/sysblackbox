//! Paneli (pencere sürecini) açma.

use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const KURULU_YOL: &str = "/usr/bin/sistem-paneli";

/// Ajanın yanındaki dosya, yoksa kurulu olan.
fn yol_sec(ajan: &Path) -> PathBuf {
    ajan.parent().map(|k| k.join("sistem-paneli")).filter(|y| y.is_file()).unwrap_or_else(|| KURULU_YOL.into())
}

pub fn ac(ajan: &Path) -> io::Result<()> {
    let mut cocuk = Command::new(yol_sec(ajan))
        .stdin(Stdio::null())
        // Ajana gelen Ctrl+C pencereyi kapatmasın.
        .process_group(0)
        .spawn()?;
    // Pencere kapanınca çıkış kodu alınır, zombi kalmaz.
    std::thread::Builder::new().name("pencere".into()).spawn(move || cocuk.wait())?;
    Ok(())
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::gecici::GeciciKlasor;

    #[test]
    fn once_yandaki_dosya() {
        let g = GeciciKlasor::yeni();
        let ajan = g.yol().join("sistem-paneli-ajan");
        assert_eq!(yol_sec(&ajan), Path::new(KURULU_YOL));
        std::fs::write(g.yol().join("sistem-paneli"), "").unwrap();
        assert_eq!(yol_sec(&ajan), g.yol().join("sistem-paneli"));
    }
}
