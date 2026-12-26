use super::*;
use crate::sahte::SahteAgac;
use ortak::metin::Dil;
use ortak::olcum::{Bolum, Disk, Gpu, GpuIslem};

const TR: Basliklar = Basliklar {
    rapor: "Sistem raporu",
    dagitim: "Dağıtım",
    cekirdek: "Çekirdek",
    oturum: "Oturum",
    masaustu: "Masaüstü",
    islemci: "İşlemci",
    ekran_karti: "Ekran kartı",
    surucu: "sürücü",
    ram: "RAM",
    takas: "Takas",
    disk: "Disk",
    cikarilabilir: "Çıkarılabilir",
    son_olcum: "Son ölçüm",
    programlar: "Programlar",
};

/// Toplanmaması gereken her yere konan işaret.
const GIZLI: &str = "GIZLI-BILGI";

fn agac() -> SahteAgac {
    let a = SahteAgac::yeni();
    a.yaz("etc/os-release", "NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 22.04.5 LTS\"\n")
        .yaz("proc/sys/kernel/osrelease", "6.8.0-1-generic\n")
        .yaz("proc/cpuinfo", "processor\t: 0\nmodel name\t: Örnek CPU_9 @ 2.60GHz\nprocessor\t: 1\n")
        .yaz("proc/meminfo", "MemTotal:       16777216 kB\nSwapTotal:      0 kB\n")
        .yaz("sys/devices/system/cpu/online", "0-3,6\n")
        .yaz("usr/share/misc/pci.ids", "10de  NVIDIA Corporation\n\t1f91  TU117M [GeForce GTX 1650]\n");
    let k = "sys/bus/pci/devices/0000:01:00.0";
    a.yaz(&format!("{k}/class"), "0x030000\n")
        .yaz(&format!("{k}/vendor"), "0x10de\n")
        .yaz(&format!("{k}/device"), "0x1f91\n")
        .bagla(&format!("{k}/driver"), "../../drivers/nvidia")
        .yaz("sys/module/nvidia/version", "620.70\n");
    a.yaz("sys/bus/pci/devices/0000:00:1f.0/class", "0x060100\n");
    a.yaz("sys/block/nvme0n1/size", "2097152\n").yaz("sys/block/loop0/size", "8\n");
    a.yaz("sys/block/sda/size", "4194304\n").yaz("sys/block/sda/queue/rotational", "1\n");
    // Buradan sonrası rapora hiç girmemeli.
    for yol in [
        "proc/version",
        "proc/sys/kernel/hostname",
        "etc/hostname",
        "etc/machine-id",
        "etc/passwd",
        "proc/self/mountinfo",
        "sys/block/sda/device/model",
        "sys/block/nvme0n1/device/serial",
        "sys/class/dmi/id/product_uuid",
        "sys/class/net/eth0/address",
    ] {
        a.yaz(yol, GIZLI);
    }
    a
}

fn ortam() -> Ortam {
    Ortam { oturum_turu: Some("x11".into()), masaustu: Some("ubuntu:GNOME".into()) }
}

fn olcum() -> AjanOlcumu {
    let mut a = AjanOlcumu::default();
    a.olcum.cpu.kullanim_yuzde = 41.6;
    a.olcum.cpu.sicaklik_c = Some(70.2);
    a.olcum.bellek.kullanilan = 7 << 30;
    let gizli = || GIZLI.to_owned();
    a.olcum.gpular = vec![Gpu {
        kullanim_yuzde: Some(12),
        vram_kullanilan: Some(1 << 30),
        islemler: vec![GpuIslem { ad: gizli(), ..Default::default() }],
        ..Default::default()
    }];
    let bolum = Bolum { baglama_noktasi: gizli(), ..Default::default() };
    a.olcum.diskler = vec![Disk { model: gizli(), bolumler: vec![bolum], ..Default::default() }];
    a
}

#[test]
fn tam_rapor() {
    let a = agac();
    let r = SistemRaporu::topla(a.kok(), &ortam()).olcumle(&olcum());
    assert_eq!(
        markdown(&r, &TR, Dil::Tr),
        "# Sistem raporu\n\n\
         - **Dağıtım:** Ubuntu 22.04.5 LTS\n\
         - **Çekirdek:** 6.8.0-1-generic\n\
         - **Oturum:** X11\n\
         - **Masaüstü:** ubuntu:GNOME\n\
         - **İşlemci:** Örnek CPU\\_9 @ 2.60GHz (x5)\n\
         - **Ekran kartı:** NVIDIA GeForce GTX 1650 (sürücü: nvidia 620.70)\n\
         - **RAM:** 16,0 GiB\n\
         - **Disk:** HDD, 2,0 GiB\n\
         - **Disk:** NVMe, 1,0 GiB\n\
         \n## Son ölçüm\n\n\
         - **İşlemci:** %42, 70°C\n\
         - **RAM:** 7,0 GiB\n\
         - **Ekran kartı:** %12, VRAM 1,0 GiB\n"
    );
    assert!(markdown(&r, &TR, Dil::En).contains("42%, 70°C\n- **RAM:** 7.0 GiB"));
    assert!(!format!("{r:?}").contains(GIZLI));
}

#[test]
fn programlar_yalniz_istenince_ve_yolsuz() {
    let a = agac();
    let r = SistemRaporu::topla(a.kok(), &ortam()).olcumle(&olcum());
    assert!(r.programlar.is_empty() && !markdown(&r, &TR, Dil::Tr).contains("Programlar"));
    let adlar = ["/home/biri/bin/oyun".to_owned(), "<b>x</b\n>".into(), "\n".into()];
    let m = markdown(&r.programlarla(&adlar), &TR, Dil::Tr);
    assert!(m.ends_with("## Programlar\n\n- oyun\n- b\\>\n"), "{m}");
    let cok = vec!["p".to_owned(); 500];
    assert_eq!(SistemRaporu::default().programlarla(&cok).programlar.len(), EN_COK_PROGRAM);
}

#[test]
fn bos_ve_bozuk_sistem() {
    let bos = SahteAgac::yeni();
    let r = SistemRaporu::topla(bos.kok(), &Ortam::default());
    assert_eq!(r, SistemRaporu::default());
    assert_eq!(markdown(&r, &TR, Dil::Tr), "# Sistem raporu\n\n");

    let a = SahteAgac::yeni();
    a.yaz("etc/os-release", [0xff, 0xfe, b'\n'])
        .yaz("proc/cpuinfo", format!("model name : {}", "x".repeat(200_000)))
        .yaz("proc/meminfo", format!("MemTotal: {} kB", u64::MAX))
        .yaz("sys/devices/system/cpu/online", "5-1")
        .yaz("sys/bus/pci/devices/a/class", "0x030000")
        .yaz("sys/bus/pci/devices/b/class", "0x030000")
        .yaz("sys/bus/pci/devices/b/vendor", "0x1002")
        .yaz("sys/bus/pci/devices/b/device", "0x0001")
        .yaz("sys/block/sda/size", u64::MAX.to_string());
    let mut r = SistemRaporu::topla(a.kok(), &Ortam { oturum_turu: Some("x".into()), masaustu: Some("\n".into()) });
    assert_eq!((r.dagitim.as_ref(), r.ram, r.mantiksal_islemci, r.oturum), (None, None, None, None));
    assert_eq!((r.cpu.as_ref().unwrap().len(), r.masaustu.as_ref(), r.diskler.len()), (EN_UZUN_METIN, None, 0));
    // Ad listesi ve sürücü yoksa numara kalır.
    assert_eq!(r.gpular, [EkranKarti { ad: "1002:0001".into(), surucu: None, surucu_surumu: None }]);
    r.olcum = Some(SonOlcum { cpu_yuzde: f32::NAN, cpu_sicaklik_c: Some(f32::INFINITY), ..Default::default() });
    assert!(markdown(&r, &TR, Dil::Tr).contains("- **İşlemci:** %0\n"));
}

#[test]
fn dagitim_adi_yedegi() {
    assert_eq!(dagitim_ayristir("NAME='Arch Linux'\n").as_deref(), Some("Arch Linux"));
    assert_eq!(dagitim_ayristir("VERSION_ID=\"12\"\nNAME=Debian").as_deref(), Some("Debian 12"));
}

/// Bu makinenin gerçek kimlik bilgileri; hiçbiri koda gömülmez.
fn kisisel_bilgiler() -> Vec<String> {
    let oku = |y: &str| std::fs::read_to_string(y).unwrap_or_default().trim().to_owned();
    let klasor = |y: &str| -> Vec<std::path::PathBuf> {
        std::fs::read_dir(y).map(|d| d.flatten().map(|g| g.path()).collect()).unwrap_or_default()
    };
    let mut liste: Vec<String> = ["USER", "LOGNAME", "HOME"].iter().filter_map(|a| std::env::var(a).ok()).collect();
    liste.push(oku("/proc/sys/kernel/hostname"));
    liste.push(oku("/etc/machine-id"));
    for y in klasor("/sys/class/net") {
        liste.push(oku(&y.join("address").to_string_lossy()));
    }
    for y in klasor("/sys/block") {
        liste.push(oku(&y.join("device/serial").to_string_lossy()));
        liste.push(oku(&y.join("device/model").to_string_lossy()));
    }
    for y in klasor("/dev/disk/by-uuid") {
        liste.extend(y.file_name().map(|a| a.to_string_lossy().into_owned()));
    }
    for satir in oku("/proc/self/mountinfo").lines() {
        // "/" ve "/boot" gibi genel yollar kişisel değildir, tek harf her metinde geçer.
        liste.extend(satir.split(' ').nth(4).filter(|n| n.starts_with("/media/")).map(str::to_owned));
    }
    liste.retain(|k| k.len() > 2);
    liste
}

#[test]
fn bu_makinenin_kimligi_rapora_girmez() {
    let r = SistemRaporu::topla(Path::new("/"), &Ortam::surecten()).olcumle(&olcum());
    let cikti = format!("{}\n{r:?}", markdown(&r, &TR, Dil::Tr)).to_lowercase();
    println!("{}", markdown(&r, &TR, Dil::Tr));
    let kimlikler = kisisel_bilgiler();
    assert!(!kimlikler.is_empty(), "denetlenecek kimlik bulunamadı");
    for (i, k) in kimlikler.iter().enumerate() {
        // Değer hata iletisine yazılmaz.
        assert!(!cikti.contains(&k.to_lowercase()), "{i}. kişisel bilgi raporda geçiyor");
    }
}
