//! ROS ve köprü bu bilgisayarda var mı.

use std::path::{Path, PathBuf};

const ROS_KOKU: &str = "/opt/ros";
const KURULU: &str = "/usr/lib/sysblackbox";
/// Kurulu ROS sürümünü betik kendisi seçer; yalnız Noetic varsa ROS 1 köprüsüne geçer.
const BETIK: &str = "ros/baslat.sh";

/// Bir klasör okuması kadar ucuzdur; süreç başlatmaz.
pub fn ros_var_mi() -> bool {
    // Kaynaktan derlenmiş ROS /opt/ros altında olmaz ama ortamı yüklüdür.
    let ortamda = ["AMENT_PREFIX_PATH", "ROS_PACKAGE_PATH"];
    ortamda.iter().any(|a| std::env::var_os(a).is_some_and(|d| !d.is_empty())) || kurulu_mu(Path::new(ROS_KOKU))
}

fn kurulu_mu(kok: &Path) -> bool {
    std::fs::read_dir(kok).is_ok_and(|l| l.flatten().any(|g| g.path().join("setup.sh").is_file()))
}

/// Köprünün başlatma betiği. Program geliştirme klasöründen çalışıyorsa oradaki, değilse kurulu olan.
pub fn kopru_yolu() -> Option<PathBuf> {
    let program = std::env::current_exe().ok();
    let betik = |kok: &Path| Some(kok.join(BETIK)).filter(|y| y.is_file());
    program.as_deref().and_then(gelistirme_koku).and_then(betik).or_else(|| betik(Path::new(KURULU)))
}

/// `<kök>/target/.../program` düzeninde `<kök>`. Başka yerde aranmaz: program herkesin yazabildiği
/// bir klasördeyse yanındaki yabancı betik çalıştırılmamalı.
fn gelistirme_koku(program: &Path) -> Option<&Path> {
    let kok = program.ancestors().find(|y| y.file_name().is_some_and(|a| a == "target"))?.parent()?;
    kok.join("Cargo.toml").is_file().then_some(kok)
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn kurulu_ros_setup_dosyasindan_anlasilir() {
        let kok = std::env::temp_dir().join(format!("robotik-konum-{}", std::process::id()));
        assert!(!kurulu_mu(&kok));
        std::fs::create_dir_all(kok.join("jazzy")).unwrap();
        assert!(!kurulu_mu(&kok));
        std::fs::write(kok.join("jazzy/setup.sh"), "").unwrap();
        assert!(kurulu_mu(&kok));
        std::fs::remove_dir_all(&kok).unwrap();
    }

    #[test]
    fn gelistirme_duzeni_yalniz_target_altinda() {
        let kok = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
        assert_eq!(gelistirme_koku(&kok.join("target/robotik/debug/deps/x")), Some(kok));
        assert_eq!(gelistirme_koku(&kok.join("x")), None);
        assert_eq!(gelistirme_koku(Path::new("/usr/bin/sysblackbox")), None);
    }
}
